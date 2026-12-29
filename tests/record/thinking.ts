/** Calculations, what was done before, and the tools that remember: tests/record/recorder.ts. */

import * as fs from 'fs';
import * as path from 'path';
import { answer, plain, type Case, type Recording } from './recorder.js';

const NOON = Date.UTC(2026, 11, 28, 12);
const DAY = 86_400_000;
const LOG = ['2026-12-01 10:00:00 INFO started on port 3000', '2026-12-01T10:00:01.123Z ERROR failed to open file 12', '2026-12-02 10:00:01 ERROR failed to open file 13', '[warning] disk 91% full', 'FATAL: out of memory', 'debug: x=1', '', 'Unhandled exception in worker 4', '✗ test 3', 'errors: none', 'just a line'].join('\n');
const SUMS = ['2+2', '(12.5 * 4) / 3 + sqrt(16)', '2^3^2', '-2^2', '10 % 4', '-7 % 3', '1,000 + 1', '1,00', '7 × 8 ÷ 2', '1e3 + .5', 'PI * 2', 'e', 'round(2.567, 2)', 'round(-2.5)', 'max(1, 2, 3) - min(4, 5)', 'pow(2, 10)', 'log(1000) + ln(e) + log2(8)', 'sin(0) + cos(0) + tan(0)', 'abs(-3) + floor(2.9) + ceil(2.1)', '0.1 + 0.2', '1/3', '1/0', '5 % 0', 'sqrt(-1)', '2 +', '2 2', ')', '(1', 'foo(1)', 'foo', 'sqrt()', 'sqrt(1, 2)', 'pi(1)', '2 & 3', '', '   ', '9^999', '1'.repeat(501), `${'('.repeat(101)}1${')'.repeat(101)}`, `${'('.repeat(99)}1${')'.repeat(99)}`, '--3', '+4', '2**3', '1.2.3', '1.5e', 'max(1', 'exp(1)'];
const DATA: Array<Record<string, unknown>> = [
  ...SUMS.map((expression) => ({ action: 'calculate', expression })), { action: 'calculate' },
  { action: 'stats', numbers: '3, 1, 2' }, { action: 'stats', numbers: '4 1;2,3\n10' }, { action: 'stats', numbers: '[1, 2.5, "7", null, "x"]' }, { action: 'stats', numbers: '5' }, { action: 'stats', numbers: 'a b' }, { action: 'stats' }, { action: 'stats', numbers: [1, 2, 3, 4] }, { action: 'stats', numbers: '0.1 0.2 0.30000001 1e21' }, { action: 'stats', numbers: '-1 -2 -3' },
  { action: 'compare', items: '[{"name":"A","price":10},{"name":"B","price":"8"},{"id":7,"price":12.5},{"price":null},{"name":"none"},{"name":"C","price":"x"}]', field: 'price' }, { action: 'compare', items: '[{"name":"A","price":10},{"name":"B","price":8}]', field: 'price', higher_is_better: false }, { action: 'compare', items: '[{"name":"A","value":0},{"name":"B","value":-2}]' }, { action: 'compare', items: '[{"name":"A"}]', field: 'price' }, { action: 'compare', items: '{"name":"A"}' }, { action: 'compare', items: [{ name: 'A', value: 1 }, { name: 'B', value: 1 }] },
  { action: 'log_summary', text: LOG }, { action: 'log_summary' }, { action: 'log_summary', text: Array.from({ length: 9 }, (_, i) => `error ${String.fromCharCode(97 + i)} happened\n`.repeat(i + 1)).join('') }, { action: 'fly' }, {},
];

const EPISODES = [
  { timestamp: NOON - 3 * DAY, data: { goal: 'open notepad and write a note', outcome: 'success' } }, { timestamp: NOON - DAY, data: { goal: 'find my keys', outcome: 'failure' } }, { timestamp: NOON - DAY + 60_000, data: { goal: 'my password is correct-horse-battery', outcome: 'partial' } },
  { timestamp: NOON - 60_000, data: { goal: `long ${'word '.repeat(60)}`, outcome: 'success' } }, { timestamp: NOON, data: { goal: 'open notepad' } }, { timestamp: NOON, summary: 'no task', data: {} }, { timestamp: 'x', data: { goal: 'no time' } },
];
const PAST: Array<Record<string, unknown>> = [{ day: 'today' }, { day: ' Yesterday ' }, { day: '2026-12-25' }, { day: '2026-12-01' }, { day: 'last week' }, { day: '2026-13-40' }, { about: 'notepad' }, { about: 'notepad', limit: 1 }, { about: 'the moon' }, { day: 'today', about: 'notepad' }, { limit: 3 }, { limit: 'many' }, { limit: -4 }];

