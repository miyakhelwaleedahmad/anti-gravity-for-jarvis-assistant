/**
 * tests/selfJudgementTest.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * What JARVIS says of a plan before it runs it (core/selfJudgement.ts):
 *
 *   1. a tool that fails now or never worked is named, with its count and, when
 *      that is clear, the reason in plain words
 *   2. a good, untried or unneeded tool is not mentioned; the same is not said
 *      again within ten minutes
 *   3. the planner is told what to avoid
 *   4. it only speaks: it stops, allows and changes nothing
 */

import * as fs from 'fs';
import * as os from 'os';
import * as path from 'path';

const root = fs.mkdtempSync(path.join(os.tmpdir(), 'jarvis-judge-'));
for (const dir of ['memory', 'data']) fs.mkdirSync(path.join(root, dir), { recursive: true });
process.env['JARVIS_WORKSPACE_ROOT'] = root;
process.env['JARVIS_DATA_ROOT'] = root;
process.env['JARVIS_MIN_TOOL_GAP_MS'] = '0';

const { doubtAbout, failingForPlanner, failingNow, forgetWhatWasSaid, plainReason } = await import('../core/selfJudgement.js');
const { knowSelfPicture } = await import('../core/selfPicture.js');
const { toolRegistryV2 } = await import('../core/toolRegistryV2.js');
const { WorldState } = await import('../core/worldState.js');
type Standing = import('../system/mindFeed.js').Standing;

let passed = 0;
let failed = 0;
function ok(label: string, condition: boolean, detail = ''): void {
  if (condition) { console.log(`  PASS: ${label}`); passed++; }
  else { console.error(`  FAIL: ${label}${detail ? ` (${detail})` : ''}`); failed++; }
}
const plan = (...tools: string[]) => ({ nodes: new Map(tools.map((tool, i) => [`n${i}`, { id: `n${i}`, tool, args: {}, status: 'pending' }])) }) as any;
const say = (...tools: string[]) => { forgetWhatWasSaid(); return doubtAbout(plan(...tools)) ?? ''; };
let broken = '';
for (const name of ['web_search', 'get_weather', 'open_app', 'read_file']) {
  toolRegistryV2.register({
    name, description: 'test', riskLevel: 'low', inputSchema: {}, fallbacks: [], retryPolicy: { maxRetries: 0, baseDelayMs: 1 },
    meta: { category: 'INFORMATION', risk: 0, reversible: 'yes', external: 'none', effect: 'test', output: { format: 'text', description: 'test' } },
    execute: async () => { if (broken) throw new Error(broken); return 'Done.'; },
  } as any);
}
type T = [name: string, standing: Standing, ok: number, failed: number, inRow: number | null];
const know = (...tools: T[]) => knowSelfPicture(() => ({ at: Date.now(), parts: [], tools: tools.map(([name, standing, okN, failedN, failuresInRow]) => ({ name, standing, ok: okN, failed: failedN, failuresInRow, proof: 'little' })) }));

