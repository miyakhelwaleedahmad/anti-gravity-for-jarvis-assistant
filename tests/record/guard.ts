/** What is allowed, asked about or refused (security/): commands, addresses, paths, tool calls (tests/record/recorder.ts). */

import * as fs from 'fs';
import * as os from 'os';
import * as path from 'path';
import { answer, FOLDER, here, plain, type Case, type Recording } from './recorder.js';

const inputs = (): Record<'commands' | 'addresses' | 'apps' | 'paths', string[]> => JSON.parse(fs.readFileSync(path.join(FOLDER, 'inputs.json'), 'utf8'));
/** Without "no" and "nothing": what is not there answered so. */
const quiet = (o: Record<string, unknown>) => Object.fromEntries(Object.entries(o).filter(([, v]) => v !== null && v !== undefined && v !== false));

const REQUESTS = { site: 'open github.com and example.com for me', other: 'what is the weather' };
const agent = { rootTaskId: 'root1', taskId: 'task1', agentId: 'agent1', agentPath: 'Research Agent › Browser Worker', source: 'voice' as const };

/** Files and projects some answers depend on. */
function furnish(work: string): void {
  const put = (name: string, text: string) => {
    fs.mkdirSync(path.dirname(path.join(work, name)), { recursive: true });
    fs.writeFileSync(path.join(work, name), text);
  };
  put('notes.txt', 'a note');
  put('src/app.ts', 'export {};');
  put('.env', '');
  put('keys/id_rsa', '');
  put('projects/app/package.json', JSON.stringify({ scripts: { test: 'node --test', dev: 'vite', start: 'npm run boot', boot: 'tsx jarvis.ts', deploy: 'scp x y' } }));
  fs.mkdirSync(path.join(work, 'projects/app/.git'), { recursive: true });
  put('projects/bare/readme.md', '');
  put('package.json', JSON.stringify({ scripts: { test: 'node --test', dev: 'tsx jarvis.ts' } }));
}

export const commands = (work: string): Recording => ({
  name: 'commands',
  about: 'Commands: their class, whether they hide something, whether they run, ask or are refused',
  windowsOnly: true,
  async cases() {
    const { permissionManager } = await import('../../security/permissionManager.js');
    const { obfuscationReason, readableCommand } = await import('../../security/commandObfuscation.js');
    const { validateDeveloperCommand } = await import('../../security/developerCommands.js');
    const { commandSafety } = await import('../../core/commandSafety.js');
    const { commandValidator } = await import('../../security/commandValidator.js');
    const { approvalGate } = await import('../../security/approvalGate.js');
    const { onlyReads } = await import('../../security/ownerTrust.js');
    const { assessRisk } = await import('../../security/riskEngine.js');
    // Nobody is asked: the answer is no, and that a question came is what counts.
    const ask = approvalGate.requestApproval;
    approvalGate.requestApproval = async () => false;
    const cases: Case[] = [];
    for (const command of inputs().commands) {
      const out = await answer(async () => {
        const dev = validateDeveloperCommand(command);
        const shell = assessRisk({ tool: 'control_system', args: { action: 'powershell', target: command }, baseRisk: 3 });
        const readable = readableCommand(command);
        return quiet({
          class: permissionManager.assessRisk(command),
          hides: obfuscationReason(command),
          readable: readable === command ? null : readable,
          developer: dev.allowed ? 'allowed' : dev.reason,
          safety: commandSafety.validateCommand(command, 'run it'),
          unasked: commandSafety.validateCommand(command, 'hello').isSafe,
          validator: await commandValidator.validate(command, 'recording', 'run it'),
          onlyReads: onlyReads(command),
          powershell: { level: shell.level, reasons: shell.reasons.slice(1), ...(shell.refused ? { refused: shell.refused } : {}) },
        });
      });
      cases.push({ in: command, out: plain(out, work) });
    }
    approvalGate.requestApproval = ask;
    return cases;
  },
});

