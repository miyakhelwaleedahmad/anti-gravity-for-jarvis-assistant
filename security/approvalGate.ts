/**
 * security/approvalGate.ts
 * Real human-in-the-loop approval gate.
 *
 * Before an action that needs approval, JARVIS shows ACTION, WHY, TARGET,
 * EXPECTED EFFECT, RISK and REVERSIBILITY and asks "Do you approve this
 * action?" (security/approvalRequest.ts). Only an answer to the request on
 * display counts:
 *  - typed: APPROVE, YES or CONFIRM while it is displayed (30 s); for level 4
 *    only `APPROVE <code>`;
 *  - spoken: "approve", "confirm" or "yes" within 20 s after JARVIS has
 *    finished asking (however long its speaker takes to say the question);
 *    never for level 4.
 * Anything else, silence, or no way to answer denies. One request is on
 * display at a time; each decision is recorded on the task step and in the
 * security audit log.
 */

import * as readline from 'readline';
import { securityAuditLogger } from './securityAuditLogger.js';
import { currentApproval, coversNested } from './approvalScope.js';
import {
  buildApprovalRequest,
  classifyVoiceAnswer,
  formatApprovalRequest,
  isConsoleApproval,
  riskFromLabel,
  spokenApprovalRequest,
  type ApprovalDecision,
  type ApprovalRequest,
  type ApprovalSource,
  voiceMayApprove,
} from './approvalRequest.js';
import { redact } from './redactor.js';
import { currentTaskNode } from '../core/taskContext.js';
import { getRequestSource, getRequestText } from '../core/traceContext.js';
import { currentToolCall, whileOwnerAnswers } from '../core/toolExecutionSandbox.js';

/**
 * How long a typed approval waits for an answer: 30 s, or the owner's
 * JARVIS_APPROVAL_TIMEOUT_S (10–120). A longer wait gives more time to read
 * the box; it never approves anything: no answer still denies.
 */
export function typedApprovalSeconds(env: NodeJS.ProcessEnv = process.env): number {
  const n = Number(env['JARVIS_APPROVAL_TIMEOUT_S']);
  if (!env['JARVIS_APPROVAL_TIMEOUT_S'] || !Number.isFinite(n)) return 30;
  return Math.min(120, Math.max(10, Math.round(n)));
}
/**
 * The spoken answer window, from when JARVIS has finished asking. 10 s was
 * too short on the owner's PC: the microphone takes a moment to come back
 * after JARVIS speaks, and speech recognition a few seconds more.
 */
const VOICE_TIMEOUT_SECONDS = 20;
const DEFAULT_REASON = 'This action requires explicit human confirmation.';
/** Spoken answers are prefixed so that they are never read as typed ones. */
const VOICE_PREFIX = 'VOICE:';
/** JARVIS's own voice can still reach the microphone just after it stops. */
const ECHO_TAIL_MS = 300;
/**
 * If nothing has started saying the request by then, no speaker is connected.
 * The owner's speaker took longer than the old 2 s just to synthesise a
 * sentence, so the answer window ran out before the question was heard.
 */
const SPEECH_START_WAIT_MS = 10_000;
/**
 * The longest JARVIS waits for its speaker to finish asking. The question can
 * be queued behind other replies (speaking_end comes when the whole queue is
 * done): on the owner's PC that took longer than the old 15 s, and the window
 * closed while JARVIS was still asking.
 */
const SPEECH_MAX_MS = 90_000;
/**
 * Asked while JARVIS was already speaking, the request waits in the speaker's
 * queue and the speaker says speaking_end once, when all of it is said. If it
 * starts speaking again within this time, the request was said separately and
 * its own end is waited for.
 */
const QUEUE_END_GRACE_MS = 1_000;
const HISTORY_LIMIT = 50;
/**
 * A request from background goal work (core/goalRuntime.ts) takes typed
 * answers only this long after it appears: it can turn up while the user is
 * answering something else, and a late "yes" meant for that must not approve it.
 */
