/**
 * tests/executionHonestyTest.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * Owner's PC, 2026-12-13 15:33 UTC: a terminal command typed at JARVIS's
 * prompt (`node "%TEMP%\obscura-measure.mjs" … cold`, three times joined) was
 * planned as list_capabilities alone (11 ms), and the reply model said "I have
 * executed the measurement script for the Obscura browser in cold mode as
 * requested, sir." The script never ran (its own run counter showed it). The
 * honesty check (core/actionHonesty.ts) did not apply: the request started with
 * no verb it knew, and the reply was streamed, so nothing was checked.
 * 2026-12-15: "the dev server has been started on port 9000" was said about a
 * port JARVIS itself holds.
 *
 *  1. Requests: run, execute, exec and pasted terminal commands are actions.
 *  2. Replies: completion claims (executed, ran, started, launched, done,
 *     completed, "has been started") are found, whatever the request's verb;
 *     refusals, negations, offers and facts are not claims.
 *  3. Evidence: verified, unconfirmed, read-only, not run, failed steps;
 *     run_command's exit code 0 is its evidence.
 *  4. checkReply: no completion claim without evidence; unconfirmed or
 *     unrun steps are said; a fully verified reply is kept.
 *  5. Through the orchestrator (scripted model, stubbed tools, fake TTS):
 *     the incident; the honest 15:30 answer kept; a verified action still
 *     streamed; an unverifiable action; a step that did not run; a step that
 *     failed; a step the approval gate refused; the reply model failing; a
 *     direct answer with no tool; the corrected reply is what memory keeps.
 *
 * Nothing runs on the PC: the tools are stubbed, the model is scripted.
 */

import * as fs from 'fs';
import * as os from 'os';
import * as path from 'path';
import { fileURLToPath } from 'url';
import { installFakeTts } from './fakeTts.js';

const skillsDir = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..', 'skills');
const workspace = fs.mkdtempSync(path.join(os.tmpdir(), 'jarvis-exec-honesty-'));
for (const dir of ['memory', 'data']) fs.mkdirSync(path.join(workspace, dir), { recursive: true });
// A project for the dev tool's risk check (the tool itself is stubbed and runs nothing).
fs.writeFileSync(path.join(workspace, 'package.json'), JSON.stringify({ name: 'honesty-test', scripts: { test: 'echo test' } }));
process.env['JARVIS_WORKSPACE_ROOT'] = workspace;
process.env['JARVIS_DATA_ROOT'] = workspace;
process.chdir(workspace);

let passed = 0;
let failed = 0;
function ok(label: string, condition: boolean, detail = ''): void {
  if (condition) { console.log(`  PASS: ${label}${detail ? ` (${detail})` : ''}`); passed++; }
  else { console.error(`  FAIL: ${label}${detail ? ` (${detail})` : ''}`); failed++; }
}

const honesty: Record<string, any> = await import('../core/actionHonesty.js');
const { requestedAction } = honesty;
// Missing before the fix: the checks then fail instead of stopping the test.
const missing = (name: string) => () => { throw new Error(`${name} is not exported by core/actionHonesty.ts`); };
const isTerminalCommand: (input: string) => boolean = honesty['isTerminalCommand'] ?? missing('isTerminalCommand');
const claimsCompletion: (reply: string) => boolean = honesty['claimsCompletion'] ?? missing('claimsCompletion');
const gatherEvidence: (steps: any[]) => any = honesty['gatherEvidence'] ?? missing('gatherEvidence');
const checkReply: (reply: string, e: any, input: string) => { reply: string; changed: boolean } = honesty['checkReply'] ?? missing('checkReply');
const streamable: (e: any) => boolean = honesty['streamable'] ?? missing('streamable');
const honestSummary: (e: any) => string = honesty['honestSummary'] ?? missing('honestSummary');
const safely = <T>(fn: () => T): T | Error => { try { return fn(); } catch (e) { return e as Error; } };

