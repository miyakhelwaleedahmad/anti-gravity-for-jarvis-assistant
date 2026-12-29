/** Whole lives of the notes in the Obsidian vault (memory/secondBrain.ts, memoryIntelligence.ts): tests/record/recorder.ts. */

import * as fs from 'fs';
import * as path from 'path';
import { answer, type Case, type Recording } from './recorder.js';

const DAY = 86_400_000;
const NOON = Date.UTC(2026, 11, 28, 12);

type Step = [string, ...unknown[]];
const mine = (id: string, meta: string, text: string) => `---\njarvis_kind: memory\n${meta}\njarvis_managed: true\njarvis_id: ${id}\n---\n${text}`;
const issue = (more: object) => ({ issueId: 'iss-0123456789ab', signature: 'sig-aabbcc', component: 'tts', summary: 'the voice service did not answer on port 8001: refused', category: 'service', recurrenceCount: 0, verification: { passed: true, evidence: 'the voice answered twice' }, sourceLocation: { status: 'KNOWN', file: 'voice/tts.py', line: 12 }, ...more });

/** Each step gives its answer and every file it changed. */
const LIVES: Array<{ about: string; steps: Step[] }> = [
  { about: 'new spaces grow from what keeps coming back', steps: [
    ['start'],
    ['remember', { text: 'Tomatoes in the greenhouse want water twice each week.' }],
    ['remember', { text: 'The greenhouse window sticks when it rains.' }],
    ['days', 1],
    ['remember', { text: 'Greenhouse seeds arrive from the shop on Friday.', tags: ['shop, garden', 'spring'] }],
    ['remember', { text: 'Peppers in the greenhouse are hotter than tomatoes.', title: 'Peppers' }],
    ['find', 'greenhouse tomatoes'],
    ['organize'],
    ['days', 2],
    ['organize'],
    ['status'],
  ] },
  { about: 'spaces the owner asks for, refused ones, and two that are the same', steps: [
    ['space', 'cooking'], ['space', 'Cooking'], ['space', 'projects'], ['space', 'x'], ['space', 'A: strange / name'], ['space', 'deadlines'],
    ['space', 'french kitchen', { keywords: ['cooking', 'recipe', 'french', 'kitchen'], description: 'What is cooked in France.', type: 'recipes' }],
    ['space', 'home meals', { keywords: ['recipe', 'french', 'kitchen', 'home', 'meals'] }],
    ['remember', { text: 'A french recipe: onions, butter and time in the kitchen.', title: 'Onion soup' }],
    ['remember', { text: 'For meals at home the recipe is always too large.', title: 'Too much' }],
    ['days', 1], ['organize'], ['remember', { text: 'Another french recipe for the kitchen: cooking pears in wine.', title: 'Pears' }], ['find', 'french recipe'], ['status'],
  ] },
  { about: 'a word that is taken makes no space, and is not tried again for a day', steps: [
    ...['The first milestone was late.', 'Another milestone, a good one.', 'No milestone at all!'].map((text, i) => ['owner', `JARVIS/08 Memory Inbox/Note ${i}.md`, mine(`mem-${i}`, `category: inbox\ncreated: "2026-12-2${i}T10:00:00.000Z"\nmoves: ${i}`, `# Note ${i}\n\n${text}\n`)] as Step),
    ['owner', 'JARVIS/08 Memory Inbox/Own.md', 'My own milestone note.\n'], ['organize'], ['organize'], ['days', 2], ['organize'],
    ['space', 'late things', { keywords: ['late', 'milestone'] }], ['organize'], ['organize'],
  ] },
  { about: 'two new spaces a day, no more, and a note moves three times at most', steps: [
    ...['Violin lessons are loud.', 'My violin is brown.', 'The violin wants strings.', 'Soup with onions.', 'Onions make me cry.', 'Red onions are sweet.', 'The kayak leaks.', 'A kayak on the lake.', 'Paint for the kayak.'].map((text, i) => ['owner', `JARVIS/08 Memory Inbox/Note ${i}.md`, mine(`mem-${i}`, `category: inbox\ncreated: "2026-12-2${i}T10:00:00.000Z"${i ? `\nmoves: ${i === 4 ? 3 : 1}` : ''}`, `# Note ${i}\n\n${text}\n\n## History\n\n- one\n`)] as Step),
    ['organize'], ['organize'], ['days', 1], ['organize'],
  ] },
  { about: 'the vault is away and comes back', steps: [
    ['remember', { text: 'The router stands behind the green sofa in the hall.', title: 'Router' }],
    ['away'],
    ['remember', { text: 'The spare key hangs beside the garage door.', title: 'Router' }], ['remember', { text: 'My password: correct-horse-battery opens the garage.', title: 'Garage' }],
    ['did', 'open notepad', 'success'], ['did', 'find   my\nkeys', 'failed', 'nothing was found'], ['lesson', issue({})], ['learn', 'I like funny stories'], ['find', 'router'], ['forget', 'x'], ['organize'], ['start'], ['status'], ['sync'],
    ['back'], ['owner', 'JARVIS/07 Daily Logs/2026-12-28.md', 'My own diary.\n'], ['sync'], ['remove', 'JARVIS/07 Daily Logs/2026-12-28.md'], ['sync'], ['sync'], ['status'], ['did', 'close notepad', 'blocked', 'policy'],
  ] },
  { about: 'what the owner wrote is never changed', steps: [
    ['owner', 'JARVIS/08 Memory Inbox/Boat.md', '# Boat\n\nMy boat lies in the harbour.\n'], ['owner', 'JARVIS/08 Memory Inbox/Memory Inbox Index.md', 'Mine.\n'], ['owner', 'JARVIS/09 Templates/Preferences Template.md', 'Mine too.\n'],
    ['owner', 'Harbour.md', '---\ntags: [boat]\n---\nThe harbour master has api_key=abcdefghijklmnop1234567890 for the boat.\n- 2026 the harbour burned\n'], ['owner', '.trash/Old.md', 'harbour'], ['owner', 'pictures/harbour.txt', 'harbour'],
    ['start'], ['remember', { text: 'The boat needs new paint before the summer, says the harbour.', title: 'Boat' }], ['find', 'harbour boat'], ['forget', 'My boat lies in the harbour.'], ['organize'], ['context', 'where is my boat in the harbour'], ['context', 'nothing'],
  ] },
  { about: 'yes becomes no, and back', steps: [
    ['remember', { text: 'User IS vegetarian', explicit: true, source: 'owner' }], ['remember', { text: 'User IS_NOT vegetarian', explicit: true, source: 'owner' }], ['forget', 'User IS vegetarian'], ['forget', 'User IS_NOT vegetarian'], ['forget', 'User IS_NOT vegetarian'], ['forget', ''],
    ['remember', { text: 'User LIVES_IN Lahore', explicit: true }], ['remember', { text: 'User LIVES_IN Karachi', source: 'agents', explicit: true }], ['remember', { text: 'User LIVES_IN Multan', source: 'owner', explicit: true }], ['find', 'karachi multan lahore'],
    ['owner', 'JARVIS/08 Memory Inbox/Early.md', mine('mem-e8c2a72c0b7f', 'category: inbox', '# Early\n\nUser LIKES cricket\n')], ['remember', { text: 'User DISLIKES cricket', explicit: true }],
  ] },
  { about: 'lessons and the log of a day', steps: [
    ['lesson', issue({ verification: undefined })], ['lesson', issue({ verification: { passed: false, evidence: 'no' } })], ['lesson', issue({})], ['days', 1], ['lesson', issue({ recurrenceCount: 2, verification: { passed: true, evidence: 'it answered again' } })],
    ['lesson', issue({ signature: 'sig-ddee', sourceLocation: { status: 'EXTERNAL' } })], ['lesson', issue({ signature: 'sig-ff', component: 'a/b', sourceLocation: undefined })],
    ['did', 'open the door', 'success'], ['did', 'x'.repeat(200), 'failed', 'y'.repeat(300)], ['did', 'my password is correct-horse-battery', 'blocked'], ['days', 1], ['did', 'open the door', 'success'],
  ] },
  { about: 'the notes about earlier repairs move once', steps: [
    ['owner', 'JARVIS/Repairs/iss-0123456789ab.md', '---\njarvis_issue_id: iss-0123456789ab\n---\nOpen\n'], ['owner', 'JARVIS/Repairs/iss-0123456789ac.md', 'Not from JARVIS\n'], ['owner', 'JARVIS/Repairs/notes.md', 'Mine\n'],
    ['owner', 'JARVIS/Repairs/Resolved/iss-0123456789ad.md', '---\njarvis_issue_id: iss-0123456789ad\r\n---\nClosed\n'], ['owner', 'JARVIS/Repairs/Resolved/iss-0123456789ae.md', '---\njarvis_issue_id: iss-0123456789ae\n---\nClosed\n'], ['owner', 'JARVIS/02 Resolved Errors/iss-0123456789ae.md', 'There already\n'],
    ['start'], ['start'],
  ] },
  { about: 'likes and dislikes', steps: [
    ['learn', 'hello'], ['learn', 'I like maybe sad stories'], ['likings', 'story'], ['recall', 'story'], ['unlike', 'story'],
    ['learn', 'I like funny stories'], ['learn', 'Jarvis, remember that I love science fiction'], ['learn', 'I like funny stories.'], ['learn', 'I like short poems and stories about dragons'], ['likings', 'story'], ['likings', 'poem'], ['likings', 'creative'],
    ['learn', "I don't like funny stories anymore, I prefer stories about old ships"], ['likings', 'story'], ['learn', 'what are my story preferences?'], ['recall', 'creative'],
    ['again'], ['learn', 'I hate long jokes and I like dry jokes'], ['learn', 'forget that I like dry jokes'], ['unlike', 'joke', 'dry'], ['unlike', 'story'], ['unlike', 'creative'], ['recall', 'creative'],
  ] },
  { about: 'the owner edits the likings by hand', steps: [
    ['learn', 'I like funny stories'], ['learn', 'I like funny poems'], ['days', 1],
    ['owner', 'JARVIS/03 Preferences/Second.md', mine('pref-2', 'type: preference\nmemory_domain: creative\nsubject: story\nstance: like\ntopic: funny\nphrase: funny stories\nstatus: active\ncreated: "2026-12-29T09:00:00.000Z"', '# Second\n\nMe too.\n\n## Related\n\n- [[Likes funny poems]]\n- [[Likes funny stories]]\n')],
    ['owner', 'JARVIS/03 Preferences/Mine.md', '---\ntype: preference\nmemory_domain: creative\nsubject: story\nstance: dislike\ntopic: funny\nstatus: active\n---\nI do not like them.\n'],
    ['likings', 'story'], ['recall', 'story'], ['tidy'], ['learn', 'I like funny stories'], ['unlike', 'story', 'funny'], ['unlike', 'story'], ['tidy'],
  ] },
  { about: 'a liking with quotes in it', steps: [['learn', 'I like "dark" stories'], ['learn', 'I like "dark" stories'], ['learn', "I don't like \"dark\" stories"], ['likings', 'story']] },
  { about: 'no vault', steps: [['off'], ['start'], ['remember', { text: 'The router stands behind the green sofa.' }], ['forget', 'x'], ['find', 'router'], ['learn', 'I like funny stories'], ['recall', 'story'], ['likings', 'story'], ['did', 'x', 'success'], ['lesson', issue({})], ['status'], ['sync']] },
  { about: 'not a vault', steps: [['bare'], ['start'], ['status'], ['note'], ['start']] },
];

