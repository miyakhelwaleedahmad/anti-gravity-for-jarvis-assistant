/**
 * tests/record/recorder.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * Phase 1 of the Rust brain (docs/implementation/JARVIS_RUST_BRAIN.md): what
 * today's brain decides for fixed inputs, as plain files any language can read
 * (tests/recordings/). The brain in Rust is held against the same files.
 *
 * One line of JSON for each input: { "in": …, "out": … }. Folders that differ
 * from PC to PC are written as <work>, <home> and <tmp>, clock times as <time>.
 *
 *   npx tsx tests/brainRecordingsTest.ts            compare
 *   npx tsx tests/brainRecordingsTest.ts --record   write the files anew (only for an intended change)
 *   npx tsx tests/brainOutsideTest.ts               the same for the whole program, from outside
 */

import * as fs from 'fs';
import * as os from 'os';
import * as path from 'path';
import { fileURLToPath } from 'url';
import { isDeepStrictEqual } from 'util';

/** The network as it is, for a recording that needs a server on this PC. */
export const realFetch = globalThis.fetch;

export const FOLDER = path.join(path.dirname(fileURLToPath(import.meta.url)), '..', 'recordings');

export interface Recording {
  /** The file name without .jsonl. */
  name: string;
  /** What it says about JARVIS, for the README and the report. */
  about: string;
  /** Answers that hold for Windows only (its paths and rules): not compared elsewhere. */
  windowsOnly?: boolean;
  /** Why it cannot be compared on this PC, if it cannot. */
  notHere?(): string | undefined;
  cases(): Promise<Case[]> | Case[];
}
export interface Case { in: unknown; out: unknown }

/** The day the recordings were made. "What is the date" must have the same answer on every day. */
const THAT_DAY = Date.UTC(2026, 11, 28, 12, 0, 0);

/** From here on the clock of this program stands at that day, and runs on. */
function onThatDay(): void {
  const Real = globalThis.Date;
  const clock = Real.now;
  const back = clock() - THAT_DAY;
  const now = () => clock() - back;
  Real.now = now;
  globalThis.Date = new Proxy(Real, {
    construct: (target, args, self) => Reflect.construct(target, args.length ? args : [now()], self) as Date,
    apply: (target) => new target(now()).toString(),
  });
}

/** A workspace of its own, before anything of JARVIS is loaded. */
export function ownWorkspace(): string {
  onThatDay();
  const work = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'jarvis-rec-')));
  for (const dir of ['memory', 'data', 'projects']) fs.mkdirSync(path.join(work, dir), { recursive: true });
  // Settings of the PC this runs on must not change an answer.
  for (const name of Object.keys(process.env)) if (name === 'GITHUB_TOKEN' || (name !== 'JARVIS_BRAIN_UNDER_TEST' && /^(?:JARVIS|GEMINI|GROQ|ANTHROPIC|OPENROUTER|REDIS|NEO4J|SERPER|YOUTUBE|VISION|LLM)_/.test(name))) delete process.env[name];
  Object.assign(process.env, {
    JARVIS_WORKSPACE_ROOT: work, JARVIS_DATA_ROOT: work, JARVIS_PROJECT_DIRS: path.join(work, 'projects'),
    TZ: 'UTC', REDIS_URL: 'redis://127.0.0.1:1', REDIS_PORT: '1',
    JARVIS_LLM_PROVIDER: 'gemini', GEMINI_API_KEY: 'not-a-key', JARVIS_BRAIN_MODEL: 'brain-model', JARVIS_FAST_MODEL: 'fast-model',
    JARVIS_OBSIDIAN_VAULT: '', LOCALAPPDATA: path.join(work, 'local'),
  });
  // Nothing leaves this PC: no model is asked, no page read.
  globalThis.fetch = async () => { throw new Error('fetch failed: the recorder has no network'); };
  return work;
}

const escaped = (s: string) => s.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');

