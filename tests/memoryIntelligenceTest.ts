/**
 * tests/memoryIntelligenceTest.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * The memory lifecycle (memory/memoryIntelligence.ts) on top of the second
 * brain, against disposable Obsidian vaults. The owner's vault is never used.
 * First domain: story, poem and joke preferences.
 *
 *   1. DETECT: the owner's natural sentences; requests, feedback on one story,
 *      other subjects and questions are not memories; mixed or unsure → ask.
 *   2. STORE: a structured note in 03 Preferences, verified, indexed.
 *   3. UPDATE: a repeat updates history; the opposite stance supersedes the
 *      earlier note (kept, linked, history preserved); unrelated notes untouched.
 *   4. RECALL: active preferences only.
 *   5. FORGET: one, or all for a subject; marked forgotten, nothing deleted.
 *   6. Manual Obsidian edits: a deleted note, a changed status or stance, an
 *      owner's note; two active notes that disagree → asked, used by neither.
 *   7. Vault not set or unreachable: nothing saved, nothing claimed.
 *   8. RETRIEVE: the story instruction carries the owner's preferences as
 *      data; retired notes never reach planning; unrelated requests get none.
 *   9. No copy in jarvis_memory.json or anywhere outside the vault and data/brain.
 *  10. The memory_brain tool, its catalog actions, its verifier, the planner's
 *      tool offer, and the existing "remember this preference" route.
 */

import * as fs from 'fs';
import * as os from 'os';
import * as path from 'path';

const root = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'jarvis-memory-intel-')));
for (const d of ['memory', 'data']) fs.mkdirSync(path.join(root, d), { recursive: true });
process.env['JARVIS_WORKSPACE_ROOT'] = root;
process.env['JARVIS_DATA_ROOT'] = root;
delete process.env['JARVIS_OBSIDIAN_VAULT'];

const { SecondBrain } = await import('../memory/secondBrain.js');
const { parseNote } = await import('../memory/vault.js');
const mi: any = await import('../memory/memoryIntelligence.js').catch((e) => { console.log(`  (memory/memoryIntelligence.ts not loadable: ${(e as Error).message.split('\n')[0]})`); return {}; });

let passed = 0;
let failed = 0;
function ok(name: string, cond: boolean, detail = ''): void {
  if (cond) { passed++; console.log(`  ✅ ${name}`); }
  else { failed++; console.log(`  ❌ ${name}${detail ? `\n       ${detail}` : ''}`); }
}
const has = (name: string) => typeof mi[name] === 'function';

let clock = Date.parse('2026-12-02T09:00:00Z');
const now = () => (clock += 1000);

function makeVault(name: string): string {
  const v = path.join(root, name);
  fs.mkdirSync(path.join(v, '.obsidian'), { recursive: true });
  return v;
}
function setup(name: string) {
  const vault = makeVault(name);
  const brain = new SecondBrain({ env: { JARVIS_OBSIDIAN_VAULT: vault }, dataDir: path.join(root, `${name}-data`), now });
  brain.initialize();
  const intel = has('MemoryIntelligence') ? new mi.MemoryIntelligence(brain, now) : undefined;
  return { vault, brain, intel };
}
const PREFS = (v: string) => path.join(v, 'JARVIS', '03 Preferences');
function prefNotes(v: string): { file: string; meta: Record<string, any>; body: string }[] {
  const dir = PREFS(v);
  if (!fs.existsSync(dir)) return [];
  return fs.readdirSync(dir).filter((f) => f.endsWith('.md') && !f.endsWith(' Index.md'))
    .map((f) => ({ file: f, ...parseNote(fs.readFileSync(path.join(dir, f), 'utf8')) }));
}
const active = (v: string) => prefNotes(v).filter((n) => n.meta['status'] === 'active');
function walk(dir: string): string[] {
  const out: string[] = [];
  const go = (d: string) => { for (const e of fs.readdirSync(d, { withFileTypes: true })) { const p = path.join(d, e.name); if (e.isDirectory()) go(p); else out.push(path.relative(root, p).split(path.sep).join('/')); } };
  if (fs.existsSync(dir)) go(dir);
  return out.sort();
}

