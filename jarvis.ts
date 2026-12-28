/**
 * jarvis.ts — Main Entry Point (v2)
 * ─────────────────────────────────────────────────────────────────────────────
 * Upgraded to route all input through the new Central Orchestration Kernel.
 *
 * Changes from v1:
 *   - jarvisBrain.execute() → orchestrator.process()
 *   - agentStateMachine handles interrupt state (via systemController shim)
 *   - All voice pipeline events still work exactly as before
 *   - Self-healing, watchdog, fsWatcher unchanged
 *   - Reflection is inline TypeScript: core/reflectionEngine.ts for each
 *     request, core/goalLearning.ts across goals. The old 30-minute Python job
 *     (voice/reflectionEngine.py, which no longer exists) was removed.
 */

// First, before any other module runs (owner-approved, 2026-12-17): a JARVIS started by a server of its own dev tool stops here.
import './system/startupGuard.js';
import 'dotenv/config';
import { wireExecutionTracing } from './monitoring/traceWiring.js';
import { startIssueRecording } from './core/issueStore.js';
import { hasNoWords } from './core/cliInput.js';
import { handleSelfHealCommand } from './core/selfHealCommands.js';
import { handleModelCommand } from './core/modelCommands.js';
import { healthLedger } from './monitoring/healthLedger.js';
import { configValidator } from './config/configValidator.js';
import { llmConfig } from './config/llmconfig.js';
import * as readline from 'readline';
import * as path from 'path';
import * as fs from 'fs';
import { fileURLToPath } from 'url';

import { memoryManager }   from './memory/memoryManager.js';
import { nodeBridge }      from './bridge/nodeBridge.js';
import { orchestrator, normalizeVoiceInput }    from './core/orchestrator.js';
import { brainLoop }       from './core/brainLoop.js';
import { conversationBus } from './core/conversationBus.js';
import { agentStateMachine, AgentState, speechStartMovesState, tryTransition } from './core/agentStateMachine.js';
import { endListening as endListeningSession, resumeWakeWordWhenFree, sttRecording } from './core/listenSession.js';
import { evaluateEcho }    from './core/voiceEchoFilter.js';
import { voiceWhileBusy }  from './core/deterministicRoutes.js';
import { mergePendingVoiceContinuation, shouldUseContinuationContext, accumulateContinuationFragment } from './core/voiceContinuation.js';
import { queuedCommandMaxAgeMs, DROPPED_COMMAND_NOTICE, followUpSeconds, visionEnabled } from './core/voiceSettings.js';
import { answerListenSeconds, earlyApproval, HELD_WAKE_MS, justApproved, wakeWordDuringApproval, wakeWordWhileAsking } from './core/voiceApprovalListen.js';
import { followUpRejection } from './core/followUpFilter.js';

// Compat shim — unchanged API surface
import { systemController, SystemState } from './core/stateShim.js';

// Self-healing system
import { selfHealingManager } from './self_healing/selfHealingManager.js';
import { pipelineRegistry }   from './self_healing/pipelineRegistry.js';
import { pipelineWatchdog }   from './self_healing/pipelineWatchdog.js';
import { fsWatcher }          from './self_healing/fsWatcher.js';

// NEW: Phase 1 — shutdown hook imports
import { goalManager }           from './core/goalManager.js';
import { approvalGate }          from './security/approvalGate.js';
import { redact }                from './security/redactor.js';
// NEW: Phase 2 — Runtime health dashboard
import { runtimeDashboard }      from './monitoring/runtimeDashboard.js';
// NEW: Phase 3 — Vector memory supervisor
import { vectorMemorySupervisor } from './memory/vectorMemorySupervisor.js';
// NEW: PC State Observer
import { systemStateObserver }    from './perception/systemStateObserver.js';
import { healthManager }          from './monitoring/healthManager.js';
import { ensureAgentSystem, shutdownAgentSystem } from './core/agents/jarvisAgents.js';
import { startGoalRuntime, stopGoalRuntime } from './core/goalService.js';
import { backupIntervalMs, backupRestore } from './system/backupRestore.js';
import { goalStatusText } from './core/goalTools.js';
import { createCrashPolicy } from './system/crashPolicy.js';
import { runShutdownSteps } from './system/shutdownSteps.js';
import { resourceMonitor } from './monitoring/resourceMonitor.js';
import { CONTROL_CENTER_DEFAULT_PORT, startControlCenter, type ControlCenter } from './system/controlCenter.js';
import { llmStatus } from './bridge/llmStatus.js';
import { scheduleObscuraBootRead } from './control/obscura/obscuraSupervisor.js';

/** The local Control Center, when JARVIS_CONTROL_CENTER=1 started it. */
let controlCenter: ControlCenter | null = null;

const __dirname = path.dirname(fileURLToPath(import.meta.url));

// ─── Global Error Handlers ────────────────────────────────────────────────────

// REL-02: these only logged, and JARVIS went on in an unknown state. An
// uncaught exception now saves and shuts down with exit code 1; repeated
// unhandled rejections do the same (system/crashPolicy.ts).
const crashPolicy = createCrashPolicy({ shutdown: (reason, code) => shutdown(reason, code) });
process.on('uncaughtException', (err) => crashPolicy.onUncaughtException(err));
process.on('unhandledRejection', (err) => crashPolicy.onUnhandledRejection(err));

// ─── Phase 4: Mic Ownership State Machine ──────────────────────────────────────────────────────────────
// Only one subsystem can "own" the microphone at a time:
//   NONE       — mic is released, not actively captured by any subsystem
//   WAKE_WORD  — wakeWords.py is capturing for wake detection
//   STT        — stt.py is capturing for command transcription
//
// This prevents the classic race where WakeWord resumes while STT is still
// recording, causing double-capture and phantom wake-word triggers.

const enum MicOwner { NONE = 'NONE', WAKE_WORD = 'WAKE_WORD', STT = 'STT' }
let _micOwner: MicOwner = MicOwner.NONE;
let _micOwnerSince = 0;

function takeMic(owner: MicOwner, reason: string): boolean {
  if (_micOwner === owner) return true; // already owner
  if (_micOwner !== MicOwner.NONE) {
    console.warn(`[MicOwner] ${owner} tried to take mic but it is owned by ${_micOwner} (${reason}). Rejected.`);
    return false;
  }
  console.log(`[MicOwner] ${owner} now owns mic (${reason})`);
  _micOwner = owner;
  _micOwnerSince = Date.now();
  return true;
}

function releaseMic(owner: MicOwner, reason: string): void {
  if (_micOwner !== owner) {
    if (_micOwner !== MicOwner.NONE) {
      console.warn(`[MicOwner] ${owner} tried to release mic but owner is ${_micOwner} (${reason}). Ignoring.`);
    }
    return;
  }
  const held = Date.now() - _micOwnerSince;
  console.log(`[MicOwner] ${owner} released mic after ${held}ms (${reason})`);
  _micOwner = MicOwner.NONE;
}

