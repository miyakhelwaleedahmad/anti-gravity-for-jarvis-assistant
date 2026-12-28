/** The tools at work, where no test called them: files, git, the web, the hands (what they are told, not done), settings, the agents' shared notes: tests/record/recorder.ts. */

import { execFileSync } from 'child_process';
import * as fs from 'fs';
import * as path from 'path';
import { answer, here, plain, type Case, type Recording } from './recorder.js';

/** An answer as data, without the clock, the random numbers and the slashes of the system. */
function settled(value: unknown, work: string): unknown {
  let v = value;
  if (typeof v === 'string') { try { v = JSON.parse(v); } catch { /* plain text */ } }
  const ids = new Map<string, string>();
  const text = JSON.stringify(plain(v, work) ?? null)
    .replace(/\d{4}-\d\d-\d\dT(?:<time>|\d\d-\d\d-\d\d)[.-]\d{3}Z-[0-9a-f]{6}/g, (id) => { if (!ids.has(id)) ids.set(id, `<trash ${ids.size + 1}>`); return ids.get(id)!; })
    .replace(/\d{4}-\d\d-\d\dT[^"Z\s]{2,24}Z/g, '<when>')
    .replace(/\\\\/g, '/');
  return JSON.parse(text);
}

const NOTES = Array.from({ length: 12 }, (_, i) => `line ${i + 1}`).join('\n');
const FILES: Array<Record<string, unknown>> = [
  { action: 'create', path: 'box', folder: true }, { action: 'create', path: 'box', folder: true }, { action: 'create', path: 'box/notes.txt', content: NOTES }, { action: 'create', path: 'box/notes.txt', content: 'again' }, { action: 'create', path: 'box/deep/er/a.md', content: '# A' }, { action: 'create', path: 'box/run.bat', content: 'x' }, { action: 'create', path: 'C:\\Windows\\a.txt', content: 'x' }, { action: 'create' },
  { action: 'list', path: 'box' }, { action: 'list', path: 'box', depth: 3 }, { action: 'list', path: 'box/notes.txt' }, { action: 'list', path: 'nowhere' },
  { action: 'search', path: 'box', name: 'NOTES' }, { action: 'search', path: 'box', text: 'line 1' }, { action: 'search', path: 'box', text: 'line', max: 2 }, { action: 'search', path: 'box' },
  { action: 'modify', path: 'box/notes.txt', find: 'line 3', replace: 'line three' }, { action: 'modify', path: 'box/notes.txt', find: 'line', replace: 'row' }, { action: 'modify', path: 'box/notes.txt', find: 'line', replace: 'row', all: true }, { action: 'modify', path: 'box/notes.txt', find: 'not there', replace: 'x' }, { action: 'modify', path: 'box/notes.txt', content: 'all new\n' }, { action: 'modify', path: 'box/none.txt', content: 'x' }, { action: 'modify', path: 'box/notes.txt' },
  { action: 'compare', path: 'box/notes.txt', other: 'box/deep/er/a.md' }, { action: 'compare', path: 'box/notes.txt', other: 'box/notes.txt' }, { action: 'compare', path: 'box/notes.txt', other: 'none' },
  { action: 'rename', path: 'box/notes.txt', to: 'names.txt' }, { action: 'rename', path: 'box/names.txt', to: 'deep/names.txt' }, { action: 'move', path: 'box/names.txt', to: 'box/deep' }, { action: 'move', path: 'box/none.txt', to: 'box/deep' }, { action: 'move', path: 'box/deep/names.txt', to: 'C:\\Windows' },
  { action: 'trash' }, { action: 'delete', path: 'box/deep/names.txt' }, { action: 'delete', path: 'box/none.txt' }, { action: 'delete', path: '<work>' }, { action: 'restore', id: 'nonsense' }, { action: 'restore', id: 'the last deleted' }, { action: 'delete', path: 'box' }, { action: 'empty_trash' }, { action: 'trash' }, { action: 'fly' },
  { action: 'list', path: '.env' }, { action: 'compare', path: '.env', other: 'package.json' },
];

const HANDS: Array<[string, Record<string, unknown>]> = [
  ...['open', 'close', 'focus', 'restart', 'fly'].map((action) => ['control_app', { action, target: 'notepad' }] as [string, Record<string, unknown>]),
  ...['focus', 'close', 'close_current', 'minimize', 'maximize', 'move', 'resize', 'fly'].map((action) => ['control_window', { action, target: 'notepad', ...(action === 'move' ? { x: 5, y: 6 } : {}) }] as [string, Record<string, unknown>]),
  ...['list', 'focus', 'close', 'close_current', 'open_url', 'refresh', 'close_browser', 'fly'].map((action) => ['control_browser', { action, target: 'github' }] as [string, Record<string, unknown>]),
  ...['search', 'read', 'write', 'copy', 'move', 'rename', 'delete', 'create_folder', 'delete_folder', 'fly'].map((action) => ['control_file', { action, path: 'a.txt', content: 'x', destination: 'b.txt' }] as [string, Record<string, unknown>]),
  ['control_keyboard', { action: 'type', text: 'hello' }], ['control_keyboard', { action: 'press_key', key: 'enter' }], ['control_keyboard', { action: 'press_hotkey', keys: ['ctrl', 's'] }], ['control_keyboard', { action: 'press_hotkey', keys: 'ctrl+s' }], ['control_keyboard', { action: 'fly' }],
  ...['move', 'click', 'right_click', 'double_click', 'scroll', 'drag', 'fly'].map((action) => ['control_mouse', { action, x: 1, y: 2, amount: 3, fromX: 4, fromY: 5, toX: 6, toY: 7 }] as [string, Record<string, unknown>]), ['control_mouse', { action: 'click' }],
  ...['list', 'find', 'kill', 'restart', 'fly'].map((action) => ['control_process', { action, target: 'notepad' }] as [string, Record<string, unknown>]),
  ...['network_status', 'disk_status', 'settings', 'restart_jarvis', 'shell', 'powershell', 'start_service', 'stop_service', 'restart_service', 'FLY'].map((action) => ['control_system', { action, target: 'x' }] as [string, Record<string, unknown>]),
  ['get_pc_state', {}],
];

/** What the server of a page answers: a status and a body. */
type Page = [number, unknown];
const REPO = { full_name: 'a/b', html_url: 'https://github.com/a/b', description: 'A thing', stargazers_count: 5, forks_count: 1, language: 'Rust', license: { spdx_id: 'MIT' }, topics: ['x'], pushed_at: '2026-01-02T03:04:05Z', archived: false, open_issues_count: 2 };
const FORECAST = { current: { temperature_2m: 12.3, relative_humidity_2m: 80, wind_speed_10m: 4, weather_code: 45, apparent_temperature: 11 }, daily: { time: ['2026-12-28', '2026-12-29', '2026-12-30'], temperature_2m_max: [15, 16, 17], temperature_2m_min: [5, 6, 7], weather_code: [45, 0, 61] } };
const WEB: Array<{ tool: string; args: Record<string, unknown>; pages: Page[]; settings?: Record<string, string> }> = [
  { tool: 'web_search', args: { query: 'cats' }, pages: [] }, { tool: 'web_search', args: { query: ' ' }, pages: [] },
  { tool: 'web_search', args: { query: 'cats' }, settings: { SERPER_API_KEY: 'k' }, pages: [[200, { answerBox: { answer: 'Cats are animals' }, knowledgeGraph: { title: 'Cat', description: 'An animal' }, organic: [{ title: 'Cat', link: 'https://en.wikipedia.org/wiki/Cat', snippet: 'The cat' }] }]] },
  { tool: 'web_search', args: { query: 'cats' }, settings: { SERPER_API_KEY: 'k' }, pages: [[200, {}]] }, { tool: 'web_search', args: { query: 'cats' }, settings: { SERPER_API_KEY: 'k' }, pages: [[500, {}]] },
  { tool: 'news_search', args: { query: 'rust', period: 'day', limit: 2 }, settings: { SERPER_API_KEY: 'k' }, pages: [[200, { news: [{ title: 'Rust 2', link: 'https://x.y', source: 'X', date: '1 hour ago', snippet: 'New' }, { title: 'no link' }] }]] }, { tool: 'news_search', args: { query: 'rust' }, settings: { SERPER_API_KEY: 'k' }, pages: [[200, {}]] }, { tool: 'news_search', args: { query: 'rust' }, pages: [] }, { tool: 'news_search', args: {}, pages: [] },
  { tool: 'youtube_trending', args: { region: 'pk', category: 'music', limit: 1 }, settings: { YOUTUBE_API_KEY: 'k' }, pages: [[200, { items: [{ id: 'v1', snippet: { title: 'Song', channelTitle: 'Singer' }, statistics: { viewCount: '1234567' } }] }]] }, { tool: 'youtube_trending', args: { region: 'nowhere' }, pages: [] }, { tool: 'youtube_trending', args: { category: 'cooking' }, pages: [] }, { tool: 'youtube_trending', args: {}, pages: [] },
  { tool: 'youtube_trending', args: {}, settings: { SERPER_API_KEY: 'k' }, pages: [[200, { videos: [{ title: 'Pop', link: 'https://www.youtube.com/watch?v=1', channel: 'C', date: '2 days ago' }, { title: 'Other', link: 'https://vimeo.com/1' }] }]] },
  { tool: 'github_search', args: { query: 'cats', sort: 'stars', limit: 99 }, pages: [[200, { total_count: 1, items: [REPO, { full_name: 'c/d', license: { spdx_id: 'NOASSERTION', name: 'Own' } }] }]] }, { tool: 'github_search', args: { query: 'cats' }, pages: [[403, {}]] }, { tool: 'github_search', args: {}, pages: [] },
  { tool: 'github_repo', args: { repo: 'https://github.com/a/b.git' }, pages: [[200, REPO], [200, [{ name: 'src', type: 'dir' }, { name: 'a.rs', type: 'file' }]], [200, '# Readme']] }, { tool: 'github_repo', args: { repo: 'a/b', readme: false }, pages: [[200, REPO], [404, {}]] }, { tool: 'github_repo', args: { repo: 'a/b' }, pages: [[404, {}]] }, { tool: 'github_repo', args: { repo: 'nonsense' }, pages: [] },
  { tool: 'get_weather', args: { location: 'Lahore' }, pages: [[200, { results: [{ latitude: 31.5, longitude: 74.3, name: 'Lahore', country: 'Pakistan' }] }], [200, FORECAST]] }, { tool: 'get_weather', args: { location: 'Lahore', units: 'imperial' }, pages: [[200, { results: [{ latitude: 31.5, longitude: 74.3, name: 'Lahore', country: 'Pakistan' }] }], [200, { current: { ...FORECAST.current, weather_code: 1234 } }]] },
  { tool: 'get_weather', args: { location: 'Nowhereville' }, pages: [[200, {}]] }, { tool: 'get_weather', args: { location: 'Lahore' }, pages: [] }, { tool: 'get_weather', args: { location: 'Lahore' }, pages: [[200, { results: [{ latitude: 1, longitude: 2, name: 'L', country: 'P' }] }], [500, {}]] }, { tool: 'get_weather', args: {}, pages: [] },
];

const REST: Array<[string, Record<string, unknown>]> = [
  ['list_capabilities', { category: 'MEMORY' }], ['list_capabilities', { category: 'nonsense' }],
  ['explain_code', { file_path: 'src/app.ts', focus: 'types' }], ['explain_code', { file_path: 'src/long.py' }], ['explain_code', { file_path: '.env' }], ['explain_code', { file_path: '../x' }], ['explain_code', { file_path: 'none.ts' }], ['explain_code', { file_path: 'src' }], ['explain_code', {}],
  ['read_file', { filePath: 'src/app.ts' }], ['read_file', { filePath: '.env' }], ['read_file', { filePath: 'none.txt' }], ['read_file', { filePath: 'C:\\Windows\\win.ini' }], ['write_file', { filePath: 'src/new.md', content: '# New' }], ['write_file', { filePath: 'src/new.bat', content: 'x' }], ['write_file', { filePath: '../out.txt', content: 'x' }], ['read_file', { filePath: 'src/new.md' }],
  ['browser_settings', { action: 'status' }], ['browser_settings', { action: 'set', browser: 'netscape' }], ['browser_settings', { action: 'set', browser: 'obscura' }], ['browser_settings', { action: 'fly' }],
  ['model_settings', { action: 'status' }], ['model_settings', { action: 'list', specialist: 'coding' }], ['model_settings', { action: 'list', specialist: 'cook' }], ['model_settings', { action: 'set', specialist: 'coding', model: 'nonsense' }], ['model_settings', { action: 'reset', specialist: 'coding' }], ['model_settings', { action: 'fly' }],
  ['speak_first', { action: 'status' }], ['speak_first', { action: 'off' }], ['speak_first', { action: 'status' }], ['speak_first', { action: 'fly' }], ['speak_first', { action: 'useful', id: 'none' }], ['improvements', { action: 'list' }], ['improvements', { action: 'done', id: 'none' }], ['improvements', { action: 'fly' }],
  ['take_photo', {}], ['look_through_camera', {}], ['owner_face', {}], ['propose_code_repair', {}], ['search_documents', { query: '' }], ['ingest_documents', {}], ['ingest_documents', { path: 'nowhere' }], ['get_permission_status', {}],
  ['browser_click', { ref: 'e999' }], ['browser_type', { ref: 'e999', text: 'x' }], ['browser_select', { ref: 'e999', option: 'x' }], ['browser_download', { ref: 'e999' }], ['browser_upload', { ref: 'e999', path: 'a' }], ['git_overview', { path: '../../elsewhere' }],
];

export const doing = (work: string): Recording => ({
  name: 'doing',
  about: 'The tools at work: files, the web with a stand-in server, what the hands are told, settings',
  async cases() {
    const { toolRegistryV2 } = await import('../../core/toolRegistryV2.js') as any;
    const { pcControlKernel } = await import('../../control/pcControlKernel.js') as any;
    const { memoryManager } = await import('../../memory/memoryManager.js') as any;
    const { endTrace } = await import('../../core/traceContext.js');
    endTrace();
    await memoryManager.init();
    const cases: Case[] = [];
    const run = (tool: string, args: Record<string, unknown>) => answer(() => toolRegistryV2.get(tool).execute(here(args, work)));
    for (const [name, text] of [['.env', ''], ['src/app.ts', 'export const a = 1;\n'], ['src/long.py', `${'print("x")\n'.repeat(700)}`], ['package.json', '{}']] as const) { fs.mkdirSync(path.dirname(path.join(work, name)), { recursive: true }); fs.writeFileSync(path.join(work, name), text); }
    fs.rmSync(path.join(work, 'box'), { recursive: true, force: true }); fs.rmSync(path.join(work, 'data', 'trash'), { recursive: true, force: true });

    let deleted = '';
    for (const args of FILES) {
      const got = await run('files', args['id'] === 'the last deleted' ? { ...args, id: deleted } : args);
      const id = /"(?:id|trashId)":\s*"([^"]+)"/.exec(String(got))?.[1];
      if (args['action'] === 'delete' && id) deleted = id;
      cases.push({ in: { files: args }, out: settled(got, work) });
    }

    // The hands: every way to the PC is taken away, and what it would have been told is written down.
    let told: unknown[] = [];
    const real = new Map<string, unknown>();
    for (let o = pcControlKernel; o && o !== Object.prototype; o = Object.getPrototypeOf(o)) for (const k of Object.getOwnPropertyNames(o)) if (k !== 'constructor' && !real.has(k) && typeof pcControlKernel[k] === 'function') real.set(k, pcControlKernel[k]);
    for (const k of real.keys()) pcControlKernel[k] = async (...args: unknown[]) => { told.push([k, ...args.filter((a) => !(a instanceof AbortSignal) && a !== undefined)]); return { success: true, message: 'done' }; };
    for (const [tool, args] of HANDS) { told = []; const got = await run(tool, args); cases.push({ in: { tool, args }, out: { told, got: settled(got, work) } }); }
    for (const k of real.keys()) delete pcControlKernel[k];

    // The web: a stand-in answers; what was asked is written down.
    const network = globalThis.fetch;
    for (const { tool, args, pages, settings = {} } of WEB) {
      const left = [...pages];
      const asked: unknown[] = [];
      globalThis.fetch = (async (url: unknown, init: any = {}) => {
        asked.push({ url: String(url), method: init.method ?? 'GET', headers: Object.keys(init.headers ?? {}), ...(init.body ? { body: JSON.parse(init.body) } : {}) });
        const page = left.shift();
        if (!page) throw new Error('fetch failed');
        return new Response(typeof page[1] === 'string' ? page[1] : JSON.stringify(page[1]), { status: page[0], statusText: page[0] === 200 ? 'OK' : 'Problem', headers: page[0] === 403 ? { 'x-ratelimit-remaining': '0', 'x-ratelimit-reset': '1800000000' } : { 'x-ratelimit-remaining': '9' } });
      }) as typeof fetch;
      Object.assign(process.env, settings);
      const got = await run(tool, args);
      for (const k of Object.keys(settings)) delete process.env[k];
      cases.push({ in: { tool, args, pages, ...(Object.keys(settings).length ? { settings: Object.keys(settings) } : {}) }, out: { asked, got: settled(got, work) } });
    }
    globalThis.fetch = network;

    for (const [tool, args] of REST) cases.push({ in: { tool, args }, out: settled(await run(tool, args), work) });
    return cases;
  },
});