const MEMORY: Array<[string, Record<string, unknown>, string?]> = [
  ['search_memory', { query: 'where do I live' }], ['search_memory', { query: ' ' }], ['search_memory', {}],
  ['save_relation', { entity1: 'User', relation: 'lives_in', entity2: 'Lahore' }], ['save_relation', { entity1: 'User', relation: 'LIVES_IN', entity2: 'Karachi' }], ['save_relation', { entity1: 'User', relation: 'FAVOURITE_COLOUR', entity2: 'green' }], ['save_relation', { entity1: ' User ', relation: 'LIKES', entity2: 'tea ' }], ['save_relation', { entity1: 'User', relation: 'LIKES' }],
  ['save_relation', { entity1: 'User', relation: 'HAS', entity2: 'password: correct-horse-battery' }], ['save_relation', { entity1: 'User', relation: 'LIKES', entity2: 'a\nb' }], ['save_relation', { entity1: 'User', relation: 'LIKES', entity2: 'a  b' }], ['save_relation', { entity1: 'User', relation: 'LIKES', entity2: 'x'.repeat(150) }], ['save_relation', { entity1: 'User', relation: 'LIKES', entity2: 'te\u200Ba' }],
  ['search_memory', { query: 'where do I live' }], ['search_memory', { query: 'where did I live before' }], ['search_memory', { query: 'where do I live' }, 'where was I living before'], ['search_memory', { query: 'what do I like', top_k: 1 }], ['search_memory', { query: 'quantum physics' }],
  ['forget_memory', {}], ['forget_memory', { fact: 'te' }], ['forget_memory', { fact: 'my favourite colour' }], ['forget_memory', { fact: 'my favourite colour' }], ['forget_memory', { fact: 'nothing like this' }], ['forget_memory', { id: 'none' }], ['forget_memory', { fact: 'karachi' }], ['search_memory', { query: 'where do I live' }],
  ['remember six', {}], ['forget_memory', { fact: 'cup' }], ['forget_memory', { fact: 'my blue cup' }], ['forget_memory', { fact: 'cup number 3' }],
];
const NOTES: Array<[string, string?]> = [
  ['status'], ['init'], ['status'], ['init'], ['remember'], ['remember', ' '], ['remember', 'my password: correct-horse-battery'], ['remember', 'The router stands behind the sofa.'], ['remember', 'Behind the sofa stands the router.'], ['remember', 'x'.repeat(20_001)], ['remember_preference', 'I like funny stories'], ['remember_preference', 'I always prefer short answers'], ['remember_preference', 'maybe I like sad stories'],
  ['learn', 'I hate long poems'], ['learn', ''], ['learn', 'my api_key=abcdefghijklmnop1234567890'], ['learn', 'hello'], ['recall', 'stories'], ['recall', 'what are my poem preferences'], ['recall', ''], ['forget', 'forget my joke preferences'], ['forget', 'stories'], ['forget', 'the moon'],
  ['create_space', 'for garden'], ['create_space', 'garden'], ['create_space', ''], ['create_space', 'on x'], ['search', 'router sofa'], ['search', 'quantum physics'], ['organize'], ['review_inbox'], ['fly'],
];