// ─── Boot ─────────────────────────────────────────────────────────────────────

console.log('===================================');
console.log('🚀 JARVIS AI SYSTEM STARTING... v2');
console.log('===================================');

let hasStarted = false;

// ─── Voice Input Arbitration Queue ───────────────────────────────────────────
// Holds voice commands that arrived while orchestrator was busy (PLANNING /
// EXECUTING / OBSERVING / REFLECTING / REPAIRING). Replayed after the current
// task completes and the state machine returns to IDLE.
interface QueuedVoiceInput {
  text: string;
  timestamp: number;
}
const voiceInputQueue: QueuedVoiceInput[] = [];

// ─── JS-Side STT Debug Logging ───────────────────────────────────────────────
// Part B (TS side): also log STT events from the NodeBridge handler.

const JS_STT_LOG = path.join(__dirname, 'data', 'logs', 'stt_debug.log');
let sttLogDirReady: Promise<void> | null = null;

function appendSttLogLine(entry: string): void {
  sttLogDirReady ??= fs.promises.mkdir(path.dirname(JS_STT_LOG), { recursive: true }).then(() => undefined);
  void sttLogDirReady
    .then(() => fs.promises.appendFile(JS_STT_LOG, entry + '\n', 'utf8'))
    .catch(() => {
      // STT debug logging must never block or crash the voice path.
    });
}

function sttJsLog(event: string, text: string, note?: string): void {
  try {
    const entry = JSON.stringify({
      ts: new Date().toISOString(),
      source: 'jarvis.ts',
      event,
      text: redact(text).slice(0, 200),
      ...(note ? { note: note.slice(0, 120) } : {}),
    });
    appendSttLogLine(entry);
  } catch {
    // log errors must never crash the main process
  }
}

// ─── Echo Filter (Part E) ─────────────────────────────────────────────────────
// Protects command keywords (open, launch, start, youtube, …) from being
// wrongly discarded when word-overlap ratio is borderline.

const COMMAND_KEYWORDS_SET = new Set([
  'open', 'launch', 'start', 'close', 'run', 'stop', 'play', 'search',
  'youtube', 'google', 'chrome', 'notepad', 'calculator', 'spotify',
]);

function hasCommandKeyword(text: string): boolean {
  const words = text.toLowerCase().replace(/[^a-z0-9\s]/g, '').split(/\s+/).filter(Boolean);
  return words.some(w => COMMAND_KEYWORDS_SET.has(w));
}

function isCommandLike(text: string): boolean {
  const clean = text.toLowerCase().replace(/[^a-z0-9\s]/g, '').trim();
  const words = clean.split(/\s+/).filter(Boolean);
  if (words.length < 2) return false;
  
  const commandVerbs = ['open', 'launch', 'start', 'run', 'play', 'search', 'close', 'stop'];
  const hasVerb = words.some(w => commandVerbs.includes(w));
  return hasVerb;
}

function drainVoiceInputQueue(): void {
  // REL-03: a `_isDraining` flag was set and cleared with nothing in between
  // that could run in parallel (this function never awaits), so it guarded
  // nothing. One item is taken per call.
  if (voiceInputQueue.length === 0) return;

  const now = Date.now();
  const item = voiceInputQueue.shift();
  if (!item) return;

  // PHASE2-QUEUE-1: commands that waited too long are discarded. The limit
  // was a fixed 6 s, shorter than one request on a slow PC, so a command
  // JARVIS had promised to "get to right after this" was dropped in silence.
  if (now - item.timestamp > queuedCommandMaxAgeMs()) {
    console.log(`[JARVIS] Dropped stale queued command: "${item.text}" (age: ${((now - item.timestamp) / 1000).toFixed(1)}s)`);
    sttJsLog('STT_QUEUE_STALE_DROPPED', item.text, `age=${((now - item.timestamp) / 1000).toFixed(1)}s`);
    nodeBridge.speakToClients(DROPPED_COMMAND_NOTICE);
    drainVoiceInputQueue();
    return;
  }

  const cur = agentStateMachine.currentState;
  const BUSY_STATES: AgentState[] = [
    AgentState.PLANNING,
    AgentState.EXECUTING,
    AgentState.OBSERVING,
    AgentState.REFLECTING,
    AgentState.REPAIRING,
    AgentState.SPEAKING,
  ];

  if (BUSY_STATES.includes(cur)) {
    // Put back if still busy
    voiceInputQueue.unshift(item);
    return;
  }

  console.log(`[JARVIS] Draining queued command: "${item.text}"`);
  sttJsLog('STT_QUEUE_DRAINED', item.text);

  tryTransition(AgentState.PROCESSING_STT, 'queued voice command');

  orchestrator.process(item.text, 'voice').catch(err => {
    console.error('[Voice] Queued command execution error:', err);
  });
}

function isEcho(sttText: string, lastTtsText: string): boolean {
  // Phase 4: Pass ttsStartedMs for barge-in echo detection
  const decision = evaluateEcho(
    sttText,
    lastTtsText,
    orchestrator,
    nodeBridge.lastTtsTimestamp,
    nodeBridge.ttsStartedMs,
    nodeBridge.ttsEndedMs,
  );
  const accepted = !decision.isEcho;
  console.log(
    `[EchoFilter] ${accepted ? 'accepted' : 'rejected'} reason="${decision.reason}" ` +
    `combined=${decision.overlapScore.toFixed(2)} uni=${decision.unigramScore.toFixed(2)} bi=${decision.bigramScore.toFixed(2)} ` +
    `stt="${sttText}" lastTts="${lastTtsText}"`
  );
  try {
    const entry = JSON.stringify({
      ts: new Date().toISOString(),
      source: 'jarvis.ts',
      event: accepted ? 'ECHO_ACCEPTED' : 'ECHO_REJECTED',
      decision: accepted ? 'accepted' : 'rejected',
      reason: decision.reason,
      overlapScore: decision.overlapScore,
      lastTtsText,
      sttText,
    });
    appendSttLogLine(entry);
  } catch {
    // ignore log write errors
  }
  return decision.isEcho;
}

