/**
 * tests/serviceStatusFreshnessTest.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * The service status JARVIS answers with is fresh at start (Problem 1,
 * owner-approved 2026-12-10).
 *
 * On the owner's PC "Redis, vector memory and the voice services are
 * offline" was said 18 s and 26 s after start, while all were up: the only
 * service check had run 0.5 s after start, before any of them was ready, and
 * the next was 60 s later (JARVIS_SERVICES_POLL_MS). The snapshot carried no
 * time, so it was read as current. Vector memory still loading its model was
 * called "offline".
 *
 *   1. during the first minute the services are checked again every few
 *      seconds, so a question at 18 s gets what is up then; after that the
 *      normal interval applies (no extra checks)
 *   2. the snapshot says when it was checked and how old it is
 *   3. vector memory: ready = online, loading = loading, failed or no answer =
 *      offline (from /liveness, which answers while the model loads)
 *
 * A stand-in probe; no service, port or process.
 */

import * as fs from 'fs';
import * as os from 'os';
import * as path from 'path';

const workspace = fs.mkdtempSync(path.join(os.tmpdir(), 'jarvis-service-status-'));
fs.mkdirSync(path.join(workspace, 'data', 'runtime'), { recursive: true });
process.env['JARVIS_DATA_ROOT'] = workspace;

const { SystemStateObserver } = await import('../perception/systemStateObserver.js');
const services = await import('../perception/jarvisServiceState.js') as Record<string, unknown>;

let passed = 0;
let failed = 0;
function ok(label: string, condition: boolean, detail = ''): void {
  if (condition) { console.log(`  PASS: ${label}${detail ? ` (${detail})` : ''}`); passed++; }
  else { console.error(`  FAIL: ${label}${detail ? ` (${detail})` : ''}`); failed++; }
}
const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));

console.log('\n=== Fresh service status at start ===\n');

const DOWN = { redis: 'offline', vectorMemory: 'offline', nodeBridge: 'offline', stt: 'disconnected', tts: 'disconnected', wakeword: 'disconnected', vision: 'disconnected' };
const UP = { redis: 'online', vectorMemory: 'online', nodeBridge: 'online', stt: 'connected', tts: 'connected', wakeword: 'connected', vision: 'connected' };

// 1 and 2. The observer, with times scaled down: normal interval 60 s, start-up checks every 40 ms for 400 ms.
{
  const t0 = Date.now();
  let probes = 0;
  const probe = async () => { probes++; return (Date.now() - t0 > 100 ? UP : DOWN) as any; };
  const obs = new (SystemStateObserver as any)({
    jarvisServicesIntervalMs: 60_000, activeWindowIntervalMs: 60_000, openAppsIntervalMs: 60_000, chromeTabsIntervalMs: 60_000,
    systemStatsIntervalMs: 60_000, writeIntervalMs: 60_000, windowsFirstPollDelayMs: 60_000,
    servicesStartupPollMs: 40, servicesStartupWindowMs: 400,
  }, { probeServices: probe });
  // Only the service checks run: the other probes would touch the PC.
  for (const m of ['pollWindowsState', 'pollChromeState', 'pollSystemStats', 'writeStateToFile']) (obs as any)[m] = async () => {};
  obs.start();
  await sleep(30);
  ok('1. right after start the services are not up yet (as on the PC)', obs.getState().jarvisServices?.redis === 'offline', JSON.stringify(obs.getState().jarvisServices));
  await sleep(250);
  const s = obs.getState();
  ok('1. a question a moment later gets the services that are up then, not the first check', s.jarvisServices?.redis === 'online' && s.jarvisServices?.stt === 'connected', JSON.stringify(s.jarvisServices));
  ok('2. the snapshot says when it was checked', typeof s.jarvisServices?.checkedAt === 'string' && !Number.isNaN(Date.parse(s.jarvisServices.checkedAt)), String(s.jarvisServices?.checkedAt));
  ok('2. and how old it is, in seconds', typeof s.jarvisServices?.ageSeconds === 'number' && s.jarvisServices.ageSeconds >= 0 && s.jarvisServices.ageSeconds < 5, String(s.jarvisServices?.ageSeconds));
  await sleep(300);
  const afterWindow = probes;
  await sleep(250);
  ok('1. after the first minute (here 400 ms) the extra checks stop', probes === afterWindow, `${afterWindow} → ${probes}`);
  obs.stop();
}

// 3. Vector memory's state.
{
  const fn = services['vectorStatusFrom'] as ((body: unknown) => string) | undefined;
  ok('3. vectorStatusFrom() exists', typeof fn === 'function');
  if (typeof fn === 'function') {
    ok('3. model ready → online', fn({ status: 'alive', model_ready: true, model_state: 'ready' }) === 'online');
    ok('3. model loading → loading, not offline', fn({ status: 'alive', model_ready: false, model_state: 'loading' }) === 'loading');
    ok('3. model failed → offline', fn({ status: 'alive', model_ready: false, model_state: 'failed' }) === 'offline');
    ok('3. no answer → offline', fn(undefined) === 'offline');
  }
}

try { fs.rmSync(workspace, { recursive: true, force: true }); } catch { /* Windows: still in use */ }
console.log(`\n=== Results: ${passed} passed, ${failed} failed ===`);
process.exit(failed > 0 ? 1 : 0);