const DEFAULT_ANSWER_GRACE_MS = 1500;
/** The largest grace accepted: far below Node's timer limit (about 24.8 days) once added to a deadline (review T2). */
const MAX_ANSWER_GRACE_MS = 60_000;
/**
 * JARVIS_APPROVAL_GRACE_MS: a finite number of ms from 0 to 60 000. Missing,
 * empty, not a number, negative, infinite or above 60 000: 1500 ms. A NaN used
 * to reach every question's deadline and deny it within 1 ms (review S1); a
 * huge value overflowed the deadline's timer and did the same (review T2).
 */
export function approvalGraceMs(value: string | undefined): number {
  const v = value === undefined || value.trim() === '' ? NaN : Number(value);
  return Number.isFinite(v) && v >= 0 && v <= MAX_ANSWER_GRACE_MS ? v : DEFAULT_ANSWER_GRACE_MS;
}
const ANSWER_GRACE_MS = approvalGraceMs(process.env['JARVIS_APPROVAL_GRACE_MS']);
/**
 * Lines already waiting in the console when the gate starts reading it were
 * typed before the request was shown; they arrive within this time and are
 * dropped (an Enter pressed while JARVIS loaded denied a request on the
 * owner's PC, and an early "yes" would have approved one).
 */
const TYPE_AHEAD_DRAIN_MS = 300;

interface Pending {
  request: ApprovalRequest;
  console: boolean;
  voice: boolean;
  /** Spoken answers count from here: JARVIS has finished asking. */
  listeningFrom: number;
  /** Typed answers count from here (ANSWER_GRACE_MS). */
  consoleFrom: number;
  expiresAt: number;
  toldVoiceCannot?: boolean;
  settle: (answer: Answer) => void;
}

/** The request was withdrawn because the call that asked it was stopped (B4 R3-1). */
const CANCELLED = Symbol('cancelled');
/** An answer: what was typed or heard, null when the time ran out, or CANCELLED. */
type Answer = string | null | typeof CANCELLED;

function sleep(ms: number): Promise<void> {
  return new Promise((r) => setTimeout(r, ms));
}

/** Resolves when `promise` settles or `signal` aborts, whichever is first. */
function settledOrAborted(promise: Promise<unknown>, signal?: AbortSignal): Promise<void> {
  if (!signal) return promise.then(() => undefined, () => undefined);
  if (signal.aborted) return Promise.resolve();
  return new Promise<void>((resolve) => {
    const done = () => { signal.removeEventListener('abort', done); resolve(); };
    signal.addEventListener('abort', done, { once: true });
    promise.then(done, done);
  });
}

function words(text: string): string {
  return text.toLowerCase().replace(/[^a-z0-9\s]/g, ' ').replace(/\s+/g, ' ').trim();
}

export class ApprovalGate {
  /** When JARVIS last started and stopped speaking (the bridge), once a spoken request was made. */
  private speech?: { ttsStartedMs: number; ttsEndedMs: number };

  private pending: Pending | null = null;
  /** When a request on display was last withdrawn (its call was stopped), on the monotonic clock. */
  private withdrawnAt = Number.NEGATIVE_INFINITY;
  private turn: Promise<void> = Promise.resolve();
  private consoleAttached = false;
  private history: ApprovalDecision[] = [];
  /** Told when JARVIS has finished asking aloud and listens for the spoken answer (jarvis.ts). */
  private answerWindowListeners: Array<(w: { from: number; until: number }) => void> = [];

  /**
   * Called when a spoken request has been asked and its answer time starts.
   * jarvis.ts has the wake-word listener forward speech without "Jarvis" until
   * it ends: JARVIS is not idle then, so no follow-up window was open and a
   * spoken "approve" was dropped (owner's PC, 2026-12-06).
   */
  onVoiceAnswerWindow(fn: (w: { from: number; until: number }) => void): void {
    this.answerWindowListeners.push(fn);
  }

