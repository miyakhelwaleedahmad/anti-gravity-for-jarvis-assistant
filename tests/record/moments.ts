/** Sentences whose meaning depends on the moment: what was said before, which browser is in use, what time it is (tests/record/recorder.ts). */

import * as fs from 'fs';
import * as path from 'path';
import { plain, type Case, type Recording } from './recorder.js';

const ANSWERS = ['yes', 'Yes please', 'yeah', 'go ahead', 'try again', 'no', 'No thanks', 'leave it', "don't", 'dont', 'okay', 'maybe', 'stop', 'yes do it now'];
const ASKED_WHAT = ["Tell me the object and I'll save it to memory.", 'What should I remember, sir?', 'I will remember that.', 'What colour do you like?', 'Your memory is good. Let me know what to add.'];
const SHORT = ['red', 'my cat', 'Lahore', 'a very long answer with many many words', 'no', 'open chrome', 'what is it', 'delete it', '', 'blue and green', 'forget it'];
const PAGES = ['read this page', 'open github.com', 'what does the page say', 'click the login button', 'summarize it', 'search for cats', 'open example.com in my chrome', 'use obscura to read example.com', 'close the browser', 'scroll down on the page', 'what is the weather', 'what does it say', 'use your chrome to open example.com'];
const MOODS = ['I am so sad today', "I'm not sad", 'I had a really bad day', "I'm bored", 'I am driving', 'I feel great', "I don't feel tired", 'cheer me up', 'it is for my kids', "I'm stressed and tired", 'I said "I am angry" to him', "I can't say I feel sad", 'do not cheer me up', 'hello'];
const STORIES = ['tell me a story', "I'm bored, tell me a joke", 'tell me a bedtime story', 'write a poem about driving lessons'];
const SCHEDULES = ['every 2 hours', 'every 15 minutes', 'every 3 days', 'hourly', 'Every Hour', 'daily at 9', 'daily at 9pm', 'daily 12am', 'every day at 12:30 pm', 'daily at 25', 'daily at 13pm', 'weekdays at 8am', 'every weekday at 07:45', 'on weekdays 18:00',
  'every monday at 18:00', 'mondays and fridays at 9', 'every monday, wednesday and friday at 6:15 am', 'on sunday 10', 'every funday at 9', 'once at 2027-01-05T09:00', '2027-01-05 09:00', '2027-01-05T09:00:30z', 'at 2027-01-05T09:00+05:00', '2027-01-05T09:00-03:30', '2027-01-05T09:00+0530', '2027-01-05T24:00', '2027-01-05T25:00', '2027-02-30T09:00', '2027-13-01T09:00',
  'in 30 minutes', 'in 2 hours', 'in 1 day', 'in an hour', 'soon', '', 'every 0 minutes', '  Daily   at   9 '];
const PIECES: Array<[string, string]> = [['open', 'chrome'], ['open', 'close notepad'], ['', 'chrome'], ['open', ''], ['search', 'for cats please'], ['open the', 'you tube'], ['play', 'a song for me'], ['close', 'the note pad'], ['go to', 'git hub'], ['open', 'one two three four five six seven eight nine ten eleven twelve thirteen']];
const LONG = Array.from({ length: 40 }, (_, i) => `word${i}`).join(' ');

/** What no sentence of the older tests decides. */
const ROUTES = ['show me trending videos on youtube in the background', 'show me trending videos on youtube', 'search youtube for cats and play the best one', 'search youtube for cats and play the first video', 'what is trending in music while i work'];
const SELF_HEAL = ['self-heal close iss-0123456789ab iss-0123456789ab', 'self-heal close iss-0123456789ab nonsense', 'self-heal issue iss-0123456789ab', 'self-heal issue 7'];
const FULL_CONTROL = ['enable full contrl mode', 'enable full kontroll mode', 'enable full contaner mode', 'enable full consol mode', 'enable full contrast', 'enable full controls now', 'turn on full control'];
const REPLIES = ['No tab is open, so nothing was closed.', 'I have not closed the tab.', 'The tab is closed.', "I couldn't close it.", 'No problem, sir, I closed it.', "Tell me the name and I'll close it.", "I'll close it once you confirm.", 'Closing it now.', 'It is now open.', 'I closed one, but the other is not closed.'];