export const vault = (work: string): Recording => ({
  name: 'vault',
  about: 'Lives of an Obsidian vault: new spaces, a vault that is away, the owner\'s own notes, lessons, the log of a day, likes and dislikes; every file after every step',
  async cases() {
    const { SecondBrain } = await import('../../memory/secondBrain.js') as any;
    const { MemoryIntelligence, preferenceContext } = await import('../../memory/memoryIntelligence.js') as any;
    const place = (s: string): string => (process.platform === 'win32' ? s.replace(new RegExp(work.replace(/[.*+?^${}()|[\]\\]/g, '\\$&'), 'gi'), '<work>').replace(/<work>(?:[\\/][\w.-]+)+/g, (m) => m.replace(/\\/g, '/')) : s.split(work).join('<work>'));
    const named = (v: any): any => (typeof v === 'string' ? place(v) : Array.isArray(v) ? v.map(named) : v && typeof v === 'object' ? Object.fromEntries(Object.entries(v).filter(([, x]) => x !== undefined).map(([k, x]) => [k, named(x)])) : v);
    const folder = path.join(work, 'vault');
    const data = path.join(work, 'brain');
    const texts = (dir: string): Record<string, string> => Object.assign({}, ...(fs.existsSync(dir) ? fs.readdirSync(dir, { withFileTypes: true }) : []).map((e) => (e.isDirectory() ? texts(path.join(dir, e.name)) : { [path.join(dir, e.name)]: fs.readFileSync(path.join(dir, e.name), 'utf8') })));
    const files = () => Object.fromEntries(Object.entries({ ...texts(folder), ...texts(data) }).sort(([a], [b]) => (a.replace(/\\/g, '/') < b.replace(/\\/g, '/') ? -1 : 1)).map(([file, text]) => {
      const name = path.relative(work, file).split(path.sep).join('/');
      if (name.endsWith('.jsonl')) return [name, text.split('\n').filter(Boolean).map((l) => { const { at: _at, ...rest } = JSON.parse(l); return named(rest); })];
      return [name, name.endsWith('.json') ? named(JSON.parse(text)) : text];
    }));
    const cases: Case[] = [];
    for (const life of LIVES) {
      for (const dir of [folder, `${folder}-away`, data]) fs.rmSync(dir, { recursive: true, force: true });
      fs.mkdirSync(path.join(folder, '.obsidian'), { recursive: true });
      const env: Record<string, string> = { JARVIS_OBSIDIAN_VAULT: folder };
      let at = NOON;
      const now = () => at;
      let brain: any;
      let likes: any;
      const again = () => { brain = new SecondBrain({ env, dataDir: data, now }); likes = new MemoryIntelligence(brain, now); };
      again();
      let before: Record<string, unknown> = {};
      for (const [what, a, b, c] of life.steps as any[]) {
        at += 60_000;
        const got = await answer(() => {
          switch (what) {
            case 'start': return brain.initialize();
            case 'remember': return brain.remember(a);
            case 'forget': return brain.forgetMemory(a);
            case 'find': return brain.search(a).map((h: any) => ({ ...h, score: Math.round(h.score * 1000) / 1000 }));
            case 'context': return brain.retrieveForTask(a);
            case 'organize': { const r = brain.organize(); return { ...r, inbox: brain.inboxCount() }; }
            case 'space': { const s = brain.createCategory(a, { origin: 'requested', reason: 'asked by the owner', ...b }); return s.folder; }
            case 'lesson': return { ...brain.noteResolvedIssue(a), known: brain.lessons().length };
            case 'did': return brain.noteTaskOutcome(a, b, c);
            case 'status': return brain.status();
            case 'sync': return brain.sync();
            case 'learn': return likes.learn(a);
            case 'recall': return likes.recall(a);
            case 'unlike': return likes.forget(a, b);
            case 'likings': return preferenceContext(a, likes);
            case 'tidy': return likes.maintain();
            case 'days': at += a * DAY; return null;
            case 'again': return again();
            case 'owner': fs.mkdirSync(path.dirname(path.join(folder, a)), { recursive: true }); fs.writeFileSync(path.join(folder, a), b); return again();
            case 'remove': fs.unlinkSync(path.join(folder, a)); return again();
            case 'away': return fs.renameSync(folder, `${folder}-away`);
            case 'back': return fs.renameSync(`${folder}-away`, folder);
            case 'off': env['JARVIS_OBSIDIAN_VAULT'] = ' '; return null;
            case 'bare': return fs.rmdirSync(path.join(folder, '.obsidian'));
            case 'note': fs.mkdirSync(path.join(folder, '.obsidian')); fs.writeFileSync(path.join(folder, 'a.md'), 'x'); env['JARVIS_OBSIDIAN_VAULT'] = path.join(folder, 'a.md'); return null;
            default: throw new Error(`no step ${what}`);
          }
        });
        const after = files();
        // A folder that is away is not a change of its files.
        const changed = Object.fromEntries(Object.entries(after).filter(([f, t]) => JSON.stringify(before[f]) !== JSON.stringify(t)));
        const gone = Object.keys(before).filter((f) => !(f in after));
        const step = JSON.parse(JSON.stringify([what, a, b, c].filter((x) => x !== undefined)));
        cases.push({ in: { life: life.about, step }, out: { got: named(got ?? null), ...(what === 'away' || what === 'back' ? {} : { ...(Object.keys(changed).length ? { files: changed } : {}), ...(gone.length ? { gone: gone.sort() } : {}) }) } });
        before = after;
      }
    }
    return cases;
  },
});