  /** The spoken-answer window of the request on display, while it is open (not while JARVIS still asks). */
  voiceAnswerWindow(): { from: number; until: number } | undefined {
    const p = this.pending;
    if (!p?.voice || !Number.isFinite(p.expiresAt) || Date.now() > p.expiresAt) return undefined;
    return { from: p.listeningFrom, until: p.expiresAt };
  }

  /** A spoken request is on display and JARVIS has not finished asking it: no spoken answer counts yet. */
  stillAsking(): boolean {
    const p = this.pending;
    return !!p?.voice && !(Date.now() >= p.listeningFrom);
  }

  /**
   * The CLI loop owns stdin and hands typed lines to `offerConsoleAnswer`.
   * Without it, the gate reads one line itself (a second reader on stdin would
   * also have run the answer as a command).
   */
  attachConsole(): void {
    this.consoleAttached = true;
  }

  /**
   * Ask for approval. Takes a request built with `buildApprovalRequest`, or —
   * for the controllers' own checks — the older arguments, from which one is
   * built.
   */
  public async requestApproval(
    actionOrRequest: string | ApprovalRequest,
    command: string = '',
    riskLevel: string = 'HIGH_RISK',
    reason: string = DEFAULT_REASON,
    sourceOrTimeout?: ApprovalSource | number,
    timeoutSecs?: number,
  ): Promise<boolean> {
    // A controller that names no source asks the way the request came in.
    const source: ApprovalSource = typeof sourceOrTimeout === 'string'
      ? sourceOrTimeout
      : getRequestSource() ?? 'cli';
    const userRequest = getRequestText();
    const request = typeof actionOrRequest === 'string'
      ? buildApprovalRequest({
          title: actionOrRequest,
          target: command,
          request: userRequest,
          reason,
          ...(userRequest && reason !== DEFAULT_REASON ? { effect: reason } : {}),
          risk: riskFromLabel(riskLevel),
          source,
        })
      : actionOrRequest;
    const seconds = timeoutSecs ?? (typeof sourceOrTimeout === 'number' ? sourceOrTimeout : undefined);

    // The registry already asked for this call; the controller it reached
    // (process kill, services, shell) used to ask a second time.
    // Only when it is the same thing the user approved (SEC-08); anything else
    // inside the call is asked like any other request.
    const approvedCall = currentApproval();
    if (approvedCall && coversNested(approvedCall, request)) {
      if (!request.tool) approvedCall.nestedAnswered = (approvedCall.nestedAnswered ?? 0) + 1;
      console.log(`[ApprovalGate] "${request.action}" is part of the approved ${approvedCall.tool} call — not asking again.`);
      this.record(request, { approved: true, by: 'scope' }, approvedCall.requestId);
      return true;
    }
    if (approvedCall) {
      console.log(`[ApprovalGate] "${request.action}" was asked inside the approved ${approvedCall.tool} call but is not what was approved — asking.`);
    }

    // Asked inside a tool call (core/toolExecutionSandbox.ts): its time budget
    // is paused while the owner answers, and a call that is stopped is not
    // asked, or its question is withdrawn as a denial (B4 R3-1).
    const call = currentToolCall();
    if (call?.signal.aborted) return this.cancelled(request);
    return whileOwnerAnswers(async () => {
      // One request on display at a time: parallel steps wait their turn.
      const previous = this.turn;
      let release!: () => void;
      this.turn = new Promise<void>((r) => { release = r; });
      try {
        await settledOrAborted(previous, call?.signal);
        if (call?.signal.aborted) return this.cancelled(request);
        return await this.ask(request, seconds, call?.signal);
      } finally {
        // The turn passes on only once the request before this one is done,
        // also when this one stopped waiting early (cancelled).
        void previous.then(release, release);
      }
    });
  }

  /** A request whose call was stopped before or while it was asked: denied, never asked again. */
  private cancelled(request: ApprovalRequest): false {
    console.log('  Cancelled: the action was stopped, so it was not approved.\n');
    this.record(request, { approved: false, by: 'cancelled' });
    return false;
  }

