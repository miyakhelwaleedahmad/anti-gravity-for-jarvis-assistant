/** What JARVIS knows of now, and when it speaks first (core/worldState.ts, nowPicture.ts, scene.ts, firstWords.ts): tests/record/recorder.ts. */

import * as fs from 'fs';
import * as path from 'path';
import { plain, type Case, type Recording } from './recorder.js';

type Step = Record<string, any>;
const NOW = Date.UTC(2026, 11, 28, 12);
const SEC = 1_000;
const MIN = 60 * SEC;
const HOUR = 60 * MIN;
const DAY = 24 * HOUR;

const here = { app: 'Code', private: false, owner: 'here', fullScreen: false, appSince: 12 * MIN, ownerSince: 3 * HOUR };
const pc = { cpu: { usagePercent: 41.6 }, memory: { freeGB: 3.2, totalGB: 11.9 }, disks: [{ mount: 'W:', freeGB: 120.6 }, { mount: 'C:', freeGB: 2 }] };
const apps = { activeWindow: { title: 'notes.txt - Notepad' }, openApps: ['Notepad', 'Code', 'Chrome', 'Calc', 'A <b>', 'Paint', 'Seventh'].map((name) => ({ name })), readAt: -5 * SEC };
const tabs = { running: true, tabs: [{ title: 'Mail', active: false }, { title: 'A very long title of a page that goes on and on without an end', active: true }, ...Array.from({ length: 5 }, (_, i) => ({ title: `t${i}` }))] };
const dev = { ports: [{ port: 3000, open: true, http: { status: 200 } }, { port: 5173, open: true }, { port: 8000, open: false }], repositories: [{ path: 'W:\\code\\shop', branch: 'main', changed: 3 }, { path: '/home/a/blog', branch: 'x<y>' }] };
const goal = (id: string, title: string, status: string, more: Step = {}) => ({ id, kind: 'temporary', description: title, status, updatedAt: NOW, ...more });
const goals = [
  goal('g1', 'compare laptops', 'ready', { policy: { deadline: NOW + 2 * HOUR } }), goal('g2', 'the news', 'waiting', { waitingFor: 'schedule', nextRunAt: NOW + 30 * MIN }), goal('g3', 'clean up', 'blocked', { blockedReason: 'it needs   a key <x>' }),
  goal('g4', 'old one', 'completed', { completedAt: NOW - HOUR }), goal('g5', 'a talk', 'ready', { kind: 'request' }), goal('g6', 'late', 'executing', { policy: { deadline: NOW - 3 * DAY } }), goal('g7', 'a yes', 'waiting', { waitingFor: 'approval' }), goal('g8', 'look at it', 'waiting', { waitingFor: 'review' }),
  goal('g9', 'broken', 'failed', { completedAt: NOW - 2 * MIN }), goal('g10', 'stopped', 'paused', { policy: { deadline: NOW + HOUR } }), goal('g11', 'done too', 'completed', { completedAt: NOW - MIN }), goal('g12', 'and this', 'failed', { updatedAt: NOW - MIN }),
];
const ask = (kind: string, about = '', since: number | null = null) => ({ offer: kind, about, since });
const works = (names: string[]) => names.map((name, i) => ({ name, standing: 'fails', ok: i, failed: 4, failuresInRow: i ? 4 : 1 }));