async function startJarvis() {
  if (hasStarted) {
    console.warn('[JARVIS] startJarvis() called again. Ignoring duplicate startup.');
    return;
  }
  hasStarted = true;
  
  const startTime = Date.now();
  const timings: Record<string, number> = {};

  try {
    console.log('🔹 Loading configuration...');

    // 0. Validate configuration BEFORE any subsystem starts (JARVIS-011).
    // configValidator existed but was called from nowhere, so a missing
    // GROQ_API_KEY surfaced as a 401 midway through the first request instead
    // of as a clear message at startup.
    const configReport = configValidator.validate();
    console.log(configReport.summary);
    // Warnings were counted but never shown, so a wrong model name or provider
    // was only discovered by the first failing request.
    for (const issue of configReport.issues.filter(i => i.level === 'WARNING' && !i.field.startsWith('REDIS'))) {
      console.warn(`   ⚠ [${issue.field}] ${issue.message}\n     → ${issue.fix}`);
    }
    if (!configReport.canStart) {
      console.error('\n❌ JARVIS cannot start with the current configuration:\n');
      for (const issue of configReport.issues.filter(i => i.level === 'CRITICAL')) {
        console.error(`   [${issue.field}] ${issue.message}`);
        console.error(`   → ${issue.fix}\n`);
      }
      process.exit(1);
    }

    // 0b. Join the structured logger to the task graph's event stream so a
    // request produces one traceable, correlated record (JARVIS-015).
    wireExecutionTracing();

    // 0c. Failures observed from here on are kept, deduplicated by signature, in
    // data/repairs (core/issueStore.ts); ledger successes resolve what they prove.
    startIssueRecording(healthLedger);
    // Idle and during-conversation healing (core/selfHealScheduler.ts, Phase 4 step 4): both act only when the
    // owner switches them on (self-heal idle on / self-heal conversation on); off by default.
    void import('./core/selfHealScheduler.js').then(({ startSelfHealScheduler }) => startSelfHealScheduler())
      .catch((err) => console.warn('[SelfHeal] ⚠️ the self-healing scheduler did not start:', (err as Error).message));
    // A repair that JARVIS's own restart interrupted waits for you (core/repairRun.ts).
    const { repairRunner } = await import('./core/repairRun.js');
    repairRunner.load();
    if (repairRunner.active()?.status === 'AWAITING_APPROVAL') console.log('[Repair] ⏸️  A repair was interrupted by a restart; say "continue the repair" or "stop healing".');
    // The second brain in the Obsidian vault (memory/secondBrain.ts): only when JARVIS_OBSIDIAN_VAULT is set.
    try {
      const { startSecondBrain } = await import('./memory/secondBrain.js');
      const { issueStore } = await import('./core/issueStore.js');
      startSecondBrain(console.log, (fn) => { issueStore.onResolved(fn); });
    } catch (err) { console.warn('[SecondBrain] ⚠️ not started:', (err as Error).message); }

    // 1. Parallel Core Systems Init (Memory + Goals)
    const tMemory = Date.now();
    console.log('🔹 Initializing memory & core systems in parallel...');
    await Promise.all([
      memoryManager.init(),
      goalManager.init(),
    ]);
    timings['Core Memory & Goals'] = Date.now() - tMemory;

    // 1a. Vector Memory Supervisor (Phase 3) — non-blocking fire-and-forget
    const tVector = Date.now();
    console.log('🔹 Starting vector memory supervisor...');
    vectorMemorySupervisor.start().catch(err =>
      console.warn('[Startup] Vector supervisor non-fatal error:', err)
    );
    timings['Vector Memory Supervisor'] = Date.now() - tVector;

    if (llmConfig.primary === 'anthropic' && llmConfig.anthropic) {
      console.log(`🔹 LLM: Claude — brain ${llmConfig.anthropic.model}, fast ${llmConfig.anthropic.fastModel}` +
        (llmConfig.apiKey ? `; fallback ${llmConfig.provider} (${llmConfig.model}, ${llmConfig.fastModel})` : '; no fallback'));
    } else {
      console.log(`🔹 LLM: ${llmConfig.provider} at ${llmConfig.baseURL} — brain ${llmConfig.model}, fast ${llmConfig.fastModel}` +
        (llmConfig.reasoningEffort ? `, reasoning_effort=${llmConfig.reasoningEffort}` : ''));
    }
    for (const note of llmConfig.providerNotes) console.log(`   ℹ ${note}`);

    // 2. WebSocket server & Brain loop
    const tBridge = Date.now();
    nodeBridge.start();
    brainLoop.start();
    timings['NodeBridge & Brain Loop'] = Date.now() - tBridge;

    // 3. Deferred Non-Critical Background Observers (started right after core online)
    setImmediate(() => {
      systemStateObserver.start();
      runtimeDashboard.start(60_000, true);
      // The specialist agents (core/agents); the A2A endpoint only if JARVIS_A2A_PORT is set.
      // Then the Goal Runtime, which runs stored goals through those agents.
      ensureAgentSystem({ startHttp: true })
        .catch((err) => console.warn('[JARVIS] Agent system did not start:', err))
        .then(() => startGoalRuntime())
        .catch((err) => console.warn('[JARVIS] Goal Runtime did not start; goals are kept and run at the next start:', err));
      // Snapshots of memory, goals and logs (data/backups); JARVIS_BACKUP_INTERVAL_HOURS=0 turns them off.
      const every = backupIntervalMs();
      if (every > 0) backupRestore.startScheduled(every);
      else console.log('[BackupRestore] Scheduled backups are off (JARVIS_BACKUP_INTERVAL_HOURS=0).');
      // CPU, event-loop lag and heap, sampled every 10 s; warns only above its
      // thresholds (PERF-05: the readings the budgets are to be set from).
      resourceMonitor.start();
      // The local Control Center (OPS-01), only when asked for: JARVIS_CONTROL_CENTER=1.
      if (process.env['JARVIS_CONTROL_CENTER'] === '1') {
        const port = Number(process.env['JARVIS_CONTROL_CENTER_PORT']) || CONTROL_CENTER_DEFAULT_PORT;
        startControlCenter({
          port,
          extraStatus: () => ({ llm: llmStatus.snapshot(), resources: resourceMonitor.getLatest(), trend: resourceMonitor.getTrend() }),
        })
          .then((cc) => { controlCenter = cc; })
          .catch((err) => console.warn(`[JARVIS] Control Center did not start: ${redact(err instanceof Error ? err.message : String(err))}`));
      }
    });

    // Register barge-in hook to clear voice command queue
    orchestrator.onBargeIn.push(() => {
      console.log('[JARVIS] Clearing voiceInputQueue on orchestrator barge-in.');
      voiceInputQueue.length = 0;
    });

    // 4. Voice services via SelfHealingManager
    const tServices = Date.now();
    const launchPythonServiceStaggered = (script: string, label: string, delayMs: number) => {
      console.log(`[Startup] Scheduling ${label} startup in ${delayMs}ms (${script}).`);
      const startService = () => {
        console.log(`[Startup] Launching ${label} (${script}).`);
        selfHealingManager.launchPythonService(script, label);
      };
      if (delayMs <= 0) {
        startService();
        return;
      }
      setTimeout(startService, delayMs).unref?.();
    };

    launchPythonServiceStaggered('tts.py', 'TTS', 0);
    launchPythonServiceStaggered('stt.py', 'STT', 0);
    launchPythonServiceStaggered('wakeWords.py', 'WakeWord', 500);
    if (visionEnabled()) {
      launchPythonServiceStaggered('../vision/screen_capture.py', 'Vision', 5000);
    } else {
      console.log('[Startup] Vision service not started (JARVIS_VISION=off).');
    }
    timings['Python Services Launch'] = Date.now() - tServices;

    // ── Voice Loop Part 1: Wake word → trigger STT listen ──────────────────
    let isSttListening = false;
    let pendingVoicePrefix: string | null = null;
    let pendingVoicePrefixExpiresAt = 0;
    const CONTINUATION_DURATION_SECONDS = 10;

    const activateWakeWordContinuation = (reason: string) => {
      console.warn(`[JARVIS] WakeWord continuation active (${reason}) for ${CONTINUATION_DURATION_SECONDS}s.`);
      nodeBridge.sendToRole('wakeword', {
        type: 'command',
        payload: { action: 'context_active', duration: CONTINUATION_DURATION_SECONDS },
      });
    };

    const rememberVoicePrefix = (partialCommand: string | undefined) => {
      const partial = normalizeVoiceInput(partialCommand ?? '');
      if (!shouldUseContinuationContext(partial)) return;
      pendingVoicePrefix = partial;
      pendingVoicePrefixExpiresAt = Date.now() + CONTINUATION_DURATION_SECONDS * 1000;
      console.log(`[JARVIS] Waiting for voice continuation after partial command: "${pendingVoicePrefix}"`);
      activateWakeWordContinuation('partial_command');
    };

    /**
     * Phase 4: accumulateContinuationFragment is used for multi-pause speech.
     * Each time a continuation fragment arrives, the expiry window resets from NOW.
     */
    const accumulateVoicePrefix = (fragment: string): void => {
      pendingVoicePrefix = accumulateContinuationFragment(pendingVoicePrefix, fragment);
      pendingVoicePrefixExpiresAt = Date.now() + CONTINUATION_DURATION_SECONDS * 1000;
      console.log(`[JARVIS] Accumulated continuation buffer: "${pendingVoicePrefix}" (expires in ${CONTINUATION_DURATION_SECONDS}s)`);
    };

    const applyPendingVoicePrefix = (text: string): string => {
      if (!pendingVoicePrefix) return text;
      if (Date.now() > pendingVoicePrefixExpiresAt) {
        console.log(`[JARVIS] Continuation prefix expired: "${pendingVoicePrefix}"`);
        pendingVoicePrefix = null;
        pendingVoicePrefixExpiresAt = 0;
        return text;
      }

      const merged = mergePendingVoiceContinuation(pendingVoicePrefix, text);
      if (merged !== text) {
        console.log(`[JARVIS] Merged voice continuation: "${pendingVoicePrefix}" + "${text}" -> "${merged}"`);
      }
      pendingVoicePrefix = null;
      pendingVoicePrefixExpiresAt = 0;
      return merged;
    };

    nodeBridge.on('client_ready', (msg) => {
      const role = (msg.payload as any)?.role;
      if (role === 'stt')      console.log('🔹 STT Ready!');
      else if (role === 'tts') console.log('🔹 TTS Ready!');
      else if (role === 'wakeword') console.log('🔹 WakeWord Ready!');
    });

    nodeBridge.onBridgeEvent('client_connected', (role: string) => {
      console.log(`[JARVIS] 🟢 Voice client connected: ${role} — refreshing dashboard...`);
      runtimeDashboard.refresh().catch(() => {});
    });

    nodeBridge.onBridgeEvent('stt_unavailable', (data: { reason?: string; pendingMs?: number }) => {
      const pendingMs = data?.pendingMs ?? 0;
      console.warn(`[JARVIS] STT unavailable while waiting for listen_start (${pendingMs}ms). Keeping WakeWord continuation enabled.`);
      sttJsLog('STT_UNAVAILABLE', '', data?.reason ?? 'listen_start_timeout');
      activateWakeWordContinuation('stt_unavailable');
    });

    nodeBridge.on('wake_word', async (msg) => {
      const detected    = (msg.payload as any)?.detected as boolean | undefined;
      const hasCommand  = (msg.payload as any)?.has_command as boolean | undefined;
      const partialCommand = (msg.payload as any)?.partial_command as string | undefined;

      if (detected) {
        console.log(`[NodeBridge] RX type=wake_word role=wakeword has_command=${hasCommand ?? false}`);
        if (!hasCommand) {
          rememberVoicePrefix(partialCommand);
        }

        // Phase 4: WakeWord is releasing mic; STT will take ownership
        releaseMic(MicOwner.WAKE_WORD, 'wake_word_detected');

        // While an approval waits for a spoken answer, "Jarvis" starts the answer: it used to
        // interrupt the task and cancel the approval (owner's PC, 2026-12-05).
        if (wakeWordDuringApproval(!!hasCommand, {
          window: () => approvalGate.voiceAnswerWindow(),
          startListening: () => {
            isSttListening = true;
            takeMic(MicOwner.STT, 'approval_answer');
            if (!nodeBridge.sendListenStart()) activateWakeWordContinuation('stt_not_ready_for_approval');
          },
          log: (m) => console.log(m),
        })) return;

        // Still asking: the words after "Jarvis" decide (stt_result below).
        if (wakeWordWhileAsking(!!hasCommand, approvalGate.stillAsking() || justApproved(approvalGate.recentDecisions(1)), (m) => console.log(m))) {
          heldWakeAt = Date.now();
          return;
        }

        if (interruptForWakeWord(!!hasCommand)) return;

        console.log('[JARVIS] 🗣️  Wake word detected — pausing WakeWord & signalling STT...');
        nodeBridge.sendToRole('wakeword', { type: 'command', payload: { action: 'pause' } });

        if (!hasCommand) {
          // No inline command — ask STT to listen
          if (!isSttListening) {
            isSttListening = true;
            takeMic(MicOwner.STT, 'wake_no_command');
            tryTransition(AgentState.LISTENING, 'resume listening');
            console.log('[JARVIS] Wake word detected; requesting STT listen_start');
            const listenStarted = nodeBridge.sendListenStart();
            if (!listenStarted) {
              activateWakeWordContinuation('stt_not_ready');
            }
          } else {
            console.log('[JARVIS] STT already listening, ignoring duplicate listen_start.');
          }
        }
        // If hasCommand=true, wakeWords.py already sent stt_result inline — no listen_start needed
      }
    });

    /** When "Jarvis …" was heard while JARVIS asked for an approval; 0 once its words have come. */
    let heldWakeAt = 0;

    /** A wake word while JARVIS speaks or works stops that. False when it does neither. */
    const interruptForWakeWord = (hasCommand: boolean): boolean => {
      const cur = agentStateMachine.currentState;
      const isSpeaking = conversationBus.isSpeaking || cur === AgentState.SPEAKING;
      const BUSY_STATES: AgentState[] = [
        AgentState.PLANNING,
        AgentState.EXECUTING,
        AgentState.OBSERVING,
        AgentState.REFLECTING,
        AgentState.REPAIRING,
      ];

      if (isSpeaking || BUSY_STATES.includes(cur)) {
        console.log(`[JARVIS] Wake word accepted as barge-in/interrupt during state=${cur}`);
        // Stop TTS
        nodeBridge.sendToRole('tts', { type: 'command', payload: { action: 'stop' } });
        // Pause/clear WakeWord
        nodeBridge.sendToRole('wakeword', { type: 'command', payload: { action: 'clear' } });
        nodeBridge.sendToRole('wakeword', { type: 'command', payload: { action: 'pause' } });
        // Clear voice queue
        voiceInputQueue.length = 0;

        // Transition to INTERRUPTED safely
        agentStateMachine.interrupt();

        if (!hasCommand) {
          isSttListening = true;
          takeMic(MicOwner.STT, 'interrupt_listen');
          tryTransition(AgentState.LISTENING, 'resume listening');
          console.log('[JARVIS] Requesting STT listen_start after interrupt');
          const listenStarted = nodeBridge.sendListenStart();
          if (!listenStarted) {
            activateWakeWordContinuation('stt_not_ready_after_interrupt');
          }
        }
        return true;
      }
      return false;
    };

    /**
     * A listen session that produced nothing (stt_no_speech, or the LISTENING
     * watchdog): JARVIS goes back to waiting for the wake word. Before this,
     * a session whose audio the VAD gate rejected sent nothing back: the state
     * stayed LISTENING, STT kept the mic and the wake word stayed paused, so
     * JARVIS was deaf until something unrelated resumed it (BUG-1).
     */
    const endListening = (reason: string, stuck = false): void => endListeningSession(reason, {
      micOwner: () => _micOwner,
      releaseSttMic: (why) => releaseMic(MicOwner.STT, why),
      setListening: (on) => { isSttListening = on; },
      resumeWakeWord: () => nodeBridge.sendToRole('wakeword', { type: 'command', payload: { action: 'resume' } }),
      log: (event, why) => sttJsLog(event, '', why),
    }, stuck);

    nodeBridge.on('stt_no_speech', (msg) => {
      const reason = String((msg.payload as any)?.reason ?? 'no_speech').slice(0, 60);
      console.log(`[JARVIS] STT heard nothing to transcribe (${reason}); back to the wake word.`);
      endListening(`stt_${reason}`);
    });

    // A spoken approval: once JARVIS has finished asking, the wake-word listener forwards what
    // is said without "Jarvis" until the answer time ends. Only an idle JARVIS opened that window,
    // so "approve" was heard, dropped, and the request timed out (owner's PC, 2026-12-06).
    approvalGate.onVoiceAnswerWindow((w) => {
      const seconds = answerListenSeconds(w);
      console.log(`[JARVIS] Listening ${seconds}s for the answer to the approval (no wake word needed).`);
      nodeBridge.sendToRole('wakeword', { type: 'command', payload: { action: 'context_active', duration: seconds } });
    });

    // ── Voice Loop Part 2: STT result → orchestrator → TTS ─────────────────
    nodeBridge.on('stt_result', async (msg) => {
      isSttListening = false;
      // Phase 4: STT is done — release mic ownership. Results also arrive from
      // the wake-word process (inline "Jarvis, open Chrome" and follow-ups),
      // when STT never held the mic; releasing then only logged a warning.
      if (_micOwner === MicOwner.STT) releaseMic(MicOwner.STT, 'stt_result_received');

      const rawText = (msg.payload as any).text as string | undefined;

      // Part B (JS side): log what arrived
      sttJsLog('STT_RECEIVED', rawText ?? '', rawText ? '' : 'empty payload');

      if (!rawText) {
        console.warn('[JARVIS] Received stt_result message with empty payload text.');
        sttJsLog('STT_DROPPED_EMPTY', '', 'stt_result arrived with no text');
        return;
      }

      // An answer to the approval JARVIS is waiting for is not a new command.
      // Checked before the echo filter: the request itself says "approve or
      // confirm", so the filter would drop the user's answer as an echo; the
      // gate ignores what it hears while JARVIS is still asking.
      // Said without the wake word (the follow-up window; wakeWords.py labels it): anyone in the room.
      const viaFollowUp = (msg.payload as any)?.via === 'follow_up';
      if (approvalGate.offerVoiceAnswer(rawText, { followUp: viaFollowUp })) {
        sttJsLog('STT_APPROVAL_ANSWER', rawText, 'taken as the answer to the pending approval');
        nodeBridge.sendToRole('wakeword', { type: 'command', payload: { action: 'resume' } });
        return;
      }
      // "Jarvis …" said while JARVIS was still asking: an early "approve" approves nothing and stops nothing;
      // any other words are the interruption the wake word was held for.
      const heldWake = heldWakeAt > 0 && Date.now() - heldWakeAt < HELD_WAKE_MS;
      heldWakeAt = 0;
      if ((heldWake || approvalGate.stillAsking()) && earlyApproval(rawText)) {
        console.log(`[JARVIS] "${rawText.slice(0, 60)}" is no answer now: JARVIS is still asking, or has the answer already.`);
        sttJsLog('STT_APPROVAL_TOO_EARLY', rawText, 'JARVIS had not finished asking');
        nodeBridge.sendToRole('wakeword', { type: 'command', payload: { action: 'resume' } });
        return;
      }
      if (heldWake) interruptForWakeWord(true);
      // An extra safeguard for the English-only local voice (core/followUpFilter.ts).
      if (viaFollowUp) {
        const notACommand = followUpRejection(rawText);
        if (notACommand) {
          console.log(`[JARVIS] Follow-up ignored: "${rawText.slice(0, 60)}" — ${notACommand}.`);
          sttJsLog('STT_FOLLOWUP_IGNORED', rawText, notACommand);
          nodeBridge.sendToRole('wakeword', { type: 'command', payload: { action: 'resume' } });
          return;
        }
      }

      // Voice Input Normalization (Requirement 2)
      let text = normalizeVoiceInput(rawText);
      text = applyPendingVoicePrefix(text);
      console.log(`[JARVIS] Normalized voice input: "${text}" (raw: "${rawText}")`);

      if (!text) {
        console.warn('[JARVIS] STT result normalized to empty string.');
        sttJsLog('STT_DROPPED_EMPTY_NORMALIZED', rawText, 'normalized to empty string');
        nodeBridge.sendToRole('wakeword', { type: 'command', payload: { action: 'resume' } });
        return;
      }

      // Echo Suppression Check (Part E)
      if (isEcho(text, nodeBridge.lastTtsText)) {
        console.log(`[JARVIS] Echo detected and suppressed: "${text}" (last TTS was: "${nodeBridge.lastTtsText}")`);
        sttJsLog('ECHO_SUPPRESSED', text, `last TTS: ${nodeBridge.lastTtsText.slice(0, 60)}`);
        nodeBridge.sendToRole('wakeword', { type: 'command', payload: { action: 'resume' } });
        return;
      }

      // Self-healing commands (core/selfHealCommands.ts, Phase 4 step 3): "self-heal status", "turn off idle
      // healing", … A mode switch from the follow-up window (no "Jarvis") changes nothing.
      const heal = handleSelfHealCommand(text, { source: 'voice', viaWake: !viaFollowUp });
      if (heal) {
        console.log(`[JARVIS] ${heal.text}`);
        sttJsLog('STT_SELF_HEAL_COMMAND', text, 'self-healing command');
        nodeBridge.sendToRole('wakeword', { type: 'command', payload: { action: 'resume' } });
        nodeBridge.speakToClients(heal.spoken);
        heal.settled?.then((report) => console.log(`[JARVIS] ${report}`)).catch(() => { /* the repair runner logs its own failure */ });
        return;
      }

      // Drop low-value fragment (under 2 words unless they match action verbs, stop triggers, or registered aliases)
      const cleanInput = text.toLowerCase().replace(/[^a-z0-9\s]/g, '').trim();
      const words = cleanInput.split(/\s+/).filter(Boolean);
      
      const actionVerbs = ['open', 'launch', 'start', 'close', 'kill', 'stop', 'exit', 'press', 'type', 'click', 'run', 'show', 'get', 'is', 'help', 'status', 'cancel', 'pause', 'resume', 'shutdown', 'focus', 'switch', 'list', 'what', 'move', 'copy', 'delete', 'rename'];
      const aliases = ['youtube', 'google', 'gmail', 'github', 'notepad', 'cmd', 'calculator', 'spotify', 'chrome', 'firefox', 'edge'];
      const simplePhrases = ['hello', 'hi', 'hey', 'how are you', 'thank you', 'thanks', 'good morning', 'good evening', 'good night', 'okay', 'ok', 'yes', 'no'];

      const isAction = words.some(w => actionVerbs.includes(w));
      const isAlias = words.some(w => aliases.includes(w));
      const isSimplePhrase = simplePhrases.includes(cleanInput);

      const isValidCommand = words.length >= 2 || isAction || isAlias || isSimplePhrase;

      if (!isValidCommand) {
        console.log(`[JARVIS] Dropped low-value fragment: "${text}"`);
        sttJsLog('STT_DROPPED_FRAGMENT', text, `words=${words.length}, no action verb/alias/phrase matched`);
        nodeBridge.sendToRole('wakeword', { type: 'command', payload: { action: 'resume' } });
        return;
      }

      pipelineRegistry.recordSuccess('wake_to_stt');
      pipelineRegistry.recordSuccess('stt_to_brain');
      nodeBridge.sendToRole('wakeword', { type: 'command', payload: { action: 'resume' } });

      const cur = agentStateMachine.currentState;
      const isSpeaking = conversationBus.isSpeaking || cur === AgentState.SPEAKING;

      if (isSpeaking) {
        console.log('[JARVIS] STT result received during SPEAKING. Treating as barge-in.');
        
        // Stop TTS
        nodeBridge.sendToRole('tts', { type: 'command', payload: { action: 'stop' } });
        // Pause/clear WakeWord
        nodeBridge.sendToRole('wakeword', { type: 'command', payload: { action: 'clear' } });
        nodeBridge.sendToRole('wakeword', { type: 'command', payload: { action: 'pause' } });
        // Clear queue
        voiceInputQueue.length = 0;
        
        // Transition SPEAKING -> INTERRUPTED
        agentStateMachine.interrupt();
      }

      // Now the state is INTERRUPTED (or IDLE/LISTENING/etc. or busy)
      const nextState = agentStateMachine.currentState;

      // ── Busy-state arbitration ──────────────────────────────────────────────
      const BUSY_STATES: AgentState[] = [
        AgentState.PLANNING,
        AgentState.EXECUTING,
        AgentState.OBSERVING,
        AgentState.REFLECTING,
        AgentState.REPAIRING,
      ];

      if (BUSY_STATES.includes(nextState)) {
        // Check if this is a safe deterministic command (open YouTube, stop, etc.)
        const route = orchestrator.matchDeterministicCommand(text);
        const whileBusy = voiceWhileBusy(route);

        // Voice #2: small talk ("ok thanks") is not run now: orchestrator.process()
        // would cancel the request in progress. Nothing is said.
        if (whileBusy === 'ignore') {
          console.log(`[JARVIS] Small talk while ${nextState} ignored; the request in progress continues: "${text}"`);
          sttJsLog('STT_SMALL_TALK_IGNORED_BUSY', text, `state=${nextState}`);
          return;
        }

        if (whileBusy === 'run') {
          console.log(`[JARVIS] Voice input received during ${nextState}; using safe arbitration path.`);
          console.log(`[JARVIS] 🧠 Routing to Orchestrator (arbitrated): "${text}"`);
          orchestrator.process(text, 'voice').catch(err => {
            pipelineRegistry.recordFailure('stt_to_brain', String(err));
            console.error('[Voice] Arbitrated orchestrator error:', err);
          });
          return;
        }

        // max queue size should be 1. Replace the existing item.
        voiceInputQueue.length = 0;
        console.log(`[JARVIS] Queued voice input because assistant is busy (state=${nextState}): "${text}"`);
        voiceInputQueue.push({ text, timestamp: Date.now() });
        nodeBridge.speakToClients('One moment, sir. I will get to that right after this.');
        return;
      }

      // ── Normal path: safe states ────────────────────────────────────────────
      const PROCESSING_STT_ALLOWED: AgentState[] = [
        AgentState.IDLE,
        AgentState.LISTENING,
        AgentState.INTERRUPTED,
      ];
      if (PROCESSING_STT_ALLOWED.includes(nextState)) {
        if (nextState === AgentState.INTERRUPTED) {
          console.log('[JARVIS] 🔄 Seamless handoff: INTERRUPTED → PROCESSING_STT');
        }
        try {
          agentStateMachine.transition(AgentState.PROCESSING_STT);
        } catch { /* already in PROCESSING_STT — idempotent */ }
      }

      try {
        console.log(`[JARVIS] 🧠 Routing to Orchestrator: "${text}"`);
        await orchestrator.process(text, 'voice');
      } catch (err) {
        pipelineRegistry.recordFailure('stt_to_brain', String(err));
        selfHealingManager.reportError(err, 'brain');
        console.error('[Voice] Orchestrator execution error:', err);
      } finally {
        // Guarantee voice queue drains after execution regardless of error/success
        drainVoiceInputQueue();
      }
    });

    // ── Voice Loop Part 3: Interrupt Handling ──────────────────────────────
    nodeBridge.on('speech_detected' as any, () => {
      const curState = agentStateMachine.currentState;
      const isSpeaking = conversationBus.isSpeaking || agentStateMachine.is(AgentState.SPEAKING);

      if (isSpeaking) {
        console.log('[JARVIS] speech_detected accepted as barge-in during SPEAKING');
        // Stop TTS
        nodeBridge.sendToRole('tts', { type: 'command', payload: { action: 'stop' } });
        // Clear/pause WakeWord
        nodeBridge.sendToRole('wakeword', { type: 'command', payload: { action: 'clear' } });
        nodeBridge.sendToRole('wakeword', { type: 'command', payload: { action: 'pause' } });
        // Clear queue
        voiceInputQueue.length = 0;

        agentStateMachine.interrupt();
      } else {
        console.log(`[JARVIS] speech_detected ignored because assistant is not speaking. state=${curState}`);
      }
    });

    // ── Voice Loop Part 4: Conversation Continuity ─────────────────────────
    conversationBus.on('idle', () => {
      if (!agentStateMachine.is(AgentState.IDLE)) {
        agentStateMachine.transition(AgentState.IDLE);
      }
      const followUp = followUpSeconds();
      // The follow-up window turns the wake-word capture on (wakeWords.py
      // _activate_context_capture): not while STT records (owner's PC,
      // 2026-12-05 15:10:47: the wake word heard the sentence STT was recording).
      if (followUp > 0 && sttRecording({ micOwner: _micOwner, sttListening: isSttListening, sttSince: _micOwnerSince })) {
        console.log('[JARVIS] STT is still listening; no follow-up window for the wake word now.');
      } else if (followUp > 0) {
        console.log(`[JARVIS] ⏱️  Context active for follow-ups (${followUp}s)...`);
        nodeBridge.sendToRole('wakeword', {
          type: 'command',
          payload: { action: 'context_active', duration: followUp },
        });
      }
    });

    // ── Voice Loop Part 5: Echo Prevention ────────────────────────────────
    conversationBus.on('speaking:start', () => {
      const cur = agentStateMachine.currentState;
      if (cur !== AgentState.SPEAKING && speechStartMovesState(cur)) {
        agentStateMachine.transition(AgentState.SPEAKING);
      }
      console.log('[JARVIS] 🔇 TTS Started — Pausing mic to prevent echo.');
      // Phase 4: Take mic ownership; prevent WakeWord from re-enabling during playback
      takeMic(MicOwner.WAKE_WORD, 'tts_speaking_pause'); // WAKE_WORD owns it but is paused
      nodeBridge.sendToRole('wakeword', { type: 'command', payload: { action: 'pause' } });
    });

    // The wake word is resumed only when STT is not recording (owner's PC,
    // 2026-12-05: both listeners heard one sentence and it was answered twice).
    const wakeResumeDeps = (afterResume?: () => void) => ({
      micOwner: () => _micOwner as string,
      sttListening: () => isSttListening,
      sttSince: () => _micOwnerSince,
      resume: () => {
        nodeBridge.sendToRole('wakeword', { type: 'command', payload: { action: 'resume' } });
        afterResume?.();
      },
      log: (m: string) => console.log(m),
      schedule: (fn: () => void, ms: number) => { setTimeout(fn, ms).unref?.(); },
    });

    conversationBus.on('speaking:end', () => {
      console.log('[JARVIS] 🔉 TTS Finished — Resuming mic.');
      // Phase 4: Release mic so WakeWord can take it back
      releaseMic(MicOwner.WAKE_WORD, 'tts_speaking_end');
      resumeWakeWordWhenFree('tts_speaking_end', wakeResumeDeps(() => takeMic(MicOwner.WAKE_WORD, 'wakeword_resume')));
      drainVoiceInputQueue();
    });

    agentStateMachine.on('watchdog_reset', (data) => {
      console.log(`[JARVIS] Watchdog reset from ${data.fromState} (${data.reason}) — resuming mic & draining queue.`);
      if (data.fromState === AgentState.LISTENING) endListening('listening_watchdog', true);
      nodeBridge.sendToRole('wakeword', { type: 'command', payload: { action: 'resume' } });
      drainVoiceInputQueue();
    });

    agentStateMachine.on('state_changed', (state) => {
      if (state === AgentState.IDLE) {
        // BUG-4: in IDLE nobody listens through STT; a mic STT still holds is stale
        // (the owner's log: "WAKE_WORD tried to take mic but it is owned by STT").
        if (_micOwner === MicOwner.STT && !isSttListening) releaseMic(MicOwner.STT, 'idle_guard');
        // Safety guard: ensure mic is resumed when system enters IDLE (not while STT records).
        if (!conversationBus.isSpeaking) resumeWakeWordWhenFree('idle_guard', wakeResumeDeps());
        drainVoiceInputQueue();
      }
    });

    // 5. Health checks + watchdogs
    selfHealingManager.startHealthChecks();
    pipelineWatchdog.start();
    fsWatcher.start(__dirname);
    scheduleObscuraBootRead();

    const totalStartupTime = Date.now() - startTime;

    console.log('==================================================');
    console.log('⚙️  JARVIS STARTUP TIMING SUMMARY');
    for (const [name, ms] of Object.entries(timings)) {
      console.log(`   - ${name.padEnd(28)}: ${ms}ms`);
    }
    console.log(`   - Total Core Bootstrap Time  : ${totalStartupTime}ms`);
    console.log('==================================================');

    // Defer non-critical health probe to background
    setImmediate(() => {
      healthManager.probe().then(snapshot => {
        console.log(`[HealthProbe] System Initial Status: ${snapshot.overallStatus.toUpperCase()}`);
      }).catch(() => {});
    });

    console.log('===================================');
    console.log('✅ JARVIS v2 IS NOW ONLINE');
    console.log('   Orchestration Kernel: ACTIVE');
    console.log('   Task Graph Engine:    ACTIVE');
    console.log('   Reflection Engine:    ACTIVE');
    console.log('   Agent Memory:         ACTIVE');
    console.log('   Goal Runtime:         starting after the agents (see [GoalRuntime])');
    console.log('===================================');

    nodeBridge.speakToClients('JARVIS version 2 is online, sir.');

    startCLI();

  } catch (err) {
    console.error('❌ JARVIS FAILED TO START:', err);
    process.exit(1);
  }
}

