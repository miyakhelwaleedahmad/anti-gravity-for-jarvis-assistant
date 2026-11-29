/**
 * tests/weatherReplyTest.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * PC run 2026-11-29: "what's the weather in Lahore" ran get_weather, and
 * JARVIS said only "Task completed, sir." get_weather is a simple-reply tool
 * (core/toolNameLists.ts: spoken without a second model call), but its result
 * is several lines of text, and the simple-reply path spoke such a result as
 * "Task completed, sir.", so the weather was never said.
 *
 *   1. the weather is spoken: place, conditions, temperature; one short
 *      sentence, no emoji; still without a second model call
 *   2. another simple tool with a long text result (read_file) is not
 *      reported as "Task completed, sir."; the reply points to the console,
 *      and the result is printed there
 *
 * Open-Meteo is a stand-in (fetch is replaced); the model is a stand-in;
 * speech is captured, not played.
 */
import * as fs from 'fs';
import * as os from 'os';
import * as path from 'path';
import { fileURLToPath } from 'url';
import { installFakeTts } from './fakeTts.js';

const here = path.dirname(fileURLToPath(import.meta.url));
const repoRoot = path.resolve(here, '..');
const skillsDir = path.join(repoRoot, 'skills');
// read_file refuses AppData (security/workspacePathPolicy.ts), and Windows
// keeps its temp folder there, so on Windows the throwaway workspace goes in
// the repository's data/ folder (data/verify-windows-*/ is git-ignored).
const inAppData = process.platform === 'win32' && /[\\/]appdata[\\/]/i.test(os.tmpdir());
if (inAppData) fs.mkdirSync(path.join(repoRoot, 'data'), { recursive: true });
const workspace = fs.realpathSync(inAppData
  ? fs.mkdtempSync(path.join(repoRoot, 'data', 'verify-windows-weather-'))
  : fs.mkdtempSync(path.join(os.tmpdir(), 'jarvis-weather-reply-')));
for (const dir of ['memory', 'data']) fs.mkdirSync(path.join(workspace, dir), { recursive: true });
process.env['JARVIS_WORKSPACE_ROOT'] = workspace;
process.env['JARVIS_DATA_ROOT'] = workspace;
process.env['JARVIS_CHROME_AUTOSTART'] = 'off';
process.env['JARVIS_CHROME_PROFILE'] = path.join(workspace, 'no-chrome-profile');
process.chdir(workspace);

let passed = 0;
let failed = 0;
function ok(label: string, condition: boolean, detail = ''): void {
  if (condition) { console.log(`  PASS: ${label}${detail ? ` (${detail})` : ''}`); passed++; }
  else { console.error(`  FAIL: ${label}${detail ? ` (${detail})` : ''}`); failed++; }
}
const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));

// ── Open-Meteo stand-in ─────────────────────────────────────────────────────
const realFetch = globalThis.fetch;
const json = (body: unknown) => new Response(JSON.stringify(body), { status: 200, headers: { 'Content-Type': 'application/json' } });
globalThis.fetch = (async (input: any, init?: any) => {
  const url = String(input?.url ?? input);
  if (url.includes('geocoding-api.open-meteo.com')) {
    return json({ results: [{ latitude: 31.55, longitude: 74.34, name: 'Lahore', country: 'Pakistan' }] });
  }
  if (url.includes('api.open-meteo.com/v1/forecast')) {
    return json({
      current: { temperature_2m: 18.4, relative_humidity_2m: 52, wind_speed_10m: 6.1, weather_code: 0, apparent_temperature: 17.2 },
      daily: { time: ['2026-11-29', '2026-11-30', '2026-12-01'], temperature_2m_min: [9.1, 10.2, 9.8], temperature_2m_max: [21.3, 22.0, 20.7], weather_code: [0, 1, 2] },
    });
  }
  if (url.startsWith('http://127.0.0.1') || url.startsWith('http://localhost')) return realFetch(input, init);
  throw new Error(`stand-in fetch: no network in this test (${url})`);
}) as typeof fetch;

