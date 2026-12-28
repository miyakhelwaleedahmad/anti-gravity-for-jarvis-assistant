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
 */

import * as fs from 'fs';
import * as os from 'os';
import * as path from 'path';
import { fileURLToPath } from 'url';

export const FOLDER = path.join(path.dirname(fileURLToPath(import.meta.url)), '..', 'recordings');

export interface Recording {
  /** The file name without .jsonl. */
  name: string;
  /** What it says about JARVIS, for the README and the report. */
  about: string;
  /** Answers that hold for Windows only (its paths and rules): not compared elsewhere. */
  windowsOnly?: boolean;
  cases(): Promise<Case[]> | Case[];
}
export interface Case { in: unknown; out: unknown }

/** A workspace of its own, before anything of JARVIS is loaded. */
export function ownWorkspace(): string {
  const work = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'jarvis-rec-')));
  for (const dir of ['memory', 'data', 'projects']) fs.mkdirSync(path.join(work, dir), { recursive: true });
  // Settings of the PC this runs on must not change an answer.
  for (const name of Object.keys(process.env)) if (/^(?:JARVIS|GEMINI|GROQ|ANTHROPIC|OPENROUTER|REDIS|NEO4J|SERPER|YOUTUBE|VISION|LLM)_/.test(name)) delete process.env[name];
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