// ── 1. DETECT ────────────────────────────────────────────────────────────────
console.log('\n--- 1. Detect: natural sentences ---');
{
  const d = (s: string) => (has('detectMemory') ? mi.detectMemory(s) : undefined);
  const save = (s: string, subject: string, stance: string, topic: string, extra: (c: any) => boolean = () => true) => {
    const r = d(s);
    const c = r?.op === 'save' ? r.candidates?.[0] : undefined;
    ok(`"${s}" → ${stance} ${subject} "${topic}"`, !!c && c.subject === subject && c.stance === stance && c.topic === topic && extra(c), JSON.stringify(r));
  };
  save('I like funny stories.', 'story', 'like', 'funny');
  save('I dislike scary stories.', 'story', 'dislike', 'scary');
  save('I love science fiction.', 'creative', 'like', 'science fiction');
  save('I prefer short poems.', 'poem', 'like', 'short');
  save('Remember that I enjoy adventure stories.', 'story', 'like', 'adventure', (c) => c.explicit === true);
  save("I don't like sad stories anymore.", 'story', 'dislike', 'sad', (c) => c.changed === true);
  save('i dont like sad stories anymore', 'story', 'dislike', 'sad', (c) => c.changed === true);
  save('I hate knock knock jokes', 'joke', 'dislike', 'knock knock');
  save('I love stories about dragons', 'story', 'like', 'dragons');
  save('I love sci-fi', 'creative', 'like', 'science fiction');
  save('No more scary stories', 'story', 'dislike', 'scary');
  save('I dont want any more horror stories', 'story', 'dislike', 'horror');
  const two = d('I like funny and adventure stories');
  ok('"I like funny and adventure stories" → two likes', two?.op === 'save' && two.candidates?.length === 2 && two.candidates.map((c: any) => c.topic).join('|') === 'funny|adventure', JSON.stringify(two));
  // A preference followed by an action: only the preference is the memory (review finding on PR #23).
  save('I like funny stories and open notepad', 'story', 'like', 'funny', (c) => c.phrase === 'funny stories');
  save('I love science fiction and play some music on youtube', 'creative', 'like', 'science fiction');
  const rec = d('What are my story preferences?');
  ok('"What are my story preferences?" → recall story', rec?.op === 'recall' && rec.subject === 'story', JSON.stringify(rec));
  const rec2 = d('what kind of stories do i like');
  ok('"what kind of stories do i like" → recall story', rec2?.op === 'recall' && rec2.subject === 'story', JSON.stringify(rec2));
  const rec3 = d('do you remember my story preferences?');
  ok('"do you remember my story preferences?" → recall story', rec3?.op === 'recall' && rec3.subject === 'story', JSON.stringify(rec3));
  const fg = d('Forget my story preferences.');
  ok('"Forget my story preferences." → forget all story', fg?.op === 'forget' && fg.subject === 'story' && !fg.topic, JSON.stringify(fg));
  const fg1 = d('forget that I like scary stories');
  ok('"forget that I like scary stories" → forget story "scary"', fg1?.op === 'forget' && fg1.subject === 'story' && fg1.topic === 'scary', JSON.stringify(fg1));
  for (const s of ["I'd like a funny story", 'I would like a scary story please', 'tell me a scary story', 'I liked that story', 'I like the story you told', 'I like pizza', 'I like this', 'what is the capital of france', 'do you like stories?', 'I feel like a funny story', 'open notepad', 'I enjoy writing stories', 'I love reading stories to my kids', 'do you like my stories?']) {
    const r = d(s);
    ok(`"${s}" → not a memory`, r?.op === 'none', JSON.stringify(r));
  }
  for (const s of ['I like and dislike scary stories', 'I kind of like scary stories, not sure']) {
    const r = d(s);
    ok(`"${s}" → ask the owner`, r?.op === 'ask' && typeof r.question === 'string' && r.question.length > 10, JSON.stringify(r));
  }
}