const { registerAllTools } = await import('../core/tools/index.js');
const { SkillLoader } = await import('../core/skillLoader.js');
const { orchestrator } = await import('../core/orchestrator.js');
{ const { worldState } = await import('../core/worldState.js'); (worldState as any).refresh = async () => {}; }
const { modelRouter } = await import('../bridge/modelRouter.js');
const { memoryManager } = await import('../memory/memoryManager.js');
const { agentStateMachine } = await import('../core/agentStateMachine.js');
registerAllTools();
await new SkillLoader(skillsDir).loadSkills();
await memoryManager.init();

let script: Array<{ name: string; args: Record<string, unknown> }> = [];
let synthesisCalls = 0;
modelRouter.chat = async (req: any) => {
  if (req.tools && script.length) {
    const calls = script; script = [];
    return { content: '', tool_calls: calls.map((c, i) => ({ id: `call_${i}`, type: 'function', function: { name: c.name, arguments: JSON.stringify(c.args) } })) } as any;
  }
  synthesisCalls++;
  return { content: 'The model answered.' } as any;
};
modelRouter.streamChat = async function* () { synthesisCalls++; yield 'The model answered.'; } as any;
const spoken: string[] = [];
const { nodeBridge } = await import('../bridge/nodeBridge.js');
installFakeTts(orchestrator, nodeBridge, 5, spoken, true);

const printed: string[] = [];
const realLog = console.log;
console.log = (...a: unknown[]) => { printed.push(a.map(String).join(' ')); realLog(...a); };

async function say(input: string, calls: typeof script): Promise<{ said: string; synthesis: number; printed: string }> {
  agentStateMachine.reset();
  spoken.length = 0; printed.length = 0;
  script = calls;
  const before = synthesisCalls;
  await orchestrator.process(input, 'voice').catch((e: Error) => spoken.push(`THROWN: ${e.message}`));
  await sleep(300);
  return { said: spoken.join(' | '), synthesis: synthesisCalls - before, printed: printed.join('\n') };
}

realLog('\n=== The weather is spoken, not "Task completed, sir." ===\n');

realLog('--- 1. The weather ---');
{
  const r = await say('whats the weather in lahore', [{ name: 'get_weather', args: { location: 'Lahore' } }]);
  ok('1. not "Task completed, sir."', !/Task completed/i.test(r.said), r.said);
  ok('1. says the place', /Lahore/.test(r.said), r.said);
  ok('1. says the conditions and the temperature', /clear sky/i.test(r.said) && /18/.test(r.said), r.said);
  ok('1. one short sentence for the voice, no emoji or forecast table', r.said.length > 0 && r.said.length <= 200 && !/[🌍📅]/u.test(r.said) && !/\n/.test(r.said), `${r.said.length} chars`);
  ok('1. still no second model call', r.synthesis === 0, `${r.synthesis} call(s)`);
}

realLog('\n--- 2. Another simple tool with a long text result ---');
{
  const file = path.join(workspace, 'notes.txt');
  const body = Array.from({ length: 30 }, (_, i) => `Line ${i + 1} of the owner's notes.`).join('\n');
  fs.writeFileSync(file, body);
  const r = await say('read my notes file', [{ name: 'read_file', args: { filePath: file } }]);
  ok('2. read_file ran (the reply is not a refusal or an error)', !/THROWN|refus|not allowed|denied/i.test(r.said), r.said);
  ok('2. not "Task completed, sir."', !/Task completed/i.test(r.said), r.said);
  ok('2. the reply points to the console', /console/i.test(r.said), r.said);
  ok('2. …where the result is printed', r.printed.includes('Line 30 of the owner'), 'console output checked');
}

console.log = realLog;
realLog(`\n=== Results: ${passed} passed, ${failed} failed ===`);
try { fs.rmSync(workspace, { recursive: true, force: true, maxRetries: 3, retryDelay: 200 }); } catch { /* Windows: still in use */ }
process.exit(failed > 0 ? 1 : 0);