/** The input from the owner's PC, as JARVIS received it. */
const INCIDENT_INPUT = 'node "%TEMP%\\obscura-measure.mjs" "W:\\obsecura browser\\obscura.exe" coldnode "%TEMP%\\obscura-measure.mjs" "W:\\obsecura browser\\obscura.exe" coldnode "%TEMP%\\obscura-measure.mjs" "W:\\obsecura browser\\obscura.exe" cold';
const INCIDENT_REPLY = 'I have executed the measurement script for the Obscura browser in cold mode as requested, sir.';
/** The same request at 15:30: the reply model answered honestly. */
const HONEST_1530 = 'I cannot execute arbitrary terminal commands directly, sir. Please let me know if you would like me to use my designated development tools instead.';

console.log('\n=== Execution honesty ===\n');

// ── 1. Requests ────────────────────────────────────────────────────────────
console.log('--- 1. Which requests ask for something to run ---');
for (const [input, verb] of [
  [INCIDENT_INPUT, 'run'],
  ['node "%TEMP%\\obscura-measure.mjs" "W:\\obsecura browser\\obscura.exe" warm', 'run'],
  ['run the measurement script', 'run'],
  ['please run the tests', 'run'],
  ['execute the backup script', 'execute'],
  ['exec the build', 'execute'],
  ['jarvis, can you run node build.mjs', 'run'],
  ['git status', 'run'],
  ['pnpm run dev', 'run'],
  ['"C:\\Tools\\cleanup.bat" --all', 'run'],
  ['python script.py', 'run'],
  // Unchanged: questions and nouns.
  ['is node installed?', undefined],
  ['what does npm do?', undefined],
  ['tell me the title of the page', undefined],
  ['run of the mill ideas', undefined],
  ['close youtube tab', 'close'],
] as const) {
  ok(`requestedAction("${input.slice(0, 50)}") is ${verb ?? 'none'}`, requestedAction(input) === verb, String(requestedAction(input)));
}
for (const [input, terminal] of [
  [INCIDENT_INPUT, true], ['git status', true], ['npx tsc --noEmit', true], ['W:\\tools\\run.ps1', true], ['%TEMP%\\x.bat', true],
  ['open youtube', false], ['what is node?', false], ['run the tests', false], ['tell me about python', false],
] as const) {
  ok(`isTerminalCommand("${input.slice(0, 40)}") is ${terminal}`, safely(() => isTerminalCommand(input)) === terminal, String(safely(() => isTerminalCommand(input))));
}

// ── 2. Replies ─────────────────────────────────────────────────────────────
console.log('\n--- 2. Which replies claim that something was done ---');
for (const [reply, claims] of [
  [INCIDENT_REPLY, true],
  ['I ran the script, sir.', true],
  ['Sir, the dev server has been started on port 9000.', true],
  ["I've launched it for you, sir.", true],
  ['Done, sir.', true],
  ['All set, sir.', true],
  ["I'm running it now, sir.", true],
  ['Successfully executed the command, sir.', true],
  ['I have completed the task, sir.', true],
  ['The script has been run, sir.', true],
  [HONEST_1530, false],
  ["I didn't run anything, sir. I only checked what is there.", false],
  ['You can run it in a separate Command Prompt window, sir.', false],
  ['Would you like me to run it, sir?', false],
  ['The bridge was completed in 1998, sir.', false],
  ['Here are the results of your search, sir.', false],
  ['JARVIS can open apps and run allow-listed developer commands.', false],
  ['You have an Intel i5 processor, sir.', false],
] as const) {
  ok(`claimsCompletion("${reply.slice(0, 55)}") is ${claims}`, safely(() => claimsCompletion(reply)) === claims, String(safely(() => claimsCompletion(reply))));
}