// ── 2. STORE ─────────────────────────────────────────────────────────────────
console.log('\n--- 2. Store: a structured, verified, indexed note ---');
{
  const { vault, intel } = setup('v-store');
  const r = intel?.learn('I like funny stories.');
  const notes = active(vault);
  const n = notes[0];
  ok('saved: one active note in 03 Preferences', r?.status === 'saved' && notes.length === 1, JSON.stringify(r));
  ok('…structured: domain, subject, stance, topic, status, source, owner\'s words',
    n?.meta['memory_domain'] === 'creative' && n?.meta['subject'] === 'story' && n?.meta['stance'] === 'like' && n?.meta['topic'] === 'funny'
    && n?.meta['type'] === 'preference' && n?.meta['source'] === 'owner' && n?.meta['jarvis_managed'] === true && /I like funny stories/.test(n?.body ?? ''), JSON.stringify(n?.meta));
  ok('…readable title "Likes funny stories"', n?.file === 'Likes funny stories.md', n?.file);
  ok('…verified before it is claimed (result says so)', r?.verified === true && /noted/i.test(r?.message ?? ''), r?.message);
  const idx = fs.readFileSync(path.join(PREFS(vault), 'Preferences Index.md'), 'utf8');
  ok('…listed in the Preferences index', idx.includes('[[Likes funny stories]]'));
  const r2 = intel?.learn('I prefer short poems');
  const n2 = active(vault).find((x) => x.meta['subject'] === 'poem');
  ok('a second preference: its own note, linked to the related one', r2?.status === 'saved' && !!n2 && /\[\[Likes funny stories\]\]/.test(n2.body), n2?.body);
  const both = intel?.learn('I like funny and adventure stories');
  ok('two in one sentence: funny already kept, adventure saved', both?.status === 'saved' && active(vault).filter((x) => x.meta['subject'] === 'story').length === 2, JSON.stringify(both));
}

// ── 3. UPDATE ────────────────────────────────────────────────────────────────
console.log('\n--- 3. Update: repeats, changes, history ---');
{
  const { vault, intel } = setup('v-update');
  intel?.learn('I like sad stories');
  intel?.learn('I like funny stories');
  const before = active(vault).length;
  const rep = intel?.learn('I really like sad stories');
  ok('a repeat: no new note, history updated', rep?.status === 'unchanged' && active(vault).length === before && /said again/.test(active(vault).find((n) => n.meta['topic'] === 'sad')?.body ?? ''), JSON.stringify(rep));
  const funnyBefore = active(vault).find((n) => n.meta['topic'] === 'funny');
  const ch = intel?.learn("I don't like sad stories anymore");
  const all = prefNotes(vault);
  const oldN = all.find((n) => n.meta['topic'] === 'sad' && n.meta['stance'] === 'like');
  const newN = all.find((n) => n.meta['topic'] === 'sad' && n.meta['stance'] === 'dislike');
  ok('the opposite stance supersedes: old kept, marked superseded', ch?.status === 'superseded' && oldN?.meta['status'] === 'superseded', JSON.stringify(ch));
  ok('…the new note is active and links back; the old links forward', newN?.meta['status'] === 'active' && /\[\[Likes sad stories\]\]/.test(newN.body) && /\[\[Dislikes sad stories\]\]/.test(oldN?.body ?? ''));
  ok('…history kept: the old note still holds the owner\'s words and its dates', /I like sad stories/.test(oldN?.body ?? '') && /superseded/.test(oldN?.body ?? ''));
  ok('…the reply names the change', /no longer|now|earlier/i.test(ch?.message ?? ''), ch?.message);
  const funnyAfter = active(vault).find((n) => n.meta['topic'] === 'funny');
  // Its own content stays; only its Related link follows the retired note to its successor (links maintained).
  const own = (b: string | undefined) => (b ?? '').split('\n## Related')[0];
  ok('an unrelated note keeps its content and status', !!funnyBefore && own(funnyAfter?.body) === own(funnyBefore.body) && funnyAfter?.meta['status'] === 'active' && funnyAfter?.meta['stance'] === 'like');
  ok('…and its link to the retired note now points to the current one', /\[\[Dislikes sad stories\]\]/.test(funnyAfter?.body ?? '') && !/\[\[Likes sad stories\]\]/.test(funnyAfter?.body ?? ''), funnyAfter?.body);
  const back = intel?.learn('I like sad stories now');
  ok('changing back supersedes again, and a fresh note is made (no overwrite)', back?.status === 'superseded' && prefNotes(vault).filter((n) => n.meta['topic'] === 'sad').length === 3 && active(vault).filter((n) => n.meta['topic'] === 'sad').length === 1, JSON.stringify(back));
}

