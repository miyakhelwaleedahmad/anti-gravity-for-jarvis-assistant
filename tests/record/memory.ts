/** What JARVIS remembers, finds, forgets, and puts before a model (memory/): tests/record/recorder.ts. */

import * as fs from 'fs';
import * as path from 'path';
import { answer, FOLDER, plain, type Case, type Recording } from './recorder.js';

const DAY = 86_400_000;
const NOON = Date.UTC(2026, 11, 28, 12);
/** A clock the script moves. */
async function atTime<T>(start: number, fn: (go: (ms: number) => void) => Promise<T>): Promise<T> {
  const real = Date.now;
  let at = start;
  Date.now = () => at;
  try { return await fn((ms) => { at += ms; }); } finally { Date.now = real; }
}

const FACTS = ['User LIVES_IN Lahore', 'User LIVES_IN Karachi', 'User lives in Lahore, Pakistan', 'User HOME_CITY Multan', 'User LIKES tea', 'User DISLIKES tea', 'User IS vegetarian', 'User IS_NOT vegetarian', 'User FAVOURITE_COLOUR green', 'User FAVORITE_COLOR blue', 'My favourite food is biryani', 'User HAS_BIRTHDAY 5 May',
  'User BORN_IN 1999', 'User BORN_IN Multan', 'User AGE 27', 'User STUDIES_AT a university', 'Ali LIVES_IN Karachi', 'Ali IS_BROTHER_OF User', 'User used to live in Quetta', 'User WANTS to live in Paris', 'User WORKS_ON JARVIS', 'User HAS_BLOOD_GROUP B positive', 'User NAME Owner', 'User IS ALLERGIC_TO nuts', 'User never drinks coffee', 'User drinks coffee', 'User LIVES_AT 5 Mall Road'];
const QUESTIONS = ['where do I live', 'what is my favourite colour', 'do I like tea', 'when was I born', 'how old am I', 'where does Ali live', 'what is my blood group', 'who is my brother', 'what is my wife\'s name', 'what do you know about me', 'vegetarian research cricket', 'what do I drink', 'am I allergic to something', 'what is my address', 'quantum physics', ''];

export const facts = (): Recording => ({
  name: 'facts',
  about: 'Rules about facts: a new one that replaces an old one, how well one answers a question, and preferences heard in a sentence',
  async cases() {
    const rules = await import('../../memory/factRules.js');
    const { negative, sameSubjectOpposite } = await import('../../memory/factPolarity.js');
    const { detectMemory } = await import('../../memory/memoryIntelligence.js');
    const phrases: string[] = JSON.parse(fs.readFileSync(path.join(FOLDER, 'phrases.json'), 'utf8'));
    const round = (n: number) => Math.round(n * 1e6) / 1e6;
    return [
      ...FACTS.map((fact) => ({ in: { fact }, out: { one: rules.oneValue(fact) ?? null, about: [...rules.subjects(fact)].map(([w, g]) => (g ? `${w} ${g}` : w)), says: negative(fact) ? 'not' : 'is' } })),
      ...FACTS.flatMap((newer) => FACTS.filter((older) => older !== newer).map((older) => ({ in: { newer, older }, out: rules.changesFact(newer, older) ?? null }))).filter((c) => c.out !== null),
      ...FACTS.flatMap((a) => FACTS.filter((b) => a < b && sameSubjectOpposite(a, b)).map((b) => ({ in: { opposite: [a, b] }, out: true }))),
      ...QUESTIONS.map((question) => ({ in: { question }, out: { needs: round(rules.leastFit(question)), fits: Object.fromEntries(FACTS.map((f) => [f, round(rules.fits(question, f))]).filter(([, n]) => n)) } })),
      ...phrases.map((said) => ({ in: { said }, out: detectMemory(said) as unknown })).filter((c) => (c.out as { op: string }).op !== 'none'),
    ];
  },
});

