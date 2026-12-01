/**
 * tests/creativeRequestToolsTest.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * A request for a story, poem, joke or riddle is answered by the model itself:
 * the planner is offered no tools.
 *
 * On the owner's PC (2026-11-30) "tell me a story about the moon" matched no
 * tool words, so the default set (with web_search) was offered; the model
 * searched the web and JARVIS read out night-time weather for Washington DC.
 * The model and web_search are stand-ins here (no network).
 *
 *   1. "tell me a story about the moon in ten sentences": no tools
 *   2. "write a poem about rain": no tools (not the file or weather tools)
 *   3. "tell me a joke" / "read me a bedtime story": no tools
 *   4. still offered: a story to save in a file (file tools), a search for a
 *      story (web_search), the weather (get_weather)
 *   5. end to end: the story is spoken; web_search does not run
 */

import * as fs from 'fs';
import * as os from 'os';
import * as path from 'path';
import { fileURLToPath } from 'url';
import { installFakeTts } from './fakeTts.js';

const skillsDir = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..', 'skills');
const workspace = fs.mkdtempSync(path.join(os.tmpdir(), 'jarvis-creative-'));
for (const dir of ['memory', 'data']) fs.mkdirSync(path.join(workspace, dir), { recursive: true });
process.env['JARVIS_WORKSPACE_ROOT'] = workspace;
process.env['JARVIS_DATA_ROOT'] = workspace;
process.chdir(workspace);

const { registerAllTools } = await import('../core/tools/index.js');
const { SkillLoader } = await import('../core/skillLoader.js');
const { toolRegistryV2 } = await import('../core/toolRegistryV2.js');
const { selectPlanningToolNames } = await import('../core/planningToolSelection.js');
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

const tools = (s: string) => selectPlanningToolNames(s);
console.log('\n=== A story, poem or joke is answered without tools ===\n');

let t = tools('tell me a story about the moon in ten sentences');
ok('1. a story: no tools', t.length === 0, JSON.stringify(t));
t = tools('write a poem about rain');
ok('2. a poem about rain: no tools', t.length === 0, JSON.stringify(t));
t = tools('tell me a joke');
ok('3. a joke: no tools', t.length === 0, JSON.stringify(t));
t = tools('read me a bedtime story');
ok('3. a bedtime story: no tools', t.length === 0, JSON.stringify(t));

t = tools('write a story about the moon and save it in a file called moon.txt');
ok('4. a story to save in a file: file tools offered', t.some((n) => /file/.test(n)), JSON.stringify(t));
t = tools('search the web for a story about the moon');
ok('4. a search for a story: web_search offered', t.includes('web_search'), JSON.stringify(t));
t = tools('what is the weather in london');
ok('4. the weather: get_weather offered', t.includes('get_weather'), JSON.stringify(t));

// End to end: a stand-in model that calls web_search whenever it is offered.
const STORY = 'Once upon a time, the moon kept watch over a quiet sea, sir.';
let searched = 0;
modelRouter.chat = async (req: any) => {
  const offered: string[] = (req.tools ?? []).map((d: any) => d?.function?.name ?? d?.name);
  if (offered.includes('web_search')) {
    return { content: '', tool_calls: [{ id: 'c1', type: 'function', function: { name: 'web_search', arguments: '{"query":"moon tonight"}' } }] } as any;
  }
  return { content: STORY } as any;
};
modelRouter.streamChat = async function* () { yield 'Temperatures drop to 37 degrees tonight, sir.'; } as any;
const search = toolRegistryV2.get('web_search') as any;
search.execute = async () => { searched++; return 'Tonight: partly cloudy, 37 degrees.'; };

const spoken: string[] = [];
installFakeTts(orchestrator, nodeBridge, 5, spoken, true);
await orchestrator.process('tell me a story about the moon', 'voice');
ok('5. the story is spoken', spoken.join(' | ').includes('Once upon a time'), spoken.join(' | '));
ok('5. web_search did not run', searched === 0, `${searched} search(es)`);

console.log(`\n=== Results: ${passed} passed, ${failed} failed ===`);
try { process.chdir(os.tmpdir()); fs.rmSync(workspace, { recursive: true, force: true }); } catch { /* best effort */ }
process.exit(failed > 0 ? 1 : 0);
