/**
 * scripts/measureJarvis.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * Phase 1 of the Rust brain: the numbers the new brain is held against.
 *
 *   pnpm run measure            JARVIS runs: what all its parts use while nobody speaks to it (3 minutes).
 *                               JARVIS does not run: its brain is started from a copy in an empty folder,
 *                               three times, and measured: start, rest, ten questions, a memory search, stop.
 *   pnpm run measure -- 10      with 10 minutes of rest instead of 3
 *
 * It only looks and counts. The copy has a stand-in for the model (so its time
 * does not count and nothing is paid), invented facts, no voice, no window and
 * no .env. Nothing of the owner is read, changed or written down: a process is
 * recognised by its command line, but only its kind is kept.
 *
 * The result is shown and kept in data/measure/. Another brain is measured the
 * same way with JARVIS_BRAIN_UNDER_TEST (tests/record/outside.ts).
 */

import { execFileSync } from 'child_process';
import * as fs from 'fs';
import * as net from 'net';
import * as os from 'os';
import * as path from 'path';
import { fileURLToPath } from 'url';
import { Outside } from '../tests/record/outside.js';

const REPO = path.join(path.dirname(fileURLToPath(import.meta.url)), '..');
const MINUTES = Math.max(0.2, Number(process.argv.slice(2).find((a) => /^[\d.]+$/.test(a)) ?? 3));
const RUNS = 3;
const sleep = (ms: number) => new Promise<void>((r) => { setTimeout(r, ms); });
const round = (n: number, to = 1) => Math.round(n * 10 ** to) / 10 ** to;
const middle = (list: number[]) => [...list].sort((a, b) => a - b)[Math.floor((list.length - 1) / 2)] ?? NaN;

interface Process { pid: number; parent: number; name: string; line: string; mb: number; ownMb: number; cpuMs: number }
function processes(): Process[] {
  if (process.platform === 'win32') {
    const out = execFileSync('powershell', ['-NoProfile', '-Command',
      'Get-CimInstance Win32_Process | Select-Object ProcessId,ParentProcessId,Name,CommandLine,WorkingSetSize,PrivatePageCount,KernelModeTime,UserModeTime | ConvertTo-Json -Compress'],
    { maxBuffer: 64 * 1024 * 1024, windowsHide: true }).toString('utf8');
    return (JSON.parse(out) as Record<string, any>[]).map((p) => ({
      pid: p['ProcessId'], parent: p['ParentProcessId'], name: String(p['Name'] ?? ''), line: String(p['CommandLine'] ?? ''),
      mb: Number(p['WorkingSetSize']) / 1048576, ownMb: Number(p['PrivatePageCount']) / 1048576, cpuMs: (Number(p['KernelModeTime']) + Number(p['UserModeTime'])) / 10_000,
    }));
  }
  return fs.readdirSync('/proc').filter((d) => /^\d+$/.test(d)).flatMap((d) => {
    try {
      const stat = fs.readFileSync(`/proc/${d}/stat`, 'utf8');
      const f = stat.slice(stat.lastIndexOf(')') + 2).split(' ');
      const status = fs.readFileSync(`/proc/${d}/status`, 'utf8');
      const kb = (name: string) => Number(new RegExp(`^${name}:\\s+(\\d+)`, 'm').exec(status)?.[1] ?? 0);
      return [{ pid: Number(d), parent: Number(f[1]), name: stat.slice(stat.indexOf('(') + 1, stat.lastIndexOf(')')), line: fs.readFileSync(`/proc/${d}/cmdline`, 'utf8').replace(/\0/g, ' '), mb: kb('VmRSS') / 1024, ownMb: kb('RssAnon') / 1024, cpuMs: (Number(f[11]) + Number(f[12])) * 10 }];
    } catch { return []; } // it ended meanwhile
  });
}

/** What a process of JARVIS is. */
function kind(p: Process): string {
  const script = /([A-Za-z_]+)\.py\b/.exec(p.line)?.[1];
  if (/^python/i.test(p.name) || script) return `Python: ${script ?? 'helper'}`;
  if (/jarvis-interface/i.test(p.name)) return 'the window';
  if (/jarvis-mind/i.test(p.name)) return 'the mind';
  if (/jarvis-camera/i.test(p.name)) return 'the camera';
  if (/^(?:node|tsx|MainThread)/i.test(p.name)) return 'the brain (Node)';
  if (/^(?:powershell|pwsh|conhost)/i.test(p.name)) return 'PowerShell';
  if (/chrome/i.test(p.name)) return "JARVIS's Chrome";
  return p.pid && /jarvis-brain/i.test(p.name) ? 'the brain (Rust)' : 'other';
}
function family(all: Process[], roots: number[]): Process[] {
  const ids = new Set(roots);
  for (let grew = true; grew;) { grew = false; for (const p of all) if (!ids.has(p.pid) && ids.has(p.parent)) { ids.add(p.pid); grew = true; } }
  return all.filter((p) => ids.has(p.pid));
}