export const STORIES: Array<[string, Step[]]> = [
  ['which parts a question is about', [{ parts: ['what am I doing', 'what is on my screen', 'how long have I been here', 'which program is this', 'is the server running', 'open the page in chrome', 'close the window', 'what is due today', 'why is my pc slow', 'tell me a joke', 'What IS going on', 'am I away', 'am i a good person', 'list my goals and my tabs'] }]],
  ['what the model is told', [
    { ask: 'what am i doing' }, { scene: here }, { ask: 'what am i doing' }, { scene: { ...here, fullScreen: true, private: true, app: null } }, { ask: 'what am i doing' }, { scene: { ...here, owner: 'away', ownerSince: 40 * SEC } }, { ask: 'am i here' }, { scene: { ...here, owner: 'locked', ownerSince: 100 * MIN } }, { ask: 'am i here' }, { scene: { ...here, app: null, appSince: null, ownerSince: null } }, { ask: 'am i here' },
    { reads: { system: pc } }, { ask: 'why is my pc so slow, look at the memory' }, { wait: 2 * MIN }, { ask: 'why is my pc so slow, look at the memory' }, { wait: 4 * MIN }, { ask: 'show the cpu' }]],
  ['windows, tabs and servers', [
    { reads: { apps, browser: tabs, development: dev } }, { ask: 'which apps are open' }, { ask: 'which tabs are there' }, { ask: 'is my backend up' }, { ask: 'which window and which tab and which server' }, { wait: 20 * SEC }, { ask: 'which apps are open' },
    { reads: { apps: { unavailable: 'PowerShell did not answer' }, browser: { running: false, tabs: [] }, development: {} } }, { wait: MIN }, { ask: 'which window and which tab and which server' }, { reads: { apps: {}, browser: { running: true }, system: {} } }, { wait: MIN }, { ask: 'which window and which tab and the cpu' }]],
  ['a part that cannot be read', [{ reads: { system: 'fails' } }, { ask: 'show the cpu' }, { reads: { system: pc } }, { ask: 'show the cpu' }, { wait: 6 * MIN }, { reads: { system: 'fails' } }, { ask: 'show the cpu' }, { now: true }]],
  ['the open goals', [{ goals: [] }, { ask: 'what is on my list of goals' }, { goals }, { ask: 'which goals are due' }, { now: true }]],
  ['the task at hand', [{ task: ['open the shop and look <now>', ['open_app', 'browser_navigate']] }, { ask: 'hello' }, { step: 'open_app' }, { ask: 'hello' }, { now: true }, { ended: 'open_app', ok: true }, { step: 'browser_navigate' }, { approval: 'send the form' }, { ask: 'hello' }, { ended: 'browser_navigate', ok: false }, { ask: 'hello' }, { state: true }, { approval: null }, { over: true }, { ask: 'hello' }, { state: true }]],
  ['tools that fail', [{ failing: works(['web_search', 'dev', 'files', 'git', 'open_app', 'weather']) }, { ask: 'hello' }, { reads: { system: pc, apps, browser: tabs, development: dev } }, { scene: here }, { goals }, { ask: 'which window, tab, server and goal is due, and the cpu, what am i doing' }]],
  ['the picture for the window', [{ now: true }, { scene: { ...here, fullScreen: true } }, { reads: { system: pc, apps, browser: tabs, development: dev } }, { ask: 'which window, tab, server and the cpu' }, { now: true }, { wait: 45 * SEC }, { scene: { ...here, owner: 'away' } }, { now: true }, { scene: { ...here, owner: 'locked', private: true } }, { now: true }]],
  ['only shown at first', [{ status: true }, { scene: here }, { goals }, ask('goal_due', 'g1'), { view: true }, { again: true }, { view: true }, { status: true }]],
  ['three a day and no more', [{ scene: here }, { goals }, { say: 'speak' }, ask('goal_due', 'g1'), ask('goal_due', 'g1'), ask('goal_due', 'g6'), { wait: 44 * MIN }, ask('goal_due', 'g6'), { wait: MIN }, ask('goal_due', 'g6'), { wait: 45 * MIN }, ask('goal_needs_you', 'g3'), { wait: 45 * MIN }, ask('goal_needs_you', 'g7'), { wait: DAY - 3 * HOUR }, ask('goal_needs_you', 'g7'), ask('goal_due', 'g1'), { view: true }]],
  ['the night', [{ scene: here }, { goals }, { wait: 9 * HOUR + 59 * MIN }, ask('goal_needs_you', 'g3'), { wait: 46 * MIN }, ask('goal_needs_you', 'g7'), { wait: 9 * HOUR }, ask('goal_needs_you', 'g7'), { wait: 15 * MIN }, ask('goal_needs_you', 'g7')]],
  ['not a good moment', [{ goals }, ask('goal_needs_you', 'g3'), { scene: { ...here, owner: 'away' } }, ask('goal_needs_you', 'g3'), { scene: { ...here, fullScreen: true } }, ask('goal_needs_you', 'g3'), { scene: here }, { waits: true }, ask('goal_needs_you', 'g3'), { waits: false }, { say: 'speak' }, { busy: true }, ask('goal_needs_you', 'g3'), { busy: false }, ask('goal_needs_you', 'g3'), { said: true }]],
  ['it is off', [{ scene: here }, { goals }, { say: 'off' }, ask('goal_due', 'g1'), { again: true }, { status: true }, { say: 'show' }, ask('goal_due', 'g1'), { say: 'dance' }, { say: 'useful' }]],
  ['unwanted twice', [{ scene: here }, { goals }, ask('goal_due', 'g1'), { judge: 'unwanted' }, { wait: HOUR }, ask('goal_due', 'g6'), { judge: 'unwanted' }, { wait: DAY }, ask('goal_due', 'g1'), ask('goal_needs_you', 'g3'), { judge: 'useful' }, { again: true }, { wait: 8 * DAY }, ask('goal_due', 'g1'), { wait: 22 * DAY }, ask('goal_due', 'g1'), { view: true }]],
  ['the words', [{ goals }, { failing: works(['web_search', 'dev']) }, ...['g1', 'g2', 'g3', 'g4', 'g5', 'g6', 'g7', 'g8', 'g10', 'g99'].flatMap((id) => [{ words: 'goal_due', about: id }, { words: 'goal_needs_you', about: id }]), { words: 'while_away', since: null }, { words: 'while_away', since: 3 * HOUR }, { words: 'while_away', since: 90 * SEC }, { words: 'while_away', since: SEC }, { words: 'tool_stopped', about: 'web_search' }, { words: 'tool_stopped', about: 'dev' }, { words: 'tool_stopped', about: 'files' }]],
  ['a file that is broken', [{ file: '{"v":1,"mode":"speak","since":5,"words":[{"id":"a","kind":"goal_due","about":"g1","at":1798455600000,"how":"shown","verdict":null},{"id":"b","kind":"song","about":"","at":1},{"id":"c","kind":"tool_stopped","about":"x"}]}' }, { view: true }, { file: '{"v":1,"mode":"shout","words":[]}' }, { view: true }, { file: 'x' }, { view: true }, { status: true }]],
  ['two weeks of only showing', [{ status: true }, { wait: 14 * DAY }, { view: true }, { wait: 1 }, { view: true }, { say: 'show' }, { view: true }, { say: 'speak' }, { view: true }]],
];

