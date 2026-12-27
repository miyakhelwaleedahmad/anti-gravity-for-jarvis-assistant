/**
 * system/interfaceViews.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * The contents of the native window's screens (interface/), served by the
 * Control Center at GET /api/view?name=…
 *
 * Every view copies what a JARVIS module already keeps. Nothing is started,
 * probed, repaired or changed by looking, and nothing is made up: what JARVIS
 * does not know is null, and a view that cannot be read says why. Tool
 * arguments are left out (they can hold file contents and page text); the
 * Control Center removes secrets from every answer.
 */

import * as fs from 'fs';
import * as path from 'path';
import { firstWords } from '../core/firstWords.js';
import { improvements } from '../core/improvements.js';
import { nowPicture } from '../core/nowPicture.js';
import { scene } from '../core/scene.js';
import { PART_NAMES, selfPicture, toolsKnown, type SelfPicture } from '../core/selfPicture.js';
import { dataRoot } from '../core/workspaceRoot.js';

export type View = () => unknown | Promise<unknown>;
export type Views = Record<string, View>;
/** The views, and how to stop what they listen to. */
export interface ViewSet { views: Views; close(): void }

const cut = (text: unknown, max: number): string => {
  const s = String(text ?? '');
  return s.length > max ? `${s.slice(0, max - 1)}…` : s;
};
const optional = (text: unknown, max: number): string | null => (text === undefined || text === null || text === '' ? null : cut(text, max));
const newest = <T>(list: readonly T[], n: number): T[] => list.slice(-n).reverse();

/** What the self-aware layer concluded; null without it. */
export function mindView(p: SelfPicture | undefined) {
  if (!p) return null;
  const { failing, ...counts } = toolsKnown(p);
  return { at: p.at, parts: p.parts.map((x) => ({ name: PART_NAMES[x.id], standing: x.standing })), ...counts, failing: failing.slice(0, 20) };
}

/** The answer for one view: its data, or why there is none. */
export async function readView(views: Views, name: string): Promise<{ ok: true; data: unknown } | { ok: false; reason: string } | undefined> {
  if (!Object.prototype.hasOwnProperty.call(views, name)) return undefined;
  try {
    return { ok: true, data: await views[name]!() };
  } catch (err) {
    return { ok: false, reason: cut(err instanceof Error ? err.message : err, 200) };
  }
}

/** The last complete lines of a JSON-lines file, newest first. Reads at most the last 128 KB. */
export async function lastJsonLines(file: string, count: number): Promise<Record<string, unknown>[]> {
  let handle: fs.promises.FileHandle;
  try { handle = await fs.promises.open(file, 'r'); } catch { return []; }
  try {
    const { size } = await handle.stat();
    const length = Math.min(size, 128 * 1024);
    const { buffer } = await handle.read(Buffer.alloc(length), 0, length, size - length);
    const lines = buffer.toString('utf8').split('\n');
    if (length < size) lines.shift(); // cut in the middle
    const out: Record<string, unknown>[] = [];
    for (let i = lines.length - 1; i >= 0 && out.length < count; i--) {
      try {
        const v = JSON.parse(lines[i]!);
        if (v && typeof v === 'object') out.push(v);
      } catch { /* empty or still being written */ }
    }
    return out;
  } finally {
    await handle.close();
  }
}