interface Use { [kind: string]: { memoryMb: number; ownMemoryMb: number; cpuPercentOfOneCore: number } }
/** Memory now, and processor time over `minutes`, of a family of processes, by kind. */
async function atRest(roots: () => number[], minutes: number): Promise<Use> {
  const before = new Map(family(processes(), roots()).map((p) => [p.pid, p.cpuMs]));
  const from = performance.now();
  await sleep(minutes * 60_000);
  const seconds = (performance.now() - from) / 1000;
  const use: Use = {};
  for (const p of family(processes(), roots())) {
    if (p.pid === process.pid) continue;
    const u = use[kind(p)] ??= { memoryMb: 0, ownMemoryMb: 0, cpuPercentOfOneCore: 0 };
    u.memoryMb += p.mb; u.ownMemoryMb += p.ownMb; u.cpuPercentOfOneCore += (p.cpuMs - (before.get(p.pid) ?? 0)) / 10 / seconds;
  }
  for (const u of Object.values(use)) { u.memoryMb = round(u.memoryMb, 0); u.ownMemoryMb = round(u.ownMemoryMb, 0); u.cpuPercentOfOneCore = round(u.cpuPercentOfOneCore, 2); }
  return use;
}
function show(use: Use): void {
  for (const [name, u] of Object.entries(use).sort((a, b) => b[1].memoryMb - a[1].memoryMb)) console.log(`  ${name.padEnd(26)}${String(u.memoryMb).padStart(6)} MB   processor ${u.cpuPercentOfOneCore.toFixed(2)} % of one core`);
  console.log(`  ${'together'.padEnd(26)}${String(Object.values(use).reduce((n, u) => n + u.memoryMb, 0)).padStart(6)} MB   processor ${Object.values(use).reduce((n, u) => n + u.cpuPercentOfOneCore, 0).toFixed(2)} % of one core`);
}

/** Ten questions: fixed commands, answers of a model, and one that searches the memory. */
const QUESTIONS: Array<{ say: string; model?: Array<string | { tools: Array<[string, Record<string, unknown>]> }> }> = [
  { say: 'hello' }, { say: 'who are you' }, { say: 'thank you' }, { say: 'how are you' }, { say: 'list your tools' },
  { say: 'why is the sky blue', model: ['Because blue light is scattered more, sir.'] }, { say: 'why is water wet', model: ['It clings to things, sir.'] }, { say: 'explain what a loop is', model: ['A loop repeats steps, sir.'] },
  { say: 'what do you know about my garden', model: [{ tools: [['search_memory', { query: 'garden' }]] }] }, { say: 'what do you know about my budget', model: [{ tools: [['search_memory', { query: 'budget' }]] }] },
];
const WORDS = ['python', 'project', 'meeting', 'coffee', 'invoice', 'client', 'laptop', 'music', 'report', 'server', 'backup', 'family', 'travel', 'budget', 'recipe', 'garden', 'friday', 'notes'];