export const notesOfAgents = (work: string): Recording => ({
  name: 'research',
  about: 'What agents write down for each other: sources, findings, claims that disagree, who waits for a place',
  async cases() {
    const { SharedWorkspace } = await import('../../core/agents/workspace.js');
    const { PrioritySemaphore } = await import('../../core/agents/semaphore.js');
    const { jevConfig } = await import('../../config/jevConfig.js');
    const { describeSnapshot } = await import('../../perception/systemProbe.js');
    const cases: Case[] = [];
    const told: unknown[] = [];
    const w = new SharedWorkspace('r1', 'which laptop', (type, _who, data) => { told.push({ type, ...data }); });
    const names = new Map<string, string>();
    /** The random numbers by their order. */
    const tidy = (v: unknown) => JSON.parse(JSON.stringify(plain(v ?? null, work), (k, x) => (/At$|^at$/.test(k) ? undefined : x)).replace(/\b(src|fnd|clm|cfl|art)-[0-9a-f]{8}\b/g, (id, kind) => { if (!names.has(id)) names.set(id, `${kind} ${[...names.values()].filter((n) => n.startsWith(kind)).length + 1}`); return names.get(id)!; }));
    const step = (about: string, fn: () => unknown) => { told.length = 0; const got = fn(); cases.push({ in: about, out: tidy({ got, told: [...told] }) }); return got as any; };
    const A = { agentId: 'a', taskId: 't1' }; const B = { agentId: 'b', taskId: 't2' };
    const s1 = step('a source', () => w.addSource({ url: 'https://Example.com/a/?utm_source=x#top', title: 'Test A', kind: 'web', quality: 0.9 }, 'a')).source;
    step('the same address, written another way, better', () => w.addSource({ url: 'https://example.com/a', title: 'Test A again', kind: 'web', quality: 2, metadata: { x: 1 } }, 'b'));
    const s2 = step('a poor source', () => w.addSource({ title: 'A forum', kind: 'forum', quality: 0.2 }, 'b')).source;
    step('a finding', () => w.addFinding({ text: ' Laptop A has 16 GB of memory. ', sourceIds: [s1.id], confidence: 0.7, tags: ['memory'] }, A));
    step('the same finding by another agent', () => w.addFinding({ text: 'laptop a has 16 gb of memory', sourceIds: [s2.id], confidence: 0.4 }, B));
    step('the same finding by the same agent', () => w.addFinding({ text: 'Laptop A has 16 GB of memory', confidence: 0.1 }, A));
    step('a claim', () => w.addClaim({ subject: 'Laptop A', attribute: 'price', value: '900', sourceIds: [s1.id], confidence: 0.9 }, A));
    step('the same claim', () => w.addClaim({ subject: 'laptop a', attribute: 'Price', value: ' 900 ', confidence: 0.5 }, B));
    const c = step('another price', () => w.addClaim({ subject: 'Laptop A', attribute: 'price', value: '1200', sourceIds: [s2.id], confidence: 0.5 }, B)).conflict;
    step('settled by the better source', () => w.resolveBySourceQuality(c.id, A));
    step('settled again', () => w.resolveBySourceQuality(c.id, A));
    const d = step('two weights', () => { w.addClaim({ subject: 'Laptop B', attribute: 'weight', value: '1 kg', confidence: 0.5 }, A); return w.addClaim({ subject: 'Laptop B', attribute: 'weight', value: '2 kg', confidence: 0.5 }, B); }).conflict;
    step('nobody knows better, left open', () => w.resolveBySourceQuality(d.id, A, 0.2, { leaveOpenIfUnclear: true }));
    step('nobody knows better', () => w.resolveBySourceQuality(d.id, A));
    step('all of it', () => ({ sources: w.sources(), findings: w.findings(), byTag: w.findings({ tag: 'memory' }).length, claims: w.claims({ subject: 'LAPTOP A' }).length, open: w.conflicts('open').length, unresolved: w.conflicts('unresolved').length }));

    // Two places, five who want one.
    const order: string[] = [];
    const places = new PrioritySemaphore(2);
    const stop = new AbortController();
    const want = (name: string, priority: number, signal?: AbortSignal) => places.acquire(priority, signal).then((leave) => { order.push(`${name} in`); return leave; }, (e: Error) => { order.push(`${name} gave up: ${e.message}`); return () => {}; });
    const [a, b] = [await want('first', 5), await want('second', 5)];
    const waiting = [want('low', 1), want('high', 9), want('also high', 9), want('tired', 9, stop.signal)];
    stop.abort('enough');
    a(); a(); await new Promise((r) => setTimeout(r, 5)); b(); await new Promise((r) => setTimeout(r, 5));
    (await waiting[1]!)(); (await waiting[2]!)(); (await waiting[0]!)();
    cases.push({ in: 'two places: first and second come, then low (1), high (9), also high (9), tired (9, gives up)', out: { order, inUse: places.active, waiting: places.waiting } });

    for (const env of [{}, { JARVIS_JEV_ENABLED: 'TRUE', JARVIS_JEV_MODEL: ' m ', JARVIS_JEV_BASE_URL: 'https://x.y/', JARVIS_JEV_TIMEOUT_MS: '5', JARVIS_JEV_ZDR: 'false', JARVIS_JEV_MAX_CALLS_PER_HOUR: 'many' }]) cases.push({ in: { jevSettings: env }, out: jevConfig(env) });
    for (const disks of [[{ mount: 'C:\\', totalGB: 500, freeGB: 100.4, usedPercent: 80 }], [{ mount: '/', totalGB: 5, freeGB: 1, usedPercent: 80 }], []]) cases.push({ in: { pcInWords: disks }, out: describeSnapshot({ cpu: { model: 'x', cores: 4, usagePercent: 12.6 }, memory: { totalGB: 12, freeGB: 3.5, usedPercent: 70 }, disks } as never) });
    return cases;
  },
});

