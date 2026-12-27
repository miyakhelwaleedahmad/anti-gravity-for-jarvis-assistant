/**
 * scripts/findTestNotes.ts — npx tsx scripts/findTestNotes.ts [--move]
 * Lists the made-up notes JARVIS's own tests wrote into the owner's vault
 * (memory/testNotes.ts). Without --move it only reads. With --move the listed
 * notes go to data/removed-notes; nothing is deleted.
 */

import 'dotenv/config';
import * as fs from 'fs';
import * as path from 'path';
import { dataRoot, getWorkspaceRoot } from '../core/workspaceRoot.js';
import { findTestNotes, moveTestNotes, type Found } from '../memory/testNotes.js';
import { checkVault } from '../memory/vault.js';

const st = checkVault();
if (!st.ok) { console.log(`Nothing was read: ${st.detail}`); process.exit(1); }
const data = dataRoot(getWorkspaceRoot());
const read = (file: string): any => { try { return JSON.parse(fs.readFileSync(path.join(data, file), 'utf8')); } catch { return undefined; } };

const issues = read('data/repairs/issues.json')?.issues;
const memory = read('memory/jarvis_memory.json');
if (!memory || !Array.isArray(memory.longTerm)) { console.log('Nothing was listed: JARVIS\'s own memory could not be read, so I cannot tell what you said yourself.'); process.exit(1); }
const facts = new Set<string>([...memory.longTerm, ...(Array.isArray(memory.superseded) ? memory.superseded : [])].map((f: any) => String(f?.fact ?? '').trim()));

const { found, kept, problems } = findTestNotes(st.vault, { ...(Array.isArray(issues) ? { issues: new Set<string>(issues.map((i: any) => String(i.issueId))) } : {}), facts });
const show = (kind: Found['kind'], title: string) => {
  const of = found.filter((f) => f.kind === kind);
  console.log(`\n${title}: ${of.length}`);
  for (const f of of.slice(0, 40)) console.log(`  ${f.text}`);
  if (of.length > 40) console.log(`  … and ${of.length - 40} more`);
};
console.log(`Vault: ${st.vault}`);
show('fact', 'Made-up facts');
show('log', 'Made-up lines in the daily logs');
show('error', 'Made-up errors');
if (kept.length) console.log(`\nKept, because JARVIS's own memory has it too: ${kept.join(' | ')}`);
for (const p of problems) console.log(`\nNote: ${p}`);

if (!found.length) console.log('\nNothing to move.');
else if (!process.argv.includes('--move')) console.log('\nThis was only a list. Nothing was changed.');
else {
  const to = path.join(data, 'data', 'removed-notes', new Date().toISOString().replace(/[:.]/g, '-'));
  const r = moveTestNotes(st.vault, found, to);
  console.log(`\nMoved ${r.moved} note(s) and took ${r.lines} line(s) out of the daily logs. The originals are in ${to}`);
  for (const f of r.failed) console.log(`NOT moved: ${f}`);
  if (r.failed.length) process.exit(1);
}
