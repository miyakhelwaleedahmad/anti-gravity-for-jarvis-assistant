/**
 * security/openAppPolicy.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * What JARVIS may open: the website and app allow-lists, the apps that need
 * approval, and the paths, file types and shell characters that are refused.
 * `open_app` (resolveTargetUrl) opens the lists and Command Prompt only;
 * `control_app` (openRule) also opens other installed apps by name, but asks
 * first. The automation skill and the app controller open what this allows;
 * the risk engine rates calls by it. Moved here unchanged from skills/automation/skill.ts (ARCH-04): a skill
 * folder is trusted by its description's hash, not its code, and security
 * policy should not live in the module it governs.
 */

export interface ResolvedOpenTarget {
  allowed: boolean;
  requestedTarget: string;
  resolvedTarget: string;
  reason?: string;
  requiresApproval?: boolean;
}

const WEBSITE_ALLOWLIST: Record<string, string> = {
  'youtube': 'https://www.youtube.com',
  'https://www.youtube.com': 'https://www.youtube.com',
  'google': 'https://www.google.com',
  'https://www.google.com': 'https://www.google.com',
  'gmail': 'https://mail.google.com',
  'https://mail.google.com': 'https://mail.google.com',
  'github': 'https://github.com',
  'https://github.com': 'https://github.com',
  'whatsapp': 'https://web.whatsapp.com',
  'whats app': 'https://web.whatsapp.com',
  'https://web.whatsapp.com': 'https://web.whatsapp.com',
};

const APP_ALLOWLIST: Record<string, string> = {
  'chrome': 'chrome.exe',
  'notepad': 'notepad.exe',
  'calculator': 'calc.exe',
  'calc': 'calc.exe',
  'vscode': 'code',
  'vs code': 'code',
  'code': 'code',
  'visual studio code': 'code',
  'settings': 'ms-settings:',
  'downloads': 'shell:Downloads',
  // The voice router and this tool's description have always offered these;
  // without entries here every "open spotify / firefox / edge" was refused.
  'spotify': 'spotify:',
  'firefox': 'firefox.exe',
  'mozilla firefox': 'firefox.exe',
  'google chrome': 'chrome.exe',
  'edge': 'msedge.exe',
  'microsoft edge': 'msedge.exe',
};

const APPROVAL_REQUIRED_APPS: Record<string, string> = {
  'cmd': 'cmd.exe',
  'command prompt': 'cmd.exe',
};

const BLOCKED_FILE_EXTENSION_RE = /\.(bat|cmd|ps1|vbs|js|exe)$/i;

/** A target only Windows can open: a program file, a Settings page or a shell folder (phase A5d, owner Q2). */
export function windowsOnlyTarget(resolvedTarget: string): boolean {
  return /\.exe$/i.test(resolvedTarget) || /^(ms-settings|shell):/i.test(resolvedTarget);
}
const SHELL_METACHAR_RE = /[&|^%><;]/;
const WINDOWS_ABSOLUTE_PATH_RE = /^[a-zA-Z]:[\\/]/;
const POSIX_ABSOLUTE_PATH_RE = /^\//;
const UNC_PATH_RE = /^\\\\/;

export function resolveTargetUrl(target: string): ResolvedOpenTarget {
  const requestedTarget = target.trim();
  const targetLower = target.toLowerCase().trim();

  if (!requestedTarget) {
    return { allowed: false, requestedTarget, resolvedTarget: '', reason: 'Target is empty.' };
  }

  if (
    SHELL_METACHAR_RE.test(requestedTarget) ||
    UNC_PATH_RE.test(requestedTarget) ||
    WINDOWS_ABSOLUTE_PATH_RE.test(requestedTarget) ||
    POSIX_ABSOLUTE_PATH_RE.test(requestedTarget)
  ) {
    return {
      allowed: false,
      requestedTarget,
      resolvedTarget: requestedTarget,
      reason: 'Target contains a path or shell metacharacter blocked by open_app policy.',
    };
  }

  if (BLOCKED_FILE_EXTENSION_RE.test(requestedTarget) && !APP_ALLOWLIST[targetLower] && !APPROVAL_REQUIRED_APPS[targetLower]) {
    return {
      allowed: false,
      requestedTarget,
      resolvedTarget: requestedTarget,
      reason: 'Executable/script targets are blocked unless explicitly allowlisted.',
    };
  }

  if (WEBSITE_ALLOWLIST[targetLower]) {
    return { allowed: true, requestedTarget, resolvedTarget: WEBSITE_ALLOWLIST[targetLower] };
  }

  if (APP_ALLOWLIST[targetLower]) {
    return { allowed: true, requestedTarget, resolvedTarget: APP_ALLOWLIST[targetLower] };
  }

  if (APPROVAL_REQUIRED_APPS[targetLower]) {
    return {
      allowed: false,
      requestedTarget,
      resolvedTarget: APPROVAL_REQUIRED_APPS[targetLower],
      reason: 'Opening Command Prompt requires explicit approval.',
      requiresApproval: true,
    };
  }

  if (/^https?:\/\//i.test(requestedTarget) || /^www\./i.test(requestedTarget)) {
    return {
      allowed: false,
      requestedTarget,
      resolvedTarget: requestedTarget,
      reason: 'Raw URLs are blocked unless they exactly match the open_app allowlist.',
    };
  }

  return {
    allowed: false,
    requestedTarget,
    resolvedTarget: requestedTarget,
    reason: 'Target is not in the open_app allowlist.',
  };
}