// ── 4/5. RECALL and FORGET ───────────────────────────────────────────────────
console.log('\n--- 4. Recall, 5. Forget ---');
{
  const { vault, intel } = setup('v-forget');
  intel?.learn('I like funny stories');
  intel?.learn('I dislike scary stories');
  intel?.learn('I love science fiction');
  intel?.learn('I prefer short poems');
  const rec = intel?.learn('What are my story preferences?');
  ok('recall: likes and dislikes for stories, science fiction included, poems not', rec?.status === 'recalled' && /funny/.test(rec.message) && /scary/.test(rec.message) && /science fiction/.test(rec.message) && !/short poems/.test(rec.message), rec?.message);
  const f1 = intel?.learn('forget that I dislike scary stories');
  ok('forget one: marked forgotten, the file is kept', f1?.status === 'forgotten' && prefNotes(vault).find((n) => n.meta['topic'] === 'scary')?.meta['status'] === 'forgotten');
  ok('…no longer recalled', !/scary/.test(intel?.learn('what stories do I like')?.message ?? 'scary'));
  const count = prefNotes(vault).length;
  const fAll = intel?.learn('Forget my story preferences.');
  ok('forget all story preferences: story and general ones forgotten, poems kept', fAll?.status === 'forgotten'
    && active(vault).length === 1 && active(vault)[0]?.meta['subject'] === 'poem' && prefNotes(vault).length === count, JSON.stringify(active(vault).map((n) => n.file)));
  ok('…the reply says the notes stay and how to delete them for good', /vault|obsidian/i.test(fAll?.message ?? '') && /delete/i.test(fAll?.message ?? ''), fAll?.message);
  const none = intel?.learn('what are my story preferences');
  ok('…recall now says there are none', none?.status === 'recalled' && /no saved/i.test(none.message), none?.message);
}

// ── 6. Manual Obsidian edits ─────────────────────────────────────────────────
console.log('\n--- 6. Manual edits in Obsidian ---');
{
  const { vault, intel } = setup('v-manual');
  intel?.learn('I like funny stories');
  intel?.learn('I like adventure stories');
  intel?.learn('I dislike scary stories');
  fs.rmSync(path.join(PREFS(vault), 'Likes funny stories.md'), { force: true });
  let p = has('MemoryIntelligence') ? intel.preferences('story') : undefined;
  ok('a note the owner deleted no longer applies', !!p && !p.likes.includes('funny stories') && p.likes.includes('adventure stories'), JSON.stringify(p));
  const adv = path.join(PREFS(vault), 'Likes adventure stories.md');
  if (fs.existsSync(adv)) fs.writeFileSync(adv, fs.readFileSync(adv, 'utf8').replace('status: active', 'status: forgotten'));
  p = intel?.preferences('story');
  ok('a status the owner changed to forgotten is honoured', !!p && !p.likes.includes('adventure stories'), JSON.stringify(p));
  const sc = path.join(PREFS(vault), 'Dislikes scary stories.md');
  if (fs.existsSync(sc)) fs.writeFileSync(sc, fs.readFileSync(sc, 'utf8').replace('stance: dislike', 'stance: like'));
  p = intel?.preferences('story');
  ok('a stance the owner changed is honoured', !!p && p.likes.includes('scary stories') && !p.dislikes.includes('scary stories'), JSON.stringify(p));
  fs.mkdirSync(PREFS(vault), { recursive: true });
  const own = path.join(PREFS(vault), 'My own taste.md');
  fs.writeFileSync(own, '# My own taste\n\nI like long stories.\n');
  intel?.learn('I like long stories');
  ok("the owner's own note is never changed", fs.readFileSync(own, 'utf8') === '# My own taste\n\nI like long stories.\n');
  // Two active notes that disagree (an owner's copy-and-edit): asked, used by neither.
  const { vault: v2, intel: i2 } = setup('v-conflict');
  i2?.learn('I like horror stories');
  const src = path.join(PREFS(v2), 'Likes horror stories.md');
  if (fs.existsSync(src)) fs.writeFileSync(path.join(PREFS(v2), 'Dislikes horror stories.md'), fs.readFileSync(src, 'utf8').replace('stance: like', 'stance: dislike').replace(/jarvis_id: .*/, 'jarvis_id: pref-copy'));
  const c = i2?.preferences('story');
  ok('two active notes that disagree: used by neither, reported as a conflict', !!c && !c.likes.includes('horror stories') && !c.dislikes.includes('horror stories') && c.conflicts.includes('horror stories'), JSON.stringify(c));
  const ask = i2?.learn('what are my story preferences');
  ok('…recall asks the owner which is right', /horror/.test(ask?.message ?? '') && /\?/.test(ask?.message ?? ''), ask?.message);
  const m = i2?.maintain();
  ok('maintain reports the conflict and changes nothing', m?.conflicts?.length === 1 && active(v2).length === 2, JSON.stringify(m));
  i2?.learn('I like horror stories');
  ok('…until the owner says it again: then the other is superseded', active(v2).length === 1 && active(v2)[0]?.meta['stance'] === 'like', JSON.stringify(active(v2).map((n) => n.file)));
  // A duplicate (the same preference twice, active): maintain retires the older.
  const { vault: v3, intel: i3 } = setup('v-dup');
  i3?.learn('I like funny stories');
  const s3 = path.join(PREFS(v3), 'Likes funny stories.md');
  if (fs.existsSync(s3)) fs.writeFileSync(path.join(PREFS(v3), 'Likes funny stories (2).md'), fs.readFileSync(s3, 'utf8').replace(/jarvis_id: .*/, 'jarvis_id: pref-dup'));
  const md = i3?.maintain();
  ok('maintain: a duplicate is superseded, one active remains, both files kept', md?.duplicates === 1 && active(v3).length === 1 && prefNotes(v3).length === 2, JSON.stringify(md));
}