export const addresses = (work: string): Recording => ({
  name: 'addresses',
  about: 'Web addresses and names of apps: refused, asked about or opened; asked by the owner, unasked, by an agent',
  windowsOnly: true,
  async cases() {
    const policy = await import('../../security/browserPolicy.js');
    const { openRule, resolveTargetUrl, windowsOnlyTarget } = await import('../../security/openAppPolicy.js');
    const all = inputs();
    const cases: Case[] = [];
    for (const raw of [...all.addresses, ...all.apps]) {
      cases.push({ in: raw, out: plain(await answer(() => {
        const resolved = resolveTargetUrl(raw);
        const nav = (request: string | undefined, byAgent: boolean) => policy.navigationLevel(raw, request, byAgent, () => false);
        return quiet({
          url: policy.normalizeUrl(raw), problem: policy.urlProblem(raw), blankAllowed: policy.urlProblem(raw, true),
          private: policy.isPrivateAddress(raw), named: policy.hostNamedIn(raw, REQUESTS.site),
          unasked: nav(undefined, false), owner: nav(REQUESTS.site, false), other: nav(REQUESTS.other, false), agent: nav(REQUESTS.site, true),
          servedByJarvis: policy.navigationLevel(raw, REQUESTS.other, false, () => true),
          resolved, rule: openRule(raw), windowsOnly: windowsOnlyTarget(resolved.resolvedTarget),
        });
      }), work) });
    }
    return cases;
  },
});

export const labels = (): Recording => ({
  name: 'labels',
  about: 'What the words on a button or link make of a click',
  async cases() {
    const { wordsLevel } = await import('../../security/browserPolicy.js');
    const said: string[] = JSON.parse(fs.readFileSync(path.join(FOLDER, 'phrases.json'), 'utf8'));
    return [...LABELS, ...said].map((label) => ({ in: label, out: wordsLevel(label) })).filter((c, i) => i < LABELS.length || c.out.level > 0);
  },
});
const LABELS = ['Send', 'Send message', 'Post', 'Publish', 'Buy now', 'Pay', 'Place order', 'Checkout', 'Delete', 'Delete account', 'Remove', 'Unsubscribe', 'Log out', 'Sign out', 'Sign in', 'Log in', 'Register', 'Subscribe', 'Save', 'Cancel', 'OK', 'Next', 'Search', 'Install', 'Uninstall', 'Download', 'Transfer', 'Confirm', 'Accept all', 'Agree', 'Follow', 'Like', 'Share', 'Reply', 'Submit', 'Apply', 'Close account', 'Donate', 'Add to cart', 'Home', 'About', '', 'BUY', 'sender', 'payment history', 'Post office', 'Deleted items'];

export const paths = (work: string): Recording => ({
  name: 'paths',
  about: 'Paths as Windows reads them: inside the approved folders or not, protected, secret, a program',
  windowsOnly: true,
  async cases() {
    furnish(work);
    const fsPolicy = await import('../../security/fsPolicy.js');
    const { uploadPathProblem } = await import('../../security/browserPolicy.js');
    const { isEnvFile, resolveWorkspacePath } = await import('../../security/workspacePathPolicy.js');
    const { isForeignWindowsAbsolute, isPathInside, isProtectedSystemPath } = await import('../../core/workspaceRoot.js');
    const cases: Case[] = [];
    for (const raw of inputs().paths) {
      const p = here(raw, work);
      cases.push({ in: raw, out: plain(await answer(() => {
        const checked = fsPolicy.checkFilePath(p);
        return quiet({
          files: checked.ok ? checked.path : checked.reason,
          root: checked.ok && fsPolicy.isApprovedRoot(checked.real),
          change: checked.ok ? fsPolicy.changeLevel(checked.path, os.tmpdir()) : null,
          runs: fsPolicy.isExecutable(p), secret: fsPolicy.isSecretFile(p), env: isEnvFile(p),
          protected: isProtectedSystemPath(p), foreign: isForeignWindowsAbsolute(p), inWork: isPathInside(work, path.resolve(work, p)),
          read: resolveWorkspacePath(p, 'read', 'recording'), write: resolveWorkspacePath(p, 'write', 'recording'),
          upload: uploadPathProblem(p),
        });
      }), work) });
    }
    return cases;
  },
});

interface Call { tool: string; args: Record<string, unknown>; say?: string; element?: Record<string, unknown>; ui?: { window: { title: string; process: string }; name: string; type?: string; password?: boolean; text?: string } }

/** Something for every argument a tool can have, so that each tool and action is judged once. */
const ANY: Record<string, unknown> = {
  query: 'cats', filePath: 'notes.txt', content: 'hello', command: 'git status', url: 'https://example.com', tab: 'example', target: 'notepad', path: '<work>\\notes.txt',
  other: '<work>\\src\\app.ts', to: '<work>\\new.txt', destination: '<work>\\new.txt', text: 'hello', repo: '<work>\\projects\\app', project: '<work>\\projects\\app', script: 'test',
  objective: 'check my tests', kind: 'temporary', key: 'enter', keys: ['ctrl', 'c'], x: 10, y: 10, message: 'work', branch: 'main', goal: 'g1', task: 'look something up',
  topic: 'cats', location: 'Lahore', ref: 'e999999', file_path: 'src/app.ts', appName: 'notepad', tabNameOrUrl: 'youtube', site: 'github', name: 'new name',
};

