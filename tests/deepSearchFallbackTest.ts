/**
 * tests/deepSearchFallbackTest.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * deep_search takes `topic`; its fallback web_search needs `query`. Since
 * 2026-11-29 a fallback without its required arguments is left out, so when
 * deep_search failed, web_search was never tried. Run record:
 * ai_workflows/runs/2026-11-30_deep-search-fallback-query/.
 *
 *   1. deep_search fails: web_search runs with the topic as its query, and
 *      its answer is returned
 *   2. a call that already has a query keeps it (no overwrite)
 *   3. get_weather is unchanged: no mapping, web_search not run
 *
 * The real skills are loaded; deep_search, web_search and fetch are stand-ins.
 */
import * as fs from 'fs';
import * as os from 'os';
import * as path from 'path';
import { fileURLToPath } from 'url';

const here = path.dirname(fileURLToPath(import.meta.url));
const skillsDir = path.join(path.resolve(here, '..'), 'skills');
const workspace = fs.mkdtempSync(path.join(os.tmpdir(), 'jarvis-deep-search-fb-'));
for (const dir of ['memory', 'data']) fs.mkdirSync(path.join(workspace, dir), { recursive: true });
process.env['JARVIS_WORKSPACE_ROOT'] = workspace;
process.env['JARVIS_DATA_ROOT'] = workspace;
process.chdir(workspace);

let passed = 0;
let failed = 0;
function ok(label: string, condition: boolean, detail = ''): void {
  if (condition) { console.log(`  PASS: ${label}${detail ? ` (${detail})` : ''}`); passed++; }
  else { console.error(`  FAIL: ${label}${detail ? ` (${detail})` : ''}`); failed++; }
}

const json = (body: unknown) => new Response(JSON.stringify(body), { status: 200, headers: { 'Content-Type': 'application/json' } });
globalThis.fetch = (async (input: any) => {
  const url = String(input?.url ?? input);
  if (url.includes('geocoding-api.open-meteo.com')) return json({ results: [] });
  throw new Error(`stand-in fetch: no network in this test (${url})`);
}) as typeof fetch;

const { registerAllTools } = await import('../core/tools/index.js');
const { SkillLoader } = await import('../core/skillLoader.js');
const { toolRegistryV2 } = await import('../core/toolRegistryV2.js');
registerAllTools();
await new SkillLoader(skillsDir).loadSkills();

const tools = (toolRegistryV2 as any).tools;
const webCalls: Record<string, unknown>[] = [];
tools.get('web_search').execute = async (args: Record<string, unknown>) => { webCalls.push(args); return `Web results for ${String(args['query'])}.`; };
tools.get('deep_search').execute = async () => 'Error: deep search could not reach any source.';

console.log('\n=== deep_search falls back to web_search with its topic ===\n');

console.log('--- 1. deep_search fails ---');
{
  webCalls.length = 0;
  const r = await toolRegistryV2.execute('deep_search', { topic: 'history of Pakistan' });
  ok('1. web_search ran', webCalls.length === 1, `${webCalls.length} call(s)`);
  ok('1. with the topic as its query', webCalls[0]?.['query'] === 'history of Pakistan', JSON.stringify(webCalls[0]));
  ok('1. its answer is returned', r.success && /Web results for history of Pakistan/.test(r.output), `${r.tool}: ${r.output}`);
}

console.log('\n--- 2. A query already given is kept ---');
{
  webCalls.length = 0;
  await toolRegistryV2.execute('deep_search', { topic: 'history of Pakistan', query: 'Pakistan 1947' });
  ok('2. the given query is not overwritten', webCalls[0]?.['query'] === 'Pakistan 1947', JSON.stringify(webCalls[0]));
}

console.log('\n--- 3. get_weather is unchanged ---');
{
  webCalls.length = 0;
  const r = await toolRegistryV2.execute('get_weather', { location: 'Atlantis' });
  ok('3. web_search is not run for an unknown place', webCalls.length === 0 && /could not find location/i.test(r.output), r.output);
}

console.log(`\n=== Results: ${passed} passed, ${failed} failed ===`);
process.exit(failed > 0 ? 1 : 0);