/** Programs that run commands or change the system: the owner answers at the console, as for cmd. */
const POWERFUL_APPS = new Set([
  'cmd', 'command prompt', 'powershell', 'windows powershell', 'powershell ise', 'powershell_ise', 'pwsh', 'terminal', 'windows terminal', 'windowsterminal', 'wt',
  'wsl', 'bash', 'sh', 'ubuntu', 'git bash', 'conhost', 'regedit', 'regedt32', 'registry editor', 'reg', 'mmc', 'msconfig', 'taskschd', 'task scheduler',
  'mshta', 'wscript', 'cscript', 'rundll32', 'regsvr32', 'msiexec', 'installutil', 'schtasks', 'bitsadmin', 'certutil', 'diskpart', 'bcdedit', 'python', 'pythonw', 'node',
]);
/** Files that run something, or change settings, when Windows opens them. `.exe` is judged by its name. */
const RUNS_WHEN_OPENED = /\.(?:bat|cmd|com|ps1|psm1|vbs|vbe|js|jse|wsf|wsh|hta|msi|msp|scr|pif|lnk|url|reg|inf|cpl|jar|py|pyw|appref-ms|application|gadget|scf|settingcontent-ms)$/i;
/** An app's name as people say it: letters, digits and a few signs, no path and no address. */
const PLAIN_NAME = /^[\p{L}\p{N}](?:[\p{L}\p{N} ._+()'-]*[\p{L}\p{N}+)])?$/u;

export type OpenRule =
  /** Opens without a question; `open` is what Windows is given. */
  | { rule: 'open'; open: string }
  /** The owner is asked. `powerful`: at the console, never by voice. */
  | { rule: 'ask'; powerful: boolean; reason: string }
  | { rule: 'refuse'; reason: string };

/** The one rule for opening or restarting an app by control_app. */
export function openRule(target: string): OpenRule {
  const wanted = target.trim();
  if (!wanted) return { rule: 'refuse', reason: 'no app was named.' };
  // Before anything else: `start` would read these as commands or variables.
  if (/[&|^<>%"\u0000-\u001f]/.test(target)) return { rule: 'refuse', reason: `"${wanted}" contains characters Command Prompt would run as a command.` };
  const lower = wanted.toLowerCase();

  // A web page, and Chrome by any path, go to JARVIS's own Chrome; the path itself is never run.
  if (/^https?:\/\//.test(lower) || /^www\.[^\s]+$/.test(lower)) return { rule: 'open', open: wanted };
  if (/(?:^|[\\/])chrome\.exe$/.test(lower)) return { rule: 'open', open: 'chrome.exe' };

  const name = lower.replace(/\.exe$/, '');
  const listed = APP_ALLOWLIST[name] ?? WEBSITE_ALLOWLIST[name]
    ?? Object.values(APP_ALLOWLIST).find((program) => program === `${name}.exe`);
  if (listed) return { rule: 'open', open: listed };

  // A longer name would not be shown whole in the question.
  if (!PLAIN_NAME.test(name) || wanted.length > 80) return { rule: 'refuse', reason: 'JARVIS opens apps by their name, not by a path or an address of a program.' };
  if (RUNS_WHEN_OPENED.test(lower)) return { rule: 'refuse', reason: 'the file runs something when it is opened.' };
  if (POWERFUL_APPS.has(name) || /\.msc$/.test(name)) return { rule: 'ask', powerful: true, reason: 'the app can run commands or change the system' };
  return { rule: 'ask', powerful: false, reason: 'the app is not on the list JARVIS opens without asking' };
}