async function measureCopy(run: number): Promise<Record<string, unknown>> {
  const folder = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'jarvis-measure-')));
  const o = new Outside(folder);
  try {
    await o.start((copy) => {
      const now = Date.now();
      fs.mkdirSync(path.join(copy, 'memory'), { recursive: true });
      const longTerm = Array.from({ length: 500 }, (_, i) => ({ id: `f${i}`, fact: `The ${WORDS[i % 18]} ${WORDS[(i * 7 + 3) % 18]} is number ${i}`, source: 'conversation', timestamp: now, importance: 5, lastAccessed: now, accessCount: 0, confidence: 0.8, version: 1, origin: 'user' }));
      fs.writeFileSync(path.join(copy, 'memory', 'jarvis_memory.json'), JSON.stringify({ shortTerm: [], longTerm, sessionId: 'measure' }));
    });
    await o.comes('wakeword');
    const portMs = performance.now() - o.startedAt;
    await o.comes('tts'); await o.comes('stt');
    await o.until('the first words', () => o.told.tts.length > 0, 90_000);
    const answers: Record<string, number> = {};
    for (const q of QUESTIONS) {
      const times: number[] = [];
      for (let i = 0; i < 3; i++) {
        await o.quiet(800);
        o.told.tts = [];
        Object.assign(o.model, { replies: [...(q.model ?? [])], thinks: 0 });
        const from = performance.now();
        const heard = o.nextWords();
        o.hears(q.say);
        await Promise.race([heard, sleep(20_000)]);
        times.push(performance.now() - from);
      }
      answers[q.say] = round(middle(times));
    }
    await o.quiet(800);
    const rest = await atRest(() => [o.pid], run === 1 ? MINUTES : 0.2);
    // The voice programs of the copy only wait: their size says nothing about the real ones.
    for (const name of Object.keys(rest)) if (name.startsWith('Python: ')) delete rest[name];
    const stopFrom = performance.now();
    o.type('exit');
    const code = await o.ended(60_000);
    return { readyMs: round(portMs, 0), answersMs: answers, rest, stopMs: round(performance.now() - stopFrom, 0), exitCode: code };
  } finally {
    await o.stop();
    for (let i = 0; i < 20; i++) { try { fs.rmSync(folder, { recursive: true, force: true }); break; } catch { await sleep(300); } } // Windows: still in use
  }
}

const listens = (port: number) => new Promise<boolean>((resolve) => { const s = net.connect(port, '127.0.0.1', () => { s.destroy(); resolve(true); }); s.on('error', () => resolve(false)); });

const pc = { system: `${os.type()} ${os.release()}`, processor: os.cpus()[0]?.model.trim(), cores: os.cpus().length, memoryGb: round(os.totalmem() / 2 ** 30), node: process.version };
const result: Record<string, unknown> = { at: new Date().toISOString(), pc };
console.log(`\n${pc.processor}, ${pc.cores} cores, ${pc.memoryGb} GB, ${pc.system}\n`);
if (await listens(Number(process.env['BRIDGE_PORT'] ?? 9000))) {
  console.log(`JARVIS is running. I look at all its parts for ${MINUTES} minutes. Please do not speak to it.\n`);
  const roots = () => processes().filter((p) => p.pid !== process.pid && ((/^(?:node|MainThread)/i.test(p.name) && /\bjarvis\.ts\b/.test(p.line)) || /^jarvis-(?:interface|mind|brain)/i.test(p.name))).map((p) => p.pid);
  if (!roots().length) { console.log('Something answers on its port, but I find no JARVIS. Nothing was measured.'); process.exit(1); }
  result['running'] = await atRest(roots, MINUTES);
  show(result['running'] as Use);
  console.log('\nNow close JARVIS (type exit in its window) and run this once more.');
} else {
  const program = process.env['JARVIS_BRAIN_UNDER_TEST'];
  console.log(`JARVIS is not running. I start ${program ? `another brain (${program})` : 'its brain'} from a copy, ${RUNS} times. This takes about ${Math.ceil(MINUTES + 6)} minutes; please leave the PC alone.\n`);
  const runs: Record<string, any>[] = [];
  for (let run = 1; run <= RUNS; run++) {
    const r = await measureCopy(run);
    runs.push(r);
    console.log(`  run ${run}: ready after ${r['readyMs']} ms, an answer in ${middle(Object.values(r['answersMs'] as Record<string, number>))} ms, stopped in ${r['stopMs']} ms${r['exitCode'] === 0 ? '' : ` (end: ${r['exitCode']})`}`);
  }
  result['copy'] = { program: program ?? 'today\'s brain', runs };
  console.log('\nAt rest:'); show(runs[0]!['rest']);
  console.log('\nFrom the last word heard to the first word said, without the model\'s own time:');
  for (const { say } of QUESTIONS) console.log(`  ${say.padEnd(36)}${String(middle(runs.map((r) => r['answersMs'][say]))).padStart(8)} ms`);
}
const file = path.join(REPO, 'data', 'measure', `${new Date().toISOString().replace(/[:.]/g, '-')}.json`);
fs.mkdirSync(path.dirname(file), { recursive: true });
fs.writeFileSync(file, JSON.stringify(result, null, 2));
console.log(`\nKept in ${path.relative(REPO, file)}`);
process.exit(0);