/** What differs from PC to PC and from minute to minute, by name. */
export function plain(value: unknown, work: string): unknown {
  const places: Array<[string, string]> = ([[work, '<work>'], [fs.realpathSync(os.tmpdir()), '<tmp>'], [os.tmpdir(), '<tmp>'], [os.homedir(), '<home>']] as Array<[string, string]>)
    .sort((a, b) => b[0].length - a[0].length);
  const text = (s: string): string => {
    let t = s;
    for (const [place, name] of places) t = t.replace(new RegExp(escaped(place), process.platform === 'win32' ? 'gi' : 'g'), name);
    return t.replace(/\b\d{1,2}:\d{2}(?::\d{2})?(?: ?[AP]M)?\b/g, '<time>');
  };
  const walk = (v: unknown): unknown => {
    if (typeof v === 'string') return text(v);
    if (Array.isArray(v)) return v.map(walk);
    if (v instanceof Map) return walk([...v]);
    if (v instanceof Set) return walk([...v]);
    if (v && typeof v === 'object') return Object.fromEntries(Object.entries(v).filter(([, x]) => x !== undefined && typeof x !== 'function').map(([k, x]) => [k, walk(x)]));
    return v;
  };
  return walk(value);
}

/** The placeholders of an input, put in for the call. */
export function here<T>(value: T, work: string): T {
  const put = (s: string) => s.replace(/<work>/g, work).replace(/<tmp>/g, os.tmpdir()).replace(/<home>/g, os.homedir());
  const walk = (v: unknown): unknown => (typeof v === 'string' ? put(v) : Array.isArray(v) ? v.map(walk) : v && typeof v === 'object' ? Object.fromEntries(Object.entries(v).map(([k, x]) => [k, walk(x)])) : v);
  return walk(value) as T;
}

export const fileOf = (r: Recording) => path.join(FOLDER, `${r.name}.jsonl`);
export const line = (c: Case) => JSON.stringify({ in: c.in, out: c.out });

/** An answer, or that it threw: that is an answer too. */
export async function answer(fn: () => unknown): Promise<unknown> {
  try { return (await fn()) ?? null; } catch (e) { return { threw: (e as Error).message }; }
}

/** Compares each recording with its file, or writes it (`--record`), all of them or the one named. Returns the exit code. */
export async function compare(title: string, recordings: Recording[], say: (line: string) => void): Promise<number> {
  const record = process.argv.includes('--record');
  const only = process.argv.slice(2).find((a) => !a.startsWith('--'));
  let passed = 0;
  let failed = 0;
  say(`\n=== ${title} ===\n`);
  for (const r of recordings) {
    if (only && r.name !== only) continue;
    if (r.windowsOnly && process.platform !== 'win32') { say(`  ${r.name}: for Windows only, not compared here`); continue; }
    const missing = r.notHere?.();
    if (missing) { say(`  ${r.name}: not compared, ${missing}`); continue; }
    const now = (await r.cases()).map(line);
    if (record) {
      fs.writeFileSync(fileOf(r), `${now.join('\n')}\n`);
      say(`  recorded ${now.length} for ${r.name}`);
      continue;
    }
    const then = fs.existsSync(fileOf(r)) ? fs.readFileSync(fileOf(r), 'utf8').trimEnd().split(/\r?\n/) : [];
    // The order of the fields says nothing: another brain writes them in its own.
    const same = (a: string, b?: string) => a === b || (!!b && isDeepStrictEqual(JSON.parse(a), JSON.parse(b)));
    const different = now.flatMap((l, i) => (same(l, then[i]) ? [] : [[then[i] ?? '(not recorded)', l]]));
    passed += now.length - different.length;
    failed += different.length + Math.max(0, then.length - now.length);
    say(`  ${r.name}: ${now.length - different.length} of ${now.length} as recorded`);
    for (const [was, is] of different.slice(0, 5)) {
      // From a little before the first difference.
      const at = Math.max(0, [...was!].findIndex((c, i) => c !== is![i]) - 120);
      console.error(`  FAIL: ${r.name}: ${is!.slice(0, 160)}\n    was …${was!.slice(at, at + 500)}\n    now …${is!.slice(at, at + 500)}`);
    }
  }
  say(`\n=== Results: ${passed} passed, ${failed} failed ===`);
  return failed > 0 ? 1 : 0;
}