  /** A line typed while a request is displayed. True when it was taken as the answer. */
  offerConsoleAnswer(line: string): boolean {
    const p = this.pending;
    const now = Date.now();
    if (!p?.console || now > p.expiresAt) return false;
    if (now < p.consoleFrom) {
      console.log(`[ApprovalGate] "${line.slice(0, 20)}" was typed as the request appeared; it is not taken as the answer. Answer again.`);
      return true; // swallowed: neither an answer nor a command
    }
    p.settle(line);
    return true;
  }

  /**
   * Something the user said. True when it was taken as the answer (it must
   * then not run as a command). Words heard while JARVIS is still asking are
   * its own voice; anything other than an answer denies the request and is
   * left to run as a command.
   */
  offerVoiceAnswer(text: string, opts: { followUp?: boolean } = {}): boolean {
    const p = this.pending;
    const kind = classifyVoiceAnswer(text);
    if (!p?.voice) {
      if (kind === 'approve') {
        console.log(`[ApprovalGate] "${text}" heard with no approval pending — it approves nothing.`);
      }
      return false;
    }
    const now = Date.now();
    if (now < p.listeningFrom || now > p.expiresAt) return false;
    // Anything JARVIS says while the request waits (a reminder, "voice cannot
    // approve this one") is its own voice too, while it plays and just after.
    const tts = this.speech;
    if (tts && (tts.ttsStartedMs > tts.ttsEndedMs || now < tts.ttsEndedMs + ECHO_TAIL_MS)) return false;
    if (kind === 'other') {
      const heard = words(text);
      if (heard && words(spokenApprovalRequest(p.request)).includes(heard)) return false; // the request, heard back
      // Heard without the wake word (the follow-up window): it may be anyone in the room. Only
      // an answer counts; anything else neither denies the request nor runs as a command. It used
      // to do both (owner's PC, 2026-12-06: speech nearby reached JARVIS without "Jarvis").
      if (opts.followUp) {
        console.log(`[ApprovalGate] "${text.slice(0, 60)}" heard without "Jarvis" while waiting for an answer: not an answer, ignored.`);
        return true;
      }
      p.settle(`${VOICE_PREFIX}${text}`);
      return false;
    }
    if (kind === 'approve' && !voiceMayApprove(p.request)) {
      // Heard, and not enough: the request stays pending for a typed answer (SEC-02).
      if (!p.toldVoiceCannot) {
        p.toldVoiceCannot = true;
        this.speak(p.request.strong
          ? 'Voice cannot approve this one, sir. Type the code shown in the console.'
          : 'Voice cannot approve this one, sir. Type approve in the console.');
      }
      return true;
    }
    p.settle(`${VOICE_PREFIX}${text}`);
    return true;
  }

  /** The request on display, in a few words, if one is waiting for an answer. */
  pendingSummary(): string | undefined {
    const r = this.pending?.request;
    return r ? `${r.action} — ${r.target} (level ${r.risk})` : undefined;
  }

  /** The request on display (a copy), with its goal and agent ids, if one waits for an answer. */
  pendingRequest(): ApprovalRequest | undefined {
    return this.pending ? { ...this.pending.request } : undefined;
  }

  /** The latest decisions, oldest first. */
  recentDecisions(limit = 20): ApprovalDecision[] {
    return this.history.slice(-limit);
  }

