/**
 * tests/selfPictureTest.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * JARVIS answers about itself from the self-aware layer's picture
 * (core/selfPicture.ts), and as before when there is none.
 */

import * as fs from 'fs';
import * as os from 'os';
import * as path from 'path';

const root = fs.mkdtempSync(path.join(os.tmpdir(), 'jarvis-self-picture-'));
for (const dir of ['memory', 'data']) fs.mkdirSync(path.join(root, dir), { recursive: true });
process.env['JARVIS_WORKSPACE_ROOT'] = root;
process.env['JARVIS_DATA_ROOT'] = root;

const { knowSelfPicture, sayTools, selfPicture, toolsSentence } = await import('../core/selfPicture.js');
const { healthCheck, overclaims } = await import('../core/selfCheck.js');
const { capabilitiesReply } = await import('../core/replyText.js');
const { registerAllTools } = await import('../core/tools/index.js');
const { startControlCenter } = await import('../system/controlCenter.js');
const { MindFeed } = await import('../system/mindFeed.js');
const { mindView } = await import('../system/interfaceViews.js');
type Standing = import('../system/mindFeed.js').Standing;

let passed = 0;
let failed = 0;
function ok(label: string, condition: boolean, detail = ''): void {
  if (condition) { console.log(`  PASS: ${label}`); passed++; }
  else { console.error(`  FAIL: ${label}${detail ? ` (${detail})` : ''}`); failed++; }
}
const NAMES = ['get_weather', 'web_search', 'open_app', 'read_file', 'write_file'];
registerAllTools(); // what JARVIS can do; the picture below is about five of them
const of = (...standings: Standing[]) => ({
  at: Date.now(),
  parts: [{ id: 'voice' as const, standing: 'works' as const }, { id: 'hearing' as const, standing: 'blocked' as const }],
  tools: NAMES.map((name, i) => ({ name, standing: standings[i] ?? 'never_tried' as const, ok: 3, failed: 2, failuresInRow: 2, proof: 'little' as const })),
});
const check = async (full = false) => healthCheck(full, { connectedRoles: () => ['tts'], services: async () => [], chrome: async () => ({}), powershell: async () => ({ ok: true, version: '5' }), permission: () => ({ level: 1, remainingSeconds: null }) });

console.log('\n--- 1. Without the layer ---');
const before = { check: await check(), can: capabilitiesReply() };
ok('nothing is claimed about tools', selfPicture() === undefined && !/Of my/.test(before.check.spoken) && !/not tried/.test(before.can), `${before.check.spoken} | ${before.can}`);
ok('the screen says so', mindView(undefined) === null);

console.log('\n--- 2. With it ---');
knowSelfPicture(() => of('works', 'fails', 'worked_before', 'off'));
let r = await check();
ok('"check yourself" says what worked, what fails, what was never tried', /Of my 5 tools, 2 have worked, 1 fails \(web search\), 1 was not tried yet and 1 cannot run on this computer\./.test(r.spoken), r.spoken);
ok('…beside what it said before', r.spoken.startsWith(before.check.spoken.split(' Permission:')[0]!) && /Permission: level 1/.test(r.spoken), r.spoken);
ok('the details name the failing tool with its counts, and the parts', r.details.some((l) => /web_search: fails \(worked 3, failed 2\)/.test(l)) && r.details.some((l) => /hearing: blocked/.test(l)), r.details.join('\n'));
ok('it never claims that everything works', !overclaims(r.spoken), r.spoken);
let can = capabilitiesReply();
ok('"what can you do" names what fails and what was never tried', /But web search fails at the moment\. I have not tried 1 of them yet\./.test(can), can);

knowSelfPicture(() => of('fails', 'fails', 'fails', 'fails', 'fails'));
can = capabilitiesReply();
ok('many failing tools: three names and a number', /But get weather, web search, open app and 2 more fail at the moment\./.test(can) && !/not tried/.test(can), can);
ok('one, two and four names', sayTools(['a']) === 'a' && sayTools(['a', 'b_c']) === 'a and b c' && sayTools(['a', 'b', 'c', 'd']) === 'a, b, c and 1 more');
knowSelfPicture(() => of('works', 'works', 'works', 'works', 'works'));
r = await check(true);
ok('all worked: counted, and still no "everything works"', /Of my 5 tools, 5 have worked\./.test(r.spoken) && !overclaims(r.spoken), r.spoken);
ok('no tools yet: nothing is said', toolsSentence({ at: 1, parts: [], tools: [] }) === '');
const view = mindView(of('works', 'fails')) as any;
ok('the screen gets the same counts', view.total === 5 && view.worked === 1 && view.failing.join() === 'web_search' && view.neverTried === 3 && view.parts[1].name === 'hearing' && view.parts[1].standing === 'blocked', JSON.stringify(view));

console.log('\n--- 3. Through the Control Center ---');
knowSelfPicture(undefined);
const feed = new MindFeed({
  part: () => ({ pipeline: 'brain_to_tts', state: 'unknown', detail: '', failuresInRow: 0 }), hasModelKey: () => true,
  tools: () => NAMES.map((name) => ({ name, off: false })), subscribe: () => () => {},
});
const key = 'k'.repeat(32);
const cc = await startControlCenter({ port: 0, token: 't'.repeat(32), mindKey: key, tools: { execute: async () => ({ success: true }) }, mind: async () => feed, log: () => {} });
const auth = { Authorization: `Bearer ${key}`, 'Content-Type': 'application/json' };
const facts = await (await fetch(`http://127.0.0.1:${cc.port}/api/mind/facts`, { headers: auth })).json() as any;
ok('the layer has asked but not answered: still as before', capabilitiesReply() === before.can);
await fetch(`http://127.0.0.1:${cc.port}/api/mind/picture`, { method: 'POST', headers: auth, body: JSON.stringify({ v: 1, boot: facts.boot, parts: [], tools: [{ name: 'web_search', standing: 'fails', ok: 0, failed: 2 }] }) });
ok('its picture is used at once', /web search fails/.test(capabilitiesReply()), capabilitiesReply());
await cc.close();
ok('and not after the Control Center closed', capabilitiesReply() === before.can);

console.log(`\nResults: ${passed} passed, ${failed} failed`);
process.exit(failed > 0 ? 1 : 0);