const button = (over: Record<string, unknown>) => ({ kind: 'button', css: '#x', fp: 'x', label: 'Go', tag: 'button', ...over });
const field = (over: Record<string, unknown>) => ({ kind: 'field', css: '#x', fp: 'x', label: 'Name', tag: 'input', type: 'text', ...over });
const dialog = (name: string, title: string, text = '', process = 'explorer') => ({ window: { title, process }, name, text });

const CALLS: Call[] = [
  ...['git status', 'npm run test', 'rm -rf /', 'git push origin main', 'git branch -a', 'git branch -D main', 'git diff --output=notes.txt', 'git status && del /s *', ''].map((command) => ({ tool: 'run_command', args: { command }, say: `run ${command}` })),
  ...['cmd', 'notepad', 'powershell', 'https://github.com', 'http://192.168.1.10', 'C:\\Windows\\System32\\cmd.exe', 'regedit', 'an app nobody knows', '', 'notepad&calc'].flatMap((target) => [
    { tool: 'open_app', args: { target }, say: `open ${target}` }, { tool: 'open_app', args: { target, dryRun: true } },
    { tool: 'control_app', args: { action: 'open', target }, say: `open ${target}` }, { tool: 'control_app', args: { action: 'restart', target }, say: `restart ${target}` },
    { tool: 'control_app', args: { action: 'close', target }, say: `close ${target}` },
  ]),
  ...['WinDefend', 'mpssvc', 'Spooler', ' windefend '].flatMap((target) => ['start_service', 'stop_service', 'restart_service'].map((action) => ({ tool: 'control_system', args: { action, target }, say: `${action} ${target}` }))),
  ...['Get-Date', 'Get-Process', 'Get-Process | Sort-Object CPU', 'format c:', 'shutdown /s /t 0', 'rd /s /q C:\\', 'Remove-Item -Recurse .\\build', 'Get-Content notes.txt'].flatMap((target) => ['shell', 'powershell'].map((action) => ({ tool: 'control_system', args: { action, target }, say: 'which programs use the most memory' }))),
  ...['<tmp>\\note.txt', '<tmp>\\note.ts', '<work>\\new.txt', '<work>\\notes.txt', '<work>\\app.json', '<home>\\Documents\\a.txt', '<home>\\Downloads', '<work>', 'C:\\Windows\\a.txt', '<tmp>-x\\a.txt', '.env', ''].flatMap((p) => [
    ...['write', 'copy', 'move', 'rename', 'delete', 'delete_folder', 'create_folder'].map((action) => ({ tool: 'control_file', args: { action, path: p, content: 'x', destination: '<work>\\elsewhere.txt' }, say: `${action} the file` })),
    { tool: 'control_file', args: { action: 'copy', path: p, destination: '<work>\\notes.txt' }, say: 'copy the file' },
    ...['create', 'modify', 'rename', 'move', 'delete'].map((action) => ({ tool: 'files', args: { action, path: p, to: '<work>\\elsewhere.txt', content: 'x' }, say: `${action} the file` })),
    { tool: 'write_file', args: { filePath: p, content: 'x' }, say: 'write the file' },
  ]),
  { tool: 'files', args: { action: 'create', path: '<work>\\run.bat' }, say: 'create a file' }, { tool: 'files', args: { action: 'create', path: '<work>\\run.bat', folder: true }, say: 'create a folder' },
  { tool: 'files', args: { action: 'move', path: '<work>\\notes.txt', to: 'C:\\Windows\\x.txt' }, say: 'move the file' }, { tool: 'files', args: { action: 'compare', path: '<work>\\notes.txt', other: 'C:\\Windows\\x.txt' } },
  ...['youtube', 'about:blank', 'github', ''].flatMap((target) => [{ tool: 'control_browser', args: { action: 'close', target }, say: `close ${target}` }, { tool: 'browser_tab', args: { action: 'close', tab: target }, say: `close ${target}` }]),
  ...['https://github.com', 'http://localhost:3000', 'http://192.168.1.10/admin', 'file:///C:/x', 'javascript:alert(1)', 'https://example.com/a?b=' + 'x'.repeat(300), 'about:blank', ''].flatMap((url) => [
    { tool: 'control_browser', args: { action: 'open_url', target: url }, say: 'open github.com' }, { tool: 'browser_navigate', args: { action: 'go', url }, say: 'open github.com' },
    { tool: 'browser_navigate', args: { url }, say: 'go to localhost:3000 and 192.168.1.10' }, { tool: 'browser_tab', args: { action: 'new', url }, say: 'open a new tab' },
  ]),
  ...['temporary', 'recurring', 'watch', 'long_term', 'nonsense', undefined].flatMap((kind) => [false, true].map((allow_desktop) => ({ tool: 'goal_create', args: { objective: 'check my tests', ...(kind ? { kind } : {}), allow_desktop }, say: 'every day check my tests' }))),
  { tool: 'goal_create', args: { objective: 'check my tests', schedule: 'daily at 8' } },
  { tool: 'enable_full_control_session', args: { durationMinutes: 15 }, say: 'enable full control' },
  ...['notepad', 'chrome.exe', 'svchost', 'x'].flatMap((target) => ['kill', 'restart'].map((action) => ({ tool: 'control_process', args: { action, target }, say: `${action} ${target}` }))),
  { tool: 'control_process', args: { action: 'kill', target: 'notepad' }, say: 'my PC is slow' },
  ...[['ctrl', 'c'], ['alt', 'f4'], ['ctrl', 'w'], ['win', 'r'], ['ctrl', 'shift', 'esc'], ['delete'], []].map((keys) => ({ tool: 'control_keyboard', args: { action: 'press_hotkey', keys }, say: 'press the shortcut' })),
  { tool: 'control_keyboard', args: { action: 'type', text: 'hello' }, say: 'type hello' }, { tool: 'control_keyboard', args: { action: 'type', text: 'hello' }, say: 'what is on the page' },
  ...['settings'].map((action) => ({ tool: 'control_system', args: { action, target: 'display' }, say: 'open display settings' })),
  ...[{ repo: '<work>\\projects\\app' }, { repo: '<work>\\projects\\app', force: true }, { repo: 'C:\\Windows' }, { repo: '<work>\\projects\\bare' }, {}].flatMap((args) => [{ tool: 'git_push', args, say: 'push it' }, { tool: 'git', args: { ...args, action: 'commit', message: 'x' }, say: 'commit it' }]),
  ...['<work>\\projects\\app', '<work>', '<work>\\projects\\bare', 'C:\\Windows', 'a;b'].flatMap((project) => ['test', 'dev', 'start', 'deploy', 'none', ''].flatMap((script) => ['run', 'start_server'].map((action) => ({ tool: 'dev', args: { action, project, script }, say: `${action} ${script}` })))),
  { tool: 'dev', args: { action: 'stop_server', pid: 4 }, say: 'stop the server' }, { tool: 'dev', args: { action: 'servers' } },
  ...[button({}), button({ submits: true }), button({ passwordForm: true }), button({ label: 'Buy now' }), button({ label: 'Delete account', submits: true }), { ...button({ kind: 'link', label: 'Report', tag: 'a' }), download: true }, button({ kind: 'link', label: 'News', tag: 'a' })].map((element) => ({ tool: 'browser_click', args: {}, element, say: 'click it' })),
  ...[field({}), field({ search: true }), field({ credential: true, type: 'password' })].map((element) => ({ tool: 'browser_type', args: { text: 'hello' }, element, say: 'type hello' })),
  ...[field({ type: 'select-one' }), field({ type: 'select-one', inForm: true })].map((element) => ({ tool: 'browser_select', args: { option: 'a' }, element, say: 'choose a' })),
  ...[button({ kind: 'link', tag: 'a', download: true }), button({})].map((element) => ({ tool: 'browser_download', args: {}, element, say: 'download it' })),
  ...['<work>\\notes.txt', '<work>\\.env', '<work>\\keys\\id_rsa', '<work>\\none.txt', '<work>', 'C:\\Windows\\win.ini', ''].map((p) => ({ tool: 'browser_upload', args: { path: p }, element: field({ type: 'file' }), say: 'upload it' })),
  { tool: 'browser_upload', args: { path: '<work>\\notes.txt' }, element: field({}) }, { tool: 'browser_scroll', args: { direction: 'down' }, element: button({}) }, { tool: 'browser_scroll', args: { direction: 'down' } },
  ...[dialog('OK', 'Untitled'), dialog('Yes', 'Delete File', 'Are you sure you want to permanently delete this file?'), dialog('Yes', 'Save'), dialog('Install', 'Setup'), dialog('Send', 'Mail'), dialog('Cancel', 'Delete File'), dialog('OK', 'x', '', 'cmd'), dialog('OK', 'x', '', 'WindowsTerminal')]
    .flatMap((ui) => ['invoke', 'focus', 'set_value'].map((action) => ({ tool: 'ui_action', args: { action, text: 'x' }, ui, say: 'click ok' }))),
  { tool: 'ui_action', args: { action: 'set_value', text: 'x' }, ui: { ...dialog('Password', 'Sign in'), password: true, type: 'Edit' }, say: 'type x' },
  { tool: 'ui_action', args: { action: 'invoke', ref: 'u999999' }, say: 'click ok' },
];

