/**
 * tests/fallbackArgsTest.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * Owner's PC, 2026-11-29: the weather for a place Open-Meteo does not know was
 * answered "web search requires a query argument". A fallback tool ran with the
 * primary's arguments (core/toolRegistryV2.ts executeWithFallbacks): get_weather
 * takes `location`, its fallback web_search needs `query`, so the fallback
 * always failed and its error hid the real one. Run record:
 * ai_workflows/runs/2026-11-29_fallback-missing-args/.
 *
 *   1. get_weather for an unknown place: the place-not-found error is returned,
 *      web_search is not called
 *   2. a fallback missing a required argument is left out; the next fallback
 *      that gets what it needs still runs
 *   3. a fallback that gets its required arguments runs as before
 *   4. a call whose primary succeeds says nothing about fallbacks (the
 *      "not used" line printed on every get_weather call on the owner's PC)
 *
 * Open-Meteo is a stand-in (fetch is replaced); the other tools are stand-ins
 * registered here. No network.
 */
import * as fs from 'fs';
import * as os from 'os';
import * as path from 'path';
import { fileURLToPath } from 'url';

const here = path.dirname(fileURLToPath(import.meta.url));
const skillsDir = path.join(path.resolve(here, '..'), 'skills');
const workspace = fs.mkdtempSync(path.join(os.tmpdir(), 'jarvis-fallback-args-'));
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

// Open-Meteo stand-in: the geocoder knows no place.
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

// Count web_search calls without running it.
const webSearch = (toolRegistryV2 as any).tools.get('web_search');
let webSearchCalls = 0;
webSearch.execute = async () => { webSearchCalls++; return 'Web results.'; };

const calls: string[] = [];
const meta = { category: 'SYSTEM', risk: 0, reversible: 'yes', external: 'none', effect: 'Test stand-in.', output: { format: 'text', description: 'Text' } };
const stand = (name: string, inputSchema: Record<string, unknown>, fallbacks: string[], reply: string) => toolRegistryV2.register({
  name, description: `Test stand-in ${name}.`, riskLevel: 'low', meta, inputSchema, fallbacks,
  async execute() { calls.push(name); return reply; },
} as any);
stand('test_fb_needs_query', { query: { type: 'string', description: 'q', required: true } }, [], 'needs-query answered');
stand('test_fb_any', { note: { type: 'string', description: 'n', required: false } }, [], 'any answered');
stand('test_fb_primary', { location: { type: 'string', description: 'l', required: true } }, ['test_fb_needs_query', 'test_fb_any'], 'Error: primary failed for its own reason.');
stand('test_fb_primary_ok', { location: { type: 'string', description: 'l', required: true } }, ['test_fb_needs_query'], 'primary answered');
stand('test_fb_primary_q', { query: { type: 'string', description: 'q', required: true } }, ['test_fb_needs_query'], 'Error: primary_q failed.');

console.log('\n=== A fallback is not run without the arguments it needs ===\n');

console.log('--- 1. get_weather for an unknown place ---');
{
  webSearchCalls = 0;
  const r = await toolRegistryV2.execute('get_weather', { location: 'Atlantis' });
  ok('1. the place-not-found error is returned', /could not find location/i.test(r.output) && /Atlantis/.test(r.output), r.output);
  ok('1. not the web_search argument error', !/requires a query/i.test(r.output), r.output);
  ok('1. web_search is not called', webSearchCalls === 0, `${webSearchCalls} call(s)`);
  ok('1. the call is a failure, not a fallback success', r.success === false && !r.fromFallback, JSON.stringify({ success: r.success, fromFallback: r.fromFallback }));
}

console.log('\n--- 2. A fallback missing a required argument is left out ---');
{
  calls.length = 0;
  const r = await toolRegistryV2.execute('test_fb_primary', { location: 'x' });
  ok('2. the fallback that needs "query" is not run', !calls.includes('test_fb_needs_query'), calls.join(' → '));
  ok('2. the next fallback, which gets what it needs, runs', calls.includes('test_fb_any') && r.success && r.output === 'any answered' && r.fromFallback === 'test_fb_any', `${calls.join(' → ')}; ${r.output}`);
}

console.log('\n--- 3. A fallback that gets its arguments runs as before ---');
{
  calls.length = 0;
  const r = await toolRegistryV2.execute('test_fb_primary_q', { query: 'x' });
  ok('3. it runs and answers', calls.join(',') === 'test_fb_primary_q,test_fb_needs_query' && r.success && r.output === 'needs-query answered', `${calls.join(' → ')}; ${r.output}`);
}

console.log('\n--- 4. A primary that succeeds says nothing about fallbacks ---');
{
  const warned: string[] = [];
  const realWarn = console.warn;
  console.warn = (...a: unknown[]) => { warned.push(a.map(String).join(' ')); };
  let r;
  try { r = await toolRegistryV2.execute('test_fb_primary_ok', { location: 'x' }); } finally { console.warn = realWarn; }
  ok('4. the primary answers', r.success && r.output === 'primary answered', r.output);
  ok('4. no "not used" line for its fallback', !warned.some((w) => /not used/.test(w)), warned.join(' | ') || 'nothing printed');
}

console.log(`\n=== Results: ${passed} passed, ${failed} failed ===`);
try { fs.rmSync(workspace, { recursive: true, force: true, maxRetries: 3, retryDelay: 200 }); } catch { /* Windows: still in use */ }
process.exit(failed > 0 ? 1 : 0);