export const git = (work: string): Recording => ({
  name: 'git',
  about: 'Git in a small repository of its own: looked at, committed, switched, pushed; keys and strange names refused',
  notHere: () => { try { execFileSync('git', ['--version'], { stdio: 'ignore' }); return undefined; } catch { return 'there is no git'; } },
  async cases() {
    const { toolRegistryV2 } = await import('../../core/toolRegistryV2.js') as any;
    const repo = path.join(work, 'projects', 'gitplace');
    const far = path.join(work, 'far.git');
    fs.rmSync(repo, { recursive: true, force: true }); fs.rmSync(far, { recursive: true, force: true });
    fs.mkdirSync(repo, { recursive: true });
    const own = (...args: string[]) => execFileSync('git', args, { cwd: repo, stdio: 'ignore', env: { ...process.env, GIT_CONFIG_GLOBAL: path.join(work, 'none'), GIT_CONFIG_NOSYSTEM: '1' } });
    own('init', '-q', '-b', 'main'); own('config', 'user.name', 'Recorder'); own('config', 'user.email', 'recorder@example.com'); own('config', 'core.autocrlf', 'false'); own('config', 'commit.gpgsign', 'false');
    execFileSync('git', ['init', '-q', '--bare', '-b', 'main', far], { stdio: 'ignore' });
    const cases: Case[] = [];
    const put = (name: string, text: string) => fs.writeFileSync(path.join(repo, name), text);
    const run = async (args: Record<string, unknown>, tool = 'git') => {
      const got = await answer(() => toolRegistryV2.get(tool).execute({ ...args, repo }));
      cases.push({ in: tool === 'git' ? args : { tool }, out: JSON.parse(JSON.stringify(settled(got, work)).replace(/\b[0-9a-f]{7,40}\b/g, '<commit>').replace(/\b\d+ (?:seconds?|minutes?) ago/g, '<ago>')) });
    };
    await run({ action: 'status' }); await run({ action: 'log' }); await run({ action: 'commit', message: 'nothing' });
    put('a.txt', 'one\n'); put('b c.txt', 'two\n');
    await run({ action: 'status' }); await run({ action: 'commit' }); await run({ action: 'commit', message: 'x'.repeat(501) }); await run({ action: 'commit', message: 'first', paths: ['a.txt'] }); await run({ action: 'commit', message: 'second\n\nwith more' });
    put('a.txt', 'one\nmore\n'); own('add', 'a.txt'); put('a.txt', 'one\nmore\nstill\n');
    await run({ action: 'status' }); await run({ action: 'diff' }); await run({ action: 'diff', staged: true }); await run({ action: 'diff', path: 'b c.txt' }); await run({ action: 'diff', path: '../x' }); await run({ action: 'diff', path: '--output=x' });
    put('id_rsa', 'x'); await run({ action: 'commit', message: 'with a key file' }); fs.rmSync(path.join(repo, 'id_rsa'));
    put('c.txt', `password: ${'correct-horse-'.repeat(2)}\n`); await run({ action: 'commit', message: 'with a password' }); fs.rmSync(path.join(repo, 'c.txt'));
    await run({ action: 'switch', branch: 'work', create: true }); await run({ action: 'branches' }); await run({ action: 'switch', branch: 'nowhere' }); await run({ action: 'switch', branch: '-f' }); await run({ action: 'switch', branch: 'a..b' });
    await run({}, 'git_push'); own('remote', 'add', 'origin', far); await run({}, 'git_push'); await run({ action: 'status' }); await run({}, 'git_push'); await run({ action: 'log', count: 1 }); await run({ action: 'fly' });
    return cases;
  },
});