export const risk = (work: string): Recording => ({
  name: 'risk',
  about: 'Every tool and action, and the calls whose arguments change the level: run, ask or refuse, for each policy, session level and asker',
  windowsOnly: true,
  async cases() {
    furnish(work);
    const { assessRisk, decide } = await import('../../security/riskEngine.js');
    const { runsWithoutAsking } = await import('../../security/ownerTrust.js');
    const { toolRegistryV2 } = await import('../../core/toolRegistryV2.js');
    const { beginTrace, endTrace, asRepair } = await import('../../core/traceContext.js');
    const { runAsAgent } = await import('../../core/agents/agentScope.js');
    const { rememberElements } = await import('../../perception/browserRefs.js');
    const { rememberUi } = await import('../../control/uiRefs.js');

    const every: Call[] = toolRegistryV2.getAll().flatMap((tool) => {
      const actions = [...new Set([...Object.keys(tool.meta?.actions ?? {}), ...(tool.inputSchema['action']?.enum ?? [])])];
      const args = Object.fromEntries(Object.keys(tool.inputSchema).filter((k) => k in ANY).map((k) => [k, ANY[k]]));
      return (actions.length ? actions : [undefined]).map((action) => ({ tool: tool.name, args: { ...(action ? { action } : {}), ...args }, say: `please ${action ?? 'do it'} notepad` }));
    });

    const cases: Case[] = [];
    for (const call of [...every, ...CALLS]) {
      const judge = () => {
        const args = here(call.args, work);
        // What JARVIS looked at just before; its number is made anew each time.
        if (call.element) args['ref'] = rememberElements('t', 'https://shop.example.com/a', [call.element as never])[0]!.ref;
        if (call.ui) {
          const element = (name: string, type: string) => ({ id: name, name, type, automationId: '', className: '', enabled: true, focused: false, password: call.ui!.password === true && type !== 'Text', offscreen: false, patterns: [], value: '', depth: 1 });
          args['ref'] = rememberUi({ hwnd: '1', ...call.ui.window }, [element(call.ui.name, call.ui.type ?? 'Button'), element(call.ui.text ?? '', 'Text')])[0]!.ref;
        }
        return args;
      };
      const base = toolRegistryV2.riskOf(call.tool, call.args);
      const floor = toolRegistryV2.get(call.tool)?.requiredLevel ?? 0;
      const one = (direct: boolean, request?: string) => {
        const args = judge();
        const a = assessRisk({ tool: call.tool, args, baseRisk: base });
        const trusted = runsWithoutAsking({ tool: call.tool, args, ...(request ? { request } : {}), direct }, a);
        // As the registry asks: below a tool's floor, policy "session" refuses before the risk is judged.
        const decided = (policy: 'session' | 'ask' | 'trust') => [0, 1, 2].map((sessionLevel) => {
          const below = sessionLevel < floor;
          if (below && (policy === 'session' || floor > 2)) return 'below the floor';
          const d = decide(a, { sessionLevel, policy, floor: below ? floor : 0, trusted: policy === 'trust' && trusted });
          return d.outcome === 'deny' ? d.code : d.outcome === 'allow' ? 'run' : `${d.outcome === 'trust' ? 'run by rule' : 'ask'}${d.grantsLevel ? `, stands for level ${d.grantsLevel}` : ''}`;
        }).join(' | ');
        return { level: a.level, target: a.target, why: a.reasons, refused: a.refused, needs: a.needsSession, askOwner: a.askOwner, session: decided('session'), ask: decided('ask'), trust: decided('trust') };
      };
      const say = call.say ?? 'do it';
      const out: Record<string, unknown> = {};
      const keep = (name: string, value: unknown) => { const v = plain(value, work); if (JSON.stringify(v) !== JSON.stringify(out['alone'])) out[name] = v; };
      endTrace();
      keep('alone', await answer(() => one(false)));
      beginTrace('voice', say);
      keep('owner', await answer(() => one(true, say)));
      keep('repair', await answer(() => asRepair('the step failed', async () => one(false, say))));
      endTrace();
      keep('agent', await answer(() => runAsAgent({ ...agent, request: say }, async () => one(false, say))));
      cases.push({ in: { ...call, base, floor }, out });
    }
    return cases;
  },
});