  private async ask(request: ApprovalRequest, timeoutSecs?: number, signal?: AbortSignal): Promise<boolean> {
    const voice = request.source === 'voice';
    const seconds = timeoutSecs ?? (voice && !request.strong ? VOICE_TIMEOUT_SECONDS : typedApprovalSeconds());
    securityAuditLogger.approvalRequest(request);
    console.log(formatApprovalRequest(request, seconds));

    let raw: string;
    try {
      raw = voice
        ? await this._voiceOrTextPromptWithTimeout(request, seconds * 1000, signal)
        : await this._promptWithTimeout('  Your decision: ', seconds * 1000, request, signal);
    } catch (err: unknown) {
      const message = err instanceof Error ? err.message : String(err);
      if (message === 'APPROVAL_CANCELLED') return this.cancelled(request);
      if (message === 'APPROVAL_UNAVAILABLE') {
        console.warn('\n  No console or voice to answer on - action DENIED.\n');
        this.record(request, { approved: false, by: 'unavailable' });
      } else if (message === 'APPROVAL_TIMEOUT') {
        console.warn('\n  Approval timeout - action DENIED by default.\n');
        this.record(request, { approved: false, by: 'timeout' });
      } else {
        console.error(`\n  Approval gate error: ${message} - action DENIED.\n`);
        this.record(request, { approved: false, by: 'unavailable', answer: message });
      }
      return false;
    }

    const spoken = raw.startsWith(VOICE_PREFIX);
    const answer = spoken ? raw.slice(VOICE_PREFIX.length) : raw;
    const approved = spoken
      ? voiceMayApprove(request) && classifyVoiceAnswer(answer) === 'approve'
      : isConsoleApproval(answer, request);
    // A yes that arrives just as its call is stopped approves nothing (B4 R3-1).
    if (approved && signal?.aborted) return this.cancelled(request);
    console.log(approved ? '  Approved by user.\n' : '  Denied by user input.\n');
    this.record(request, { approved, by: spoken ? 'voice' : 'console', answer });
    return approved;
  }

  private record(
    request: ApprovalRequest,
    outcome: { approved: boolean; by: ApprovalDecision['by']; answer?: string },
    partOf?: string,
  ): ApprovalDecision {
    const decision: ApprovalDecision = {
      requestId: request.id,
      ...(request.tool ? { tool: request.tool } : {}),
      action: request.action,
      target: request.target,
      risk: request.risk,
      approved: outcome.approved,
      by: outcome.by,
      ...(outcome.answer !== undefined ? { answer: redact(outcome.answer).slice(0, 40) } : {}),
      ...(partOf ? { partOf } : {}),
      ...(request.rootTaskId ? { rootTaskId: request.rootTaskId } : {}),
      ...(request.goalId ? { goalId: request.goalId, goalTaskId: request.goalTaskId } : {}),
      at: Date.now(),
    };
    this.history.push(decision);
    if (this.history.length > HISTORY_LIMIT) this.history.shift();
    const node = currentTaskNode();
    if (node) (node.approvals ??= []).push(decision);
    securityAuditLogger.approvalDecision(request, decision);
    return decision;
  }

  /** Make `request` the one on display; answers settle it, the clock denies it. */
  private openPending(request: ApprovalRequest, channels: { console: boolean; voice: boolean }, signal?: AbortSignal) {
    let resolve!: (answer: Answer) => void;
    const answer = new Promise<Answer>((r) => { resolve = r; });
    let timer: NodeJS.Timeout | undefined;
    let settled = false;
    const now = Date.now();
    // A request shown just after another was withdrawn: a "yes" typed for the
    // withdrawn one must not approve it (review F2). Typed answers count from
    // ANSWER_GRACE_MS after the withdrawal, and the deadline moves by as much.
    // Measured on the monotonic clock and held to 0..ANSWER_GRACE_MS: a change
    // of the system time cannot lengthen it (review S2).
    const afterWithdrawal = Math.min(ANSWER_GRACE_MS, Math.max(0, this.withdrawnAt + ANSWER_GRACE_MS - performance.now()));
    const grace = Math.max(request.goalId ? ANSWER_GRACE_MS : 0, afterWithdrawal);
    // The call that asked was stopped: the request is withdrawn at once (B4 R3-1).
    const onAbort = () => pending.settle(CANCELLED);
    const pending: Pending = {
      request,
      ...channels,
      listeningFrom: Number.POSITIVE_INFINITY,
      consoleFrom: now + grace,
      expiresAt: Number.POSITIVE_INFINITY,
      settle: (value) => {
        if (settled) return;
        settled = true;
        if (timer) clearTimeout(timer);
        signal?.removeEventListener('abort', onAbort);
        if (this.pending === pending) {
          this.pending = null;
          if (value === CANCELLED) this.withdrawnAt = performance.now();
        }
        resolve(value);
      },
    };
    this.pending = pending;
    if (signal?.aborted) pending.settle(CANCELLED);
    else signal?.addEventListener('abort', onAbort, { once: true });
    return {
      answer,
      settle: pending.settle,
      isSettled: () => settled,
      /** The question is being said after all: no answer counts and no time runs until startClock(). */
      stopClock: () => {
        if (timer) clearTimeout(timer);
        pending.listeningFrom = Number.POSITIVE_INFINITY;
        pending.expiresAt = Number.POSITIVE_INFINITY;
      },
      startClock: (timeoutMs: number, listeningFrom = Date.now()) => {
        if (timer) clearTimeout(timer);
        pending.listeningFrom = listeningFrom;
        pending.expiresAt = listeningFrom + timeoutMs + afterWithdrawal;
        timer = setTimeout(() => pending.settle(null), Math.max(0, pending.expiresAt - Date.now()));
      },
    };
  }

