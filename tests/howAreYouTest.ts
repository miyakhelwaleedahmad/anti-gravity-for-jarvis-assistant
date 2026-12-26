/**
 * tests/howAreYouTest.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * "How are you?" is answered from the health ledger. It was always
 * "Operational and ready, sir.", also when speech or the language model was
 * failing; and "what can you do?" named every tool as if all of them worked.
 */

import * as fs from 'fs';
import * as os from 'os';
import * as path from 'path';

const root = fs.mkdtempSync(path.join(os.tmpdir(), 'jarvis-how-are-you-'));
for (const dir of ['memory', 'data']) fs.mkdirSync(path.join(root, dir), { recursive: true });
process.env['JARVIS_WORKSPACE_ROOT'] = root;
process.env['JARVIS_DATA_ROOT'] = root;

const { matchDeterministicCommand } = await import('../core/deterministicRoutes.js');
const { healthLedger, LEDGER_PIPELINES: P, LEDGER_STALE_MS, knowConnectedRoles } = await import('../monitoring/healthLedger.js') as any;
const { toolRegistryV2 } = await import('../core/toolRegistryV2.js');
const selfCheck = await import('../core/selfCheck.js') as any;

let passed = 0;
let failed = 0;
function ok(label: string, condition: boolean, detail = ''): void {
  if (condition) { console.log(`  PASS: ${label}`); passed++; }
  else { console.error(`  FAIL: ${label}${detail ? ` (${detail})` : ''}`); failed++; }
}
const say = (phrase = 'how are you') => matchDeterministicCommand(phrase)?.reply ?? '(no fixed answer)';
const roles = (list: string[] | undefined) => (knowConnectedRoles as any)?.(list ? () => list : undefined);
const all = ['tts', 'stt', 'wakeword'];
const FINE = /\b(?:good|well|ready|fine|operational)\b/i;

console.log('\n=== How are you? ===\n--- 1. The question ---');
for (const phrase of ['how are you', 'How are you?', 'how are you jarvis', 'how are you doing', 'how are you doing today', 'how are you feeling', 'are you okay', 'are you ok', 'are you alright', 'how r u']) {
  ok(`"${phrase}" is answered at once`, matchDeterministicCommand(phrase)?.type === 'simple_reply', JSON.stringify(matchDeterministicCommand(phrase)));
}
for (const phrase of ['how are you going to do that', 'how are you able to open notepad', 'are you okay with deleting it', 'how are my servers']) {
  ok(`"${phrase}" is another question`, matchDeterministicCommand(phrase)?.type !== 'simple_reply', JSON.stringify(matchDeterministicCommand(phrase)));
}

console.log('\n--- 2. The answer ---');
healthLedger.clear(); roles(all);
let r = say();
ok('just started: ready, and says that not everything was checked', /^Ready, sir\./.test(r) && /not (?:checked|used)/.test(r), r);
healthLedger.record(P.tts, true, 'played');
healthLedger.record(P.llm, true, 'chat answered');
r = say();
ok('what worked is named', /^Good, sir\./.test(r) && /voice/.test(r) && /language model/.test(r) && !/hearing/.test(r), r);
healthLedger.record(P.tts, false, 'synthesis_failed');
r = say();
ok('the last reply failed: said, and what to do', /^Not fully well, sir/.test(r) && /voice failed the last time/.test(r) && /check yourself/.test(r), r);
healthLedger.record(P.tts, false, 'synthesis_failed'); healthLedger.record(P.tts, false, 'synthesis_failed');
r = say();
ok('three times in a row: said so', /voice failed 3 times in a row/.test(r), r);
healthLedger.record(P.llm, false, 'auth: the key was refused');
r = say();
ok('two things at once', /voice/.test(r) && /language model/.test(r) && /^Not fully well/.test(r), r);
ok('no key, address or raw error is spoken', !/auth|refused|synthesis/.test(r), r);

healthLedger.clear();
healthLedger.record(P.llm, false, 'timeout'); healthLedger.record(P.llm, false, 'timeout');
healthLedger.recordBackup(P.llm, true, 'the backup model answered');
r = say();
ok('the backup answers: both are said', /main language model is failing/.test(r) && /backup/.test(r) && !/^Good/.test(r), r);

healthLedger.clear(); roles(['tts']);
healthLedger.record(P.tts, true, 'played');
r = say();
ok('a voice program that is not connected is said once', /^Not fully well/.test(r) && /wake word is not connected/.test(r) && (r.match(/not connected/g) ?? []).length === 2, r);
roles(undefined);
r = say();
ok('when it is not known what is connected, nothing is made up', !/not connected/.test(r) && /voice/.test(r), r);
roles(all);
healthLedger.clear();
healthLedger.record(P.tts, true, 'played', undefined, Date.now() - LEDGER_STALE_MS - 1000);
r = say();
ok('what worked long ago is not called working', !/working/.test(r) && /^Ready, sir/.test(r), r);
healthLedger.clear();
healthLedger.record(P.tools, false, 'get_weather: timeout');
ok('one failed tool call is not an illness', !/^Not/.test(say()), say());

console.log('\n--- 3. Never fine while something fails ---');
let wrong = '';
for (const tts of [undefined, true, false]) for (const stt of [undefined, true, false]) for (const wake of [undefined, true, false]) for (const llm of [undefined, true, false]) {
  healthLedger.clear();
  for (const [p, v] of [[P.tts, tts], [P.stt, stt], [P.wake, wake], [P.llm, llm]] as const) if (v !== undefined) healthLedger.record(p, v, 'x');
  const said = say();
  const ill = [tts, stt, wake, llm].includes(false);
  if (ill === FINE.test(said.replace('Not fully well', '')) || selfCheck.overclaims(said)) wrong ||= `${JSON.stringify({ tts, stt, wake, llm })}: ${said}`;
}
ok('in all 81 combinations', wrong === '', wrong);

console.log('\n--- 4. What can you do? ---');
const can = () => say('what can you do');
const meta = { category: 'NETWORK', risk: 0, reversible: 'yes', external: 'none', effect: 'test', output: { format: 'text', description: 'test' } };
for (const name of ['get_weather', 'web_search', 'read_notes']) {
  toolRegistryV2.register({ name, description: 'test', riskLevel: 'low', inputSchema: {}, fallbacks: [], retryPolicy: { maxRetries: 0 }, meta, execute: async () => { throw new Error('no answer from the service'); } } as any);
}
const plain = can();
ok('nothing used yet: as before', /^I have 3 tools: I can /.test(plain) && !/fail|not work/i.test(plain), plain);
for (let i = 0; i < 2; i++) await toolRegistryV2.execute('get_weather', {});
ok('failing twice is not enough to say it', can() === plain, can());
await toolRegistryV2.execute('get_weather', {});
ok('three times in a row: the tool is named', /get weather failed the last 3 times I used it/.test(can()), can());
for (let i = 0; i < 4; i++) await toolRegistryV2.execute('web_search', {});
ok('two tools', /get weather and web search failed the last times I used them/.test(can()), can());

console.log(`\nResults: ${passed} passed, ${failed} failed`);
process.exit(failed > 0 ? 1 : 0);
