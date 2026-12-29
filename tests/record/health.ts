/** How JARVIS is: what each part did, what broke and how often, what may be behind it, healing, and what to repair (monitoring/healthLedger.ts, core/issue*.ts, core/repairRun.ts, core/selfHeal*.ts, core/improvements.ts, core/selfCheck.ts): tests/record/recorder.ts. */

import * as fs from 'fs';
import * as path from 'path';
import { plain, type Case, type Recording } from './recorder.js';

type Step = Record<string, any>;
const NOW = Date.UTC(2026, 11, 28, 12);
const MIN = 60_000;
const DAY = 24 * 60 * MIN;
const key = () => `gsk_${'x'.repeat(30)}`;

/** A traceback of Python in this repository, as its programs report it. */
const python = (file: string, line: number, what: string, from?: [string, number]) => ['Traceback (most recent call last):', ...(from ? [`  File "<repo>/${from[0]}", line ${from[1]}, in main`, '    go()'] : []), `  File "<repo>/${file}", line ${line}, in go`, '    x()', what].join('\n');
const outside = 'Traceback (most recent call last):\n  File "/usr/lib/python3/asyncio/run.py", line 44, in run\nOSError: [Errno 5] no';

const voice = { fails: 'brain_to_tts', why: 'synthesis_failed: edge-tts timed out' };
const net = [{ fails: 'brain_to_llm', why: 'Groq request failed: getaddrinfo ENOTFOUND api.groq.com' }, { wait: MIN }, { broke: 'tool:web_search', tool: 'web_search', why: 'fetch failed: ECONNRESET' }, { wait: MIN }, voice];
const seen = { show: true };
const tool = (name: string, why: string, more = {}) => ({ broke: `tool:${name}`, tool: name, pipeline: 'tool_execution', why, ...more });
const both = ['tts', 'stt', 'wakeword'];