  /** A typed answer: through the CLI loop when it owns stdin, else one line read here. */
  private async _promptWithTimeout(prompt: string, timeoutMs: number, request?: ApprovalRequest, signal?: AbortSignal): Promise<string> {
    if (this.consoleAttached && request) {
      const pending = this.openPending(request, { console: true, voice: false }, signal);
      if (!pending.isSettled()) pending.startClock(timeoutMs);
      const answer = await pending.answer;
      if (answer === CANCELLED) throw new Error('APPROVAL_CANCELLED');
      if (answer === null) throw new Error('APPROVAL_TIMEOUT');
      return answer;
    }
    if (!process.stdin.isTTY) throw new Error('APPROVAL_UNAVAILABLE');
    const reading = this.readLine(prompt, timeoutMs);
    // The call that asked was stopped: stop reading (B4 R3-1).
    const stopReading = () => reading.close();
    signal?.addEventListener('abort', stopReading, { once: true });
    const line = await reading.promise;
    signal?.removeEventListener('abort', stopReading);
    if (signal?.aborted) throw new Error('APPROVAL_CANCELLED');
    if (line === null) throw new Error('APPROVAL_TIMEOUT');
    return line;
  }

  /**
   * One line from stdin, or null when the time is up or stdin closes. Lines
   * that were waiting before the request was shown are not an answer: they
   * are dropped, and the prompt appears once they have been read.
   */
  private readLine(prompt: string, timeoutMs: number): { promise: Promise<string | null>; close: () => void } {
    const rl = readline.createInterface({ input: process.stdin, output: process.stdout, terminal: false });
    let settled = false;
    let listening = false;
    let early = 0;
    let timer: NodeJS.Timeout | undefined;
    let drain: NodeJS.Timeout | undefined;
    let finish!: (value: string | null) => void;
    const promise = new Promise<string | null>((resolve) => {
      finish = (value) => {
        if (settled) return;
        settled = true;
        if (timer) clearTimeout(timer);
        if (drain) clearTimeout(drain);
        rl.close();
        resolve(value);
      };
    });
    timer = setTimeout(() => finish(null), timeoutMs);
    rl.on('line', (line) => {
      if (listening) finish(line);
      else early++;
    });
    rl.on('close', () => finish(null));
    // setImmediate: waiting input read in the same turn as the timer is still early.
    drain = setTimeout(() => setImmediate(() => {
      if (settled) return;
      listening = true;
      if (early > 0) {
        process.stdout.write(`  (${early === 1 ? 'A line' : `${early} lines`} typed before this request was shown: not an answer. Type your answer now.)\n`);
      }
      process.stdout.write(prompt);
    }), TYPE_AHEAD_DRAIN_MS);
    return { promise, close: () => finish(null) };
  }