export const now = (work: string): Recording => ({
  name: 'now',
  about: 'What JARVIS knows of now: which parts a question is about, what the model and the window are told, and when JARVIS speaks first',
  async cases() {
    const { WorldState, worldState } = await import('../../core/worldState.js');
    const { nowPicture, openGoals } = await import('../../core/nowPicture.js');
    const { knowScene, scene } = await import('../../core/scene.js');
    const { knowSelfPicture } = await import('../../core/selfPicture.js');
    const { FirstWords, firstWords, wordsFor } = await import('../../core/firstWords.js');
    const { speakFirstTool } = await import('../../core/tools/speakFirstTool.js');
    const { goalManager } = await import('../../core/goalManager.js') as any;
    void FirstWords;
    const Before = globalThis.Date;
    let clock = NOW;
    globalThis.Date = new Proxy(Before, {
      construct: (target, args) => Reflect.construct(target, args.length ? args : [clock]) as Date,
      apply: (target) => new target(clock).toString(),
      get: (target, name) => (name === 'now' ? () => clock : Reflect.get(target, name)),
    });
    const listGoals = goalManager.listGoals;
    const [log, warn] = [console.log, console.warn];
    const world = worldState as any; const words = firstWords as any;
    const kept = { readers: world.readers, words: { ...words } };
    const cases: Case[] = [];
    try {
      let n = 0;
      for (const [about, steps] of STORIES) {
        clock = NOW;
        console.log = () => {}; console.warn = () => {};
        const root = path.join(work, 'data', `now-${n++}`);
        let reads: Record<string, any> = {}; let list: unknown[] = []; let approval: string | undefined; let waits = false; let busy = false; const said: string[] = [];
        goalManager.listGoals = () => list;
        knowScene(undefined); knowSelfPicture(undefined);
        const reader = (name: string) => async () => {
          if (reads[name] === 'fails' || reads[name] === undefined) throw new Error('no');
          const { readAt, ...data } = reads[name];
          return { data, source: name, ...(readAt ? { observedAt: clock + readAt } : {}) };
        };
        world.readers = { system: reader('system'), apps: reader('apps'), browser: reader('browser'), development: reader('development'), you: async () => { const s = scene(); return { data: s ?? null, source: 'eyes', ...(s ? { observedAt: s.at } : {}) }; }, goals: async () => ({ data: await openGoals(), source: 'goalManager' }) };
        world.sections = {}; world.endTask(); world.watchApprovals(() => approval);
        const file = path.join(root, 'mind', 'first_words.json');
        const begin = () => { words.kept = undefined; words.texts.clear(); words.next = 0; words.file = file; words.now = () => clock; words.parts = { words: (kind: any, what: string, since: number | null) => wordsFor(kind, what, since, clock), approvalWaits: async () => waits, speak: async (t: string) => { if (busy) return false; said.push(t); return true; } }; };
        begin();
        const out: unknown[] = [];
        for (const s of steps) {
          let r: unknown;
          if (s['wait']) clock += s['wait'];
          else if (s['parts']) r = s['parts'].map((t: string) => world.sectionsFor(t));
          else if (s['scene']) { clock += 1; const { appSince, ownerSince, ...rest } = s['scene']; const at = clock; const since = (ms: number | null) => (ms === null ? null : at - ms); knowScene(() => ({ ...rest, appSince: since(appSince), ownerSince: since(ownerSince), at })); }
          else if (s['reads']) reads = { ...reads, ...s['reads'] };
          else if (s['goals']) { clock += 1; list = s['goals']; }
          else if (s['ask']) { await world.refresh(world.sectionsFor(s['ask'])); r = world.planningContext(s['ask']) ?? null; }
          else if (s['task']) world.startTask(s['task'][0], s['task'][1]);
          else if (s['step']) world.stepStarted(s['step']);
          else if (s['ended']) world.stepFinished(s['ended'], s['ok']);
          else if (s['over']) world.endTask();
          else if ('approval' in s) approval = s['approval'] ?? undefined;
          else if (s['state']) r = world.taskState();
          else if (s['failing']) { const tools = s['failing']; knowSelfPicture(() => ({ at: clock, parts: [], tools }) as never); }
          else if (s['now']) r = await nowPicture(clock);
          else if (s['offer']) r = await firstWords.offer(s['offer'], s['about'], s['since'] === null ? null : clock - s['since']);
          else if (s['view']) r = firstWords.view();
          else if (s['again']) begin();
          else if (s['status']) r = JSON.parse(await speakFirstTool.execute({ action: 'status' }, {} as never));
          else if (s['say']) r = JSON.parse(await speakFirstTool.execute({ action: s['say'] }, {} as never));
          else if (s['judge']) { const id = firstWords.view().words[0]!.id; r = JSON.parse(await speakFirstTool.execute({ action: s['judge'], id }, {} as never)); }
          else if ('waits' in s) waits = s['waits'];
          else if ('busy' in s) busy = s['busy'];
          else if (s['said']) r = said;
          else if (s['words']) r = (await wordsFor(s['words'], s['about'] ?? '', s['since'] === undefined || s['since'] === null ? null : clock - s['since'], clock)) ?? null;
          else if (s['file']) { fs.mkdirSync(path.dirname(file), { recursive: true }); fs.writeFileSync(file, s['file']); begin(); }
          else throw new Error(`an unknown step ${JSON.stringify(s)}`);
          if (r !== undefined) out.push(JSON.parse(JSON.stringify(r)));
        }
        const text = JSON.stringify(plain(out, root)).replace(/fw_[0-9a-z]+_[0-9a-z]+/g, '<fw>');
        cases.push({ in: { about, steps }, out: JSON.parse(text) });
      }
    } finally {
      [console.log, console.warn] = [log, warn];
      globalThis.Date = Before; goalManager.listGoals = listGoals; knowScene(undefined); knowSelfPicture(undefined);
      world.readers = kept.readers; world.sections = {}; world.endTask(); world.watchApprovals(() => undefined); Object.assign(words, kept.words);
    }
    void WorldState;
    return cases;
  },
});
