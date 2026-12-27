/**
 * memory/testNotes.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * Finds the notes that JARVIS's own tests wrote into the owner's Obsidian
 * vault before 2026-12-27 (tests/ownerNotesTest.ts), and moves them out when
 * the owner asks for it. Used by scripts/findTestNotes.ts only.
 *
 * Three kinds, each only in JARVIS's own folder and only in notes JARVIS wrote
 * itself (`jarvis_managed: true`):
 *   error   an error note whose issue JARVIS's own list does not have
 *   fact    one of the sentences the tests save, unless JARVIS's memory
 *           holds the same sentence: then the owner may have said it
 *   log     a line in a daily log with words only the tests use
 *
 * Nothing is deleted: a note is moved to data/removed-notes, and a daily log
 * is copied there before a line leaves it.
 */

import * as fs from 'fs';
import * as path from 'path';
import { BRAIN_ROOT, parseNote } from './vault.js';

export interface Found { kind: 'error' | 'fact' | 'log'; path: string; text: string }
export interface Search { found: Found[]; kept: string[]; problems: string[] }

const ERROR_FOLDERS = ['01 Active Errors', '02 Resolved Errors', 'Repairs', 'Repairs/Resolved'];

/** What tests/ saves as a memory. Seen by running all tests against an empty vault, 2026-12-27. */
const TEST_FACTS: readonly RegExp[] = [
  /^A lesson about ports$/, /^A lesson: retry the build after npm install$/, /^Project note \d+: deadline moved$/, /^Research note number \d+ about topic \d+$/,
  /^Research "phones": the X is popular$/, /^Research says framework X is the fastest$/, /^The owner prefers tea over coffee$/, /^User likes green tea\.?$/,
  /^User (?:NOT )?LIVES_IN Lahore$/, /^User FAVOURITE_COLOUR (?:green|blue)$/, /^User WORKS_ON JARVIS upgrade$/, /^User IS_A Vegetarian$/,
  /^Research \([\d-]+\) "find the best repo in github": The top candidate is chrisneagu\/FTC-Skystone, with 315 stars\.$/,
  /^Research \([\d-]+\) "research the best tool for taking notes": The best tool for researchers taking notes is Flexnote, paired with Zotero for citations\.$/,
  /^Research \([\d-]+\) "Find the best GitHub projects for giving JARVIS browser awareness": .*cdp-org\/aware/,
  /^chrisneagu\/FTC-Skystone: NOTICE This repository contains the public FTC SDK for the SKYSTONE season\.$/,
];

/** Words only a test asks. "Close the youtube tab" is one too, but the owner says that as well: it stays. */
const TEST_REQUEST = /\b(?:the risky thing|thing from the shelf|flaky pages?|frozen notepad process|(?:printing press|telescope) project|ghost\.txt|call mum into todo\.txt|language task set|set the printer task|quarterly report|old report draft|delete the draft file)\b/i;

function notes(dir: string): string[] {
  let entries: fs.Dirent[];
  try { entries = fs.readdirSync(dir, { withFileTypes: true }); } catch { return []; }
  return entries.flatMap((e) => (e.isDirectory() ? notes(path.join(dir, e.name)) : e.isFile() && e.name.endsWith('.md') ? [path.join(dir, e.name)] : []));
}

/** The note's own sentence: the first line under its heading. */
const sentence = (body: string) => body.split('\n').map((l) => l.trim()).find((l) => l && !l.startsWith('#')) ?? '';

/**
 * Reads only. `issues`: the ids in JARVIS's own list of errors, undefined when
 * it could not be read (then no error note is named). `facts`: every sentence
 * JARVIS's memory holds now or held before.
 */
export function findTestNotes(vault: string, known: { issues?: ReadonlySet<string>; facts: ReadonlySet<string> }): Search {
  const root = path.join(vault, BRAIN_ROOT);
  const out: Search = { found: [], kept: [], problems: [] };
  if (!known.issues) out.problems.push('JARVIS\'s own list of errors could not be read, so no error note is listed.');
  for (const file of notes(root)) {
    const rel = path.relative(root, file).split(path.sep).join('/');
    let text: string;
    try { text = fs.readFileSync(file, 'utf8'); } catch (err) { out.problems.push(`${rel}: ${(err as Error).message}`); continue; }
    const { meta, body } = parseNote(text);
    if (meta['jarvis_managed'] !== true) continue;
    const folder = path.posix.dirname(rel);
    const id = String(meta['jarvis_issue_id'] ?? '');
    if (ERROR_FOLDERS.includes(folder) && /^iss-[0-9a-f]{12}$/.test(id)) {
      if (known.issues && !known.issues.has(id)) out.found.push({ kind: 'error', path: rel, text: /\*\*Summary:\*\* (.*)/.exec(body)?.[1]?.slice(0, 110) ?? id });
    } else if (meta['jarvis_kind'] === 'memory') {
      const said = sentence(body);
      if (!TEST_FACTS.some((t) => t.test(said))) continue;
      if (known.facts.has(said)) out.kept.push(said);
      else out.found.push({ kind: 'fact', path: rel, text: said.slice(0, 110) });
    } else if (meta['category'] === 'daily') {
      for (const line of body.split('\n')) if (isTestLine(line)) out.found.push({ kind: 'log', path: rel, text: line.slice(2, 112) });
    }
  }
  return out;
}

const isTestLine = (line: string) => line.startsWith('- ') && TEST_REQUEST.test(line.split(' — ')[0]!);

/** Moves what was found to `to`. Returns how many notes moved and how many log lines left. */
export function moveTestNotes(vault: string, found: readonly Found[], to: string): { moved: number; lines: number; failed: string[] } {
  const root = path.join(vault, BRAIN_ROOT);
  const done = { moved: 0, lines: 0, failed: [] as string[] };
  for (const rel of new Set(found.map((f) => f.path))) {
    const from = path.join(root, rel);
    const target = path.join(to, rel);
    try {
      fs.mkdirSync(path.dirname(target), { recursive: true });
      // Never over an earlier copy; copied first, because the vault may be on another drive.
      fs.copyFileSync(from, target, fs.constants.COPYFILE_EXCL);
      if (found.some((f) => f.path === rel && f.kind !== 'log')) { fs.unlinkSync(from); done.moved++; continue; }
      const lines = fs.readFileSync(from, 'utf8').split('\n');
      const left = lines.filter((l) => !isTestLine(l));
      fs.writeFileSync(from, left.join('\n'));
      done.lines += lines.length - left.length;
    } catch (err) { done.failed.push(`${rel}: ${(err as Error).message}`); }
  }
  return done;
}
