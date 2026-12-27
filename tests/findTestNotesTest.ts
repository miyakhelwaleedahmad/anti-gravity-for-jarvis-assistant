/**
 * tests/findTestNotesTest.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * The made-up notes the tests left in the owner's vault (memory/testNotes.ts):
 * they are listed, the owner's own notes and words never, and moving keeps
 * every original.
 */

import * as fs from 'fs';
import * as os from 'os';
import * as path from 'path';
import { renderNote } from '../memory/vault.js';
import { findTestNotes, moveTestNotes } from '../memory/testNotes.js';

let passed = 0;
let failed = 0;
function ok(label: string, condition: boolean, detail = ''): void {
  if (condition) { console.log(`  PASS: ${label}${detail ? ` (${detail})` : ''}`); passed++; }
  else { console.error(`  FAIL: ${label}${detail ? ` (${detail})` : ''}`); failed++; }
}

const work = fs.mkdtempSync(path.join(os.tmpdir(), 'jarvis-testnotes-'));
const vault = path.join(work, 'vault');
const put = (rel: string, text: string) => { const f = path.join(vault, rel); fs.mkdirSync(path.dirname(f), { recursive: true }); fs.writeFileSync(f, text); };
const has = (rel: string) => fs.existsSync(path.join(vault, rel));
const memory = (rel: string, said: string) => put(`JARVIS/${rel}`, renderNote({ jarvis_kind: 'memory', category: 'inbox', jarvis_managed: true, jarvis_id: 'mem-1' }, `# x\n\n${said}\n\n## History\n`));
const error = (dir: string, id: string) => put(`JARVIS/${dir}/${id}.md`, renderNote({ jarvis_issue_id: id, jarvis_managed: true, jarvis_kind: 'error' }, '# Open: x\n\n**Summary:** ValueError: handled, still working\n'));

error('01 Active Errors', 'iss-0123456789ab');
error('02 Resolved Errors', 'iss-aaaaaaaaaaaa');
error('01 Active Errors', 'iss-bbbbbbbbbbbb');
memory('08 Memory Inbox/lahore.md', 'User LIVES_IN Lahore');
memory('08 Memory Inbox/colour.md', 'User FAVOURITE_COLOUR green');
memory('08 Memory Inbox/real.md', 'User LIVES_IN Peshawar');
memory('08 Memory Inbox/longer.md', 'User LIVES_IN Lahore since 2019');
put('JARVIS/08 Memory Inbox/mine.md', '# Mine\n\nUser LIVES_IN Lahore\n');
put('Private/lahore.md', 'User LIVES_IN Lahore\n');
put('JARVIS/07 Daily Logs/2026-12-01.md', renderNote({ jarvis_kind: 'log', category: 'daily', jarvis_managed: true, jarvis_id: 'daily-2026-12-01' },
  '# 2026-12-01\n\n- 10:00 done: close the youtube tab\n- 10:01 failed: do the risky thing now — denied\n- 10:02 failed: open notepad — the risky thing\n- 10:03 done: start the dev server on port 3456\n'));

console.log('\n=== The made-up notes of the tests ===\n');
const issues = new Set(['iss-bbbbbbbbbbbb']);
const facts = new Set(['User FAVOURITE_COLOUR green']);
const count = () => fs.readdirSync(vault, { recursive: true, withFileTypes: true }).filter((e) => e.isFile()).length;
const before = count();
const r = findTestNotes(vault, { issues, facts });
const paths = r.found.map((f) => `${f.kind} ${f.path}`).sort();
ok('the made-up errors, fact and log line are found, and nothing else', paths.join('; ')
  === 'error 01 Active Errors/iss-0123456789ab.md; error 02 Resolved Errors/iss-aaaaaaaaaaaa.md; fact 08 Memory Inbox/lahore.md; log 07 Daily Logs/2026-12-01.md', paths.join('; '));
ok('what JARVIS\'s memory holds too is kept, and said', r.kept.join() === 'User FAVOURITE_COLOUR green');
ok('looking changes nothing', count() === before);
const blind = findTestNotes(vault, { facts });
ok('without the list of errors no error note is named, and it says why', !blind.found.some((f) => f.kind === 'error') && /could not be read/.test(blind.problems.join()));

console.log('\n--- Moving ---');
const to = path.join(work, 'removed');
const m = moveTestNotes(vault, r.found, to);
ok('three notes move and one line leaves', m.moved === 3 && m.lines === 1 && m.failed.length === 0, JSON.stringify(m));
ok('the originals are kept', fs.existsSync(path.join(to, '08 Memory Inbox/lahore.md')) && /risky thing now/.test(fs.readFileSync(path.join(to, '07 Daily Logs/2026-12-01.md'), 'utf8')));
const log = fs.readFileSync(path.join(vault, 'JARVIS/07 Daily Logs/2026-12-01.md'), 'utf8');
ok('the log keeps its head and the owner\'s lines', /jarvis_managed: true/.test(log) && /close the youtube tab/.test(log) && /open notepad/.test(log) && /port 3456/.test(log) && !/risky thing now/.test(log));
ok('the owner\'s notes are where they were', ['Private/lahore.md', 'JARVIS/08 Memory Inbox/mine.md', 'JARVIS/08 Memory Inbox/real.md', 'JARVIS/08 Memory Inbox/longer.md', 'JARVIS/08 Memory Inbox/colour.md', 'JARVIS/01 Active Errors/iss-bbbbbbbbbbbb.md'].every(has));
ok('a second look finds nothing', findTestNotes(vault, { issues, facts }).found.length === 0);
error('01 Active Errors', 'iss-0123456789ab');
const again = moveTestNotes(vault, findTestNotes(vault, { issues, facts }).found, to);
ok('an earlier copy is never overwritten: the note stays, and it is said', again.moved === 0 && again.failed.length === 1 && has('JARVIS/01 Active Errors/iss-0123456789ab.md'));

console.log(`\n=== Results: ${passed} passed, ${failed} failed ===`);
fs.rmSync(work, { recursive: true, force: true });
process.exit(failed > 0 ? 1 : 0);