export const STORIES: Array<[string, Step[]]> = [
  ['what each part did', [{ parts: null }, { parts: [] }, { parts: both }, { works: 'wake_to_stt', cause: 'heard "Jarvis"' }, { works: 'stt_to_brain', cause: 'a transcript' }, { parts: both }, { how: true }, { wait: 16 * MIN }, { parts: both }, { how: true }, voice, { parts: both }, { how: true }, voice, { parts: both }, { how: true }, { parts: ['tts'] }, { how: true }, { fails: 'wake_to_stt', why: 'stalled' }, { fails: 'wake_to_stt', why: 'stalled' }, { parts: both }, { how: true }]],
  ['the backup answers', [{ connected: both }, { fails: 'brain_to_llm', why: 'HTTP 429 rate limit' }, { helps: 'brain_to_llm', cause: 'answered' }, { parts: both }, { how: true }, { fails: 'brain_to_llm', why: 'HTTP 429 rate limit' }, { helps: 'brain_to_llm', ok: false, cause: 'answered' }, { parts: both }, { how: true }, { helps: 'brain_to_llm', cause: 'answered' }, { parts: both }, voice, { how: true }, seen]],
  ['which failure is a fault', [{ faults: ['', 'permission needed', 'the owner did not approve it', 'rate limit', 'ratelimit', 'File not found', 'no such file', 'VERIFICATION_FAILED: window not found', 'x VERIFICATION_FAILED not found', 'fetch failed', 'HTTP 500', 'Invalid argument', 'interrupted', 'it crashed', 'Blocked by policy', 'REQUIRED field', 'timed out'] }]],
  ['one failure, again and again', [voice, seen, { wait: MIN }, voice, { wait: MIN }, voice, seen, { works: 'brain_to_tts', cause: 'it played' }, seen, { wait: MIN }, voice, seen, { say: 'self-heal issues' }, { say: 'self-heal history' }, { log: true }]],
  ['who may close what', [
    tool('files', python('voice/tts.py', 12, "TypeError: 'NoneType' object is not subscriptable")), tool('files', 'it crashed'), tool('open_app', 'it crashed'), tool('open_app', 'refused by the owner: not approved'),
    seen, { wait: 1 }, { works: 'tool_execution', cause: 'files ran' }, seen, { works: 'tool_execution', cause: 'open_app ran and more' }, { works: 'tool_execution', cause: 'open_app ran' }, seen, { wait: MIN }, { works: 'tool_execution', cause: 'open_app ran' }, { fails: 'tool_execution', why: 'x failed' }, { fails: 'stt_to_brain', why: "No module named 'whisper'" }, { works: 'stt_to_brain', cause: 'words', ago: MIN }, seen, { works: 'stt_to_brain', cause: 'words' }, seen]],
  ['where it broke', [
    { broke: 'service:tts', why: python('voice/tts.py', 12, "ValueError: 7", ['voice/run.py', 3]) }, { broke: 'service:stt', why: outside }, { broke: 'x', why: 'a word' },
    { broke: 'y', why: 'Error: no\n    at speak (<repo>/core/a.ts:10:5)\n    at async <repo>/core/b.ts:20:7\n    at node:internal/x:1:2' }, { broke: 'z', why: 'Error: no\n    at a (<repo>/node_modules/x/i.js:1:2)' }, { broke: 'w', why: 'at noon (12:30)' }, seen, { log: true }]],
  ['how an issue may change', [voice, ...['DIAGNOSING', 'OPEN', 'RESOLVED', 'REPAIRING', 'REPAIR_PLANNED', 'AWAITING_APPROVAL', 'REPAIRING', 'VERIFYING', 'BLOCKED', 'OPEN', 'BLOCKED', 'CANCELLED', 'OPEN', 'REOPENED', 'DUPLICATE'].map((to) => ({ turn: to, why: `to ${to} ${to === 'BLOCKED' ? key() : ''}`.trim() })), seen]],
  ['what is a proof', [voice, { turn: 'DUPLICATE', why: 'same', on: 'iss-000000000000' }, { solve: false, why: 'still silent' }, seen, { solve: true, why: ' ' }, { solve: true, why: `it played ${key()}` }, seen, { solve: true, why: 'again' }, { tells: `a fact ${key()}` }, { tells: 'a guess', guess: true }, seen]],
  ['the internet was gone', [...net, { wait: 3 * 60 * MIN }, tool('files', 'File missing in the list'), { behind: true }, { say: 'self-heal issues' }, { say: 'issue 1' }, { say: 'issue 4' }, { say: 'self-heal now' }, seen]],
  ['two parts with the network', [...net.slice(0, 3), { behind: true }, tool('news_search', 'timeout'), { behind: true }]],
  ['slow answers only', [{ fails: 'brain_to_llm', why: 'timeout' }, tool('web_search', 'timed out'), tool('news_search', 'timeout'), { behind: true }]],
  ['one file is wrong', [tool('a', python('core/x.py', 4, 'KeyError: 1')), { wait: DAY }, tool('b', python('core/x.py', 9, 'NameError: q')), { behind: true }, { wait: DAY }, tool('c', python('core/x.py', 19, 'IndexError: r')), { behind: true }, { say: 'issue 1' }, { say: 'self-heal now' }]],
  ['somebody asks for what is refused', [tool('a', python('core/state.py', 4, 'ValueError: not from here', ['core/one.py', 3])), { wait: DAY }, tool('b', python('core/state.py', 5, 'ValueError: not to there', ['core/one.py', 8])), { behind: true }, { wait: DAY }, tool('c', python('core/state.py', 6, 'ValueError: never', ['core/one.py', 9])), { behind: true }, { wait: DAY }, tool('d', python('core/state.py', 7, 'ValueError: no way', ['core/two.py', 9])), { behind: true }]],
  ['something is not there', [tool('a', "No module named 'cv2'"), { wait: DAY }, tool('b', 'ffmpeg is not recognized as a command'), { behind: true }, { say: 'self-heal now' }, { heal: 'explain' }]],
  ['the voices fall silent together', [{ broke: 'service:tts', why: 'Process exited with code 1' }, { broke: 'service:stt', why: 'Process exited with code 1' }, { behind: true }, { wait: MIN }, { broke: 'service:wakeword', why: 'Process exited with code 1' }, { behind: true }]],
  ['the same request', [tool('a', 'it broke', { request: 'req-7' }), { wait: DAY }, { broke: 'orchestrator', why: 'a step broke', request: 'req-7' }, { broke: 'orchestrator', why: 'another part broke', request: 'req-8' }, { behind: true }]],
  ['it happened before', [voice, { wait: MIN }, { works: 'brain_to_tts', cause: 'it played' }, { wait: 3 * DAY }, { broke: 'brain_to_tts', pipeline: 'brain_to_tts', why: 'Process exited with code 1' }, { behind: true }, { say: 'issue 2' }, { say: 'self-heal now' }]],
  ['only refusals', [tool('git_push', 'the owner did not approve it'), { behind: true }, { say: 'self-heal now' }, { heal: 'explain' }, seen]],
  ['nothing is wrong', [{ say: 'self-heal now' }, { heal: 'heal' }, { heal: 'stop' }, { heal: 'continue' }, { heal: 'explain' }, { say: 'self-heal status' }, { say: 'self-heal issues' }, { say: 'self-heal history' }, { say: 'self-heal issues iss-0123456789ab' }, { check: 'quick' }, { check: 'report' }, { check: 'stuck' }]],
  ['the voice comes back', [{ connected: both }, voice, { plays: 'played' }, { heal: 'heal' }, { done: true }, seen, { heal: 'explain' }, { say: 'self-heal history' }, { check: 'report' }]],
  ['the voice stays silent', [{ connected: both }, voice, { plays: 'no sound', ok: false }, { heal: 'heal' }, { done: true }, seen, { heal: 'explain' }]],
  ['another fault each time', [{ connected: both }, voice, { plays: ['no sound', 'no device'], ok: false }, { heal: 'last' }, { done: true }]],
  ['nobody tells of the sound', [{ connected: both }, voice, { heal: 'heal' }, { done: true }]],
  ['it does not come back', [{ connected: [] }, voice, { heal: 'heal' }, { done: true }, { say: 'self-heal status' }]],
  ['it is not JARVIS\'s to start', [{ connected: both }, voice, { fails: 'stt_to_brain', why: 'stream stalled' }, { restarts: 'TTS is not started by JARVIS' }, { heal: 'heal' }, { done: true }, seen, { heal: 'explain' }]],
  ['hearing is proven by a word', [{ connected: both }, { fails: 'stt_to_brain', why: 'stream stalled' }, { fails: 'wake_to_stt', why: 'stream stalled' }, { heal: 'heal' }, { done: true }, seen, { works: 'stt_to_brain', cause: 'a transcript' }, seen]],
  ['many things at once', [{ connected: both }, voice, { broke: 'service:tts', why: 'Process exited with code 1' }, { fails: 'brain_to_llm', why: 'Groq API error 401: invalid api key' }, tool('open_app', 'the window hung'), { broke: 'orchestrator', why: 'something odd' }, { plays: 'played' }, { say: 'self-heal now' }, { done: true }, { say: 'self-heal history' }, seen]],
  ['it comes back every time', [{ connected: both }, ...Array.from({ length: 4 }, () => [voice, { plays: 'played' }, { wait: MIN }, { heal: 'heal' }, { done: true }, { wait: DAY }]).flat(), voice, { behind: true }, { say: 'issue 1' }, { heal: 'explain' }, { set: { JARVIS_REPAIR_RECURRENCE_LIMIT: '20' } }, { behind: true }, { heal: 'heal' }, { done: true }]],
  ['stopped by the owner', [{ connected: [] }, voice, { fails: 'stt_to_brain', why: 'stream stalled' }, { slow: true }, { heal: 'heal' }, { heal: 'heal' }, { say: 'self-heal status' }, { say: 'close 1' }, { heal: 'stop' }, { done: true }, seen]],
  ['JARVIS was restarted meanwhile', [{ connected: both }, voice, { half: 'REPAIRING' }, { heal: 'heal' }, { say: 'self-heal status' }, { plays: 'played' }, { heal: 'continue' }, { done: true }, { half: 'VERIFYING' }, { heal: 'stop' }, { heal: 'continue' }, { half: 'VERIFYING' }, { heal: 'continue' }]],
  ['the numbers of the owner', [{ connected: both }, { set: { JARVIS_REPAIR_MAX_ATTEMPTS: '1', JARVIS_REPAIR_MAX_MINUTES: '5', JARVIS_REPAIR_TOKEN_CAP: 'many' } }, voice, { plays: 'no sound', ok: false }, { heal: 'heal' }, { done: true }]],
  ['closing by hand', [voice, tool('a', 'it broke'), { say: 'close 1 2 iss-0123456789ab' }, { say: 'close 1' }, { say: 'close 1', voice: true }, { say: 'close 1', voice: true, woken: true }, { say: 'self-heal close' }, { say: 'self-heal close 7' }, voice, seen]],
  ['the owner\'s switches', [{ say: 'self-heal' }, { say: 'self-heal dance' }, { say: 'self-heal idle on' }, { say: 'self-heal idle on' }, { say: 'self-heal status' }, { say: 'turn on conversation healing', voice: true }, { say: 'jarvis, turn on conversation healing', voice: true, woken: true }, { follow: true }, { say: 'self-heal status' }, { say: 'disable conversation healing' }, { say: 'turn off error detection' }, { say: 'self-heal recording off' }, { switches: true }, { switches: '{"schemaVersion":1,"idle":"yes","conversation":true}' }, { say: 'self-heal status' }, { switches: '{"schemaVersion":2,"idle":true}' }, { say: 'self-heal status' }, { switches: 'broken' }, { say: 'self-heal idle on' }, { switches: true }, { set: { JARVIS_SELFHEAL_IDLE_MIN: '1', JARVIS_SELFHEAL_IDLE_GAP_MIN: '4' } }, { say: 'self-heal status' }, { say: 'what is the weather' }]],
  ['healing while nobody is there', [{ connected: both }, { follow: true }, voice, { tick: true }, { say: 'self-heal idle on' }, { tick: true }, { wait: 2 * MIN }, { tick: true }, { wait: MIN }, { plays: 'played' }, { tick: true }, { done: true }, { tick: true }, tool('a', 'it broke'), { wait: 10 * MIN }, { tick: true }, { wait: 20 * MIN }, { tick: true }, { wait: 40 * MIN }, { tick: true }, { talks: true }, voice, { tick: true }, { wait: 4 * MIN }, { tick: true }, { talks: true }, { done: true }]],
  ['the owner comes back in the middle', [{ connected: [] }, { slow: true }, { follow: true }, { say: 'self-heal idle on' }, voice, { wait: 5 * MIN }, { tick: true }, { talks: true }, { done: true }, { tick: true }]],
  ['healing while they talk', [{ connected: both }, { follow: true }, { say: 'self-heal conversation on' }, { talks: 'on' }, voice, tool('a', 'it broke'), { tick: true }, { say: 'self-heal status' }, { tick: true }, { wait: 2 * MIN }, { tick: true }, { talks: 'off' }, { wait: MIN - 1 }, { tick: true }, { wait: 1 }, { plays: 'played' }, { tick: true }, { done: true }, { fails: 'stt_to_brain', why: 'stream stalled' }, { tick: true }, { works: 'stt_to_brain', cause: 'words' }, { wait: MIN }, { tick: true }, tool('b', 'it broke too'), { talks: true }, { tick: true }, voice, { tick: true }, { say: 'self-heal conversation off' }, { say: 'self-heal status' }]],
  ['looking at oneself', [{ connected: both }, { works: 'tool_execution', cause: 'files ran' }, voice, { wait: 30_000 }, { check: 'quick' }, { check: 'full' }, { check: 'full', chrome: { running: { port: 9333 } }, permission: { level: 2, remainingSeconds: 600 }, services: [{ name: 'Redis', status: 'online', fallback: true }, { name: 'LLM', status: 'online', detail: 'Groq' }, { name: 'STT', status: 'offline' }, { name: 'X', status: 'starting' }] }, { check: 'full', chrome: { fixedPort: 9000 }, permission: { level: 2, remainingSeconds: 30 } }, { check: 'full', chrome: { installedPath: 'chrome', autostartOff: true }, permission: { level: 2, remainingSeconds: null } }, { check: 'full', chrome: { installedPath: 'chrome' }, permission: { level: 0, remainingSeconds: null } }, tool('files', 'x\ny it broke'), { wait: 1 }, { check: 'quick', picture: true }, { check: 'report' }]],
  ['why it is stuck', [{ check: 'stuck' }, ...[
    { state: 'IDLE' }, { state: 'EXECUTING', stateSince: 100_000, request: 'open notepad' }, { state: 'THINKING', stateSince: 5_000 }, { state: 'EXECUTING', stateSince: 95_000, request: 'long', graph: { running: [{ tool: 'web_search', startedAt: 60_000 }, { tool: 'files' }], failed: ['open_app'] } }, { state: 'IDLE', request: 'delete it', approval: 'delete a.txt', traceId: 'req-9' },
  ].map((s) => ({ check: 'stuck', before: s })), { check: 'stuck', before: { state: 'LISTENING' }, goals: [{ id: 'g1', objective: 'compare laptops', status: 'blocked', blockedReason: 'needs a key' }, { id: 'g2', title: 'the news', status: 'waiting', waitingFor: 'schedule' }, { id: 'g3', status: 'retry' }], agents: { running: 1, waiting: 1, agents: [{ name: 'Scout', status: 'RUNNING', task: 'look', progress: '2 of 3' }, { name: 'Owl', status: 'WAITING' }] } }, voice, { fails: 'tool_execution', why: 'files broke' }, { check: 'stuck', before: { state: 'IDLE' } }]],
  ['notes in the vault', [{ vault: true }, voice, { file: true }, { say: 'self-heal now' }, { done: true }, { file: true }, { wait: MIN }, { works: 'brain_to_tts', cause: 'it played | loud' }, { file: true }, tool('files', python('voice/tts.py', 12, 'KeyError: 7')), { wait: MIN }, tool('open_app', python('voice/tts.py', 19, 'NameError: 8')), { say: 'self-heal now' }, { file: true }, { foreign: true }, voice, { file: true }]],
  ['what to repair', [
    ...Array.from({ length: 5 }, () => [voice, { wait: DAY }]).flat(), tool('files', 'fetch failed'), { offered: [['1', 'often'], ['2', 'growing']], judged: [] }, { improve: 'list' }, { improve: 'write' }, { proposal: true }, { improve: 'write', id: 'iss-0123456789ab' }, { improve: 'not_now' }, { improve: 'list' }, { improve: 'done', id: '2' }, { improve: 'list' }, { wait: DAY }, tool('files', 'fetch failed'), { ran: 'files' }, { ran: 'files' }, { advice: true }, { offered: [['1', 'came_back']], judged: [['2', 'helped']] }, { improve: 'list' }, { offered: [], judged: [['2', 'no_help']] }, { improve: 'list' }, { wait: 30 * DAY }, { improve: 'list' }, { offered: [], judged: [] }, { improve: 'list' }, { offered: [['3', 'often']], judged: [] }, { offered: 'x', judged: [] }, { offered: [['1', 'sometimes']], judged: [] }, { advice: true }]],
  ['a repair in the running code', [tool('files', 'it broke'), { wait: DAY }, tool('files', 'it broke'), { commit: '1' }, { offered: [['1', 'often']], judged: [] }, { improve: 'list' }, { advice: true }, { wait: DAY }, tool('files', 'it broke'), { improve: 'list' }, { advice: true }]],
  ['four things to repair', [tool('a', 'HTTP 402 no credit'), tool('b', 'ENOTFOUND x'), tool('c', 'it timed out'), tool('d', 'ENOENT x'), voice, { offered: [['1', 'often'], ['2', 'growing'], ['3', 'came_back'], ['4', 'often'], ['5', 'often']], judged: [] }, { improve: 'list' }, { improve: 'dance' }]],
];

