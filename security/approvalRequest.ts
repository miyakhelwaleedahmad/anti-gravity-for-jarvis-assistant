/**
 * security/approvalRequest.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * What JARVIS shows before an action that needs the user's approval, and how
 * an answer to it is read (docs/upgrade/PERMISSION_MODEL.md, "Approval
 * request").
 *
 *   ACTION / WHY / TARGET / EXPECTED EFFECT / RISK / REVERSIBILITY
 *   Do you approve this action?
 *
 * Level 4 asks for a code typed in the console; voice cannot approve it.
 */

import { randomInt } from 'node:crypto';
import { redact } from './redactor.js';

export type ApprovalSource = 'cli' | 'voice' | 'text' | 'llm';
export type ApprovalChannel = 'console' | 'voice';
export type ReversibilityText = 'yes' | 'partial' | 'no' | 'unknown';

export interface ApprovalRequest {
  id: string;
  tool?: string;
  /** Short title: "End process". */
  action: string;
  why: string;
  target: string;
  expectedEffect: string;
  /** 0–4. */
  risk: number;
  /** Why the level is what it is, when an argument rule decided it. */
  riskDetail?: string;
  reversibility: ReversibilityText;
  source: ApprovalSource;
  /** The agent that asked, when a background agent made the call ("Research Agent › Browser Worker"). */
  agent?: string;
  /** Ids of the asking agent, its task and root task: the decision belongs to that call only. */
  agentId?: string;
  taskId?: string;
  rootTaskId?: string;
  /** The background goal and goal-task the call works for (core/goalRuntime.ts). */
  goalId?: string;
  goalTaskId?: string;
  goalTitle?: string;
  /** Level 4: approved only with `APPROVE <code>` typed in the console. */
  strong: boolean;
  code?: string;
  createdAt: number;
}

export interface ApprovalDecision {
  requestId: string;
  tool?: string;
  action: string;
  target: string;
  risk: number;
  approved: boolean;
  /** Who or what decided: an answer, the approved call it belongs to, the clock, or the call being stopped. */
  by: 'console' | 'voice' | 'scope' | 'timeout' | 'unavailable' | 'cancelled';
  /** The answer as given (redacted, at most 40 characters). */
  answer?: string;
  /** For `by: 'scope'`: the request whose approval covered this one. */
  partOf?: string;
  /** The agent root task and goal the decision belongs to, when a background agent asked. */
  rootTaskId?: string;
  goalId?: string;
  goalTaskId?: string;
  at: number;
}

const RISK_NAMES = ['safe', 'low', 'moderate', 'high', 'critical'] as const;

/** Titles for the calls that can need approval. */
const ACTION_TITLES: Record<string, string> = {
  'control_app open': 'Open app',
  'control_app focus': 'Focus app',
  'control_app close': 'Close app',
  'control_app restart': 'Restart app',
  'control_window close': 'Close window',
  'control_window close_current': 'Close the current window',
  'control_window move': 'Move window',
  'control_window resize': 'Resize window',
  'control_browser close': 'Close browser tab',
  'browser_navigate go': 'Open a web address',
  'browser_navigate back': 'Go back a page',
  'browser_navigate forward': 'Go forward a page',
  'browser_navigate reload': 'Reload the page',
  'browser_tab new': 'Open a new tab',
  'browser_tab switch': 'Switch tab',
  'browser_tab close': 'Close a tab',
  'browser_click': 'Click on a web page',
  'browser_type': 'Type into a web page',
  'browser_select': 'Choose an option on a web page',
  'browser_scroll': 'Scroll a web page',
  'browser_screenshot': 'Save a screenshot of a tab',
  'browser_download': 'Download a file',
  'browser_upload': 'Upload a file to a web page',
  'files create': 'Create a file or folder',
  'files modify': 'Change a file',
  'files rename': 'Rename a file or folder',
  'files move': 'Move a file or folder',
  'files delete': 'Delete (to the JARVIS trash)',
  'files restore': 'Restore from the JARVIS trash',
  'files empty_trash': 'Empty the JARVIS trash for good',
  'git commit': 'Commit changes',
  'git switch': 'Switch branch',
  'git_push': 'Push commits to the remote',
  'dev run': 'Run a project script',
  'dev start_server': 'Start a development server',
  'dev stop_server': 'Stop a development server',
  'control_browser close_current': 'Close the current browser tab',
  'control_keyboard type': 'Type text',
  'control_keyboard press_key': 'Press a key',
  'control_keyboard press_hotkey': 'Press a keyboard shortcut',
  'control_mouse click': 'Click',
  'control_mouse right_click': 'Right-click',
  'control_mouse double_click': 'Double-click',
  'control_mouse drag': 'Drag with the mouse',
  'control_mouse move': 'Move the mouse',
  'control_mouse scroll': 'Scroll',
  'control_file write': 'Write file',
  'control_file copy': 'Copy file',
  'control_file move': 'Move file',
  'control_file rename': 'Rename file',
  'control_file delete': 'Delete file',
  'control_file create_folder': 'Create folder',
  'control_file delete_folder': 'Delete folder',
  'control_process kill': 'End process',
  'control_process restart': 'Restart process',
  'control_system shell': 'Run a Command Prompt command',
  'control_system powershell': 'Run a PowerShell command',
  'control_system start_service': 'Start service',
  'control_system stop_service': 'Stop service',
  'control_system restart_service': 'Restart service',
  'control_system restart_jarvis': 'Restart JARVIS services',
  'control_system settings': 'Open a Settings page',
  run_command: 'Run a developer command',
  write_file: 'Write file',
  open_app: 'Open app',
  enable_full_control_session: 'Turn on full control mode',
};

