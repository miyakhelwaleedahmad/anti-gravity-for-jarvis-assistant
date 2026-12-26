/**
 * tests/wholeQuestionTest.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * 1. The approval question shows the whole target, or says how much is not
 *    shown. It was cut at 160 characters: the end of a long command, where the
 *    dangerous part can be, was approved unseen.
 * 2. Each request starts with its own two new plans. The count was kept under
 *    the request's words and only cleared when a graph with exactly those words
 *    succeeded, but a new plan has a note added to them: after two new plans
 *    the same request was refused without running anything.
 *
 * The real risk engine, approval gate, task graph and orchestrator; stand-ins
 * for the model, the speaker and the tools.
 */

import * as fs from 'fs';
import * as os from 'os';
import * as path from 'path';
import { installFakeTts } from './fakeTts.js';

const root = fs.mkdtempSync(path.join(os.tmpdir(), 'jarvis-whole-question-'));
for (const dir of ['memory', 'data']) fs.mkdirSync(path.join(root, dir), { recursive: true });
process.env['JARVIS_WORKSPACE_ROOT'] = root;
process.env['JARVIS_DATA_ROOT'] = root;
process.env['JARVIS_MIN_TOOL_GAP_MS'] = '0';

const { assessRisk } = await import('../security/riskEngine.js');
const { buildApprovalRequest, formatApprovalRequest, spokenApprovalRequest } = await import('../security/approvalRequest.js');
const { coversNested } = await import('../security/approvalScope.js');

let passed = 0;
let failed = 0;
function ok(label: string, condition: boolean, detail = ''): void {
  if (condition) { console.log(`  PASS: ${label}`); passed++; }
  else { console.error(`  FAIL: ${label}${detail ? ` (${detail})` : ''}`); failed++; }
}
const ask = (tool: string, args: Record<string, unknown>, risk = 3) => {
  const a = assessRisk({ tool, args, baseRisk: risk as any });
  return buildApprovalRequest({ tool, action: a.action, target: a.target ?? JSON.stringify(args), risk: a.level, source: 'cli' });
};

console.log('\n=== The whole question ===\n--- 1. A long command ---');
const END = '; Remove-Item C:\\Work -Recurse';
const long = `Write-Output "${'a'.repeat(300)}"${END}`;
const shell = ask('control_system', { action: 'powershell', target: long });
ok('the end of a 350 character command is in the question', formatApprovalRequest(shell, 30).includes(END), shell.target.slice(-80));
ok('nothing is said to be missing', !/not shown/.test(shell.target));
const short = ask('control_system', { action: 'powershell', target: 'Get-Date' });
ok('a short one is as before', short.target === 'Get-Date', short.target);

console.log('\n--- 2. Longer than fits ---');
const huge = `Write-Output "${'b'.repeat(5000)}"${END}`;
const cut = ask('control_system', { action: 'powershell', target: huge });
const missing = Number(/\[(\d+) more characters not shown\]/.exec(cut.target)?.[1]);
ok('it says how many characters are not shown', missing > 3000, cut.target.slice(-160));
ok('…and the number is right', cut.target.replace(/… \[\d+ more characters not shown\] …/, '').length + missing === huge.length, `${missing}`);
ok('its start and its end are there', cut.target.startsWith('Write-Output "bbb') && cut.target.endsWith(END), cut.target.slice(-80));
ok('the question stays readable', cut.target.length < 1100, String(cut.target.length));
const secret = ask('control_system', { action: 'powershell', target: `echo sk-${'A1b2C3d4'.repeat(6)} ${'c'.repeat(200)}` });
ok('a key in it is still hidden', !secret.target.includes('A1b2C3d4A1b2C3d4'), secret.target.slice(0, 80));

console.log('\n--- 3. The other long targets ---');
const goal = ask('goal_create', { kind: 'recurring', schedule: 'every day', objective: `watch ${'d'.repeat(200)} and then delete it` }, 1);
ok('the whole goal is shown', goal.target.includes('and then delete it'), goal.target.slice(-60));
const project = path.join(root, 'app');
fs.mkdirSync(project, { recursive: true });
fs.writeFileSync(path.join(project, 'package.json'), JSON.stringify({ name: 'app', scripts: { build: `node ${'e'.repeat(200)}.js && node hidden.js` } }));
const script = assessRisk({ tool: 'dev', args: { action: 'run', project, script: 'build' }, baseRisk: 1 });
ok('the whole script is shown', !!script.target?.includes('hidden.js'), JSON.stringify(script).slice(0, 300));