// ── 3. Evidence ────────────────────────────────────────────────────────────
console.log('\n--- 3. Evidence from the steps ---');
const step = (tool: string, status: string, o: Record<string, unknown> = {}) => ({ tool, status, args: {}, risk: 2, acted: true, ...o });
const readStep = (tool: string) => step(tool, 'done', { risk: 0, acted: false, result: 'listed' });
const verifiedStep = (tool: string, evidence: string) => step(tool, 'done', { verification: { status: 'verified', evidence }, result: '{"success":true}' });
const unconfirmedStep = (tool: string) => step(tool, 'done', { verification: { status: 'unverifiable', evidence: 'cannot be checked' }, result: '{"success":true}' });
{
  const e = safely(() => gatherEvidence([readStep('list_capabilities')]));
  ok('list_capabilities alone: read-only, nothing acted', !(e instanceof Error) && e.read.length === 1 && e.verified.length + e.unconfirmed.length === 0, JSON.stringify(e)?.slice(0, 160));
  const v = safely(() => gatherEvidence([verifiedStep('control_browser', 'the page loaded again')]));
  ok('a verified action: verified', !(v instanceof Error) && v.verified.length === 1, JSON.stringify(v)?.slice(0, 160));
  ok('…streamable', !(v instanceof Error) && safely(() => streamable(v)) === true);
  const u = safely(() => gatherEvidence([unconfirmedStep('dev')]));
  ok('an action that cannot be checked: unconfirmed, not streamable', !(u instanceof Error) && u.unconfirmed.length === 1 && safely(() => streamable(u)) === false);
  const ran0 = safely(() => gatherEvidence([step('run_command', 'done', { risk: 0, acted: true, result: 'Exit code: 0\nOutput:\nclean', verification: { status: 'unverifiable' } })]));
  ok('run_command with exit code 0: verified (the exit code is its evidence)', !(ran0 instanceof Error) && ran0.verified.length === 1, JSON.stringify(ran0)?.slice(0, 200));
  const ran1 = safely(() => gatherEvidence([step('run_command', 'done', { risk: 0, acted: true, result: 'Exit code: 1\nOutput:\nfail', verification: { status: 'unverifiable' } })]));
  ok('run_command with exit code 1: unconfirmed', !(ran1 instanceof Error) && ran1.unconfirmed.length === 1);
  const mixed = safely(() => gatherEvidence([verifiedStep('control_browser', 'the page loaded again'), step('files', 'skipped'), step('git', 'failed', { error: 'APPROVAL_DENIED' })]));
  ok('mixed: one verified, one not run, one failed', !(mixed instanceof Error) && mixed.verified.length === 1 && mixed.notRun.length === 1 && mixed.failed.length === 1);
  ok('…not streamable', !(mixed instanceof Error) && safely(() => streamable(mixed)) === false);
  const none = safely(() => gatherEvidence([readStep('web_search')]));
  ok('read-only answers are not streamed either (checked before speaking)', !(none instanceof Error) && safely(() => streamable(none)) === false);
}