type Step = ['remember', string, { source?: string; importance?: number; confirmed?: boolean }?] | ['ask', string, Array<[string, number]>?] | ['past', string] | ['plan', string] | ['days', number] | ['fade'] | ['forget', string] | ['likes', string, number] | ['say', string, string];
const LIVES: Array<{ about: string; steps: Step[] }> = [
  { about: 'moving house', steps: [['remember', 'User LIVES_IN Lahore'], ['remember', 'User LIKES tea'], ['days', 3], ['remember', 'User LIVES_IN Karachi'], ['ask', 'where do I live'], ['past', 'where did I live'], ['plan', 'where do I live']] },
  { about: 'the web may not change what the owner said', steps: [['remember', 'User IS vegetarian', { confirmed: true }], ['remember', 'User IS_NOT vegetarian', { source: 'web' }], ['remember', 'User IS_NOT vegetarian', { source: 'agent' }], ['ask', 'am I vegetarian'], ['remember', 'User IS_NOT vegetarian', { confirmed: true }], ['ask', 'am I vegetarian']] },
  { about: 'what is not used fades, what the owner confirmed stays', steps: [['remember', 'User LIKES tea', { importance: 2 }], ['remember', 'User LIKES red', { confirmed: true, importance: 2 }], ['days', 5], ['fade'], ['fade'], ['days', 8], ['fade'], ['ask', 'what do I like']] },
  { about: 'used facts grow', steps: [['remember', 'User LIKES tea'], ['ask', 'do I like tea'], ['ask', 'what about tea'], ['likes', 'User LIKES tea', 1], ['likes', 'User LIKES tea', -1]] },
  { about: 'forgetting', steps: [['remember', 'User LIVES_IN Lahore'], ['remember', 'User LIVES_IN Karachi'], ['remember', 'User LIKES tea'], ['forget', 'lives'], ['past', 'where did I live'], ['forget', 'te'], ['forget', 'user']] },
  { about: 'found by meaning', steps: [['remember', 'User ENJOYS cricket'], ['remember', 'User OWNS a red Honda'], ['ask', 'which vehicle do I own', [['User OWNS a red Honda', 0.62], ['User ENJOYS cricket', 0.2]]], ['ask', 'sports on television', [['User ENJOYS cricket', 0.41]]]] },
  { about: 'a password is not kept', steps: [['remember', 'User HAS password: correct-horse-battery'], ['say', 'user', 'my password is correct-horse-battery'], ['say', 'assistant', 'Noted, sir.']] },
  { about: 'nothing to remember', steps: [['remember', '   '], ['ask', 'where do I live'], ['plan', 'where do I live']] },
  { about: 'a talk too long to keep', steps: Array.from({ length: 30 }, (_, i) => ['say', i % 2 ? 'assistant' : 'user', `line ${i} ${'word '.repeat(100)}`] as Step) },
];