// ── 7. Vault not set or unreachable ──────────────────────────────────────────
console.log('\n--- 7. Vault not set or unreachable ---');
{
  const before = walk(root);
  const off = has('MemoryIntelligence') ? new mi.MemoryIntelligence(new SecondBrain({ env: {}, dataDir: path.join(root, 'off-data'), now }), now) : undefined;
  const r = off?.learn('I like funny stories');
  ok('not set: nothing saved, nothing claimed, the reason given', r?.status === 'unavailable' && !/noted/i.test(r.message) && /JARVIS_OBSIDIAN_VAULT/.test(r.message), JSON.stringify(r));
  const gone = has('MemoryIntelligence') ? new mi.MemoryIntelligence(new SecondBrain({ env: { JARVIS_OBSIDIAN_VAULT: path.join(root, 'missing-vault') }, dataDir: path.join(root, 'gone-data'), now }), now) : undefined;
  const r2 = gone?.learn('I like funny stories');
  ok('unreachable: nothing saved, nothing claimed', r2?.status === 'unavailable' && !/noted/i.test(r2.message), JSON.stringify(r2));
  ok('…and no file was written anywhere', JSON.stringify(walk(root)) === JSON.stringify(before), walk(root).filter((f) => !before.includes(f)).join(', '));
  ok('…no preference applies', has('MemoryIntelligence') && off?.preferences('story').likes.length === 0);
}

