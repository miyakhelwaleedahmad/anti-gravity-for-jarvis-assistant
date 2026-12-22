/** Section 5 of tests/serverContainmentTest.ts: real jobs, on Windows only. */
import { spawn, spawnSync, type ChildProcess } from 'child_process';
import * as fs from 'fs';
import { createRequire } from 'module';
import * as path from 'path';
import { startContained } from '../../system/processContainer.js';
import type { JobDriver, ProcessJob } from '../../system/windowsJob.js';
import { replaceDevToolDeps } from '../../tools/devTools.js';
import { handleCount } from './win32.js';

export interface Bench {
  ok(label: string, condition: boolean, detail?: string): void;
  run(args: Record<string, unknown>): Promise<any>;
  project(name: string): string;
  idsOf(dir: string): number[];
  runs(pid: number): boolean;
  until(done: () => boolean | Promise<boolean>, ms: number): Promise<boolean>;
  sleep(ms: number): Promise<unknown>;
  base: string; repo: string; token: string;
  freePort(): Promise<number>;
  evidence(x: any): string;
  driver: JobDriver;
}
interface Row { pid: number; ppid: number; name: string; made: string }

/** The PC's processes, as Windows lists them. */
function table(): Row[] {
  const out = spawnSync('powershell.exe', ['-NoProfile', '-NonInteractive', '-Command',
    'Get-CimInstance Win32_Process | ForEach-Object { "$($_.ProcessId),$($_.ParentProcessId),$($_.Name),$($_.CreationDate.ToFileTimeUtc())" }'], { encoding: 'utf8', windowsHide: true, timeout: 60_000 });
  return out.stdout.split(/\r?\n/).filter(Boolean).map((l) => { const [pid, ppid, name, made] = l.split(','); return { pid: Number(pid), ppid: Number(ppid), name: name ?? '', made: made ?? '' }; });
}

interface Host { child: ChildProcess; dir: string; mode: string; lines: any[]; err: string; ended: Promise<unknown> }