export const health = (work: string): Recording => ({
  name: 'health',
  about: 'How JARVIS is: what each part did, what broke, what may be behind it, healing by hand and by itself, what to repair',
  async cases() {
    const { HealthLedger, healthLedger, knowConnectedRoles, isToolFault } = await import('../../monitoring/healthLedger.js');
    const { IssueStore, issueStore } = await import('../../core/issueStore.js');
    const { RepairRunner, repairRunner } = await import('../../core/repairRun.js');
    const { SelfHealService, selfHealService } = await import('../../core/selfHealService.js');
    const { SelfHealScheduler } = await import('../../core/selfHealScheduler.js');
    const { handleSelfHealCommand } = await import('../../core/selfHealCommands.js');
    const { relatedIssues, commonCauses } = await import('../../core/issueRelations.js');
    const { Improvements, improvements, sayImprovements } = await import('../../core/improvements.js');
    const { runSelfCheck, investigateStuck, howAreYou } = await import('../../core/selfCheck.js');
    const { knowSelfPicture } = await import('../../core/selfPicture.js');
    const { selfRepairTool } = await import('../../core/tools/selfRepairTool.js');
    const { improvementsTool } = await import('../../core/tools/improvementsTool.js');
    const { REPO_ROOT } = await import('../../core/sourceLocation.js');
    void [HealthLedger, IssueStore, RepairRunner, SelfHealService, Improvements, sayImprovements];

    // A clock that is turned by hand.
    const Before = globalThis.Date;
    let now = NOW;
    globalThis.Date = new Proxy(Before, {
      construct: (target, args) => Reflect.construct(target, args.length ? args : [now]) as Date,
      apply: (target) => new target(now).toString(),
      get: (target, name) => (name === 'now' ? () => now : Reflect.get(target, name)),
    });
    const say = console.log; const warn = console.warn;
    const cases: Case[] = [];
    try {
      let n = 0;
      for (const [about, steps] of STORIES) {
        now = NOW;
        const root = path.join(work, 'data', `health-${n++}`);
        const vault = path.join(root, 'vault');
        const set = new Set<string>(['JARVIS_OBSIDIAN_VAULT']);
        healthLedger.clear(); knowConnectedRoles(undefined); knowSelfPicture(undefined);
        const store = issueStore as any; store.reset(); store.dirOverride = root;
        store.attachLedger(healthLedger);
        // What the one runner of JARVIS uses, made up.
        let connected: string[] | undefined; let plays: { cause: string[]; ok: boolean } | undefined; let restarts: string | undefined; let slow = false;
        const did: string[] = [];
        const service = selfHealService as any; const runner = repairRunner as any;
        runner.reset(); runner.seq = 0;
        let letGo: (() => void) | undefined;
        runner.deps = {
          dir: path.join(root, 'runs'),
          restart: async (label: string) => { did.push(`restart ${label}`); return restarts ? { ok: false, reason: restarts } : { ok: true, reason: 'restarted' }; },
          connected: (role: string) => { if (slow) return false; if (!connected?.includes(role)) now += 10_000; return connected?.includes(role) ?? false; },
          speakProbe: (text: string) => { did.push(`say "${text}"`); if (plays) { const cause = plays.cause.length > 1 ? plays.cause.shift()! : plays.cause[0]!; healthLedger.record('brain_to_tts', plays.ok, cause); } },
          notify: (text: string) => did.push(`tell "${text}"`),
          timing: { pollMs: 1, reconnectMs: 60_000, probeMs: 30 },
        };
        service.deps = {}; service.scheduler = null;
        const fix = improvements as any;
        const commits = new Map<string, string>();
        Object.assign(fix, { file: path.join(root, 'mind', 'improvements.json'), kept: undefined, looked: false, savedAt: 0, commits: async () => commits, now: () => now });
        fix.counted.clear();
        let idle = true; let heard: Array<() => void> = [];
        const bus = { get isIdle() { return idle; }, on: (_e: string, fn: () => void) => { heard.push(fn); }, off: () => { heard = []; } };
        let clock: InstanceType<typeof SelfHealScheduler> | undefined;
        console.log = () => {}; console.warn = () => {};

        /** Every name of an issue by its place: which came first, second, … */
        const ids = () => [...(store.issues as Map<string, any>).keys()] as string[];
        const idOf = (which: string) => (/^\d+$/.test(which) ? ids()[Number(which) - 1] ?? 'iss-0123456789ab' : which);
        const issue = (i: any) => { const { environment: _e, ...rest } = i; return rest; };
        const out: unknown[] = [];
        const run = async (s: Step): Promise<unknown> => {
          const put = (t: string) => t.replace(/<repo>/g, REPO_ROOT);
          if (s['wait'] !== undefined) { now += s['wait']; return undefined; }
          if (s['set']) { for (const [k, v] of Object.entries(s['set'])) { set.add(k); process.env[k] = v as string; } return undefined; }
          if (s['connected']) { connected = s['connected']; knowConnectedRoles(() => connected!); return undefined; }
          if (s['plays']) { plays = { cause: [s['plays']].flat(), ok: s['ok'] !== false }; return undefined; }
          if (s['restarts']) { restarts = s['restarts']; return undefined; }
          if (s['slow']) { slow = true; return undefined; }
          if (s['vault']) { fs.mkdirSync(path.join(vault, '.obsidian'), { recursive: true }); process.env['JARVIS_OBSIDIAN_VAULT'] = vault; return undefined; }
          if (s['commit']) { commits.set(idOf(s['commit']), 'a'.repeat(40)); return undefined; }
          if ('parts' in s) return healthLedger.all(s['parts'] ?? undefined, now);
          if (s['works']) { healthLedger.record(s['works'], true, s['cause'], undefined, now - (s['ago'] ?? 0)); return undefined; }
          if (s['helps']) { healthLedger.recordBackup(s['helps'], s['ok'] !== false, s['cause']); return undefined; }
          if (s['fails']) { healthLedger.record(s['fails'], false, put(s['why']), s['request']); return undefined; }
          if (s['broke']) { store.recordOccurrence({ component: s['broke'], message: put(s['why']), ...(s['tool'] ? { tool: s['tool'] } : {}), ...(s['pipeline'] ? { pipeline: s['pipeline'] } : {}), ...(s['request'] ? { correlationId: s['request'] } : {}) }); return undefined; }
          if (s['faults']) return s['faults'].map(isToolFault);
          if (s['how']) return howAreYou(now);
          if (s['show']) { store.flush(); return store.all().map(issue); }
          if (s['log']) return ids().map((id) => store.occurrencesOf(id).length);
          if (s['turn']) return issue(store.transition(idOf(s['on'] ?? '1'), s['turn'], s['why'], s['of'] ? { duplicateOf: s['of'] } : {})).status;
          if ('solve' in s) return store.resolve(ids()[0], { passed: s['solve'], evidence: s['why'] }).status;
          if (s['tells']) return store.note(ids()[0], s['guess'] ? 'hypothesis' : 'fact', s['tells']).status;
          if (s['behind']) { const all = store.all(); return { related: Object.fromEntries(all.map((i: any) => [i.issueId, relatedIssues(i, all)])), causes: commonCauses(store.active(), { runs: (id: string) => runner.get(id) }) }; }
          if (s['say']) {
            const said = /^(issue|close) (.*)$/.exec(s['say']);
            const text = !said ? s['say'] : `self-heal ${said[1] === 'issue' ? 'issues' : 'close'} ${said[2]!.split(' ').map(idOf).join(' ')}`;
            const r = handleSelfHealCommand(text, { source: s['voice'] ? 'voice' : 'cli', viaWake: !!s['woken'] });
            letGo = undefined;
            if (r?.settled) settled = r.settled;
            return r ? { text: r.text, spoken: r.spoken, later: !!r.settled } : null;
          }
          if (s['heal']) {
            const before = runner.running;
            const said = JSON.parse(await selfRepairTool.execute({ action: s['heal'] }, {} as never));
            if (runner.running && runner.running !== before) settled = runner.running.then((r: any) => selfHealService.finalReport(r));
            return said;
          }
          if (s['done']) {
            const report = settled ? await settled : null;
            settled = undefined;
            await new Promise((r) => setTimeout(r, 5));
            const all = did.splice(0);
            return { report, did: all, run: runner.latest() ?? null };
          }
          if (s['half']) {
            const at = new Date().toISOString();
            const id = `run-half-${s['half'].toLowerCase()}-${fs.existsSync(path.join(root, 'runs')) ? fs.readdirSync(path.join(root, 'runs')).length : 0}`;
            fs.mkdirSync(path.join(root, 'runs'), { recursive: true });
            now += 1_000;
            fs.writeFileSync(path.join(root, 'runs', `${id}.json`), JSON.stringify({ runId: id, status: s['half'], scope: 'all', issueIds: ids(), startedAt: at, budget: { maxAttempts: 2, maxMinutes: 20, tokenCap: 20000, tokensUsed: 0 }, attempts: [], items: [], summary: '', history: [] }));
            const seq = runner.seq; runner.reset(); runner.seq = seq;
            return undefined;
          }
          if (s['follow']) { clock = new SelfHealScheduler({ bus, now: () => now, log: (l) => did.push(l), tickMs: 0 }); clock.start(); return undefined; }
          if (s['tick']) {
            const before = runner.running;
            const r = await clock!.tick();
            if (runner.running && runner.running !== before) settled = runner.running.then((x: any) => selfHealService.finalReport(x));
            return { tick: r, log: did.filter((l) => l.startsWith('[SelfHeal]')) };
          }
          if (s['talks']) { if (s['talks'] === 'on') idle = false; if (s['talks'] === 'off') idle = true; for (const fn of heard.slice(0, 1)) fn(); return undefined; }
          if (s['switches'] === true) { try { return JSON.parse(fs.readFileSync(path.join(root, 'self-heal-settings.json'), 'utf8')); } catch { return null; } }
          if (s['switches']) { fs.mkdirSync(root, { recursive: true }); fs.writeFileSync(path.join(root, 'self-heal-settings.json'), s['switches']); return undefined; }
          if (s['check']) {
            const deps = {
              connectedRoles: () => connected ?? [], services: async () => s['services'] ?? [], chrome: async () => s['chrome'] ?? {}, platform: () => 'linux' as const,
              permission: () => s['permission'] ?? { level: 1, remainingSeconds: null }, goals: () => s['goals'] ?? [], agents: () => s['agents'] ?? { running: 0, waiting: 0, agents: [] }, latestRun: () => runner.latest(), now: () => now,
            };
            if (s['picture']) knowSelfPicture(() => ({ at: now, parts: [{ id: 'voice', standing: 'fails' }, { id: 'hearing', standing: 'works' }], tools: [{ name: 'files', standing: 'works', ok: 3, failed: 0, failuresInRow: 0 }, { name: 'web_search', standing: 'fails', ok: 0, failed: 4, failuresInRow: 4 }, { name: 'dev', standing: 'never_tried', ok: 0, failed: 0, failuresInRow: 0 }] }) as never);
            if (s['before']) {
              const b = s['before']; const since = (ms?: number) => (ms === undefined ? {} : { startedAt: now - ms });
              return investigateStuck({ ...deps, snapshot: { at: now, state: b.state, ...(b.stateSince ? { stateSince: now - b.stateSince } : {}), ...(b.request ? { request: b.request } : {}), ...(b.traceId ? { traceId: b.traceId } : {}), ...(b.approval ? { approval: b.approval } : {}), ...(b.graph ? { graph: { goal: 'g', status: 'running', createdAt: now, running: b.graph.running.map((r: any) => ({ tool: r.tool, ...since(r.startedAt) })), failed: b.graph.failed } } : {}) } });
            }
            return runSelfCheck(s['check'], deps as never);
          }
          if (s['file']) {
            store.flush();
            const all: Record<string, string> = {};
            const look = (dir: string) => { for (const e of fs.readdirSync(dir, { withFileTypes: true })) { const p = path.join(dir, e.name); if (e.isDirectory()) look(p); else all[path.relative(vault, p).split(path.sep).join('/')] = fs.readFileSync(p, 'utf8'); } };
            look(vault);
            return { notes: all, sync: store.all().map((i: any) => i.obsidian) };
          }
          if (s['foreign']) { for (const id of ids()) fs.writeFileSync(path.join(vault, 'JARVIS', '01 Active Errors', `${id}.md`), 'my own note'); return undefined; }
          if (s['offered']) { const list = (l: any, name: string) => (Array.isArray(l) ? l.map(([id, w]: [string, string]) => ({ issue: idOf(id), [name]: w })) : l); return (await improvements.accept(list(s['offered'], 'why'), list(s['judged'], 'result'))) ?? null; }
          if (s['improve']) return JSON.parse(await improvementsTool.execute({ action: s['improve'], ...(s['id'] ? { id: idOf(s['id']) } : {}) }, {} as never));
          if (s['proposal']) return fs.readFileSync(path.join(root, 'mind', 'proposals', `${ids()[0]}.md`), 'utf8');
          if (s['ran']) { improvements.worked(s['ran']); return undefined; }
          if (s['advice']) return { told: improvements.facts(), shown: improvements.view() };
          throw new Error(`an unknown step ${JSON.stringify(s)}`);
        };
        let settled: Promise<unknown> | undefined;
        void letGo;
        for (const s of steps) {
          try { const r = await run(s); if (r !== undefined) out.push(JSON.parse(JSON.stringify(r))); } catch (err) { out.push({ threw: (err as Error).message }); }
        }
        // Nothing goes on into the next story.
        slow = false; await settled;
        clock?.stop();
        store.ledgerDetach?.(); store.flush(); store.dirOverride = undefined; store.reset();
        for (const name of set) delete process.env[name];
        process.env['JARVIS_OBSIDIAN_VAULT'] = '';
        console.log = say; console.warn = warn;
        // The code first: on GitHub it lies in the home folder, which "plain" has a name for too.
        const text = JSON.stringify(plain(JSON.parse(JSON.stringify(out).split(JSON.stringify(REPO_ROOT).slice(1, -1)).join('<repo>')), root))
          .replace(/occ-[0-9a-z]+-[0-9a-z]+/g, '<occ>').replace(/"commit":"[0-9a-f]{12}"/g, '"commit":"<commit>"').replace(/commit `[0-9a-f]{12}`/g, 'commit `<commit>`').replace(/code of [0-9a-f]{12}/g, 'code of <commit>')
          // Windows writes a path with its own sign between the names.
          .replace(/"path":"[^"]*"/g, (field) => field.replace(/\\\\/g, '/'))
          // In the table of a note a message is cut after 160 signs: how much of it is there depends on how long this folder's path is.
          .replace(/(\| Traceback \(most recent call last\):)[^|]*\|/g, '$1 … |');
        const masked = JSON.stringify(steps).split(key()).join('<key>');
        cases.push({ in: { about, steps: JSON.parse(masked) }, out: JSON.parse(text.split(key()).join('<key>')) });
      }
    } finally { console.log = say; console.warn = warn; globalThis.Date = Before; }
    return cases;
  },
});
