/**
 * tests/windowsFirstPollDelayTest.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * Owner's PC, 2026-11-30: the first PowerShell window query took 1.4 s with
 * JARVIS closed, but over 15 s during `pnpm start` ("PS query timed out after
 * 15000ms"; once "has not finished a query in 30s — restarting the session"),
 * because it ran while Whisper, the voice and the vector model were loading.
 * Run record: ai_workflows/runs/2026-11-30_ps-first-query-timeout/.
 *
 *   1. the background window poll starts only after
 *      JARVIS_WINDOWS_FIRST_POLL_DELAY_MS (default 30 s)
 *   2. the other background polls (Chrome, services, system) start at once
 *   3. after the delay the window poll runs, and keeps its interval
 *
 * Stand-in poll functions; nothing is read from Windows.
 */
import fs from 'fs';
import os from 'os';
import path from 'path';

process.env['JARVIS_DATA_ROOT'] = fs.mkdtempSync(path.join(os.tmpdir(), 'jarvis-firstpoll-'));
const { SystemStateObserver } = await import('../perception/systemStateObserver.js');

let passed = 0;
let failed = 0;
function ok(label: string, condition: boolean, detail = ''): void {
  if (condition) { console.log(`  PASS: ${label}${detail ? ` (${detail})` : ''}`); passed++; }
  else { console.error(`  FAIL: ${label}${detail ? ` (${detail})` : ''}`); failed++; }
}
const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));

console.log('\n=== The first window poll waits for start-up ===\n');

ok('the default delay is 30 s', (new SystemStateObserver() as any).config.windowsFirstPollDelayMs === 30_000,
  String((new SystemStateObserver() as any).config.windowsFirstPollDelayMs));

const obs = new SystemStateObserver({
  activeWindowIntervalMs: 50,
  chromeTabsIntervalMs: 60_000,
  jarvisServicesIntervalMs: 60_000,
  systemStatsIntervalMs: 60_000,
  writeIntervalMs: 60_000,
  windowsFirstPollDelayMs: 400,
} as any) as any;
const count = { windows: 0, chrome: 0, services: 0 };
obs.pollWindowsState = async () => { count.windows++; };
obs.pollChromeState = async () => { count.chrome++; };
obs.pollJarvisServices = async () => { count.services++; };
obs.start();

await sleep(250);
ok('1. no window poll during the delay (several intervals passed)', count.windows === 0, `${count.windows} poll(s) in 250 ms`);
ok('2. the other polls ran at once', count.chrome >= 1 && count.services >= 1, `chrome ${count.chrome}, services ${count.services}`);

await sleep(450);
ok('3. after the delay the window poll runs, every interval', count.windows >= 3, `${count.windows} poll(s) by 700 ms`);

obs.stop();
console.log(`\n=== Results: ${passed} passed, ${failed} failed ===`);
process.exit(failed > 0 ? 1 : 0);