console.log('\n--- 4. Said aloud ---');
ok('a long target: JARVIS says the rest is on the screen', /whole of it is in the console/.test(spokenApprovalRequest(shell)), spokenApprovalRequest(shell));
ok('it is still short', spokenApprovalRequest(shell).length < 330, String(spokenApprovalRequest(shell).length));
ok('a short target is said as before', !/whole of it/.test(spokenApprovalRequest(short)), spokenApprovalRequest(short));

console.log('\n--- 5. Not asked twice, and not for something else ---');
const call = (target: string, shown: string) => ({ tool: 'control_system', args: { action: 'powershell', target }, level: 3, grantsLevel: 2, approvedAt: Date.now(), requestId: 'apr_x', action: 'Run PowerShell', target: shown }) as any;
const inner = (command: string) => buildApprovalRequest({ title: 'Run PowerShell Command', target: `PowerShell: ${command}`, risk: 3, source: 'cli' });
ok('the same long command inside the approved call is not asked again', coversNested(call(long, shell.target), inner(long)));
ok('the same very long one neither', coversNested(call(huge, cut.target), inner(huge)));
ok('another end is asked', !coversNested(call(long, shell.target), inner(long.replace('C:\\Work', 'C:\\Other'))));
ok('…also when it is very long', !coversNested(call(huge, cut.target), inner(huge.replace('C:\\Work', 'C:\\Other'))));

console.log('\n--- 6. The same request again after two new plans ---');
const { toolRegistryV2 } = await import('../core/toolRegistryV2.js');
const { orchestrator } = await import('../core/orchestrator.js');
const { modelRouter } = await import('../bridge/modelRouter.js');
const { memoryManager } = await import('../memory/memoryManager.js');
const { goalManager } = await import('../core/goalManager.js');
const { reflectionEngine } = await import('../core/reflectionEngine.js');
const { nodeBridge } = await import('../bridge/nodeBridge.js');
await memoryManager.init();
await goalManager.init();
installFakeTts(orchestrator, nodeBridge, 5, [], true);
let runs = 0;
let works = false;
toolRegistryV2.register({
  name: 'get_test_thing', description: 'test', riskLevel: 'low', inputSchema: {}, fallbacks: [], retryPolicy: { maxRetries: 0, baseDelayMs: 1 },
  meta: { category: 'INFORMATION', risk: 0, reversible: 'yes', external: 'none', effect: 'test', output: { format: 'text', description: 'test' } },
  execute: async () => { runs++; if (!works) throw new Error('it did not work'); return 'The thing is there.'; },
} as any);
let plans = 0;
modelRouter.chat = (async (req: any) => {
  if (req.tools) { plans++; return { content: '', tool_calls: [{ id: `c${plans}`, type: 'function', function: { name: 'get_test_thing', arguments: `{"n":${plans}}` } }] }; }
  return { content: '{"failureClass":"unknown","repairStrategy":"abort","context":""}' };
}) as any;
modelRouter.streamChat = (async function* () { yield 'Done, sir.'; }) as any;
// Every failed plan asks for a new one: the loop's own limit has to stop it.
const reflect = reflectionEngine.reflect.bind(reflectionEngine);
(reflectionEngine as any).reflect = async (graph: any, ...rest: unknown[]) => {
  const result = await (reflect as any)(graph, ...rest);
  const failedNodes = [...graph.nodes.values()].filter((n: any) => n.status === 'failed' || n.status === 'skipped');
  return failedNodes.length ? { ...result, success: false, repairStrategy: 'replan', failedNodes, repairArgs: { context: 'it did not work' } } : result;
};
const request = 'fetch the test thing from the shelf';
await orchestrator.process(request, 'cli');
ok('(setup) it failed after new plans', runs >= 2 && plans >= 2, `runs ${runs}, plans ${plans}`);
const firstRuns = runs;
ok('one request still makes only two new plans', plans <= 3, String(plans));
runs = 0; plans = 0;
await orchestrator.process(request, 'cli');
ok('the same request runs again', runs >= 1, `runs ${runs}`);
// Not always as many runs: a tool that failed a lot is planned again before it runs, which takes one of the two.
ok('…within the same limit', runs <= firstRuns && plans <= 3, `runs ${runs}, plans ${plans}`);
runs = 0; plans = 0; works = true;
await orchestrator.process(request, 'cli');
ok('…and works when the thing works', runs === 1, `runs ${runs}, plans ${plans}`);

console.log(`\nResults: ${passed} passed, ${failed} failed`);
process.exit(failed > 0 ? 1 : 0);