export const memory = (work: string): Recording => ({
  name: 'memory',
  about: 'A life of facts: remembered, replaced, found, faded, forgotten; and the memory put before a model',
  async cases() {
    const { memoryManager } = await import('../../memory/memoryManager.js') as any;
    const { unifiedContextBuilder } = await import('../../memory/unifiedContextBuilder.js') as any;
    const { goalManager } = await import('../../core/goalManager.js') as any;
    await memoryManager.init();
    let near: Array<[string, number]> = [];
    const deleted: string[] = [];
    memoryManager.searchVector = async () => near.map(([text, score]) => ({ text, score }));
    memoryManager.deleteVector = async (t: string) => { deleted.push(t); };
    memoryManager.deleteVectorReported = async (t: string) => { deleted.push(t); return 'removed'; };
    memoryManager.dedupAndIndexFactInBackground = () => {};
    const data = () => memoryManager.db.data;
    const clear = async () => { await memoryManager.clearShortTerm(); Object.assign(data(), { longTerm: [], superseded: [] }); delete data().sessionSummary; memoryManager.queryCache.clear(); near = []; deleted.length = 0; };
    const round = (n: number) => Math.round(n * 1000) / 1000;
    const short = (f: any) => ({ fact: f.fact, from: f.source, origin: f.origin, ...(f.confirmed ? { confirmed: true } : {}), importance: round(f.importance), used: f.accessCount });
    const cases: Case[] = [];
    for (const life of LIVES) cases.push({ in: life, out: plain(await atTime(NOON, async (go) => {
      await clear();
      const seen: unknown[] = [];
      for (const [what, a, b, c] of life.steps as any[]) {
        const got = await answer(async () => {
          switch (what) {
            case 'remember': await memoryManager.rememberFact(a, b?.source, b?.importance, undefined, b?.confirmed); return null;
            case 'ask': near = b ?? []; memoryManager.queryCache.clear(); return (await memoryManager.searchFactsWithScores(a, 5)).map((r: any) => [r.fact.fact, round(r.score)]);
            case 'past': return memoryManager.pastFacts(a).map((p: any) => ({ fact: p.fact, days: round((p.until - p.from) / DAY) }));
            case 'plan': near = []; memoryManager.queryCache.clear(); return memoryManager.retrieveForPlanning(a);
            case 'days': go(a * DAY); return null;
            case 'fade': return memoryManager.decayMemory();
            case 'forget': { const r = await memoryManager.forgetFacts({ text: a }); return r.removed ? { ...r, removed: r.removed.map((f: any) => f.fact) } : r; }
            case 'likes': await memoryManager.applyFeedback(data().longTerm.filter((f: any) => f.fact === a).map((f: any) => f.id), b); return null;
            default: await memoryManager.addMessage(a, b); return null;
          }
        });
        if (life.steps.length < 20) seen.push({ step: [what, a, b, c].filter((x) => x !== undefined), got, facts: data().longTerm.map(short) });
      }
      return { ...(seen.length ? { seen } : {}), archived: (data().superseded ?? []).map((f: any) => ({ fact: f.fact, by: f.supersededBy, reason: f.reason ?? f.supersededReason })).map((x: any) => ({ fact: x.fact, reason: x.reason })), notInTheIndexAnymore: [...deleted],
        talk: memoryManager.getShortTerm().map((m: any) => `${m.role}: ${m.content.slice(0, 60)}`), summary: data().sessionSummary?.slice(0, 200) ?? null, told: memoryManager.buildContextSummary() };
    }), work) });

    // What the model is given of all this.
    for (const [about, options] of [['short', {}], ['with facts', { includeHeavy: true }], ['fast', { includeHeavy: true, depthHint: 'fast' }], ['deep', { includeHeavy: true, depthHint: 'deep' }], ['little room', { includeHeavy: true, budgetOverride: 200 }]] as const) {
      cases.push({ in: { context: about, options }, out: plain(await atTime(NOON, async () => {
        await clear();
        for (const f of FACTS.slice(4, 24)) await memoryManager.rememberFact(f);
        for (let i = 0; i < 16; i++) await memoryManager.addMessage(i % 2 ? 'assistant' : 'user', `${i % 2 ? 'answer' : 'question'} ${i} about tea ${'and more '.repeat(i * 3)}`, i % 4 === 3 ? ['from_tool_output'] : undefined);
        unifiedContextBuilder.cache.clear(); unifiedContextBuilder.hotCache.clear();
        const context = await unifiedContextBuilder.buildContext('do I like tea', memoryManager.getStats().sessionId, options);
        const { systemState: _s, tokenBudget: _t, ...parts } = context;
        return JSON.parse(JSON.stringify(parts).replace(/now=\w+ [\d-]+/g, 'now=<day>').replace(/Total: \d+/g, 'Total: <n>'));
      }), work) });
    }
    await clear();
    void goalManager;
    return cases;
  },
});

const NOTES: Array<Record<string, unknown>> = [
  { text: 'I prefer short answers and I always want them in simple English.', type: 'preference' }, { text: 'I always want short answers, in simple English, I prefer that.', type: 'preference' }, { text: 'I never want short answers in simple English; I do not prefer that.', type: 'preference' },
  { text: 'hello' }, { text: 'ok thanks' }, { text: '' }, { text: 'User LIVES_IN Lahore', explicit: true, title: 'Home' }, { text: 'User LIVES_IN Karachi', explicit: true, title: 'Home' },
  { text: 'The lesson learned: the build failed because the exe was locked, so close the window first next time.', title: 'Close the window first', evidence: 'PC log', tags: ['build'] },
  { text: 'The project JARVIS has a release milestone in March; the task status is on plan.', title: 'JARVIS: release?' }, { text: 'Bananas grow in warm places and need much water.', title: 'CON' }, { text: 'My password: correct-horse-battery is for the router at home.' }, { text: 'x'.repeat(20_001) },
];