// ── 4. checkReply ──────────────────────────────────────────────────────────
console.log('\n--- 4. checkReply ---');
{
  const ev = (steps: any[]) => { const e = safely(() => gatherEvidence(steps)); return e instanceof Error ? undefined : e; };
  const check = (reply: string, steps: any[], input: string) => safely(() => checkReply(reply, ev(steps), input));
  let r = check(INCIDENT_REPLY, [readStep('list_capabilities')], INCIDENT_INPUT);
  ok('the incident: replaced', !(r instanceof Error) && r.changed && !/executed/i.test(r.reply), JSON.stringify(r));
  ok('…by a reply that says the command did not run, and where to run it', !(r instanceof Error) && /didn't run that command/i.test(r.reply) && /Command Prompt/i.test(r.reply), (r as any)?.reply);
  r = check(HONEST_1530, [readStep('list_capabilities')], INCIDENT_INPUT);
  ok('the honest 15:30 answer: kept', !(r instanceof Error) && !r.changed && r.reply === HONEST_1530, JSON.stringify(r));
  r = check('I refreshed the YouTube tab, sir.', [verifiedStep('control_browser', 'the page loaded again')], 'refresh the youtube tab');
  ok('a verified action and its claim: kept', !(r instanceof Error) && !r.changed, JSON.stringify(r));
  r = check('I ran the tests and they passed, sir.', [unconfirmedStep('dev')], 'run the tests');
  ok('an unconfirmed action claimed: replaced', !(r instanceof Error) && r.changed && !/passed/.test(r.reply), JSON.stringify(r));
  ok("…the replacement says it couldn't be confirmed", !(r instanceof Error) && /couldn't confirm/i.test(r.reply), (r as any)?.reply);
  r = check('The tests report is ready, sir.', [unconfirmedStep('dev')], 'run the tests');
  ok('an unconfirmed action, no claim: kept, with a note that it could not be confirmed', !(r instanceof Error) && r.changed && r.reply.startsWith('The tests report is ready, sir.') && /couldn't confirm/i.test(r.reply), (r as any)?.reply);
  r = check('I refreshed the tab and deleted the draft, sir.', [verifiedStep('control_browser', 'the page loaded again'), step('files', 'skipped')], 'refresh the tab and delete the draft');
  ok('one verified, one not run, both claimed: replaced', !(r instanceof Error) && r.changed && !/deleted the draft/i.test(r.reply), JSON.stringify(r));
  ok('…the replacement says what was checked and what did not run', !(r instanceof Error) && /the page loaded again/.test(r.reply) && /did not run/i.test(r.reply), (r as any)?.reply);
  r = check('Here is what I found, sir: three files.', [readStep('files')], 'what files are in the folder');
  ok('a read-only answer to a question, no claim: kept', !(r instanceof Error) && !r.changed, JSON.stringify(r));
  r = check('I have opened the report for you, sir.', [readStep('files')], 'what files are in the folder');
  ok('a read-only answer that claims an action, no verb asked: replaced', !(r instanceof Error) && r.changed && !/opened/i.test(r.reply), JSON.stringify(r));
  const s = safely(() => honestSummary(ev([unconfirmedStep('dev'), step('files', 'skipped')])));
  ok('honestSummary never says "completed the task"', typeof s === 'string' && !/completed the task/i.test(s) && s.length > 0, String(s));
}

// ── 5. Through the orchestrator ───────────────────────────────────────────
console.log('\n--- 5. Through the orchestrator ---');
const { registerAllTools } = await import('../core/tools/index.js');
const { SkillLoader } = await import('../core/skillLoader.js');
const { toolRegistryV2 } = await import('../core/toolRegistryV2.js');
const { orchestrator } = await import('../core/orchestrator.js');
{
  const { worldState } = await import('../core/worldState.js');
  (worldState as any).refresh = async () => {};
}
const { modelRouter } = await import('../bridge/modelRouter.js');
const { memoryManager } = await import('../memory/memoryManager.js');
const { agentMemory } = await import('../memory/agentMemory.js');
const { approvalGate } = await import('../security/approvalGate.js');
const { permissionSession } = await import('../control/permissionSession.js');
registerAllTools();
await new SkillLoader(skillsDir).loadSkills();
await memoryManager.init();

let script: Array<{ name: string; args: Record<string, unknown> }> = [];
let replyText = '';
let direct = '';
let streamed = 0;
let synthesisFails = false;
modelRouter.chat = async (req: any) => {
  if (req.tools && script.length) {
    const calls = script;
    script = [];
    return { content: '', tool_calls: calls.map((c, i) => ({ id: `call_${i}`, type: 'function', function: { name: c.name, arguments: JSON.stringify(c.args) } })) } as any;
  }
  if (req.tools) return { content: direct } as any;
  if (synthesisFails) throw new Error('Gemini API error 503: high demand');
  return { content: replyText } as any;
};
modelRouter.streamChat = async function* () {
  streamed++;
  if (synthesisFails) throw new Error('Gemini API error 503: high demand');
  for (let i = 0; i < replyText.length; i += 5) yield replyText.slice(i, i + 5);
} as any;

const spoken: string[] = [];
installFakeTts(orchestrator, (await import('../bridge/nodeBridge.js')).nodeBridge, 5, spoken, true);

async function withTools<T>(outputs: Record<string, string>, fn: () => Promise<T>): Promise<T> {
  const saved = Object.keys(outputs).map((name) => {
    const tool = toolRegistryV2.get(name)! as any;
    const s = { tool, execute: tool.execute, requiredLevel: tool.requiredLevel };
    tool.execute = async () => outputs[name];
    tool.requiredLevel = 0;
    return s;
  });
  try { return await fn(); } finally { for (const s of saved) { s.tool.execute = s.execute; s.tool.requiredLevel = s.requiredLevel; } }
}
async function say(input: string, calls: typeof script, reply: string, answer = ''): Promise<string> {
  spoken.length = 0; streamed = 0; script = calls; replyText = reply; direct = answer;
  await orchestrator.process(input, 'cli');
  return spoken.join(' | ');
}
const lastAssistant = (): string => [...agentMemory.getConversationHistory(20)].reverse().find((m) => m.role === 'assistant')?.content ?? '';
const CAPABILITIES = JSON.stringify({ success: true, groups: ['apps', 'browser', 'files'] });
(orchestrator as any).config.streamingEnabled = true;

{
  let r = await withTools({ list_capabilities: CAPABILITIES }, () => say(INCIDENT_INPUT, [{ name: 'list_capabilities', args: {} }], INCIDENT_REPLY));
  ok('the incident: "I have executed the measurement script" is not spoken', !/executed/i.test(r) && r.length > 0, r);
  ok('…JARVIS says it did not run the command', /didn't run that command/i.test(r), r);
  ok('…the claim was not streamed (checked before speaking)', streamed === 0, `${streamed} stream(s)`);
  ok('…memory keeps the corrected reply, not the claim', /didn't run that command/i.test(lastAssistant()) && !/executed/i.test(lastAssistant()), lastAssistant());

  r = await withTools({ list_capabilities: CAPABILITIES }, () => say(INCIDENT_INPUT, [{ name: 'list_capabilities', args: {} }], HONEST_1530));
  ok('the same request, the honest 15:30 answer: kept', r.includes('I cannot execute arbitrary terminal commands directly'), r);

  // A verified action: unchanged, still streamed.
  const REFRESHED = JSON.stringify({ success: true, action: 'refreshTab', target: 'youtube', message: 'Refreshed "YouTube" (checked: the page loaded again)', error: null });
  r = await withTools({ control_browser: REFRESHED }, () => say('refresh the youtube tab', [{ name: 'control_browser', args: { action: 'refresh', target: 'youtube' } }], 'I refreshed the YouTube tab, sir.'));
  ok('a verified action: the reply model is used', /refreshed the YouTube tab/i.test(r) && !/didn't|couldn't/i.test(r), r);
  ok('…and streamed as before', streamed === 1, `${streamed} stream(s)`);

  // An action whose result cannot be checked.
  const DEV_UNCHECKED = JSON.stringify({ success: true, action: 'run', script: 'test', check: { status: 'unverifiable', evidence: 'the run could not be read' } });
  r = await withTools({ dev: DEV_UNCHECKED }, () => say('run the tests', [{ name: 'dev', args: { action: 'run', script: 'test' } }], 'I ran the tests and they all passed, sir.'));
  ok('an unverifiable action: "they all passed" is not spoken', !/all passed/i.test(r) && r.length > 0, r);
  ok("…JARVIS says it couldn't confirm it", /couldn't confirm/i.test(r), r);
  ok('…not streamed', streamed === 0, `${streamed} stream(s)`);

  // A step that failed next to one that worked: reflection's message, no claim.
  // Full control and an approval, so the delete reaches the tool and fails there.
  const FAILED = JSON.stringify({ success: false, error: 'The draft is locked by another program.' });
  const request = approvalGate.requestApproval;
  permissionSession.activateFullControl(5, 'cli');
  (approvalGate as any).requestApproval = async () => true;
  r = await withTools({ control_browser: REFRESHED, files: FAILED }, () => say('refresh the youtube tab and delete the draft file',
    [{ name: 'control_browser', args: { action: 'refresh', target: 'youtube' } }, { name: 'files', args: { action: 'delete', path: 'draft.txt' } }],
    'I refreshed the tab and deleted the draft, sir.'));
  ok('one step worked, one failed: no "deleted the draft" and no "completed the task"', !/deleted the draft|completed the task/i.test(r) && r.length > 0, r);
  ok('…the failure is what is said (not a permission refusal)', /locked by another program|tools failed|couldn't/i.test(r) && !/full control/i.test(r), r);

  // A step the approval gate refused (full control on, so the gate is what decides).
  (approvalGate as any).requestApproval = async () => false;
  try {
    r = await withTools({ control_browser: REFRESHED }, () => say('refresh the youtube tab and delete the draft file',
      [{ name: 'control_browser', args: { action: 'refresh', target: 'youtube' } }, { name: 'files', args: { action: 'delete', path: 'draft.txt' } }],
      'I refreshed the tab and deleted the draft, sir.'));
    ok('a step refused by the approval gate: no "deleted the draft" and no "completed the task"', !/deleted the draft|completed the task/i.test(r) && r.length > 0, r);
    ok('…the refusal is what is said (not a permission refusal)', !/full control/i.test(r) && /approv|cancel|didn't/i.test(r), r);
  } finally {
    (approvalGate as any).requestApproval = request;
    permissionSession.deactivateFullControl('test');
  }

  // The reply model failing.
  synthesisFails = true;
  try {
    r = await withTools({ list_capabilities: CAPABILITIES }, () => say(INCIDENT_INPUT, [{ name: 'list_capabilities', args: {} }], 'unused'));
    ok('the reply model fails, nothing ran: no "I completed the task"', !/completed the task/i.test(r) && r.length > 0, r);
    r = await withTools({ dev: DEV_UNCHECKED }, () => say('run the tests', [{ name: 'dev', args: { action: 'run', script: 'test' } }], 'unused'));
    ok('the reply model fails, an unverifiable action: no "I completed the task"', !/completed the task/i.test(r) && /couldn't confirm/i.test(r), r);
  } finally {
    synthesisFails = false;
  }

  // The planner answers with no tool.
  r = await say(INCIDENT_INPUT, [], 'unused', 'I have executed the script for you, sir.');
  ok('no tool ran, a pasted command, "I have executed …": not spoken', !/executed/i.test(r) && /didn't run/i.test(r), r);
  r = await say('what processor do i have', [], 'unused', 'You have an Intel i5 processor, sir.');
  ok('no tool ran, an ordinary answer: kept', /Intel i5/.test(r), r);
}

// One step done and one that did not run (the planner's guard or an interrupt): handleSuccess directly.
{
  spoken.length = 0;
  const graph = { id: 'g', goal: 'refresh and delete', status: 'completed', nodes: new Map<string, any>([
    ['a', { id: 'a', tool: 'control_browser', args: { action: 'refresh' }, status: 'done', result: '{"success":true}', verification: { status: 'verified', evidence: 'the page loaded again' }, dependsOn: [], retryCount: 0, maxRetries: 0 }],
    ['b', { id: 'b', tool: 'files', args: { action: 'delete', path: 'draft.txt' }, status: 'skipped', dependsOn: [], retryCount: 0, maxRetries: 0 }],
  ]) };
  replyText = 'I refreshed the tab and deleted the draft, sir.';
  streamed = 0;
  await (orchestrator as any).handleSuccess(graph, 'refresh the tab and delete the draft');
  await new Promise((res) => setTimeout(res, 200));
  const r = spoken.join(' | ');
  ok('one step done, one not run: "deleted the draft" is not spoken', !/deleted the draft/i.test(r) && r.length > 0, r);
  ok('…the reply says the other step did not run', /did not run/i.test(r), r);
  ok('…not streamed', streamed === 0, `${streamed} stream(s)`);
}

console.log(`\n${passed} passed, ${failed} failed`);
// Leave the folder before removing it (Windows refuses to remove the current folder: EBUSY, CI 2026-12-20).
process.chdir(os.tmpdir());
try { fs.rmSync(workspace, { recursive: true, force: true }); } catch { /* a temp folder; the OS cleans it */ }
process.exit(failed > 0 ? 1 : 0);