/** No 0/O or 1/I, so the code reads unambiguously. */
const CODE_ALPHABET = 'ABCDEFGHJKLMNPQRSTUVWXYZ23456789';

function newCode(): string {
  let code = '';
  for (let i = 0; i < 4; i++) code += CODE_ALPHABET[randomInt(CODE_ALPHABET.length)];
  return code;
}

export function newRequestId(): string {
  return `apr_${Date.now().toString(36)}_${randomInt(36 ** 4).toString(36).padStart(4, '0')}`;
}

function oneLine(text: string, max: number): string {
  const flat = redact(String(text ?? '')).replace(/\s+/g, ' ').trim();
  return flat.length > max ? `${flat.slice(0, max - 1)}…` : flat;
}

/** The most a question shows of its target: the start and the end of a longer one. */
const TARGET_START = 800;
const TARGET_END = 200;

/**
 * The target as shown: all of it, or its start and end with how much is
 * missing between them. It was cut at 160 characters without a word, so the
 * end of a long command could be approved unseen.
 */
function wholeTarget(text: string): string {
  const flat = oneLine(text, Infinity);
  const missing = flat.length - TARGET_START - TARGET_END;
  return missing > 0
    ? `${flat.slice(0, TARGET_START)}… [${missing} more characters not shown] …${flat.slice(-TARGET_END)}`
    : flat;
}

/** The start and the end of a target that was too long to show whole. */
export function shownParts(target: string): { start: string; end: string } | undefined {
  const m = /^([\s\S]*)… \[\d+ more characters not shown\] …([\s\S]*)$/.exec(target);
  return m ? { start: m[1]!, end: m[2]! } : undefined;
}

export function riskName(level: number): string {
  return RISK_NAMES[Math.max(0, Math.min(4, Math.round(level)))] ?? 'high';
}

/** "HIGH_RISK", "LEVEL_3", "CRITICAL_RISK" … as the old callers pass it. */
export function riskFromLabel(label: string | undefined): number {
  const text = String(label ?? '').toUpperCase();
  const level = /LEVEL_([0-4])/.exec(text);
  if (level) return Number(level[1]);
  if (text.startsWith('CRITICAL')) return 4;
  if (text.startsWith('MEDIUM')) return 2;
  if (text.startsWith('LOW')) return 1;
  if (text.startsWith('SAFE')) return 0;
  return 3;
}