// ─── CLI ──────────────────────────────────────────────────────────────────────

function startCLI() {
  const rl = readline.createInterface({
    input: process.stdin,
    output: process.stdout,
    prompt: 'You: ',
  });

  // Typed approval answers come through this loop, the only reader of stdin.
  approvalGate.attachConsole();
  rl.prompt();

  rl.on('line', async (line) => {
    // The answer to a displayed approval request, not a command.
    if (approvalGate.offerConsoleAnswer(line)) return;

    const input = line.trim();
    if (!input) { rl.prompt(); return; }
    // Only symbols (a stray "\" went to the model on the owner's PC, 2026-12-07).
    if (hasNoWords(input)) {
      console.log(`[JARVIS] Ignored: no words in "${input.slice(0, 40)}".`);
      rl.prompt();
      return;
    }

    if (input.toLowerCase() === 'exit' || input.toLowerCase() === 'quit') {
      await shutdown();
      return;
    }

    if (input.toLowerCase() === 'status') {
      const engines = selfHealingManager.getEngineStatus();
      console.log(`[JARVIS] State: ${agentStateMachine.currentState}`);
      console.log(`[JARVIS] Engines — TTS: ${engines.tts} | STT: ${engines.stt}`);
      console.log(`[JARVIS] State history:`, agentStateMachine.getStats());
      console.log(pipelineRegistry.getHealth());
      rl.prompt();
      return;
    }

    if (input.toLowerCase() === 'memory') {
      const { agentMemory } = await import('./memory/agentMemory.js');
      console.log('[JARVIS] Memory stats:', JSON.stringify(agentMemory.getStats(), null, 2));
      rl.prompt();
      return;
    }

    // "goals" / "goal status": every goal; "goal <id or words>": that goal in detail.
    if (input.toLowerCase() === 'goals' || /^goal \S/i.test(input) && !/^goal (?:control|create)\b/i.test(input)) {
      const rest = input.slice(5).trim();
      const which = input.toLowerCase() === 'goals' || /^status$/i.test(rest) ? undefined : rest;
      console.log(goalStatusText(which));
      rl.prompt();
      return;
    }

    if (input.toLowerCase() === 'tools') {
      const { toolRegistryV2 } = await import('./core/toolRegistryV2.js');
      console.log('[JARVIS] Registered tools:', toolRegistryV2.names().join(', '));
      rl.prompt();
      return;
    }

    // Self-healing commands (core/selfHealCommands.ts, Phase 4 step 3): self-heal status | now | issues | history |
    // idle on/off | conversation on/off, and plain phrasings. "heal yourself" still goes to the orchestrator.
    const heal = handleSelfHealCommand(input, { source: 'cli', viaWake: true });
    if (heal) {
      console.log(`[JARVIS] ${heal.text}`);
      heal.settled?.then((report) => { console.log(`[JARVIS] ${report}`); rl.prompt(); }).catch(() => { /* the repair runner logs its own failure */ });
      rl.prompt();
      return;
    }

    // Model commands (core/modelCommands.ts, model selection Phase 1, owner-approved 2026-12-10):
    // model status | list <specialist> | set <specialist> <model> | reset <specialist> | help.
    const modelCmd = await handleModelCommand(input, { source: 'cli' });
    if (modelCmd) {
      console.log(`[JARVIS] ${modelCmd.text}`);
      rl.prompt();
      return;
    }

    try {
      // ✅ NEW: route through orchestrator
      await orchestrator.process(input, 'cli');
    } catch (err) {
      selfHealingManager.reportError(err, 'brain:cli');
      console.error('[CLI] Orchestrator execution failed:', err);
    }

    rl.prompt();

  }).on('close', async () => {
    await shutdown();
  });
}

