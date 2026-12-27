/**
 * security/riskEngine.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * One decision for each concrete tool call — run it, ask for approval, or
 * refuse — from the tool's metadata, its arguments, the session level and the
 * user's policy (docs/upgrade/PERMISSION_MODEL.md).
 *
 * The registry calls it after its existing checks (dispatch floor, argument
 * validation); the controllers keep their own checks. It adds a decision on
 * top and never lets a call through that those checks would refuse.
 */

import * as os from 'os';
import * as path from 'path';
import type { RiskTier } from '../core/toolRegistryV2.js';
import { permissionManager, type RiskLevel as CommandClass } from './permissionManager.js';
import { validateDeveloperCommand } from './developerCommands.js';
import { openRule, resolveTargetUrl } from './openAppPolicy.js';
import { approvedFolders, isSecurityService } from './protectedTargets.js';
import { getWorkspaceRoot, isForeignWindowsAbsolute, isPathInside, isProtectedSystemPath } from '../core/workspaceRoot.js';
import { isEnvFile } from './workspacePathPolicy.js';
import { describeElement, lookupRef } from '../perception/browserRefs.js';
import { NOT_OBSERVED, NO_CREDENTIALS, navigationLevel, normalizeUrl, uploadPathProblem, urlProblem, wordsLevel } from './browserPolicy.js';
import { obfuscationReason, obfuscationRefusal, readableCommand } from './commandObfuscation.js';
import { goalKindFromArgs } from '../core/goalLifecycle.js';
import { getAgentPath, getRequestText } from '../core/traceContext.js';
import { changeLevel, checkFilePath, isApprovedRoot, isExecutable } from './fsPolicy.js';
import { pushTargetSync, repoProblem } from '../tools/gitTools.js';
import { isJarvisServer, knownServerOnPort, packageScripts, projectProblem, scriptProblem, scriptRanThisSession } from '../tools/devTools.js';
import { describeUiElement, lookupUiRef } from '../control/uiRefs.js';