console.log('\n--- 1. What is said ---');
know(['web_search', 'fails', 9, 3, 3], ['get_weather', 'fails', 0, 1, 1], ['open_app', 'works', 40, 0, 0], ['read_file', 'never_tried', 0, 0, 0]);
ok('it fails now: how often', say('web_search') === 'Before I start, sir: web search failed the last 3 times. I\'ll try anyway.', say('web_search'));
ok('it has never worked', /get weather has never worked yet/.test(say('get_weather')), say('get_weather'));
ok('two in one plan', /web search failed the last 3 times; get weather has never worked yet\. I'll try anyway/.test(say('open_app', 'web_search', 'get_weather')) || /get weather.*; web search/.test(say('open_app', 'web_search', 'get_weather')), say('open_app', 'web_search', 'get_weather'));
broken = 'Request failed: 401 Unauthorized for https://api.example.com/?key=abc123';
await toolRegistryV2.execute('web_search', {});
ok('the reason in plain words, never the raw error', /because its key is missing or was refused/.test(say('web_search')) && !/401|https|abc123/.test(say('web_search')), say('web_search'));
for (const [error, words] of [['getaddrinfo ENOTFOUND api.x.com', 'could not be reached'], ['HTTP 402 payment required', 'no credit'], ['The tool timed out after 30000 ms', 'did not answer in time'], ['spawn tesseract ENOENT', 'missing'], ['VERIFICATION_FAILED: window not found', 'nothing had happened']] as const) {
  ok(`"${error.slice(0, 30)}" → …${words}`, plainReason(error).includes(words), plainReason(error));
}
ok('an unclear error gives no reason', plainReason('something odd') === '' && plainReason(undefined) === '');

console.log('\n--- 2. What is not said ---');
ok('nothing about good and untried tools', say('open_app', 'read_file') === '');
ok('nothing about a failing tool the plan does not use', say('read_file') === '');
ok('nothing about a step that is not going to run', (forgetWhatWasSaid(), doubtAbout({ nodes: new Map([['a', { tool: 'web_search', status: 'skipped' }]]) } as any)) === undefined);
forgetWhatWasSaid();
const t = Date.now();
const three = [doubtAbout(plan('web_search'), t), doubtAbout(plan('web_search'), t + 60_000), doubtAbout(plan('web_search'), t + 11 * 60_000)];
ok('the same not twice in ten minutes', !!three[0] && three[1] === undefined && !!three[2], JSON.stringify(three));
ok('another failing tool is said at once', !!doubtAbout(plan('get_weather'), t + 11 * 60_000 + 1));
know(['web_search', 'fails', 9, 3, null]);
ok('a layer that does not tell the number', /web search fails at the moment/.test(say('web_search')), say('web_search'));

console.log('\n--- 3. The planner ---');
know(['web_search', 'fails', 9, 3, 3], ['get_weather', 'fails', 0, 1, 1], ['open_app', 'works', 40, 0, 0]);
const w = new WorldState();
const context = w.planningContext('find me a cheap laptop') ?? '';
ok('it is told what to avoid, for any request', /own tools that fail now, use another way if there is one: web_search \(failed 3 times in a row\), get_weather \(never worked\)/.test(context) && /source="world-state"/.test(context), context);
know(['open_app', 'works', 40, 0, 0]);
ok('nothing fails: nothing is added', w.planningContext('find me a cheap laptop') === undefined && failingForPlanner() === '');

console.log('\n--- 4. Without the layer ---');
knowSelfPicture(undefined);
ok('one failure in this run is not enough', failingNow().length === 0 && say('web_search') === '');
broken = 'fetch failed';
for (let i = 0; i < 3; i++) await toolRegistryV2.execute('web_search', {});
ok('three in a row are', failingNow().length === 1 && /web search has never worked yet, because its service could not be reached/.test(say('web_search')), say('web_search'));

console.log('\n--- 5. It only speaks ---');
const p = plan('web_search');
const before = JSON.stringify([...p.nodes]);
say('web_search'); forgetWhatWasSaid(); doubtAbout(p);
ok('the plan is unchanged', JSON.stringify([...p.nodes]) === before);
knowSelfPicture(() => { throw new Error('broken'); });
ok('a problem here never stops a request', say('web_search') === '');
knowSelfPicture(undefined);
const repo = path.resolve(import.meta.dirname, '..');
const inSecurity = fs.readdirSync(path.join(repo, 'security')).filter((f) => f.endsWith('.ts') && /selfJudgement|selfPicture/.test(fs.readFileSync(path.join(repo, 'security', f), 'utf8')));
ok('no rule about approval reads the record', inSecurity.length === 0 && !/selfJudgement|selfPicture/.test(fs.readFileSync(path.join(repo, 'core', 'toolRegistryV2.ts'), 'utf8')), inSecurity.join());

console.log(`\nResults: ${passed} passed, ${failed} failed`);
process.exit(failed > 0 ? 1 : 0);
