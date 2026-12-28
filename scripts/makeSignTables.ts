/**
 * scripts/makeSignTables.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * Writes interface/base/src/pattern/tables.rs: the signs behind `\p{…}` in
 * JARVIS's word rules, as this Node.js knows them.
 *
 *   npx tsx scripts/makeSignTables.ts
 *
 * To be run again when a rule uses a name that is not in the list.
 */

import * as fs from 'fs';
import * as path from 'path';
import { fileURLToPath } from 'url';

const SCRIPTS = ['Arabic', 'Syriac', 'Devanagari', 'Bengali', 'Gurmukhi', 'Gujarati', 'Oriya', 'Tamil', 'Telugu', 'Kannada', 'Malayalam', 'Sinhala', 'Mongolian'];
const NAMES = ['L', 'M', 'N', 'Cc', 'Cf', 'Zl', 'Zp', 'Default_Ignorable_Code_Point', 'Extended_Pictographic', 'Emoji_Modifier', ...SCRIPTS.map((s) => `Script=${s}`)];

const hex = (n: number) => `'\\u{${n.toString(16)}}'`;
const parts = NAMES.map((name) => {
  const rule = new RegExp(`^\\p{${name}}$`, 'u');
  const ranges: [number, number][] = [];
  for (let c = 0; c <= 0x10ffff; c++) {
    if ((c >= 0xd800 && c < 0xe000) || !rule.test(String.fromCodePoint(c))) continue;
    const last = ranges.at(-1);
    if (last && last[1] === c - 1) last[1] = c;
    else ranges.push([c, c]);
  }
  const pairs = ranges.map(([a, b]) => `(${hex(a)}, ${hex(b)}),`);
  const lines: string[] = [];
  for (let i = 0; i < pairs.length; i += 4) lines.push(`            ${pairs.slice(i, i + 4).join(' ')}`);
  return `    (\n        "${name}",\n        &[\n${lines.join('\n')}\n        ],\n    ),`;
});
const text = `//! The signs behind \`\\p{…}\`. Made by scripts/makeSignTables.ts (Unicode ${process.versions.unicode}), not by hand.

#[rustfmt::skip]
pub const PROPERTIES: &[(&str, &[(char, char)])] = &[
${parts.join('\n')}
];
`;
fs.writeFileSync(path.join(path.dirname(fileURLToPath(import.meta.url)), '..', 'interface', 'base', 'src', 'pattern', 'tables.rs'), text);