/** The views over JARVIS's own objects. */
export async function jarvisViews(): Promise<ViewSet> {
  const [
    { agentStateMachine }, { conversationBus }, { taskGraphEngine }, { toolRegistryV2 }, { goalManager },
    { agentManager }, { SPECIALIST_ROLES }, { approvalGate }, { permissionSession }, { memoryManager },
    { nodeBridge }, { fallbackRouter }, { alertManager }, { healthLedger, ledgerLabel }, { healthManager },
    { resourceMonitor }, { llmStatus, providerName }, { readRecentUsage }, { modelSelection }, { issueStore },
    { jarvisChrome }, { obscuraSupervisor }, { followUpSeconds },
  ] = await Promise.all([
    import('../core/agentStateMachine.js'), import('../core/conversationBus.js'), import('../core/taskGraphEngine.js'),
    import('../core/toolRegistryV2.js'), import('../core/goalManager.js'), import('../core/agents/agentManager.js'),
    import('../core/agents/specialists.js'), import('../security/approvalGate.js'), import('../control/permissionSession.js'),
    import('../memory/memoryManager.js'), import('../bridge/nodeBridge.js'), import('../self_healing/fallbackRouter.js'),
    import('../self_healing/alertManager.js'), import('../monitoring/healthLedger.js'), import('../monitoring/healthManager.js'),
    import('../monitoring/resourceMonitor.js'), import('../bridge/llmStatus.js'), import('../bridge/usageLedger.js'),
    import('../core/modelSelection.js'), import('../core/issueStore.js'), import('../control/jarvisChrome.js'),
    import('../control/obscura/obscuraSupervisor.js'), import('../core/voiceSettings.js'),
  ]);

  const permission = () => ({ level: permissionSession.getCurrentLevel(), fullControlSecondsLeft: permissionSession.getRemainingSeconds() });
  const ledger = () => healthLedger.all(['wakeword', 'stt', 'tts'].filter((r) => nodeBridge.isRoleReady(r)))
    .map((s) => ({ name: ledgerLabel(s.pipeline), state: s.state, detail: cut(s.detail, 240), failuresInRow: s.failuresInRow }));

  // JARVIS lets go of a task when it ends; how the last few ended is still worth showing.
  type Graph = NonNullable<ReturnType<typeof taskGraphEngine.getCurrentGraph>>;
  const lastTasks: Graph[] = [];
  const started = () => {
    const g = taskGraphEngine.getCurrentGraph();
    if (g && !lastTasks.includes(g)) { lastTasks.push(g); if (lastTasks.length > 6) lastTasks.shift(); }
  };
  started();
  taskGraphEngine.on('graph_started', started);

  const describe = (g: Graph) => ({
    id: g.id, goal: cut(g.goal, 300), status: g.status, startedAt: g.createdAt, endedAt: g.completedAt ?? null,
    steps: [...g.nodes.values()].slice(0, 100).map((n) => ({
      id: n.id, tool: n.tool, description: cut(n.description, 200), status: n.status, retries: n.retryCount, maxRetries: n.maxRetries,
      startedAt: n.startedAt ?? null, endedAt: n.completedAt ?? null, error: optional(n.error, 300),
      checked: n.verification ? n.verification.status : null,
    })),
  });
  const goals = () => goalManager.listGoals().filter((g) => g.kind && g.kind !== 'request');
  const FINISHED = new Set(['completed', 'failed', 'cancelled', 'expired']);
  const alerts = (n: number) => newest(alertManager.getRecent(n), n).map((a) => ({
    id: a.id, at: a.timestamp, severity: a.severity, from: cut(a.source, 60), message: cut(a.message, 400),
  }));
  const decisions = (n: number) => newest(approvalGate.recentDecisions(n), n).map((d) => ({
    id: d.requestId, at: d.at, action: d.action, target: cut(d.target, 200), risk: d.risk, approved: d.approved, by: d.by,
  }));
  const calls = (n: number, only?: (tool: string) => boolean) => {
    const all = toolRegistryV2.getHistory(200).filter((c) => !only || only(c.tool));
    return newest(all, n).map((c) => ({ at: c.timestamp, tool: c.tool, ok: c.success, ms: c.durationMs, error: optional(c.error, 300) }));
  };

  const views: Views = {
    overview: async () => {
      // While JARVIS starts, its goals are not loaded yet; the rest is shown anyway.
      let open: ReturnType<typeof goals> | null;
      try { open = goals().filter((x) => !FINISHED.has(x.status)); } catch { open = null; }
      const a = agentManager.status();
      const health = healthManager.getSnapshot();
      const now = await nowPicture();
      const mind = mindView(selfPicture());
      return {
        // For the round instruments and the ruler of the day; null: not known.
        meters: {
          cpu: resourceMonitor.getLatest()?.cpuPercent ?? null,
          pc: Object.keys(health.services).length ? { freeMb: health.metrics.freeRamMB, totalMb: health.metrics.totalRamMB } : null,
          tools: mind ? { total: mind.total, worked: mind.worked, failing: mind.failing.length } : null,
          zoneMinutes: -new Date().getTimezoneOffset(),
        },
        now: {
          facts: now.facts.slice(0, 12).map((f) => ({ ...f, value: cut(f.value, 400) })),
          goals: now.goals.slice(0, 5).map((g) => ({ ...g, title: cut(g.title, 200), waitingFor: optional(g.waitingFor, 200) })),
        },
        uptimeSeconds: Math.round(process.uptime()),
        permission: permission(),
        task: lastTasks.length ? describe(lastTasks.at(-1)!) : null,
        goals: open && { open: open.length, waiting: open.filter((x) => x.status === 'waiting').length },
        agents: { active: a.activeAgents, running: a.running, waiting: a.waiting },
        system: Object.keys(health.services).length ? { status: health.overallStatus, at: health.timestamp } : null,
        model: { ...llmStatus.health(), provider: providerName(llmStatus.snapshot().provider), name: llmStatus.snapshot().model },
        alerts: alerts(3),
      };
    },

    conversation: () => ({
      messages: memoryManager.getShortTerm(80).filter((m) => m.role !== 'system')
        .map((m) => ({ id: m.id, from: m.role, at: m.timestamp, text: cut(m.content, 6000) })),
    }),

    voice: () => {
      const heard = nodeBridge.lastTranscriptEngine;
      const spoke = nodeBridge.lastSpeechOutcome;
      const engines = fallbackRouter.getStatus();
      return {
        state: agentStateMachine.currentState,
        speaking: conversationBus.isSpeaking,
        services: [['Wake word', 'wakeword'], ['Speech recognition', 'stt'], ['Speaking', 'tts']]
          .map(([name, role]) => ({ name, connected: nodeBridge.isRoleReady(role!) })),
        engines: { hearing: heard ?? null, speaking: spoke?.engine ?? null, hearingPlanned: engines.stt, speakingPlanned: engines.tts },
        lastSpeech: spoke ? { outcome: spoke.outcome, detail: cut(spoke.detail, 200), at: spoke.at } : null,
        followUpSeconds: followUpSeconds(),
        pipelines: ledger(),
      };
    },

    tasks: () => ({ tasks: [...lastTasks].reverse().map(describe), calls: calls(30) }),

    agents: () => {
      const s = agentManager.status();
      return {
        counts: { active: s.activeAgents, running: s.running, waiting: s.waiting, starting: s.startingOrQueued, limit: s.slots.limit },
        roster: SPECIALIST_ROLES.filter((r) => SPECIALISTS.has(r.role)).map((r) => ({ role: r.role, name: r.name, about: cut(r.description, 200) })),
        agents: s.agents.slice(0, 60).map((a) => ({
          id: a.agentId, name: a.name, role: a.role, status: a.status, depth: a.depth, task: optional(a.task, 300), progress: optional(a.progress, 300),
        })),
        events: newest(agentManager.events.recentEvents(40), 40).map((e) => ({ id: e.id, at: e.at, type: e.type, agent: e.agentId ?? null })),
      };
    },

    tools: () => {
      const report = toolRegistryV2.getHealthReport();
      const used = new Map(report.metrics.map((m) => [m.tool, m]));
      const known = new Map(selfPicture()?.tools.map((t) => [t.name, t]));
      return {
        tools: toolRegistryV2.getAll().map((t) => {
          const m = used.get(t.name);
          const k = known.get(t.name);
          return {
            name: t.name, about: cut(t.description, 200), risk: toolRegistryV2.getMeta(t.name)?.risk ?? null,
            calls: m?.totalCalls ?? 0, failures: m?.failureCount ?? 0, averageMs: m?.totalCalls ? m.avgDurationMs : null,
            failing: m?.degraded ?? false, lastError: optional(m?.lastFailureReason, 200),
            everOk: k?.ok ?? null, everFailed: k?.failed ?? null, proof: k?.proof ?? null,
          };
        }).sort((a, b) => a.name.localeCompare(b.name)),
      };
    },

    browser: async () => {
      let chrome: { running: boolean | null; note: string | null };
      try { chrome = { running: (await jarvisChrome.running()) !== undefined, note: null }; } catch { chrome = { running: null, note: 'Chrome did not answer in time.' }; }
      return {
        chrome,
        obscura: { running: obscuraSupervisor.running() },
        calls: calls(25, (t) => /browser|tab|web|page|youtube|obscura|chrome/i.test(t)),
      };
    },

    pc: async () => ({
      permission: permission(),
      seen: scene() ?? null,
      actions: (await lastJsonLines(path.join(dataRoot(process.cwd()), 'logs', 'jarvis-actions.jsonl'), 60))
        .filter((e) => typeof e['action'] === 'string').slice(0, 40)
        .map((e) => ({
          at: Date.parse(String(e['timestamp'])) || null, action: cut(e['action'], 80), target: cut(e['target'], 200),
          request: cut(e['userCommand'], 200), risk: cut(e['riskLevel'], 20), allowed: e['allowed'] === true, result: cut(e['result'], 20), error: optional(e['error'], 200),
        })),
    }),

    memory: () => {
      const s = memoryManager.getStats();
      return {
        facts: memoryManager.getLongTermFacts(200).map((f) => ({
          id: f.id, text: cut(f.fact, 500), source: cut(f.source, 60), at: f.timestamp, importance: f.importance, confidence: f.confidence,
        })),
        factCount: s.longTermCount, recentMessages: s.shortTermCount,
      };
    },

    goals: () => ({
      goals: goals().sort((a, b) => b.updatedAt - a.updatedAt).slice(0, 60).map((g) => ({
        id: g.id, kind: g.kind, title: cut(g.description, 300), objective: optional(g.objective, 500), status: g.status,
        progress: g.progress ? { percent: g.progress.percent, note: cut(g.progress.note, 200) } : null,
        waitingFor: g.waitingFor ?? null, blocked: optional(g.blockedReason, 300), nextRunAt: g.nextRunAt ?? null, dueAt: g.policy?.deadline ?? null, updatedAt: g.updatedAt,
        outcome: optional(g.outcome ?? g.lastError, 400),
        tasks: (g.tasks ?? []).slice(0, 40).map((t) => ({ title: cut(t.title, 200), status: t.status, by: t.specialist, attempts: t.attempts })),
      })),
    }),

    health: () => {
      const h = healthManager.getSnapshot();
      const checked = Object.keys(h.services).length > 0;
      return {
        checkedAt: checked ? h.timestamp : null,
        overall: checked ? h.overallStatus : null,
        services: Object.values(h.services).map((s) => ({ name: s.name, status: s.status, ms: s.latencyMs ?? null, detail: optional(s.detail, 240) })),
        pipelines: ledger(),
        mind: mindView(selfPicture()),
        // Only problems still open; the store itself decides when one is solved.
        issues: issueStore.all().filter((i) => !['RESOLVED', 'CANCELLED', 'DUPLICATE'].includes(i.status))
          .sort((a, b) => b.lastSeen.localeCompare(a.lastSeen)).slice(0, 25)
          .map((i) => ({ id: i.issueId, status: i.status, severity: i.severity, part: i.component, summary: cut(i.summary, 300), times: i.occurrenceCount, lastSeen: Date.parse(i.lastSeen) || null })),
        improve: improvements.view().slice(0, 12).map((i) => ({
          id: i.id, why: i.why, part: i.part, summary: cut(i.summary, 300), times: i.times, canTry: i.canTry,
          repair: i.repair ? { at: i.repair.at, before: i.repair.before, after: i.repair.after, result: i.repair.result } : null,
        })),
        history: resourceMonitor.getHistory(60).map((s) => ({ at: s.timestamp, cpu: s.cpuPercent, memoryMb: s.rssMB, delayMs: s.eventLoopLagMs })),
        pc: checked ? { freeMb: h.metrics.freeRamMB, totalMb: h.metrics.totalRamMB } : null,
      };
    },

    approvals: () => ({ decisions: decisions(40) }),
    notifications: () => {
      const f = firstWords.view();
      return {
        first: {
          mode: f.mode, since: f.since, trialOver: f.trialOver, today: f.today,
          words: f.words.slice(0, 20).map((w) => ({ id: w.id, kind: w.kind, at: w.at, spoken: w.how === 'spoken', verdict: w.verdict, text: optional(w.text, 300) })),
        },
        alerts: alerts(60),
      };
    },

    activity: () => {
      const entries = [
        ...calls(60).map((c) => ({ at: c.at, kind: 'tool', what: c.tool, ok: c.ok as boolean | null, detail: c.error })),
        ...decisions(20).map((d) => ({ at: d.at, kind: 'approval', what: `${d.action}: ${d.target}`, ok: d.approved as boolean | null, detail: `answered by ${d.by}` as string | null })),
        ...newest(agentManager.events.recentEvents(40), 40).map((e) => ({ at: e.at, kind: 'agent', what: e.type, ok: null, detail: e.agentId ?? null })),
        ...agentStateMachine.stateHistory.slice(-40).map((s) => ({ at: s.timestamp, kind: 'state', what: String(s.state), ok: null, detail: null })),
      ];
      return { entries: entries.sort((a, b) => b.at - a.at).slice(0, 120) };
    },

    models: () => {
      const s = llmStatus.snapshot();
      const usage = readRecentUsage(200);
      return {
        status: { ...llmStatus.health(), provider: providerName(s.provider), name: s.model, fast: s.fastModel, keySet: s.hasKey },
        fallback: s.lastFallback ? { at: s.lastFallback.at, from: providerName(s.lastFallback.from), to: providerName(s.lastFallback.to), reason: cut(s.lastFallback.reason, 200) } : null,
        specialists: modelSelection.status().map((m) => ({ name: m.label, model: m.current, chosen: m.selected?.name ?? null, unavailable: optional(m.unavailable, 200) })),
        calls: newest(usage, 40).map((u) => ({
          at: Date.parse(u.at) || null, use: u.category, provider: providerName(u.provider), model: u.servedModel ?? u.model, ok: u.ok, ms: u.latencyMs,
          wordsIn: u.promptTokens, wordsOut: u.completionTokens, costUsd: u.estimatedCostUsd ?? null, error: optional(u.error, 200),
        })),
      };
    },
  };
  return { views, close: () => { taskGraphEngine.off('graph_started', started); } };
}

/** The permanent specialists; the other roles are temporary workers. */
const SPECIALISTS: ReadonlySet<string> = new Set([
  'research_agent', 'coding_agent', 'browser_agent', 'pc_agent', 'memory_agent', 'data_agent', 'qa_agent',
]);

/** Hands a typed message to JARVIS, as a line typed in its own window. It answers by itself. */
export async function sendToJarvis(text: string): Promise<void> {
  const { orchestrator } = await import('../core/orchestrator.js');
  await orchestrator.process(text, 'cli');
}

/** Whether a request waits for the owner's answer. */
export async function approvalWaits(): Promise<boolean> {
  const { approvalGate } = await import('../security/approvalGate.js');
  return approvalGate.pendingRequest() !== undefined;
}