export const notes = (work: string): Recording => ({
  name: 'notes',
  about: 'Notes in the Obsidian vault: where one goes, what the file holds, what is found again; names and paths that are refused',
  async cases() {
    const { SecondBrain } = await import('../../memory/secondBrain.js');
    const { brainPathProblem, parseNote, renderNote, safeName } = await import('../../memory/vault.js');
    const cases: Case[] = [];
    const vault = path.join(work, 'vault');
    fs.rmSync(vault, { recursive: true, force: true }); fs.rmSync(path.join(work, 'brain'), { recursive: true, force: true });
    fs.mkdirSync(path.join(vault, '.obsidian'), { recursive: true });
    fs.writeFileSync(path.join(vault, 'my own note.md'), 'I wrote this about bananas and routers.\n');
    let at = NOON;
    const brain = new SecondBrain({ env: { JARVIS_OBSIDIAN_VAULT: vault }, dataDir: path.join(work, 'brain'), now: () => at });
    const same = (o: unknown) => JSON.parse(JSON.stringify(plain(o ?? null, work)).replace(/\\\\/g, '/'));
    const tree = (dir = vault): string[] => fs.readdirSync(dir, { withFileTypes: true }).flatMap((e) => (e.isDirectory() ? tree(path.join(dir, e.name)) : [path.relative(vault, path.join(dir, e.name)).split(path.sep).join('/')])).sort();
    cases.push({ in: { start: 'an empty vault with one note of the owner' }, out: same(await answer(() => brain.initialize())) });
    cases.push({ in: { files: 'after the start' }, out: tree() });
    for (const note of NOTES) {
      at += 60_000;
      const short = { ...note, ...(String(note['text']).length > 1000 ? { text: '20,001 letters x' } : {}) };
      cases.push({ in: { remember: short }, out: same(await answer(() => ({ fits: (({ category, score, reason }) => ({ category: category.id, score, reason }))(brain.classify(note as never)), result: brain.remember(note as never) }))) });
    }
    cases.push({ in: { files: 'after all notes' }, out: tree() });
    for (const file of tree().filter((f) => /^JARVIS\/(0[3-8])/.test(f) && !/Index\.md$/.test(f))) cases.push({ in: { file }, out: same(fs.readFileSync(path.join(vault, file), 'utf8')) });
    for (const q of ['how long should answers be', 'where do I live', 'bananas', 'router', 'nothing like this']) cases.push({ in: { find: q }, out: same({ found: brain.search(q).map((r) => ({ ...r, score: Math.round(r.score * 1000) / 1000 })), forTheModel: brain.retrieveForTask(q) }) });
    cases.push({ in: { forget: 'User LIVES_IN Karachi' }, out: same(await answer(() => brain.forgetMemory('User LIVES_IN Karachi'))) });
    cases.push({ in: { owners: 'my own note.md' }, out: fs.readFileSync(path.join(vault, 'my own note.md'), 'utf8') });
    for (const name of ['a: b/c?', 'CON', '...', 'x'.repeat(120), 'normal name', ' .hidden ', 'com1.txt', 'ends with dot.']) cases.push({ in: { fileName: name }, out: await answer(() => safeName(name)) });
    for (const p of ['a/b.md', '../x.md', '/etc/x', 'C:/x', 'a//b', 'a/./b', 'NUL.md', 'a/b:c.md', '', 'a\\b.md', 'x'.repeat(201)]) cases.push({ in: { notePath: p }, out: brainPathProblem(p) ?? null });
    for (const text of ['---\na: 1\nb: true\nc: [x, "y z"]\nd: "q: r"\nbad line\n---\nBody\n', 'no head', '---\r\na: -2.5\r\n---\r\nBody']) { const n = parseNote(text); cases.push({ in: { note: text }, out: { ...n, again: renderNote(n.meta, n.body) } }); }
    return cases;
  },
});
