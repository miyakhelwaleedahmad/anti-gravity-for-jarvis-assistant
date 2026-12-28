/**
 * tests/record/patterns.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * Every word rule (regular expression) of JARVIS, and what it finds in every
 * text the tests know. The Rust brain reads the same rules letter for letter
 * (interface/base/src/pattern/) and must find the same.
 *
 * One line for each rule: { "in": [rule, flags], "out": [texts with a hit, sum] }.
 * `sum` is FNV-1a (32 bit) over all hits with their groups, see `written`.
 */

import * as fs from 'fs';
import * as path from 'path';
import { fileURLToPath } from 'url';
import { execFileSync } from 'child_process';
import ts from 'typescript';
import { FOLDER, type Case, type Recording } from './recorder.js';

const REPO = path.join(path.dirname(fileURLToPath(import.meta.url)), '..', '..');
const NOT_JARVIS = /^(?:tests|_legacy|scripts|ai_workflows|frontend|interface|docs)\/|\.d\.ts$/;

/** Rules put together from pieces when a file is loaded. Call before anything of JARVIS is loaded. */
export function watchBuiltRules(): () => Array<[string, string]> {
  const built = new Map<string, [string, string]>();
  const Plain = globalThis.RegExp;
  globalThis.RegExp = new Proxy(Plain, {
    construct(target, args) {
      const rule = new target(...(args as [string, string])) as RegExp;
      const from = new Error().stack?.split('\n')[2] ?? '';
      if (from.includes(REPO) && !from.includes('node_modules')) built.set(String(rule), [rule.source, rule.flags]);
      return rule;
    },
  });
  return () => { globalThis.RegExp = Plain; return [...built.values()]; };
}

function writtenRules(): Array<[string, string]> {
  const files = execFileSync('git', ['ls-files', '*.ts'], { cwd: REPO, encoding: 'utf8' }).split('\n').filter((f) => f && !NOT_JARVIS.test(f));
  const rules: Array<[string, string]> = [];
  for (const file of files) {
    const visit = (node: ts.Node): void => {
      if (node.kind === ts.SyntaxKind.RegularExpressionLiteral) {
        const text = (node as ts.RegularExpressionLiteral).text;
        const end = text.lastIndexOf('/');
        rules.push([text.slice(1, end), text.slice(end + 1)]);
      }
      ts.forEachChild(node, visit);
    };
    visit(ts.createSourceFile(file, fs.readFileSync(path.join(REPO, file), 'utf8'), ts.ScriptTarget.Latest));
  }
  return rules;
}

const read = (file: string) => JSON.parse(fs.readFileSync(path.join(FOLDER, file), 'utf8'));

/** The sentences, commands, addresses and paths, and texts a sentence never looks like (texts.json). */
function texts(): string[] {
  const inputs = read('inputs.json') as Record<string, string[]>;
  const all = [...(read('texts.json').hard as string[]), ...(read('phrases.json') as string[]), ...['commands', 'addresses', 'apps', 'paths'].flatMap((k) => inputs[k]!)];
  // An emoji is two halves for a rule without "u" and one sign in Rust.
  return [...new Set(all)].filter((t) => !/[\ud800-\udfff]/.test(t));
}

/** Texts made of the rule's own words, so that a rule for rare words has a hit too. */
const LEAVE_OUT: Array<[string, string]> = [['\\s+', ' '], ['\\s*', ' '], ['\\d+', '12'], ['\\d', '7'], ['\\b', ''], ['(?:', ''], ['[a-z]', 'q'], ['.*', ' z '], ['.+', ' z '], ['(', ''], [')', ''], ['?', ''], ['^', ''], ['$', ''], ['\\', '']];
const ownWords = (rule: string): string[] => LEAVE_OUT.reduce((text, [from, to]) => text.replaceAll(from, to), rule).split('|');

const bytes = new TextEncoder();
export class Sum {
  private value = 0x811c9dc5;
  add(text: string): void {
    for (const b of bytes.encode(text)) this.value = Math.imul(this.value ^ b, 0x01000193) >>> 0;
  }
  get(): number { return this.value; }
}

/** All hits with "g", else the first: each group with a mark, so that "" and nothing differ. */
export function written(rule: RegExp, text: string): string {
  const hits = rule.global ? [...text.matchAll(rule)] : [text.match(rule)].filter((m) => m !== null);
  return hits.map((m) => `${[...m].map((g) => (g === undefined ? '-' : `+${g}`)).join('\x01')}\x02`).join('');
}

/** Files that put rules together from pieces as they are loaded. */
const BUILDERS = ['actionHonesty', 'cameraWords', 'creativeRequest', 'desktopRouting', 'deterministicRoutes', 'faceWords', 'goalExecutor', 'goalTools', 'planningToolSelection', 'selfHealCommands', 'voiceInput', 'worldState'];

export function patterns(built: () => Array<[string, string]>): Recording {
  return {
    name: 'patterns',
    about: 'every word rule, on every text the tests know',
    async cases(): Promise<Case[]> {
      for (const file of BUILDERS) await import(`../../core/${file}.js`);
      const known = new Map([...writtenRules(), ...built()].map((r) => [`/${r[0]}/${r[1]}`, r]));
      const plain = texts();
      const whole = [...plain, ...(read('texts.json').pictures as string[])];
      return [...known.keys()].sort().map((key) => {
        const [source, flags] = known.get(key)!;
        const rule = new RegExp(source, flags);
        const sum = new Sum();
        let hits = 0;
        for (const text of [...(flags.includes('u') ? whole : plain), ...ownWords(source)]) {
          const found = written(rule, text);
          if (!found) continue;
          hits++;
          sum.add(`${text}\x03${found}`);
        }
        return { in: [source, flags], out: [hits, sum.get()] };
      });
    },
  };
}