export const moments = (work: string): Recording => ({
  name: 'moments',
  about: 'Sentences whose meaning depends on the moment: an open offer, the last reply, the browser in use, the mood, the time zone',
  async cases() {
    const { matchDeterministicCommand, brainPayload } = await import('../../core/deterministicRoutes.js');
    const { selectPlanningToolNames } = await import('../../core/planningToolSelection.js');
    const browser = await import('../../core/browserChoice.js');
    const { moodOf } = await import('../../core/creativeRequest.js');
    const { offlinePlan } = await import('../../core/offlinePlan.js');
    const { ownerFace } = await import('../../core/faceWords.js');
    const { parseSchedule } = await import('../../core/goalTools.js');
    const voice = await import('../../core/voiceContinuation.js');
    const { parseSelfHealCommand } = await import('../../core/selfHealCommands.js');
    const { isEnableFullControlPhrase } = await import('../../core/fullControlPhrase.js');
    const { claimsAction, claimsCompletion } = await import('../../core/actionHonesty.js');
    const cases: Case[] = [];
    const add = (input: unknown, out: unknown) => { cases.push({ in: input, out: plain(out ?? null, work) }); };

    for (const said of ANSWERS) add({ afterShallITryAgain: said }, matchDeterministicCommand(said, true));
    for (const before of ASKED_WHAT) for (const said of SHORT) add({ jarvisSaid: before, said }, selectPlanningToolNames(said, false, [{ role: 'assistant', content: before }]).join(' '));

    const file = browser.settingsFile();
    try {
      for (const usual of ['everyday', 'jarvis', 'obscura'] as const) for (const now of [undefined, 'everyday', 'jarvis', 'obscura'] as const) for (const said of PAGES) {
        fs.mkdirSync(path.dirname(file), { recursive: true });
        fs.writeFileSync(file, JSON.stringify({ browser: { default: usual } }));
        browser.forgetTaskBrowser();
        if (now === 'obscura') browser.noteObscuraTask(); else if (now) browser.noteTaskBrowser(now);
        add({ usualBrowser: usual, browserNow: now ?? null, said }, selectPlanningToolNames(said).join(' '));
      }
    } finally {
      browser.forgetTaskBrowser();
      fs.rmSync(file, { force: true });
    }
    for (const word of ['my chrome', 'Mine', "JARVIS's Chrome", 'your', 'obscura browser', 'firefox', '', 'jarvis’s']) add({ browserWord: word }, browser.browserFromWord(word));

    const minute = 60_000;
    for (const asked of STORIES) for (const before of MOODS) add({ mood: asked, minutesAgo: 5, ownerSaid: before }, moodOf(asked, [{ role: 'user', content: before, timestamp: Date.now() - 5 * minute }]));
    const talk = [{ role: 'user', content: 'I am so sad', timestamp: Date.now() - 19 * minute }, { role: 'assistant', content: 'I am bored', timestamp: Date.now() - 2 * minute }, { role: 'user', content: 'open chrome', timestamp: Date.now() - minute }];
    add({ mood: 'tell me a story', talk: 'sad 19 minutes ago, then JARVIS "I am bored", then "open chrome"' }, moodOf('tell me a story', talk));
    add({ mood: 'tell me a story', talk: 'sad 21 minutes ago' }, moodOf('tell me a story', [{ ...talk[0]!, timestamp: Date.now() - 21 * minute }]));
    add({ mood: `I am so happy ${LONG}` }, moodOf(`I am so happy ${LONG}`, []));

    ownerFace.known = () => true;
    for (const said of ['who am I', 'do you know me?', 'who is in front of the camera', 'who are you']) add({ faceKnownAndNoModel: said }, await offlinePlan(said));
    ownerFace.known = () => false;

    // A date without a zone is read where JARVIS runs: here that is UTC. "09:00" is written 09.00, or it would become <time>.
    for (const text of SCHEDULES) {
      const got = inUtc(() => parseSchedule(text, 'Asia/Karachi'));
      const out = typeof got === 'string' ? got
        : got.type === 'daily' ? { ...got, time: got.time.replace(':', '.') }
          : got.type === 'once' && text.startsWith('in') ? { type: 'once', minutesFromNow: Math.round((got.at - Date.now()) / minute) } : got;
      add({ schedule: text, zone: 'Asia/Karachi' }, out);
    }

    for (const said of ROUTES) add({ route: said }, matchDeterministicCommand(said));
    for (const said of SELF_HEAL) add({ selfHeal: said }, parseSelfHealCommand(said));
    for (const said of FULL_CONTROL) add({ fullControl: said }, isEnableFullControlPhrase(said));
    for (const reply of REPLIES) add({ reply }, { closed: claimsAction(reply, 'close'), opened: claimsAction(reply, 'open'), done: claimsCompletion(reply) });
    for (const [before, then] of PIECES) add({ heard: before, thenHeard: then }, { joined: voice.mergePendingVoiceContinuation(before, then), gathered: voice.accumulateContinuationFragment(before, then), cleaned: voice.normalizeContinuationText(then) });
    for (const raw of ['Remember this preference: I like Tea.', 'remember my preference that I like Tea', 'remember the preference is dark Mode', 'Remember this preference', 'remember that I like tea']) add({ preference: raw }, brainPayload(raw, 'remember_preference'));
    return cases;
  },
});

function inUtc<T>(fn: () => T): T {
  const zone = process.env['TZ'];
  process.env['TZ'] = 'UTC';
  try { return fn(); } finally { if (zone === undefined) delete process.env['TZ']; else process.env['TZ'] = zone; }
}