export function buildApprovalRequest(input: {
  tool?: string;
  action?: string;
  /** Title to show when the call has none in the table (old callers' action names). */
  title?: string;
  target?: string;
  /** The user's request, if any; shown as WHY. */
  request?: string;
  /** Why approval is needed; WHY when there is no request text. */
  reason?: string;
  risk: number;
  riskDetail?: string;
  effect?: string;
  reversible?: ReversibilityText;
  source?: ApprovalSource;
  agent?: string;
  agentIds?: { agentId: string; taskId: string; rootTaskId: string };
  goal?: { goalId: string; goalTaskId: string; title: string };
}): ApprovalRequest {
  const key = input.action ? `${input.tool} ${input.action}` : String(input.tool ?? '');
  const action = ACTION_TITLES[key]
    ?? input.title
    ?? (input.tool ? (input.action ? `${input.tool} ${input.action}` : input.tool) : 'Action');
  const request = input.request?.trim();
  const why = request
    ? `You asked: "${oneLine(request, 140)}"`
    : oneLine(input.reason || 'JARVIS planned this step.', 160);
  const risk = Math.max(0, Math.min(4, Math.round(input.risk)));
  const strong = risk >= 4;
  return {
    id: newRequestId(),
    ...(input.tool ? { tool: input.tool } : {}),
    action,
    why,
    target: wholeTarget(input.target || '—'),
    expectedEffect: oneLine(input.effect || input.reason || 'Not described by this tool.', 160),
    risk,
    ...(input.riskDetail ? { riskDetail: oneLine(input.riskDetail, 100) } : {}),
    reversibility: input.reversible ?? 'unknown',
    source: input.source ?? 'cli',
    ...(input.agent ? { agent: oneLine(input.agent, 120) } : {}),
    ...(input.agentIds ? { agentId: input.agentIds.agentId, taskId: input.agentIds.taskId, rootTaskId: input.agentIds.rootTaskId } : {}),
    ...(input.goal ? { goalId: input.goal.goalId, goalTaskId: input.goal.goalTaskId, goalTitle: oneLine(input.goal.title, 100) } : {}),
    strong,
    ...(strong ? { code: newCode() } : {}),
    createdAt: Date.now(),
  };
}

const REVERSIBILITY_TEXT: Record<ReversibilityText, string> = {
  yes: 'Yes',
  partial: 'Partly',
  no: 'No',
  unknown: 'Not stated',
};

/** The console block. */
export function formatApprovalRequest(r: ApprovalRequest, timeoutSecs: number): string {
  const rule = '='.repeat(65);
  const thin = '-'.repeat(65);
  const risk = `Level ${r.risk} — ${riskName(r.risk)}${r.riskDetail ? ` (${r.riskDetail})` : ''}`;
  const answer = r.strong
    ? [`  Type APPROVE ${r.code} within ${timeoutSecs} s. Voice cannot approve this.`,
       '  Anything else, or no answer, cancels it.']
    : [`  Type APPROVE, YES or CONFIRM within ${timeoutSecs} s.${voiceMayApprove(r) ? '' : ' Voice cannot approve this one.'}`,
       '  Anything else, or no answer, cancels it.'];
  return [
    '',
    rule,
    `JARVIS NEEDS YOUR APPROVAL  (request ${r.id})`,
    thin,
    `  ACTION:           ${r.action}`,
    `  WHY:              ${r.why}`,
    ...(r.agent ? [`  ASKED BY AGENT:   ${r.agent}`] : []),
    ...(r.goalId ? [`  FOR GOAL:         ${r.goalTitle ?? ''} (${r.goalId}, task ${r.goalTaskId})`] : []),
    `  TARGET:           ${r.target}`,
    `  EXPECTED EFFECT:  ${r.expectedEffect}`,
    `  RISK:             ${risk}`,
    `  REVERSIBILITY:    ${REVERSIBILITY_TEXT[r.reversibility]}`,
    thin,
    '  Do you approve this action?',
    ...answer,
    rule,
    '',
  ].join('\n');
}

const SPOKEN_REVERSIBILITY: Record<ReversibilityText, string> = {
  yes: 'It can be undone.',
  partial: 'It can only partly be undone.',
  no: 'It cannot be undone.',
  unknown: '',
};

/** How much of a target is said aloud. */
const SPOKEN_TARGET = 60;