const NOT_OBSERVED_UI = 'JARVIS has not looked at that element, or it was more than 10 minutes ago: list the window\'s elements (ui_elements) first.';
/** Console and terminal windows: typing there runs commands. */
const TERMINAL_PROCESS = /^(cmd|powershell|powershell_ise|pwsh|windowsterminal|wt|conhost|openconsole|bash|wsl|mintty|alacritty)$/i;
/** Buttons that do the thing a dialog asked about. */
const CONFIRMS = /^(yes|yes to all|ok|okay|continue|proceed|allow|confirm|delete|remove|replace|overwrite|install|uninstall|run|apply|accept|agree|i agree|next|finish)$/i;
const DESTRUCTIVE_DIALOG = /\b(delet|remov|uninstall|install|format|eras|overwrit|replac|permanent|cannot be undone|can't be undone|recycle bin|discard)/i;
const INSTALLS = /^(install|uninstall|repair|update now|restart now|format|erase)\b/i;

export interface RiskAssessment {
  tool: string;
  action?: string;
  target?: string;
  level: RiskTier;
  /** Why the level is what it is, for logs and approval requests. */
  reasons: string[];
  /** Refused whatever the session or approval, with the reason. */
  refused?: string;
  /** Session level the call needs before approval is offered. */
  needsSession: number;
  /** Ask the owner even below level 3 (SEC-13: a goal that keeps running). */
  askOwner?: string;
}

/**
 * `session` (default): a level-2+ action needs full control mode, as before.
 * `ask`: without full control mode, JARVIS asks to approve each such action.
 * `trust`: as `ask`, but the everyday actions in security/ownerTrust.ts run without a question.
 */
export type Level2Policy = 'session' | 'ask' | 'trust';

export type RiskDecision =
  | { outcome: 'allow' }
  | { outcome: 'approve'; grantsLevel: number }
  /** Runs without a question (policy `trust`, security/ownerTrust.ts), with this level for this call only. */
  | { outcome: 'trust'; grantsLevel: number }
  | { outcome: 'deny'; code: 'PERMISSION_DENIED' | 'RISK_REFUSED'; message: string };

export function level2Policy(env: Record<string, string | undefined> = process.env): Level2Policy {
  const set = env['JARVIS_LEVEL2_POLICY']?.trim().toLowerCase();
  return set === 'ask' || set === 'trust' ? set : 'session';
}

const COMMAND_CLASS_LEVEL: Record<CommandClass, RiskTier> = {
  SAFE_READ_ONLY: 0,
  LOW_RISK: 1,
  MEDIUM_RISK: 2,
  HIGH_RISK: 3,
  CRITICAL_RISK: 4,
};

/** Read-only git commands run_command allows. */
const READ_ONLY_GIT = /^git\s+(status|diff|log|show|branch)\b/i;

/** Deletes a folder and everything in it (cmd and PowerShell spellings). */
const TREE_DELETE = /\b(?:rd|rmdir|del|erase)\b[^\n]*\s\/s\b|\b(?:remove-item|ri|rm|rmdir|del)\b[^\n]*\s-r(?:ecurse)?\b|\brm\s+-[a-z]*r/i;

/**
 * Shell commands whose effect is hard or impossible to undo: level 4. The
 * command classes rate most of these HIGH_RISK, the same as `echo`.
 */
const CRITICAL_COMMANDS: ReadonlyArray<readonly [RegExp, string]> = [
  [TREE_DELETE, 'deletes a folder and everything in it'],
  [/\breg(?:\.exe)?\s+(?:import|restore|load|unload)\b/i, 'changes the Windows registry'],
  [/\breg(?:\.exe)?\s+(?:add|delete|copy)\b[^\n]*\b(?:hklm|hkcr|hku|hkey_local_machine|hkey_classes_root|hkey_users)\b/i, 'changes system-wide registry settings'],
  [/\b(?:set|new|remove|rename|clear)-item(?:property)?\b[^\n]*(?:\b(?:hklm|hkcr|hku):|registry::)/i, 'changes system-wide registry settings'],
  [/\bbcdedit\b/i, 'changes boot settings'],
  [/\b(?:vssadmin|wbadmin)\b[^\n]*\bdelete\b|\bshadowcopy\b[^\n]*\bdelete\b/i, 'deletes backups or restore points'],
  [/\b(?:clear-disk|initialize-disk|format-volume|remove-partition)\b/i, 'erases a disk'],
  [/\bcipher\b[^\n]*\s\/w\b/i, 'overwrites free disk space'],
  [/\btakeown\b|\b(?:icacls|cacls)\b[^\n]*\s\/(?:grant|deny|remove|setowner|reset|inheritance|restore)\b/i, 'changes file ownership or permissions'],
  [/\bset-executionpolicy\b/i, 'changes the script security policy'],
  [/\bschtasks\b[^\n]*\s\/create\b|\bregister-scheduledtask\b/i, 'creates a scheduled task'],
  [/\bnet\s+(?:user|localgroup)\b[^\n]*\s\/(?:add|delete)\b|\b(?:new|remove)-localuser\b|\badd-localgroupmember\b/i, 'changes user accounts'],
];

/** A drive, a user profile or a Windows system folder, as written in a command. */
function namesCriticalFolder(command: string): boolean {
  return (command.match(/"[^"]*"|'[^']*'|\S+/g) ?? [])
    .map((t) => t.replace(/^["']|["']$/g, '').replace(/[\\/]\*(\.\*)?$/, ''))
    .some((t) => /^[a-z]:[\\/]?$/i.test(t) || t === '/' || /^~[\\/]?$/.test(t)
      || /^(?:\$home|\$env:(?:userprofile|systemroot|windir)|%(?:userprofile|systemroot|windir)%)[\\/]?$/i.test(t)
      || /^[a-z]:[\\/]users(?:[\\/][^\\/]+)?[\\/]?$/i.test(t)
      || isProtectedSystemPath(t));
}

/** Files FileController.writeFile asks to approve before writing. */
const SENSITIVE_FILE = /\.(env|ts|js|json|py)$|package\.json$|tsconfig/i;

export function callLabel(tool: string, action?: string): string {
  return action ? `${tool} ${action}` : tool;
}

function text(args: Record<string, unknown>, key: string): string {
  return typeof args[key] === 'string' ? (args[key] as string).trim() : '';
}

function isInside(root: string, candidate: string): boolean {
  if (!candidate || isProtectedSystemPath(candidate) || isForeignWindowsAbsolute(candidate)) return false;
  return isPathInside(root, path.resolve(root, candidate));
}

function samePath(a: string, b: string): boolean {
  return !!b && path.resolve(a) === path.resolve(b);
}

/** A local address on a port where JARVIS started a dev server (SEC-17). */
function servedByJarvis(url: string): boolean {
  try {
    const port = Number(new URL(normalizeUrl(url)).port);
    return port > 0 && !!knownServerOnPort(port);
  } catch { return false; }
}

export function assessRisk(call: { tool: string; args: Record<string, unknown>; baseRisk: RiskTier }): RiskAssessment {
  const { tool, args } = call;
  const action = text(args, 'action').toLowerCase() || undefined;
  let target = text(args, 'target') || text(args, 'path') || text(args, 'command')
    || text(args, 'url') || text(args, 'file_path') || undefined;
  let level: RiskTier = call.baseRisk;
  const reasons = [`${callLabel(tool, action)} is risk ${call.baseRisk} in its metadata`];
  let refused: string | undefined;
  let needsSession: number | undefined;
  let askOwner: string | undefined;
  // The level of run_command, temp writes and YouTube tabs comes from the
  // arguments, as the controllers already treat them; everywhere else an
  // argument can only raise it.
  const set = (to: RiskTier, why: string) => { level = to; reasons.push(why); };
  const raise = (to: RiskTier, why: string) => { if (to > level) set(to, why); };

  switch (tool) {
    case 'run_command': {
      const command = text(args, 'command');
      const dev = validateDeveloperCommand(command);
      if (!dev.allowed) refused = dev.reason;
      else set(READ_ONLY_GIT.test(command) ? 0 : 1, 'allow-listed developer command');
      break;
    }
    case 'control_system': {
      if (action === 'shell' || action === 'powershell') {
        const command = text(args, 'target');
        // SEC-10: a command written to hide what it runs is refused; the rules
        // below read the command as written and as the shell reads it.
        const hidden = obfuscationReason(command);
        const forms = [...new Set([command, readableCommand(command)])];
        const assessments = forms.map((f) => permissionManager.assessRisk(f));
        const blocked = assessments.find((a) => a.isBlocked);
        if (hidden) {
          refused = obfuscationRefusal(command, hidden);
          set(4, 'hides what it runs');
        } else if (blocked) {
          refused = blocked.reason;
          set(4, 'critical command');
        } else {
          for (const a of assessments) raise(COMMAND_CLASS_LEVEL[a.riskLevel], `command class ${a.riskLevel}`);
          const critical = CRITICAL_COMMANDS.find(([pattern]) => forms.some((f) => pattern.test(f)));
          if (critical) raise(4, critical[1]);
          if (forms.some((f) => TREE_DELETE.test(f) && namesCriticalFolder(f))) {
            refused = 'JARVIS does not delete a drive, a user profile or a Windows system folder.';
          }
        }
      }
      if (action?.endsWith('_service') && isSecurityService(text(args, 'target'))) {
        refused = `JARVIS does not ${action.replace('_service', '')} the security service "${text(args, 'target')}".`;
        set(4, 'security service');
      }
      break;
    }
    case 'control_file': {
      const target = text(args, 'path');
      // The same tests FileController.writeFile makes: a .txt file in the temp
      // folder needs no full control mode; source and config files need approval.
      if (action === 'write' && path.extname(target).toLowerCase() === '.txt'
        && isInside(path.resolve(os.tmpdir()), path.resolve(target))) {
        set(1, 'text file in the temp folder');
      } else if (action === 'write' && SENSITIVE_FILE.test(target)) {
        raise(3, 'source code or configuration file');
      }
      if ((action === 'delete' || action === 'delete_folder') && approvedFolders().some((f) => samePath(f, target))) {
        raise(4, 'deletes a whole approved folder');
      }
      break;
    }
    case 'write_file':
      if (isEnvFile(text(args, 'filePath'))) raise(3, '.env files hold keys');
      break;
    case 'open_app': {
      // The skill returns before launching anything when dryRun is set.
      if (args['dryRun']) {
        set(0, 'dry run: resolves the target and opens nothing');
        break;
      }
      const resolved = resolveTargetUrl(text(args, 'target'));
      if (resolved.requiresApproval) {
        raise(3, resolved.reason ?? 'target needs approval');
        needsSession = 0; // approval alone, as open_app always required
      }
      break;
    }
    case 'control_app': {
      // The same policy as open_app (security/openAppPolicy.ts). Close and
      // focus act on a window that is already there.
      if (action !== 'open' && action !== 'restart') break;
      const rule = openRule(typeof args['target'] === 'string' ? args['target'] : '');
      if (rule.rule === 'refuse') refused = rule.reason;
      else if (rule.rule === 'ask') {
        raise(rule.powerful ? 3 : 2, rule.reason);
        askOwner = 'app not on the list';
        if (action === 'open') needsSession = 0; // approval alone, as for open_app
      } else if (/^(?:https?:\/\/|www\.)/i.test(rule.open)) {
        // As control_browser open_url.
        const nav = navigationLevel(rule.open, getRequestText(), !!getAgentPath(), servedByJarvis);
        if (nav.level) raise(nav.level, nav.why ?? 'where it points');
      }
      break;
    }
    case 'control_browser': {
      // One rule with browser_tab (owner, Q2 of 2026-11-01): a YouTube or
      // blank tab at level 1. An empty target is the tab on screen, which can
      // be any tab: no longer level 1 (phase A4, TRA-01).
      if (action === 'close' && /^about:blank$|youtube/i.test(text(args, 'target'))) {
        set(1, 'closing a YouTube or blank tab');
      }
      if (action === 'open_url') {
        const nav = navigationLevel(text(args, 'target'), getRequestText(), !!getAgentPath(), servedByJarvis);
        if (nav.level) raise(nav.level, nav.why ?? 'where it points');
      }
      break;
    }
    case 'enable_full_control_session':
      needsSession = 0; // this call is how full control mode is turned on
      break;
    case 'goal_create': {
      // A goal JARVIS keeps working on, on a schedule or with the screen and
      // browser, acts in the background long after this request (SEC-13):
      // the owner says yes once, when it is created. Its agents' actions are
      // still checked one by one.
      const kind = goalKindFromArgs(args);
      const desktop = args['allow_desktop'] === true || args['allow_desktop'] === 'true';
      if (kind !== 'temporary' || desktop) {
        raise(2, kind !== 'temporary' ? `a ${kind} goal keeps running in the background` : 'a goal allowed to use the screen and browser');
        needsSession = 0;
        askOwner = kind !== 'temporary' ? `${kind} goal` : 'goal using the desktop';
      }
      target = `${kind}: ${text(args, 'objective')}${args['schedule'] ? ` (${text(args, 'schedule')})` : ''}`;
      break;
    }
    // Browser actions (security/browserPolicy.ts). Element actions name an
    // element JARVIS has looked at; its kind and label decide the level.
    case 'browser_navigate':
      if ((action ?? 'go') === 'go') {
        target = normalizeUrl(text(args, 'url')) || undefined;
        refused = urlProblem(text(args, 'url'));
        const nav = navigationLevel(text(args, 'url'), getRequestText(), !!getAgentPath(), servedByJarvis);
        if (nav.level) raise(nav.level, nav.why ?? 'where it points');
      }
      break;
    case 'browser_tab':
      if (action === 'new') {
        target = normalizeUrl(text(args, 'url')) || 'a new empty tab';
        refused = urlProblem(text(args, 'url'), true);
        const nav = navigationLevel(text(args, 'url'), getRequestText(), !!getAgentPath(), servedByJarvis);
        if (nav.level) raise(nav.level, nav.why ?? 'where it points');
      } else {
        target = text(args, 'tab') || 'the tab on screen';
        // The same rule as control_browser close (owner, Q2; N-PC6).
        if (action === 'close' && /^about:blank$|youtube/i.test(text(args, 'tab'))) {
          set(1, 'closing a YouTube or blank tab');
        }
      }
      break;
    case 'browser_scroll':
      if (args['ref'] !== undefined && args['ref'] !== '' && !lookupRef(args['ref'])) refused = NOT_OBSERVED;
      break;
    case 'browser_click':
    case 'browser_type':
    case 'browser_select':
    case 'browser_download':
    case 'browser_upload': {
      const element = lookupRef(args['ref']);
      if (!element) {
        refused = NOT_OBSERVED;
        break;
      }
      target = describeElement(element);
      if (tool === 'browser_click') {
        // What the element is first, then what its label says (which can only raise it).
        if (element.submits) raise(2, 'it submits a form');
        if (element.passwordForm) raise(2, 'it is in a sign-in form');
        const words = wordsLevel(element.label);
        if (words.level) raise(words.level, words.why ?? 'its label');
        if (element.kind === 'link' && element.download) refused = 'That link downloads a file: use browser_download.';
      } else if (tool === 'browser_type') {
        if (element.credential) refused = NO_CREDENTIALS;
        else if (!element.search) raise(2, 'a form field, not a search box');
      } else if (tool === 'browser_select') {
        if (element.inForm) raise(2, 'a choice in a form');
      } else if (tool === 'browser_download') {
        if (element.kind !== 'link') refused = 'JARVIS downloads from links only.';
      } else {
        target = `${text(args, 'path') || 'a file'} into the ${target}`;
        refused = element.type === 'file' ? uploadPathProblem(text(args, 'path')) : 'That is not a file field.';
      }
      break;
    }
    // Windows apps (P14): only an element JARVIS has looked at; never a
    // password, never in a terminal; what a button says — and what the dialog
    // around it asks — can raise the level.
    case 'ui_action': {
      const element = lookupUiRef(args['ref']);
      if (!element) {
        refused = NOT_OBSERVED_UI;
        break;
      }
      target = describeUiElement(element);
      if (TERMINAL_PROCESS.test(element.process)) {
        refused = 'JARVIS does not press or type in a terminal window; commands go through run_command.';
        break;
      }
      if (action === 'set_value' && element.password) {
        refused = NO_CREDENTIALS;
        break;
      }
      if (action === 'invoke') {
        const label = element.name.trim();
        const words = wordsLevel(label);
        if (words.level) raise(words.level, words.why ?? 'its label');
        if (INSTALLS.test(label)) raise(3, 'it installs, removes or restarts something');
        if (CONFIRMS.test(label) && DESTRUCTIVE_DIALOG.test(`${element.windowTitle} ${element.windowText}`)) {
          raise(3, 'it confirms deleting, installing or replacing something');
        }
      }
      break;
    }
    // Files, git and development (P10): containment, then the level of the change.
    case 'files': {
      if (action === 'restore' || action === 'empty_trash' || action === 'trash') break;
      const checked = checkFilePath(text(args, 'path'));
      if (!checked.ok) { refused = checked.reason; break; }
      target = checked.path;
      if (action === 'compare') {
        const other = checkFilePath(text(args, 'other'));
        if (!other.ok) refused = other.reason;
      } else if (action === 'create' || action === 'modify') {
        if (isExecutable(checked.path) && args['folder'] !== true) {
          refused = 'JARVIS does not create or change files that run when opened.';
        } else {
          const change = changeLevel(checked.path, os.tmpdir());
          if (change === 1 && args['folder'] !== true) set(1, 'a text file in the temp folder');
          if (change === 3) raise(3, 'a source, configuration or key file');
        }
      } else if (action === 'delete' || action === 'move' || action === 'rename') {
        if (isApprovedRoot(checked.real)) refused = 'JARVIS does not delete, move or rename a whole approved folder.';
        if (action === 'move' && text(args, 'to')) {
          const to = checkFilePath(text(args, 'to'));
          if (!to.ok) refused = to.reason;
        }
      }
      break;
    }
    case 'git': {
      const { repo, refused: why } = repoProblem(args['repo']);
      if (why) refused = why;
      else target = repo;
      break;
    }
    case 'git_push': {
      if (Object.keys(args).some((key) => /force/i.test(key))) {
        refused = 'JARVIS never force-pushes.';
        break;
      }
      const { repo, refused: why } = repoProblem(args['repo']);
      if (why || !repo) { refused = why; break; }
      const pushTo = pushTargetSync(repo);
      target = `${repo} → ${pushTo}`;
      if (/(^|\/)(main|master)$/.test(pushTo)) raise(4, 'it pushes to main or master');
      break;
    }
    case 'dev': {
      if (action === 'servers') break;
      if (action === 'stop_server' && typeof args['pid'] === 'number') {
        if (!isJarvisServer(args['pid'])) refused = 'JARVIS stops only servers it started.';
        break;
      }
      const { project, refused: why } = projectProblem(args['project']);
      if (why || !project) { refused = why; break; }
      target = project;
      if (action === 'run') refused = scriptProblem(project, args['script'], 'run');
      if (action === 'start_server') refused = scriptProblem(project, text(args, 'script') || 'dev', 'server');
      if (!refused && (action === 'run' || action === 'start_server')) {
        // A script's name says nothing about what it runs (SEC-07): the
        // approval and the log show the command itself.
        const script = text(args, 'script') || 'dev';
        const body = String(packageScripts(project)[script] ?? '').replace(/\s+/g, ' ').trim();
        target = `${project}: ${script} → ${body}`;
        // An agent runs code from another project only with the owner's yes
        // (level 2; an agent limited to 1 is refused).
        if (getAgentPath() && !isPathInside(getWorkspaceRoot(), project)) {
          raise(2, 'an agent running a script in a project other than JARVIS');
        } else if (!isPathInside(getWorkspaceRoot(), project) && !scriptRanThisSession(project, script)) {
          // The owner's request: another project's script is that project's
          // code (a cloned repository, say), and a plan steered by text from
          // it could pick it. Asked once per script and text, also without
          // full control mode.
          raise(2, 'a script from a project other than JARVIS, not run before this session');
          needsSession = 0;
          askOwner = 'script from another project';
        }
      }
      break;
    }
  }

  return {
    tool,
    ...(action ? { action } : {}),
    // Whole: the approval question says so itself when it cannot show all of it.
    ...(target ? { target } : {}),
    level,
    reasons,
    ...(refused ? { refused } : {}),
    needsSession: needsSession ?? (level >= 2 ? 2 : 0),
    ...(askOwner ? { askOwner } : {}),
  };
}

/**
 * `floor` is the tool's dispatch floor (`requiredLevel`). Under policy `ask`
 * the registry lets a call below its floor reach this point, so that an
 * approval can stand in for full control mode.
 */
export function decide(
  a: RiskAssessment,
  ctx: { sessionLevel: number; policy: Level2Policy; floor?: number; trusted?: boolean },
): RiskDecision {
  if (a.refused) {
    return { outcome: 'deny', code: 'RISK_REFUSED', message: `Refused by safety policy: ${a.refused}` };
  }
  const needs = Math.max(a.needsSession, ctx.floor ?? 0);
  if (ctx.policy === 'trust' && ctx.trusted && a.level < 4) return { outcome: 'trust', grantsLevel: Math.min(needs, 2) };
  if (ctx.sessionLevel < needs) {
    return ctx.policy !== 'session'
      ? { outcome: 'approve', grantsLevel: Math.min(needs, 2) }
      : {
          outcome: 'deny',
          code: 'PERMISSION_DENIED',
          message: `${callLabel(a.tool, a.action)} needs full control mode (risk level ${a.level}).`,
        };
  }
  return a.level >= 3 || a.askOwner ? { outcome: 'approve', grantsLevel: 0 } : { outcome: 'allow' };
}
