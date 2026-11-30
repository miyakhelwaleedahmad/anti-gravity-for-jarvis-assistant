/**
 * tests/weatherLlmDownTest.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * When the language model cannot be reached, a weather question with a place
 * is still answered by the weather tool, which needs no model.
 *
 * On the owner's PC (2026-11-30) Gemini answered 503 "high demand" to "tell me
 * whats the weather in washington dc"; the rule-based fallback had branches for
 * "search" and "status" only, so JARVIS said "I'm experiencing difficulty
 * reaching my primary reasoning systems". The model and the weather tool are
 * stand-ins here (no network).
 *
 *   1. "tell me whats the weather in washington dc": get_weather runs for
 *      "washington dc" and its answer is spoken
 *   2. "what's the weather like in London today?": the place is "London"
 *   3. "weather" with no place: no weather call; the outage is said
 *   4. a request that is not about the weather: unchanged (the outage is said)
 */

import * as fs from 'fs';
import * as os from 'os';
import * as path from 'path';
import { fileURLToPath } from 'url';
import { installFakeTts } from './fakeTts.js';

const skillsDir = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..', 'skills');
const workspace = fs.mkdtempSync(path.join(os.tmpdir(), 'jarvis-weather-llm-down-'));
for (const dir of ['memory', 'data']) fs.mkdirSync(path.join(workspace, dir), { recursive: true });
process.env['JARVIS_WORKSPACE_ROOT'] = workspace;
process.env['JARVIS_DATA_ROOT'] = workspace;
process.chdir(workspace);

const { registerAllTools } = await import('../core/tools/index.js');
const { SkillLoader } = await import('../core/skillLoader.js');
const { toolRegistryV2 } = await import('../core/toolRegistryV2.js');
const { orchestrator } = await import('../core/orchestrator.js');
const { modelRouter } = await import('../bridge/modelRouter.js');
const { memoryManager } = await import('../memory/memoryManager.js');
const { nodeBridge } = await import('../bridge/nodeBridge.js');

let passed = 0;
let failed = 0;
function ok(label: string, condition: boolean, detail = ''): void {
  if (condition) { console.log(`  PASS: ${label}${detail ? ` (${detail})` : ''}`); passed++; }
  else { console.error(`  FAIL: ${label}${detail ? ` (${detail})` : ''}`); failed++; }
}

registerAllTools();
await new SkillLoader(skillsDir).loadSkills();
await memoryManager.init();

// The model is down: every call fails as Gemini did.
const down = () => Object.assign(new Error('Gemini server error 503: This model is currently experiencing high demand.'), { status: 503 });
modelRouter.chat = async () => { throw down(); };
modelRouter.streamChat = async function* () { throw down(); } as any;

// The weather tool: a stand-in that records the place it was asked for.
const asked: string[] = [];
const weather = toolRegistryV2.get('get_weather') as any;
ok('(setup) the weather tool is registered', !!weather);
weather.execute = async (args: { location?: string }) => {
  asked.push(String(args.location ?? ''));
  return `Weather in ${args.location}: 18°C, clear sky.`;
};

const spoken: string[] = [];
installFakeTts(orchestrator, nodeBridge, 5, spoken, true);

async function say(input: string): Promise<string> {
  spoken.length = 0; asked.length = 0;
  (toolRegistryV2 as any)._metrics.clear();
  await orchestrator.process(input, 'voice');
  return spoken.join(' | ');
}

console.log('\n=== A weather question is answered while the model is down ===\n');

let reply = await say('tell me whats the weather in washington dc');
ok('1. get_weather ran for "washington dc"', asked.length === 1 && asked[0]!.toLowerCase() === 'washington dc', JSON.stringify(asked));
ok('1. the weather is spoken, not the outage', /18/.test(reply) && !/difficulty reaching/i.test(reply), reply);

reply = await say("what's the weather like in London today?");
ok('2. the place is "London"', asked.length === 1 && asked[0] === 'London', JSON.stringify(asked));

reply = await say('weather');
ok('3. no place: no weather call', asked.length === 0, JSON.stringify(asked));
ok('3. …and the outage is said', /difficulty reaching/i.test(reply), reply);

reply = await say('open the downloads folder');
ok('4. not about the weather: the outage is said', asked.length === 0 && /difficulty reaching/i.test(reply), reply);

console.log(`\n=== Results: ${passed} passed, ${failed} failed ===`);
try { process.chdir(os.tmpdir()); fs.rmSync(workspace, { recursive: true, force: true }); } catch { /* best effort */ }
process.exit(failed > 0 ? 1 : 0);