/** The spoken version: short, with the target cut to a few words. */
export function spokenApprovalRequest(r: ApprovalRequest): string {
  // Older callers write the target as "Close app: code"; say only "code".
  // A target that is a call's arguments ({"durationMinutes":15,...}) is not
  // read out: on the owner's PC it made the question long and garbled.
  const named = r.target.replace(/^[A-Za-z][A-Za-z ]{1,40}:\s+/, '');
  const sayable = !!named && named !== '—' && !/^\s*[[{]/.test(named);
  const target = sayable ? ` on ${oneLine(named, SPOKEN_TARGET)}` : '';
  // Only the start of a long one is said: the owner hears that there is more.
  const more = sayable && named.length > SPOKEN_TARGET ? 'That is only its start; the whole of it is in the console.' : '';
  if (r.strong) {
    return `Sir, this is a critical action: ${r.action.toLowerCase()}${target}. ` +
      `${more ? `${more} ` : ''}` +
      'It needs the code shown in the console. Voice cannot approve it.';
  }
  // A background agent's request says which agent asks, by its own name.
  const asker = r.agent ? `the ${r.agent.split(' › ').pop()} needs` : 'I need';
  const forGoal = r.goalTitle ? ` for the goal "${oneLine(r.goalTitle, 60)}"` : '';
  if (!voiceMayApprove(r)) {
    return [
      `Sir, ${asker} your approval to ${r.action.toLowerCase()}${target}${forGoal}.`,
      more,
      `Risk level ${r.risk}.`,
      SPOKEN_REVERSIBILITY[r.reversibility],
      'Voice cannot approve this one: type approve in the console, or say cancel.',
    ].filter(Boolean).join(' ');
  }
  return [
    `Sir, ${asker} your approval to ${r.action.toLowerCase()}${target}${forGoal}.`,
    more,
    `Risk level ${r.risk}.`,
    SPOKEN_REVERSIBILITY[r.reversibility],
    // Ends on "cancel": an echo of the last word can only deny.
    'Do you approve this action? Say approve or cancel.',
  ].filter(Boolean).join(' ');
}

/**
 * The highest risk a spoken answer may approve (SEC-02). Speech can come from
 * a bystander, a video or a song, so by default voice approves only levels
 * 0-2; level 3 must be typed, level 4 needs the typed code.
 * JARVIS_VOICE_APPROVAL_MAX_RISK = 0-3 changes it (0 turns voice approval off).
 */
export function voiceApprovalMaxRisk(env: Record<string, string | undefined> = process.env): number {
  const raw = env['JARVIS_VOICE_APPROVAL_MAX_RISK'];
  const v = raw === undefined || raw.trim() === '' ? NaN : Number(raw);
  return Number.isInteger(v) && v >= 0 && v <= 3 ? v : 2;
}

/** Whether a spoken "approve" may settle this request. */
export function voiceMayApprove(r: ApprovalRequest, env: Record<string, string | undefined> = process.env): boolean {
  return !r.strong && r.risk <= voiceApprovalMaxRisk(env);
}

/** A typed answer: approves only the exact words, and for level 4 only the code. */
export function isConsoleApproval(answer: string, r: ApprovalRequest): boolean {
  const clean = String(answer ?? '').trim().replace(/\s+/g, ' ').toUpperCase();
  if (r.strong) return !!r.code && clean === `APPROVE ${r.code}`;
  return clean === 'APPROVE' || clean === 'YES' || clean === 'CONFIRM';
}

/**
 * A spoken answer. "yes" counts only because it is heard inside the window
 * right after JARVIS asked; the caller checks that window.
 */
export function classifyVoiceAnswer(text: string): 'approve' | 'deny' | 'other' {
  const clean = String(text ?? '').toLowerCase().replace(/[^a-z'\s]/g, ' ').replace(/\s+/g, ' ').trim()
    .replace(/^(?:hey )?jarvis /, '')
    // "approved Jarvis approve": the name between the words changes nothing (owner's PC, 2026-12-24).
    .replace(/\bjarvis\b/g, ' ').replace(/\s+/g, ' ').trim()
    .replace(/ (?:sir|please|jarvis)$/, '')
    .replace(/^(?:ok|okay) /, '');
  // Said again when JARVIS seemed not to hear ("approved approved approved"):
  // still only approval words.
  if (/^(?:yes )?(?:i )?(?:approve|approved|confirm|confirmed)(?: it| that)?(?: (?:approve|approved|confirm|confirmed))*$/.test(clean)
    || /^yes(?: yes)*$/.test(clean)) {
    return 'approve';
  }
  if (/^(?:no|nope|deny|denied|cancel|cancel it|stop|abort|reject|don't|do not|no don't|no do not)(?: it| that)?$/.test(clean)) {
    return 'deny';
  }
  return 'other';
}