export async function windowsSections(b: Bench): Promise<void> {
  const { ok, run, runs, until, idsOf } = b;
  console.log('\n--- 5. Real jobs ---');
  const bystanders: number[] = [];
  const hosts: Host[] = [];
  const host = async (mode: string, name: string, env: Record<string, string> = {}): Promise<Host> => {
    const dir = b.project(name);
    const child = spawn(process.execPath, ['--import', 'tsx', path.join('tests', 'containment', 'host.ts'), mode, dir, String(await b.freePort()), b.token],
      { cwd: b.repo, env: { ...process.env, ...env }, stdio: ['pipe', 'pipe', 'pipe'], windowsHide: true });
    const h: Host = { child, dir, mode, lines: [], err: '', ended: new Promise((r) => child.once('exit', r)) };
    let text = '';
    child.stdout!.on('data', (d) => { text += d; for (let i; (i = text.indexOf('\n')) >= 0; text = text.slice(i + 1)) { try { h.lines.push(JSON.parse(text.slice(0, i))); } catch { /* a log line */ } } });
    child.stderr!.on('data', (d) => { h.err += d; });
    hosts.push(h);
    return h;
  };
  const ready = (h: Host) => until(() => h.lines.some((l) => l.started || l.error) || h.child.exitCode !== null, 90_000);
  const startedOf = (h: Host) => h.lines.find((l) => l.started);
  const said = (h: Host) => `${JSON.stringify(h.lines).slice(0, 300)} ${h.err.slice(0, 200)}`;

  try {
    // T1, T6, T25 (stop)
    let job: ProcessJob | undefined;
    const spy: JobDriver = { create() { job = b.driver.create(); return job; } };
    const dir = b.project('members');
    const koffiPath = createRequire(import.meta.url).resolve('koffi');
    fs.appendFileSync(path.join(dir, 'server.js'), `
      const koffi = require(${JSON.stringify(koffiPath)}); const k32 = koffi.load('kernel32.dll');
      const create = k32.func('__stdcall', 'CreateProcessW', 'int', ['str16', 'void *', 'void *', 'void *', 'int', 'uint32_t', 'void *', 'str16', 'void *', 'void *']);
      const lastError = k32.func('__stdcall', 'GetLastError', 'uint32_t', []);
      const startup = Buffer.alloc(104); startup.writeUInt32LE(104, 0); const out = Buffer.alloc(24);
      const cmd = Buffer.from('"' + process.execPath + '" -e "setTimeout(() => {}, 240000)" ${b.token}\\0', 'utf16le');
      const made = create(null, cmd, null, null, 0, 0x01000000 | 0x08000000, null, null, startup, out); // CREATE_BREAKAWAY_FROM_JOB | CREATE_NO_WINDOW
      fs.writeFileSync('breakaway.json', JSON.stringify(made ? { pid: out.readUInt32LE(16) } : { error: lastError() }));`);
    const restore = replaceDevToolDeps({ jobDriver: async () => spy });
    let r: any;
    try { r = await run({ action: 'start_server', project: dir, script: 'dev', port: await b.freePort() }); } finally { restore(); }
    ok('(setup) a contained server started', r.success && r.body?.containment === 'job', b.evidence(r).slice(0, 200));
    const ids = [...idsOf(dir), r.body?.pid as number];
    let inside = job?.pids() ?? [];
    ok('5. T1: the server, its child and that child\'s detached child are in the job', ids.every((p) => inside.includes(p)), JSON.stringify({ ids, inside }));
    const away = JSON.parse(fs.readFileSync(path.join(dir, 'breakaway.json'), 'utf8')) as { pid?: number; error?: number };
    ok('5. T6: a process told to break away is refused, or is in the job all the same', away.error === 5 || (!!away.pid && inside.includes(away.pid)), JSON.stringify(away));
    let consoles = table().filter((p) => /conhost/i.test(p.name) && inside.includes(p.ppid));
    console.log(`  (console hosts of the server: ${consoles.map((c) => `${c.pid}${inside.includes(c.pid) ? ' in the job' : ' outside the job'}`).join(', ') || 'none'})`);
    inside = job?.pids() ?? [];
    r = await run({ action: 'stop_server', project: dir });
    ok('5. …a stop ends them all, verified', r.verification?.status === 'verified' && [...inside, away.pid ?? 0].every((p) => !p || !runs(p)), b.evidence(r).slice(0, 200));
    const same = (c: Row) => (rows: Row[]) => rows.some((x) => x.pid === c.pid && x.made === c.made);
    const consolesGone = async () => { let left = consoles; for (let i = 0; i < 4 && left.length; i++) { const now = table(); left = left.filter((c) => same(c)(now)); } return left; };
    ok('5. T25: after a stop no console host of it is left', (await consolesGone()).length === 0);

    // T5, T24, T4 and the control, side by side.
    const [crashed, exits, control, ui] = await Promise.all([host('run', 'crash'), host('run', 'exits'), host('run', 'control', { JARVIS_DEV_CONTAINMENT: 'off' }), host('ui', 'ui')]);
    await Promise.all([crashed, exits, control, ui].map(ready));
    for (const h of [crashed, exits, control, ui]) bystanders.push(...(startedOf(h)?.bystanders ?? []));
    const ready4 = (h: Host, want: string) => startedOf(h)?.started?.containment === want;
    ok('(setup) three hosts started their servers', ready4(crashed, 'job') && ready4(exits, 'job') && ready4(control, 'none'), [crashed, exits, control].filter((h) => !startedOf(h)).map(said).join(' | '));
    const uiStart = startedOf(ui)?.started;
    ok('5. T4: inside an outer job with UI limits: contained all the same, or started and said to be not protected', ui.lines.some((l) => l.outer?.ok) && (uiStart?.containment === 'job'
      || (uiStart?.containment === 'none' && /AssignProcessToJobObject|CreateJobObject/.test(uiStart?.notContained ?? '') && /not protected/.test(uiStart?.check?.evidence ?? ''))), `${uiStart?.containment} ${uiStart?.notContained ?? ''} ${uiStart ? '' : said(ui)}`);

    const tree = { crashed: idsOf(crashed.dir), exits: idsOf(exits.dir), control: idsOf(control.dir), ui: idsOf(ui.dir) };
    const rows = table();
    const under = (roots: number[]) => { const all = new Set(roots); for (let grew = true; grew;) { grew = false; for (const p of rows) if (!all.has(p.pid) && all.has(p.ppid) && p.pid) { all.add(p.pid); grew = true; } } return all; };
    const crashTree = under([startedOf(crashed)?.started?.pid ?? -1]);
    consoles = rows.filter((p) => /conhost/i.test(p.name) && crashTree.has(p.pid));
    ok('(setup) every server and its children run', Object.values(tree).flat().every(runs));
    const at = Date.now();
    crashed.child.kill('SIGKILL'); control.child.kill('SIGKILL');
    await Promise.all([crashed.ended, control.ended]);
    const gone = await until(() => [...tree.crashed, startedOf(crashed)?.started?.pid].every((p) => !runs(p)), 10_000);
    ok('5. T5: JARVIS is ended as in a crash: Windows ends its server and all it started', gone, `${Date.now() - at} ms after the crash`);
    ok('5. T2: …while programs JARVIS started before and after it still run, so none of them had the job\'s handle', startedOf(crashed)!.bystanders.every(runs));
    ok('5. …the same without a job: something is left running (so this test can see a leftover)', tree.control.some(runs), `${tree.control.filter(runs).length} of ${tree.control.length} left`);
    ok('5. T25: after a crash no console host of it is left', (await consolesGone()).length === 0, `${consoles.length} seen before`);
    exits.child.stdin!.write('exit\n');
    await exits.ended;
    ok('5. T24: JARVIS exits normally: its server ends too', await until(() => tree.exits.every((p) => !runs(p)), 10_000));
    ui.child.kill('SIGKILL');
    await ui.ended;
    if (uiStart?.containment === 'job') ok('5. T4: …and there, too, a crash ends the server', await until(() => tree.ui.every((p) => !runs(p)), 10_000));
    // Without a job a detached child is left, as expected: these are this test's own.
    for (const p of [...tree.control, ...tree.ui]) if (runs(p)) process.kill(p);

    // T5b: three times each, all points side by side.
    const points = ['before-assign', 'after-assign', 'after-go'];
    for (let round = 1; round <= 3; round++) {
      const launching = await Promise.all(points.map((m) => host(m, `${m}-${round}`)));
      for (const h of launching) {
        await Promise.race([h.ended, b.sleep(60_000)]);
        const file = path.join(h.dir, 'launcher.pid');
        const launcher = fs.existsSync(file) ? Number(fs.readFileSync(file, 'utf8')) : 0;
        const started = () => (['server.pid'].flatMap((f) => { const p = path.join(h.dir, f); return fs.existsSync(p) ? [Number(fs.readFileSync(p, 'utf8'))] : []; }));
        const clean = !!launcher && h.child.exitCode !== null && await until(() => !runs(launcher) && !started().some(runs), 10_000);
        await b.sleep(300); // a server that had slipped out would write its id by now, and is looked for again at the end by the token
        ok(`5. T5b: a crash ${h.mode.replace('-', ' ')} (${round}): nothing is left`, clean && !started().some(runs) && (h.mode === 'after-go' || started().length === 0), `launcher ${launcher || said(h)}`);
      }
    }

    // T18
    const cycle = async () => {
      const { child, container } = startContained(b.driver, { file: process.execPath, args: ['-e', 'setInterval(() => {}, 1000)', b.token], cwd: b.base });
      child.stdout!.resume(); child.stderr!.resume();
      const over = new Promise((done) => child.once('close', done));
      await b.sleep(20);
      container.terminate();
      const empty = await until(() => container.ended(), 10_000);
      container.close();
      await over;
      return empty;
    };
    for (let i = 0; i < 5; i++) await cycle();
    const first = handleCount();
    let clean = 0;
    for (let i = 0; i < 50; i++) if (await cycle()) clean++;
    await b.sleep(500);
    const last = handleCount();
    ok('5. T18: 50 starts and stops: each job ends empty, and no handles pile up', clean === 50 && last - first < 25, `${clean}/50, handles ${first} then ${last}`);
  } finally {
    for (const p of bystanders) if (runs(p)) process.kill(p);
    for (const h of hosts) if (h.child.exitCode === null && h.child.signalCode === null) h.child.kill('SIGKILL');
  }
}