// NEW: shutdown hook — double-call guard
let isShuttingDown = false;

async function shutdown(signal = 'manual', exitCode = 0) {
  if (isShuttingDown) return;   // Prevent double-shutdown
  isShuttingDown = true;

  console.log(`\n[JARVIS] 🛑 Shutdown initiated (${signal})...`);

  // 1. Persist critical state
  const notSaved: string[] = [];
  try {
    console.log('[JARVIS] 💾 Persisting memory...');
    await memoryManager.flush();
  } catch (err) {
    notSaved.push('memory');
    console.error('[JARVIS] ⚠️  Memory flush failed:', err);
  }

  try {
    // Unfinished requests are saved as paused so they do not replay by
    // themselves. Temporary, permanent and recurring goals keep their state:
    // the Goal Runtime released its claims when it stopped, and continues them
    // at the next start.
    const activeGoals = goalManager.getActiveGoals(['request']);
    for (const goal of activeGoals) {
      console.log(`[JARVIS] 💾 Saving goal "${goal.id}" as paused...`);
      await goalManager.updateGoalStatus(goal.id, 'paused', {}, 'JARVIS shut down');
    }
    await goalManager.flush();
    console.log(`[JARVIS] ✅ ${activeGoals.length} request goal(s) saved.`);
  } catch (err) {
    notSaved.push('goals');
    console.error('[JARVIS] ⚠️  Goal persistence failed:', err);
  }

  // 2. Stop subsystems. Every step runs even when one fails; failures are
  //    logged (ARCH-07). The Goal Runtime first: it stops its agents and
  //    records what was interrupted before the agent system goes.
  const failures = await runShutdownSteps([
    { name: 'goal runtime', run: () => stopGoalRuntime() },
    { name: 'scheduled backups', run: () => backupRestore.stopScheduled() },
    { name: 'agent system', run: () => shutdownAgentSystem() },
    { name: 'system state observer', run: () => systemStateObserver.stop() },
    { name: 'health checks', run: () => selfHealingManager.stopHealthChecks() },
    { name: 'pipeline watchdog', run: () => pipelineWatchdog.stop() },
    { name: 'file watcher', run: () => fsWatcher.stop() },
    { name: 'brain loop', run: () => brainLoop.stop() },
    { name: 'conversation bus', run: () => conversationBus.shutdown() },
    { name: 'node bridge', run: () => nodeBridge.stop() },
    { name: 'resource monitor', run: () => resourceMonitor.stop() },
    { name: 'control center', run: () => controlCenter?.close() },
  ], { stepTimeoutMs: 10_000 });
  for (const what of notSaved) failures.unshift({ name: `saving ${what}`, error: 'see above' });

  if (exitCode !== 0) console.log(`[JARVIS] JARVIS stopped after an error (exit code ${exitCode}).`);
  else if (failures.length === 0) console.log('[JARVIS] 👋 JARVIS shut down cleanly. Goodbye, sir.');
  else console.log(`[JARVIS] JARVIS stopped, but ${failures.length} part(s) did not stop cleanly: ${failures.map((f) => f.name).join(', ')}.`);
  process.exit(exitCode);
}

// NEW: Wire process signals for graceful shutdown
process.on('SIGINT',  () => shutdown('SIGINT'));
process.on('SIGTERM', () => shutdown('SIGTERM'));

startJarvis();