export const thinking = (work: string): Recording => ({
  name: 'thinking',
  about: 'Calculations and small analyses, the tasks of a day, and the tools that remember, find and forget',
  async cases() {
    const { toolRegistryV2 } = await import('../../core/toolRegistryV2.js') as any;
    const { memoryManager } = await import('../../memory/memoryManager.js') as any;
    const { secondBrain } = await import('../../memory/secondBrain.js') as any;
    const { runMemoryBrain } = await import('../../core/tools/secondBrainTool.js') as any;
    const { beginTrace, endTrace } = await import('../../core/traceContext.js') as any;
    const { approvalGate } = await import('../../security/approvalGate.js') as any;
    const { unshownFact } = await import('../../core/tools/memoryTool.js') as any;
    const { ownerSaidFact } = await import('../../security/ownerTrust.js') as any;
    endTrace();
    await memoryManager.init();
    const cases: Case[] = [];
    const folder = path.join(work, 'vault').split(path.sep).join('/');
    const tidy = (value: unknown): unknown => {
      let v = value;
      if (typeof v === 'string') { try { v = JSON.parse(v); } catch { /* plain text */ } }
      const ids = new Map<string, string>();
      return JSON.parse(JSON.stringify(plain(v, work) ?? null).replace(/\\\\/g, '/').split(folder).join('<work>/vault')
        .replace(/\b1\d{12}-[a-z0-9]{3,8}\b/g, (id) => { if (!ids.has(id)) ids.set(id, `<id ${ids.size + 1}>`); return ids.get(id)!; }).replace(/\d{4}-\d\d-\d\dT[^"Z\s]{2,24}Z/g, '<when>'));
    };
    const run = (tool: string, args: Record<string, unknown>) => answer(() => toolRegistryV2.get(tool).execute(args));

    for (const args of DATA) cases.push({ in: { tool: 'data_tools', args }, out: tidy(await run('data_tools', args)) });

    fs.mkdirSync(path.join(work, 'data'), { recursive: true });
    fs.writeFileSync(path.join(work, 'data', 'episodes.jsonl'), `${EPISODES.map((e) => JSON.stringify(e)).join('\n')}\n{half a line\n`);
    const [history, decided] = [toolRegistryV2.getHistory, approvalGate.recentDecisions];
    toolRegistryV2.getHistory = (n: number) => [{ tool: 'open_app', args: { appName: 'notepad' }, success: true, timestamp: NOON, durationMs: 5 }, { tool: 'files', args: { action: 'list' }, success: false, error: 'e'.repeat(300), timestamp: NOON, durationMs: 7 }].slice(-n);
    approvalGate.recentDecisions = (n: number) => [{ action: 'End process', target: 'notepad.exe', risk: 3, approved: false, by: 'typed', at: NOON }].slice(-n);
    const real = Date.now;
    Date.now = () => NOON;
    for (const args of PAST) cases.push({ in: { tool: 'action_history', args }, out: tidy(await run('action_history', args)) });
    cases.push({ in: 'the log of tasks', out: [...EPISODES.map((e) => JSON.stringify(e)), '{half a line'] });
    Object.assign(toolRegistryV2, { getHistory: history }); approvalGate.recentDecisions = decided;

    const memory = Object.fromEntries(['searchVector', 'deleteVector', 'deleteVectorReported', 'dedupAndIndexFactInBackground'].map((name) => [name, memoryManager[name]]));
    memoryManager.searchVector = async () => [];
    memoryManager.deleteVector = async () => {};
    memoryManager.deleteVectorReported = async () => 'deleted';
    memoryManager.dedupAndIndexFactInBackground = () => {};
    Object.assign(memoryManager.db.data, { longTerm: [], superseded: [] });
    let at = NOON;
    Date.now = () => at;
    for (const [tool, args, request] of MEMORY) {
      at += DAY;
      memoryManager.queryCache.clear();
      if (tool === 'remember six') { for (let i = 1; i <= 6; i++) await memoryManager.rememberFact(`User OWNS blue cup number ${i}`); cases.push({ in: { tool, args }, out: { got: null, facts: memoryManager.db.data.longTerm.map((f: any) => f.fact) } }); continue; }
      if (request) beginTrace('cli', request);
      const got = await run(tool, args);
      if (request) endTrace();
      cases.push({ in: { tool, args, ...(request ? { request } : {}) }, out: { got: tidy(got), facts: memoryManager.db.data.longTerm.map((f: any) => f.fact) } });
    }

    fs.rmSync(path.join(work, 'vault'), { recursive: true, force: true }); fs.rmSync(path.join(work, 'data', 'brain'), { recursive: true, force: true });
    secondBrain.reset();
    for (const action of ['status', 'init', 'search', 'remember', 'learn', 'recall', 'create_space', 'organize', 'forget']) cases.push({ in: { notes: action, vault: 'none', value: 'I like funny stories' }, out: tidy(await runMemoryBrain(action, 'I like funny stories')) });
    fs.mkdirSync(path.join(work, 'vault', '.obsidian'), { recursive: true });
    process.env['JARVIS_OBSIDIAN_VAULT'] = path.join(work, 'vault');
    secondBrain.reset();
    for (const [action, value = ''] of NOTES) { at += 60_000; cases.push({ in: { notes: action, value: value.length > 1000 ? '20,001 letters x' : value }, out: tidy(await runMemoryBrain(action, value)) }); }
    process.env['JARVIS_OBSIDIAN_VAULT'] = '';
    secondBrain.reset();
    Date.now = real;
    // The recordings after this one start with nothing in memory.
    Object.assign(memoryManager, memory);
    Object.assign(memoryManager.db.data, { longTerm: [], superseded: [] });
    memoryManager.queryCache.clear();
    fs.rmSync(path.join(work, 'data', 'episodes.jsonl'), { force: true });

    for (const value of ['می\u200Cخواهم', 'क्\u200Dष', 'ന്\u200D', 'ᠪ\u180Bᠠ', '\u{1F468}\u200D\u{1F469}', '1\uFE0F\u20E3', '\u{1F3F4}\u{E0067}\u{E0062}\u{E0065}\u{E006E}\u{E0067}\u{E007F}', 'pass\u200Cword', 'م\u200Ca', '\u200Cمی', 'می\u200C\u200Cخ', '\u{1F468}\u200Da', '\u{1F468}\u200D', 'ന\u200D', 'a\u180B', 'a\uFE0F', '❤\uFE0F', '❤\uFE0F\uFE0F', '\u{1F3F4}\u{E0068}\u{E0069}\u{E007F}', 'te\u3164a', 'te\u2800a', 'te\u00ADa', 'café', 'cafe\u0301', '中文', 'שָׁלוֹם', '☕', '\u{1F44D}\u{1F3FD}', 'a b', 'a  b', 'x'.repeat(140), 'x'.repeat(139)]) cases.push({ in: { shown: value }, out: unshownFact(['User', 'LIKES', value], `User LIKES ${value}`) ?? null });
    for (const [fact, request] of [['User LIVES_IN Lahore', 'remember that I live in Lahore'], ['User LIVES_IN Lahore', 'Jarvis, please remember I live in Lahore, please.'], ['User LIVES_IN Lahore', 'I live in Lahore'], ['User LIVES_IN Lahore', 'do you remember that I live in Lahore'], ['User LIVES_IN Lahore', 'remember that I lived in Lahore'], ['User FAVOURITE_COLOUR green', 'remember my favorite color is green'], ['User FAVOURITE_COLOUR green', 'remember green is my favourite colour'], ['User LIKES C', 'remember I like C++'], ['User NOT LIKES tea', "remember I don't like tea"], ['User NOT LIKES tea', 'remember I like tea'], ['User LIKES', 'remember I like'], ['Ali IS_BROTHER_OF User', "remember that Ali is my brother"], ['User HAS cats', 'ok jarvis remember that I have cats'], ['fast-tool IS best', 'remember that fast-tool is the best']] as const) cases.push({ in: { said: request, fact }, out: ownerSaidFact(fact, request) });

    // Texts of a few different lines, so that many of them are the same: every shape of a comparison comes up.
    const { unifiedDiff } = await import('../../tools/fsTools.js') as any;
    let n = 7;
    const next = (most: number) => { n = (n * 1_103_515_245 + 12_345) % 2_147_483_648; return Math.floor((n / 2_147_483_648) * most); };
    const text = (lines: number, words: number) => Array.from({ length: lines }, () => 'abcdefghij'[next(words)]).join(next(4) ? '\n' : '\r\n');
    const pairs: Array<[string, string, number]> = [['', '', 200], ['a', '', 200], ['', 'a\nb', 200], ['a\r\nb\r', 'a\nb', 200], ['x\n'.repeat(2_001), 'x', 200]];
    for (let i = 0; i < 40; i++) { const a = text(next(40), 2 + next(8)); pairs.push([a, i % 2 ? text(next(40), 2 + next(8)) : a.split('\n').map((l) => (next(9) ? l : 'new')).filter(() => next(12)).join('\n'), i % 5 ? 200 : 9]); }
    for (const [a, b, most] of pairs) cases.push({ in: { compared: a.length > 4000 ? ['long', b] : [a, b], most }, out: await answer(() => unifiedDiff(a, b, 'a', 'b', most)) as unknown });
    return cases;
  },
});