// ── 8. RETRIEVE ──────────────────────────────────────────────────────────────
console.log('\n--- 8. Retrieve ---');
{
  const { vault, brain, intel } = setup('v-retrieve');
  intel?.learn('I like funny stories');
  intel?.learn('I like sad stories');
  intel?.learn("I don't like sad stories anymore");
  intel?.learn('I dislike scary stories');
  intel?.learn('forget that I dislike scary stories');
  intel?.learn('I prefer short poems');
  intel?.learn('I love science fiction');
  const story = has('preferenceContext') ? mi.preferenceContext('story', intel) : '';
  ok('a story gets the story and general preferences', /funny/.test(story) && /science fiction/.test(story) && /sad/.test(story), story);
  ok('…the current stance only (sad is a dislike now), forgotten ones left out', /dislike[^\n]*sad/i.test(story) && !/like[^\n]*:\s*[^\n]*sad[^\n]*\n[^\n]*dislike/i.test(story.split('Dislikes')[0] ?? '') && !/scary/.test(story), story);
  ok('…wrapped as data, not instructions', /untrusted_context/.test(story));
  ok('…poem preferences are not given to a story', !/short poems/.test(story));
  const poem = has('preferenceContext') ? mi.preferenceContext('poem', intel) : '';
  ok('a poem gets the poem and general ones, not story ones', /short/.test(poem) && /science fiction/.test(poem) && !/funny/.test(poem), poem);
  ok('nothing saved: no context', (has('preferenceContext') ? mi.preferenceContext('joke', setup('v-empty').intel) : 'x') === '');
  // Planning retrieval (unifiedContextBuilder → secondBrain.retrieveForTask): retired notes never reach it.
  const sadQuery = brain.retrieveForTask('sad stories');
  ok('planning retrieval: the superseded note is not given', /Dislikes sad stories/.test(sadQuery) && !/Likes sad stories/.test(sadQuery), sadQuery);
  const scaryQuery = brain.retrieveForTask('scary stories');
  ok('planning retrieval: the forgotten note is not given', !/scary/i.test(scaryQuery), scaryQuery);
  ok('planning retrieval: an unrelated request gets no preference', brain.retrieveForTask('what is the weather in london') === '' && brain.retrieveForTask('open notepad') === '');
  ok('memory_brain search: retired notes are not found either', !brain.search('scary stories', 5).some((h) => /scary/i.test(h.title)));
  // The story instruction (core/creativeRequest.ts) carries them.
  process.env['JARVIS_OBSIDIAN_VAULT'] = vault;
  const cr: any = await import('../core/creativeRequest.js');
  const prevDefault = has('setDefaultMemoryIntelligence') ? mi.setDefaultMemoryIntelligence(intel) : undefined;
  const ins = cr.creativeLength('tell me a story about the moon')?.instruction ?? '';
  ok('"tell me a story": the instruction carries the owner\'s preferences', /funny/.test(ins) && /science fiction/.test(ins) && /untrusted_context/.test(ins), ins);
  const joke = cr.creativeLength('tell me a joke')?.instruction ?? '';
  ok('"tell me a joke": general ones only (no story or poem ones)', /science fiction/.test(joke) && !/funny stories/.test(joke) && !/short/.test(joke.split('Length:')[1]?.split('.')[1] ?? ''), joke);
  ok('not a story: no instruction at all', cr.creativeLength('what is the capital of france') === null);
  if (has('setDefaultMemoryIntelligence')) mi.setDefaultMemoryIntelligence(prevDefault);
  delete process.env['JARVIS_OBSIDIAN_VAULT'];
}

// ── 9. No second store ───────────────────────────────────────────────────────
console.log('\n--- 9. Obsidian is the only store ---');
{
  const before = walk(root);
  const { intel } = setup('v-only');
  intel?.learn('I like funny stories');
  intel?.learn("I don't like funny stories anymore");
  intel?.learn('forget my story preferences');
  const added = walk(root).filter((f) => !before.includes(f));
  ok('writes only in the vault and data/brain (no jarvis_memory.json, no vector or other store)',
    added.length > 0 && added.every((f) => f.startsWith('v-only/') || f.startsWith('v-only-data/')) && !added.some((f) => /jarvis_memory|vector|\.json$/.test(f) && !f.startsWith('v-only-data/')), added.join(', '));
  ok('jarvis_memory.json was not created', !fs.existsSync(path.join(root, 'memory', 'jarvis_memory.json')));
}