  /**
   * A spoken request: JARVIS says it, then listens. Typed answers count at
   * once; spoken ones only after JARVIS has finished asking, so that its own
   * "say approve or confirm" cannot approve anything.
   */
  private async _voiceOrTextPromptWithTimeout(request: ApprovalRequest, timeoutMs: number, signal?: AbortSignal): Promise<string> {
    const { nodeBridge } = await import('../bridge/nodeBridge.js');
    this.speech = nodeBridge;
    // A stopped call settles it (CANCELLED), which also ends the wait for speech below.
    const pending = this.openPending(request, { console: this.consoleAttached, voice: true }, signal);
    // Without the CLI loop, read a typed answer here as before.
    const typed = !this.consoleAttached && process.stdin.isTTY
      ? this.readLine('  Your decision: ', SPEECH_MAX_MS + timeoutMs)
      : null;
    typed?.promise.then((line) => { if (line !== null) pending.settle(line); });

    const askedAt = Date.now();
    const queuedBehind = nodeBridge.ttsStartedMs > nodeBridge.ttsEndedMs; // already speaking
    // A request already withdrawn (its call stopped while the bridge loaded) is not said (review F7).
    if (!pending.isSettled()) nodeBridge.speakToClients(spokenApprovalRequest(request), { allowRepeat: true });

    // Wait until JARVIS has finished saying it, or nothing is saying it.
    // Never start listening while it is saying anything at all.
    while (!pending.isSettled()) {
      const now = Date.now();
      const elapsed = now - askedAt;
      const speakingNow = nodeBridge.ttsStartedMs > nodeBridge.ttsEndedMs;
      const started = nodeBridge.ttsStartedMs >= askedAt; // a start in the same ms counts
      if (started && !speakingNow) break;
      // Queued behind other speech: one speaking_end for all of it.
      if (queuedBehind && !started && !speakingNow && nodeBridge.ttsEndedMs > askedAt
        && now - nodeBridge.ttsEndedMs >= QUEUE_END_GRACE_MS) break;
      // Nothing has started saying it since JARVIS last went quiet: no speaker.
      const quietFor = now - Math.max(askedAt, nodeBridge.ttsEndedMs);
      if (!queuedBehind && !started && !speakingNow && quietFor >= SPEECH_START_WAIT_MS) break;
      if (elapsed >= SPEECH_MAX_MS) break;
      await sleep(100);
    }
    const listen = (): void => {
      if (pending.isSettled()) return;
      pending.startClock(timeoutMs, Math.max(Date.now(), nodeBridge.ttsEndedMs + ECHO_TAIL_MS));
      const w = this.voiceAnswerWindow();
      if (w) for (const fn of this.answerWindowListeners) { try { fn(w); } catch { /* a listener's fault is not the request's */ } }
    };
    listen();
    // Nothing had said the question in time. If it is said after all (the online voice failed and the offline
    // one took over after 11 s, owner's PC, 2026-12-24), the answer time starts again when it has been said.
    if (!queuedBehind && nodeBridge.ttsStartedMs < askedAt) {
      void (async () => {
        let saying = false;
        while (!pending.isSettled() && Date.now() - askedAt < SPEECH_MAX_MS) {
          if (nodeBridge.ttsStartedMs >= askedAt) {
            if (nodeBridge.ttsEndedMs >= nodeBridge.ttsStartedMs) return listen();
            if (!saying) { saying = true; pending.stopClock(); }
          }
          await sleep(100);
        }
        if (saying) listen(); // it never ended: the wait does
      })();
    }

    const answer = await pending.answer;
    typed?.close();
    if (answer === CANCELLED) throw new Error('APPROVAL_CANCELLED');
    if (answer === null) throw new Error('APPROVAL_TIMEOUT');
    return answer;
  }

  private speak(text: string): void {
    import('../bridge/nodeBridge.js')
      .then(({ nodeBridge }) => nodeBridge.speakToClients(text, { allowRepeat: true }))
      .catch(() => { /* no bridge: the console shows it */ });
  }
}

export const approvalGate = new ApprovalGate();
