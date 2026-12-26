/**
 * tests/doubtBeforeStartTest.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * Through the real orchestrator: a plan that uses a tool which fails now is
 * preceded by one honest sentence (core/selfJudgement.ts), and then runs as
 * before, with the same approval.
 */

import * as fs from 'fs';
import * as os from 'os';
import * as path from 'path';
import { installFakeTts } from './fakeTts.js';

const root = fs.mkdtempSync(path.join(os.tmpdir(), 'jarvis-doubt-'));
for (const dir of ['memory', 'data']) fs.mkdirSync(path.join(root, dir), { recursive: true });
process.env['JARVIS_WORKSPACE_ROOT'] = root;
process.env['JARVIS_DATA_ROOT'] = root;
process.env['JARVIS_MIN_TOOL_GAP_MS'] = '0';

const { toolRegistryV2 } = await import('../core/toolRegistryV2.js');
const { orchestrator } = await import('../core/orchestrator.js');
const { modelRouter } = await import('../bridge/modelRouter.js');
const { nodeBridge } = await import('../bridge/nodeBridge.js');
const { memoryManager } = await import('../memory/memoryManager.js');
const { goalManager } = await import('../core/goalManager.js');
const { approvalGate } = await import('../security/approvalGate.js');
const { permissionSession } = await import('../control/permissionSession.js');
const { knowSelfPicture } = await import('../core/selfPicture.js');
const { forgetWhatWasSaid } = await import('../core/selfJudgement.js');

let passed = 0;
let failed = 0;
function ok(label: string, condition: boolean, detail = ''): void {
  if (condition) { console.log(`  PASS: ${label}`); passed++; }
  else { console.error(`  FAIL: ${label}${detail ? ` (${detail})` : ''}`); failed++; }
}
await memoryManager.init();
await goalManager.init();
const events: string[] = [];
installFakeTts(orchestrator, nodeBridge, 5, { push: (t: string) => events.push(`SAY ${t}`) } as any, true);
const add = (name: string, risk: number) => toolRegistryV2.register({
  name, description: 'test', riskLevel: risk >= 3 ? 'high' : 'low', inputSchema: {}, fallbacks: [], retryPolicy: { maxRetries: 0, baseDelayMs: 1 },
  meta: { category: 'INFORMATION', risk, reversible: 'yes', external: 'none', effect: 'test', output: { format: 'text', description: 'test' } },
  execute: async () => { events.push(`RUN ${name}`); return 'It is done.'; },
} as any);
add('get_thing', 0);
add('risky_thing', 3);
let use = 'get_thing';
modelRouter.chat = (async (req: any) => (req.tools
  ? { content: '', tool_calls: [{ id: 'c1', type: 'function', function: { name: use, arguments: '{"x":"1"}' } }] }
  : { content: 'Done, sir.' })) as any;
modelRouter.streamChat = (async function* () { yield 'Done, sir.'; }) as any;
const know = (standing: 'works' | 'fails') => knowSelfPicture(() => ({ at: Date.now(), parts: [], tools: ['get_thing', 'risky_thing'].map((name) => ({ name, standing, ok: 7, failed: 3, failuresInRow: standing === 'fails' ? 3 : 0, proof: 'little' as const })) }));
const asked: string[] = [];
let answer = false;
(approvalGate as any).requestApproval = async (r: { tool?: string }) => { asked.push(String(r.tool)); events.push('ASK'); return answer; };
permissionSession.activateFullControl(5, 'cli');
const run = async (request: string) => { events.length = 0; asked.length = 0; forgetWhatWasSaid(); await orchestrator.process(request, 'cli'); return events.join(' | '); };
const doubt = (list: string[]) => list.findIndex((e: string) => /^SAY Before I start, sir: /.test(e));

know('fails');
let seen = await run('fetch the thing from the shelf');
ok('it is said, once', events.filter((e) => /Before I start/.test(e)).length === 1 && /get thing failed the last 3 times\. I'll try anyway\./.test(seen), seen);
ok('…before the tool runs, and the tool runs', doubt(events) >= 0 && events.indexOf('RUN get_thing') > doubt(events), seen);
know('works');
seen = await run('fetch the thing from the shelf again');
ok('a tool that works: nothing is said, it just runs', doubt(events) < 0 && events.includes('RUN get_thing'), seen);
use = 'risky_thing';
seen = await run('do the risky thing now');
ok('a good record does not replace the approval', asked.join() === 'risky_thing' && !events.includes('RUN risky_thing'), seen);
know('fails'); answer = true;
seen = await run('do the risky thing now please');
ok('a bad record does not either, and does not forbid the try', asked.join() === 'risky_thing' && events.includes('RUN risky_thing') && doubt(events) >= 0 && doubt(events) < events.indexOf('ASK'), seen);
knowSelfPicture(() => { throw new Error('broken'); }); answer = false; use = 'get_thing';
seen = await run('fetch the thing from the shelf once more');
ok('a problem in the judgement does not touch the request', events.includes('RUN get_thing') && doubt(events) < 0, seen);
knowSelfPicture(undefined);

console.log(`\nResults: ${passed} passed, ${failed} failed`);
process.exit(failed > 0 ? 1 : 0);