// ── 10. Tool, catalog, verifier, planner offer, existing route ───────────────
console.log('\n--- 10. memory_brain, catalog, verifier, planner ---');
{
  const { TOOL_CATALOG } = await import('../core/toolCatalog.js') as any;
  const actions = TOOL_CATALOG?.memory_brain?.actions ?? {};
  ok('catalog: learn and forget are risk 1, recall risk 0', actions.learn?.risk === 1 && actions.forget?.risk === 1 && actions.recall?.risk === 0, JSON.stringify({ learn: actions.learn, forget: actions.forget, recall: actions.recall }));
  const tool: any = await import('../core/tools/secondBrainTool.js');
  ok('memory_brain offers learn, forget, recall', ['learn', 'forget', 'recall'].every((a) => tool.MEMORY_BRAIN_ACTIONS.includes(a)));
  ok('…and its description tells the planner when to use learn', /\blearn\b/.test(tool.secondBrainTool.description) && /I like funny stories/.test(tool.secondBrainTool.description));
  const { vault } = setup('v-tool');
  process.env['JARVIS_OBSIDIAN_VAULT'] = vault;
  const prev = has('setDefaultMemoryIntelligence') ? mi.setDefaultMemoryIntelligence(new mi.MemoryIntelligence(new SecondBrain({ env: { JARVIS_OBSIDIAN_VAULT: vault }, dataDir: path.join(root, 'v-tool-data'), now }), now)) : undefined;
  const out = await tool.runMemoryBrain('learn', 'I enjoy adventure stories');
  ok('learn: saved, verified, the note path returned', out.success === true && out.result?.status === 'saved' && out.result?.notes?.[0]?.path?.includes('03 Preferences'), JSON.stringify(out));
  const { VERIFIERS } = await import('../core/verifiers.js') as any;
  const verify = VERIFIERS.memory_brain as (a: Record<string, unknown>, o: string) => Promise<{ status: string }>;
  const v = await verify({ action: 'learn', value: 'I enjoy adventure stories' }, JSON.stringify(out));
  ok('the verifier finds the note in the vault with the claimed status', v?.status === 'verified', JSON.stringify(v));
  const lie = { ...out, result: { ...out.result, notes: [{ path: 'JARVIS/03 Preferences/Nope.md', status: 'active' }] } };
  const v2 = await verify({ action: 'learn' }, JSON.stringify(lie));
  ok('…and fails a claimed note that is not there', v2?.status === 'failed', JSON.stringify(v2));
  const pref = await tool.runMemoryBrain('remember_preference', 'I like funny stories');
  ok('the existing "remember this preference" route uses the same lifecycle for story preferences', pref.success === true && pref.result?.status === 'saved' && fs.existsSync(path.join(PREFS(vault), 'Likes funny stories.md')), JSON.stringify(pref));
  const fg = await tool.runMemoryBrain('learn', 'forget my story preferences');
  ok('learn with a forget sentence forgets', fg.success === true && fg.result?.status === 'forgotten', JSON.stringify(fg));
  const rc = await tool.runMemoryBrain('recall', 'story');
  ok('recall: answers from the notes', rc.success === true && /no saved/i.test(rc.message), rc.message);
  const no = await tool.runMemoryBrain('learn', 'what is the weather today');
  ok('learn with nothing to remember: refused, nothing written', no.success === false && no.refused === true, JSON.stringify(no));
  if (has('setDefaultMemoryIntelligence')) mi.setDefaultMemoryIntelligence(prev);
  delete process.env['JARVIS_OBSIDIAN_VAULT'];

  const { registerAllTools } = await import('../core/tools/index.js');
  registerAllTools();
  const { selectPlanningToolNames } = await import('../core/planningToolSelection.js');
  for (const s of ['I like funny stories', "I don't like sad stories anymore", 'What are my story preferences?', 'Forget my story preferences', 'Remember that I enjoy adventure stories', 'I love science fiction']) {
    const t = selectPlanningToolNames(s);
    ok(`planner: "${s}" is offered memory_brain`, t.includes('memory_brain'), JSON.stringify(t));
  }
  // …and the action still gets its tools (review finding on PR #23).
  // The action's own tools are whatever this computer offers for it alone (open_app is Windows-only).
  for (const [s, action] of [['I like funny stories and open notepad', 'open notepad'], ['I like funny stories, open notepad', 'open notepad'],
    ['I love science fiction and play some music on youtube', 'play some music on youtube'], ['I like funny stories and play some music on youtube', 'play some music on youtube']] as const) {
    const t = selectPlanningToolNames(s);
    const own = selectPlanningToolNames(action, true);
    ok(`planner: "${s}" → memory_brain and the action's own tools (${own.join(', ') || 'none here'})`, t.includes('memory_brain') && own.every((x) => t.includes(x)), JSON.stringify(t));
  }
  ok('…the action here has its own tools (the check above is not empty)', selectPlanningToolNames('play some music on youtube', true).includes('youtube_play'));
  const both = selectPlanningToolNames('I love science fiction, tell me a story');
  ok('planner: a preference with a story request: memory_brain, nothing else', JSON.stringify(both) === '["memory_brain"]', JSON.stringify(both));
  for (const s of ['tell me a story about the moon', "I'd like a funny story"]) {
    const t = selectPlanningToolNames(s);
    ok(`planner: "${s}" is not offered memory_brain`, !t.includes('memory_brain'), JSON.stringify(t));
  }
}

console.log(`\n=== Results: ${passed} passed, ${failed} failed ===`);
try { fs.rmSync(root, { recursive: true, force: true }); } catch { /* best effort */ }
process.exit(failed > 0 ? 1 : 0);
