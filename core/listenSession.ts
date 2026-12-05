/**
 * core/listenSession.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * Ending a listen session that produced no transcript (BUG-1): STT said
 * stt_no_speech (VAD gate rejected the audio, timeout, empty transcript,
 * error), or the LISTENING watchdog fired.
 *
 * Before this, nothing ended such a session: the state stayed LISTENING, STT
 * kept the mic and the wake word stayed paused, so JARVIS was deaf until
 * something unrelated resumed it (the owner's log: 15 minutes).
 */

import { agentStateMachine, AgentState, tryTransition } from './agentStateMachine.js';
import { healthLedger, LEDGER_PIPELINES } from '../monitoring/healthLedger.js';

export interface ListenSessionDeps {
  /** Who owns the microphone now ('STT', 'WAKE_WORD', 'NONE'). */
  micOwner(): string;
  releaseSttMic(reason: string): void;
  setListening(on: boolean): void;
  resumeWakeWord(): void;
  log(event: string, reason: string): void;
}

/**
 * Back to waiting for the wake word: mic freed, IDLE, wake word resumed.
 * `stuck`: STT never answered (the LISTENING watchdog fired). That is a fault
 * the health check must see (BUG-4: it read all green for the 15 minutes
 * JARVIS was deaf), so it is recorded as a failed STT outcome; the dashboard
 * then shows STT degraded. Silence from the owner (stt_no_speech) is not.
 */
export function endListening(reason: string, deps: ListenSessionDeps, stuck = false): void {
  if (stuck) healthLedger.record(LEDGER_PIPELINES.stt, false, 'listening timed out: STT sent no transcript and no "no speech"');
  deps.setListening(false);
  if (deps.micOwner() === 'STT') deps.releaseSttMic(reason);
  deps.log('STT_NO_SPEECH', reason);
  if (agentStateMachine.is(AgentState.LISTENING)) tryTransition(AgentState.IDLE, `no speech (${reason})`);
  deps.resumeWakeWord();
}

/**
 * The longest one STT session can take: a 5 s wait for speech, up to 20 s of
 * speech (stt.py JARVIS_STT_LISTEN_TIMEOUT, JARVIS_STT_PHRASE_TIME_LIMIT) and
 * the transcription (owner's PC, 2026-12-05: 38 s from listen_start to the
 * result). JARVIS_STT_SESSION_MAX_MS; at least 1 s, default 45 s.
 */
export function sttSessionMaxMs(env: Record<string, string | undefined> = process.env): number {
  const v = Number(env['JARVIS_STT_SESSION_MAX_MS']);
  return Number.isFinite(v) && v >= 1_000 ? Math.floor(v) : 45_000;
}

/**
 * STT is recording now: it holds the mic, is listening, and the session is
 * younger than the longest one (an older one is a crashed session, not a
 * recording).
 */
export function sttRecording(s: { micOwner: string; sttListening: boolean; sttSince: number; now?: number }, env: Record<string, string | undefined> = process.env): boolean {
  return s.micOwner === 'STT' && s.sttListening && (s.now ?? Date.now()) - s.sttSince < sttSessionMaxMs(env);
}

export interface WakeResumeDeps {
  micOwner(): string;
  sttListening(): boolean;
  /** When the current mic owner took the mic (ms). */
  sttSince(): number;
  now?(): number;
  resume(): void;
  log(message: string): void;
  schedule(fn: () => void, ms: number): void;
}

/**
 * Resume the wake-word listener, unless STT is recording (owner's PC,
 * 2026-12-05 12:51). JARVIS's speech ended while STT was recording after a
 * lone "Jarvis", and the wake word was resumed anyway: both heard the next
 * sentence, and it was answered twice. While STT records, the wake word waits:
 * stt_result and stt_no_speech resume it when STT is done, and it is checked
 * again when the longest session's time is up, so a crashed STT session never
 * leaves JARVIS deaf.
 */
export function resumeWakeWordWhenFree(why: string, deps: WakeResumeDeps, env: Record<string, string | undefined> = process.env): void {
  const now = deps.now?.() ?? Date.now();
  const recording = sttRecording({ micOwner: deps.micOwner(), sttListening: deps.sttListening(), sttSince: deps.sttSince(), now }, env);
  const left = recording ? sttSessionMaxMs(env) - (now - deps.sttSince()) : 0;
  if (left <= 0) {
    deps.resume();
    return;
  }
  deps.log(`[JARVIS] STT is still listening; the wake word resumes when it is done (${why}).`);
  deps.schedule(() => resumeWakeWordWhenFree(`${why}, checked again`, deps, env), left);
}
