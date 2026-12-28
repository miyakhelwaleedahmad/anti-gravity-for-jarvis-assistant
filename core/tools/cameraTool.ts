/**
 * core/tools/cameraTool.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * "What do you see?", "am I near or far?", "where is my bottle?": one look
 * through the camera (camera eyes, steps 5.1, 5.2 and 5.4;
 * docs/implementation/JARVIS_CAMERA_PLAN.md).
 *
 * "What am I holding?" may also go to an online model (step 5.1b, core/onlineEyes.ts):
 * the one picture, and only after the owner's yes to it. After a no, or when no
 * online model answers, the model on this PC answers as always.
 *
 * The camera belongs to jarvis-camera.exe (interface/camera, Rust): it goes on
 * for about two seconds, and it is off when that program has ended. The things
 * are found on this PC, and no picture is kept.
 *
 * Only the owner's own question turns it on: not an agent, not a goal, and not
 * a text JARVIS reads that says "use the camera".
 */

import * as fs from 'fs';
import * as path from 'path';
import { fileURLToPath } from 'url';
import { placesOf, switchedOn } from '../../system/ownProgram.js';
import { runProcess } from '../../system/processRunner.js';
import { approvalGate } from '../../security/approvalGate.js';
import { buildApprovalRequest } from '../../security/approvalRequest.js';
import { asksToLook, lookQuestion } from '../cameraWords.js';
import { modelName, nameOnline, onlineEyes, type Named, type Trouble } from '../onlineEyes.js';
import type { AgentTool } from '../toolRegistryV2.js';
import { getAgentPath, getGoalContext, getRepairReason, getRequestSource, getRequestText, getTraceId } from '../traceContext.js';

const REPO = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..', '..');
/** The program ends by itself after 15 s, and after 30 s when it learns a face; this is for one that does not. */
const LONGEST_MS = 18_000;
const LONGEST_LEARN_MS = 33_000;
/** From here on it is "I see", below "I think I see". */
const SURE = 0.7;

type CameraWord = 'look' | 'see' | 'photo' | 'learn' | 'who' | 'forget';
/** Finds and runs the camera program; tests put a stand-in here. */
export const cameraProgram = {
  find: (): string | undefined => placesOf('jarvis-camera.exe').map((p) => path.join(REPO, p)).find((file) => fs.existsSync(file)),
  run: (program: string, word: CameraWord, signal?: AbortSignal) => runProcess(program, [word], { cwd: REPO, timeoutMs: word === 'learn' ? LONGEST_LEARN_MS : LONGEST_MS, ...(signal ? { signal } : {}) }),
  /** Whether Windows' own Camera app is open: it keeps the camera for itself. */
  appOpen: async (): Promise<boolean> => (await import('../../control/appController.js')).appController.isAppOpen('camera'),
};

const DID_NOT_WORK = 'The camera did not work, sir.';
/** What the owner can put right. */
const REASONS: Record<string, string> = {
  in_use: 'Another program is using the camera, sir, or my own camera screen is on. Close it and ask me again.',
  no_camera: 'Windows finds no camera, sir.',
  not_allowed: 'Windows does not let programs use the camera, sir. Allow desktop apps in Settings, Privacy, Camera.',
};
const APP_HAS_IT = 'The Camera app is using the camera, sir. Say "close the camera", then ask me again.';
export const TOO_DARK = 'The picture is nearly black, sir. Is something in front of the camera?';
const TOO_LONG = 'The camera took too long, sir, so I turned it off.';
/** `broken`: the camera or its program failed. Otherwise the owner can put it right, and saying so is the answer. */
interface Problem { problem: string; broken: boolean; old?: true }
const broke = (problem = DID_NOT_WORK): Problem => ({ problem, broken: true });

/** The box is in parts of the picture, from 0 to 1. */
interface Thing { name: string; sure: number; left: number; top: number; right: number; bottom: number }
/** `jpeg`: the picture itself, only for a question that may go online. Never logged, kept or put into the tool's answer. */
type Look = { dark: boolean; things: Thing[]; jpeg?: string };

function readLook(a: Record<string, unknown>): Look | undefined {
  if (a['answer'] !== 'seen' || !Array.isArray(a['things'])) return undefined;
  const things: Thing[] = a['things'].map((t: Record<string, unknown>) => ({
    name: String(t['name']), sure: Number(t['sure']), left: Number(t['left']), top: Number(t['top']), right: Number(t['right']), bottom: Number(t['bottom']),
  }));
  const part = (v: number) => v >= 0 && v <= 1;
  if (things.some((t) => !/^[a-z][a-z ]{1,30}$/.test(t.name) || ![t.sure, t.left, t.top, t.right, t.bottom].every(part) || t.left > t.right || t.top > t.bottom)) return undefined;
  const jpeg = a['jpeg'];
  return { dark: a['dark'] === true, things, ...(typeof jpeg === 'string' && /^[A-Za-z0-9+/]+=*$/.test(jpeg) ? { jpeg } : {}) };
}

/**
 * Runs the camera program once and reads its one line of JSON; `read` gives
 * undefined for an answer that is not right. A camera that failed is not
 * turned on again for the same request: a failed step is tried three times.
 */
let failedFor: { request: string; problem: Problem } | undefined;
export async function askCamera<T extends object>(word: CameraWord, read: (answer: Record<string, unknown>) => T | Problem | undefined, signal?: AbortSignal): Promise<T | Problem> {
  const request = getTraceId() ?? getRequestText() ?? '';
  if (failedFor?.request === request) return failedFor.problem;
  const got = await once(word, read, signal).catch(() => broke());
  failedFor = 'problem' in got && got.broken ? { request, problem: got } : undefined;
  return got;
}

async function once<T extends object>(word: CameraWord, read: (answer: Record<string, unknown>) => T | Problem | undefined, signal?: AbortSignal): Promise<T | Problem> {
  const r = await cameraProgram.run(cameraProgram.find()!, word, signal);
  if (r.cancelled) return { problem: 'I stopped, sir. The camera is off.', broken: false };
  if (r.timedOut) return broke(TOO_LONG);
  // It explains itself when it does not know the word.
  if (/^jarvis-camera check\b/.test(r.stdout.trim())) return { problem: 'My camera program is older than this, sir. It needs its update first.', broken: false, old: true };
  try {
    const answer = JSON.parse(r.stdout.trim().split('\n').at(-1) ?? '') as Record<string, unknown>;
    const got = read(answer);
    if (got && !('problem' in got)) return got;
    if (answer['answer'] !== 'problem') return broke();
    // The program's own words, for finding out why; what JARVIS says is chosen below.
    console.log(`[Camera] ${word}: ${String(answer['kind'])}: ${String(answer['why']).slice(0, 200)}`);
    if (got) return got;
    if (answer['kind'] === 'in_use' && (await cameraProgram.appOpen().catch(() => false))) return { problem: APP_HAS_IT, broken: false };
    const reason = REASONS[String(answer['kind'])];
    return reason ? { problem: reason, broken: false } : broke(answer['kind'] === 'slow' ? TOO_LONG : DID_NOT_WORK);
  } catch {
    return broke();
  }
}

/** The camera is only for the owner's own words: not for an agent, a goal or a repair. */
export function ownerAsked(words: (request: string) => boolean): boolean {
  const request = getRequestText();
  return !!request && !getAgentPath() && !getGoalContext() && !getRepairReason() && words(request);
}

/** Why the camera cannot be used at all, said to the owner. `goesOn`: false for work of its program without the camera. */
export function noCameraNow(goesOn = true): string | undefined {
  if (goesOn && !switchedOn('JARVIS_CAMERA')) return 'My camera is switched off, sir (JARVIS_CAMERA=off in .env).';
  return cameraProgram.find() ? undefined : 'My camera program is not on this PC, sir: interface\\dist\\jarvis-camera.exe is missing.';
}

const MANY: Record<string, string> = { person: 'people', knife: 'knives', mouse: 'mice', sheep: 'sheep' };
const ALREADY_MANY = /^(?:scissors|skis)$/;
const many = (name: string) => MANY[name] ?? (ALREADY_MANY.test(name) ? name : /(?:s|ch|sh|x)$/.test(name) ? `${name}es` : `${name}s`);
const one = (name: string) => (ALREADY_MANY.test(name) ? name : `${/^[aeiou]/.test(name) ? 'an' : 'a'} ${name}`);
const middle = (t: Thing) => (t.left + t.right) / 2;
const side = (t: Thing) => (middle(t) < 1 / 3 ? 'on the left' : middle(t) > 2 / 3 ? 'on the right' : 'in the middle');
const wide = (t: Thing) => t.right - t.left;
const listed = (parts: string[]) => (parts.length < 2 ? parts.join('') : `${parts.slice(0, -1).join(', ')} and ${parts.at(-1)}`);

/** "a person in the middle and 2 cups"; the camera's left is said to be of the picture, not the owner's. */
function name(things: Thing[]): string {
  const kinds = [...new Set(things.map((t) => t.name))];
  const text = listed(kinds.map((kind) => {
    const all = things.filter((t) => t.name === kind);
    return all.length > 1 ? `${all.length} ${many(kind)}` : `${one(kind)} ${side(all[0]!)}`;
  }));
  return /on the (?:left|right)/.test(text) ? `${text} of the picture` : text;
}

const ONLY_80 = 'On my own I know only 80 everyday things.';

/**
 * How far away a person is, by how wide they are in the picture: shoulders
 * are about 45 cm, and a laptop camera sees about 60 degrees. So a third of
 * the picture is about a metre, a seventh more than two and a half. One camera
 * cannot measure it, and someone turned sideways looks further away.
 */
const distance = (t: Thing) => (wide(t) >= 0.35 ? 'close to the camera' : wide(t) >= 0.15 ? 'a few steps from the camera' : 'far from the camera');

function sayPeople(things: Thing[]): string {
  const people = things.filter((t) => t.name === 'person').sort((a, b) => wide(b) - wide(a));
  const nearest = people[0];
  if (!nearest) return 'I see nobody, sir.';
  const see = people.every((t) => t.sure >= SURE) ? 'I see' : 'I think I see';
  const where = `${side(nearest)} of the picture and ${distance(nearest)}`;
  return `${people.length === 1 ? `${see} one person, sir, ${where}` : `${see} ${people.length} people, sir. The nearest is ${where}`}. The distance is an estimate.`;
}

/** Between two boxes, across or down, whichever is more; 0 when they touch. */
const apart = (a: Thing, b: Thing) => Math.max(0, a.left - b.right, b.left - a.right, a.top - b.bottom, b.top - a.bottom);
/** Closer than this, one thing is said to be near the other. */
const NEAR = 0.08;

function sayWhere(things: Thing[], said: string, kinds: readonly string[]): string {
  const found = things.filter((t) => kinds.includes(t.name));
  const best = found[0];
  if (!best) return `I do not see ${one(said)}, sir. I see only what is in front of the camera.`;
  const see = best.sure >= SURE ? 'I see' : 'I think I see';
  if (found.length > 1) return `${see} ${name(found)}, sir${/of the picture$/.test(name(found)) ? '' : `, the clearest ${side(best)} of the picture`}.`;
  // A thing says more than a person, who is nearly always there.
  const beside = things.filter((t) => t !== best && apart(t, best) < NEAR).sort((a, b) => Number(a.name === 'person') - Number(b.name === 'person') || apart(a, best) - apart(b, best))[0];
  return `${see} ${one(best.name)} ${side(best)} of the picture, sir${beside ? `, near ${one(beside.name)}` : ''}.`;
}

export function sayLook(look: { dark: boolean; things: Thing[] }, request: string): string {
  if (look.dark) return TOO_DARK;
  const question = lookQuestion(request);
  if (question?.want === 'people') return sayPeople(look.things);
  if (question?.want === 'thing') return sayWhere(look.things, question.said, question.kinds);
  const holding = question?.want === 'held';
  const things = holding ? look.things.filter((t) => t.name !== 'person') : look.things;
  if (!things.length) return look.things.length ? `I see a person, sir, but nothing in the hand that I can name. ${ONLY_80}` : `I see nothing I can name, sir. ${ONLY_80}`;
  const sure = things.filter((t) => t.sure >= SURE);
  const unsure = things.filter((t) => t.sure < SURE);
  // A perfume bottle was called a cell phone, surely enough (owner's PC, 2026-12-28): the model gives
  // everything the nearest of its 80 names, so what is held is only said to look like it.
  if (holding) return `It looks like ${name(things)}, sir, but I know only 80 everyday things, so it may be something else. Whether it is in your hand I cannot tell.`;
  const said = !sure.length ? `I think I see ${name(unsure)}, sir.` : `I see ${name(sure)}, sir${unsure.length ? `, and I think ${name(unsure)}` : ''}.`;
  return said;
}

/** One look at a time: a second question while the camera is on gets the same look. */
let looking: Promise<Look | Problem> | undefined;

/** A camera program from before 0.5.0 gives no picture: then the look alone, as before. It says so without turning the camera on. */
async function lookOnce(withPicture: boolean, signal?: AbortSignal): Promise<Look | Problem> {
  if (withPicture) {
    const seen = await askCamera('see', readLook, signal);
    if (!('problem' in seen && seen.old)) return seen;
  }
  return askCamera('look', readLook, signal);
}

/** How long the owner has to say yes; no answer is a no. */
const ANSWER_SECONDS = 25;

/** The owner's yes to sending this one picture. JARVIS_LEVEL2_POLICY=trust does not answer it: a picture that is sent cannot be taken back. */
async function ownerSends(models: string[]): Promise<boolean> {
  const [first, ...others] = models.map(modelName);
  return approvalGate.requestApproval(buildApprovalRequest({
    tool: 'look_through_camera',
    action: 'send',
    title: 'Send this one picture',
    target: `the internet, to ${first}${others.length ? ` or ${others.join(' or ')}` : ''}`,
    request: getRequestText() ?? '',
    effect: 'An online model names what you hold. Only this picture is sent. After a no I answer with the model on this PC.',
    risk: 2,
    reversible: 'no',
    source: getRequestSource() ?? 'cli',
  }), '', undefined, undefined, ANSWER_SECONDS);
}

const NOBODY: Record<Trouble, string> = {
  no_credit: 'The online models have no credit left, sir, so I looked myself.',
  no_key: 'OpenRouter did not accept my key, sir, so I looked myself.',
  no_answer: 'The online models did not answer, sir, so I looked myself.',
};

function sayNamed(n: Named, here: string): string {
  if (!n.name) return `${n.by} sees nothing held up to the camera, sir.${/looks like/.test(here) ? ` ${here}` : ''}`;
  const detail = n.detail ? ` ${n.detail}${/[.!?…]$/.test(n.detail) ? '' : '.'}` : '';
  return `${n.sure ? 'That is' : 'That may be'} ${n.name}, sir.${detail} ${n.by} told me.`;
}

export const cameraTool: AgentTool = {
  name: 'look_through_camera',
  description:
    'Looks once through the owner\'s camera and names the everyday things it sees, with their side ("what do you see?", "what am I holding?"), ' +
    'how many people are there and whether they are near or far ("am I near or far?"), or where one thing is ("where is my bottle?"). ' +
    'It works on this PC and keeps no picture; for what is held, JARVIS itself may ask the owner to send the one picture to an online model. Not for a photo (take_photo), not for the screen (windows_overview, screenshot) and not for opening the Camera app (control_app).',
  riskLevel: 'low',
  // Its question to the owner does not count against its time.
  asksOwner: true,
  // The camera, then two online models one after the other.
  timeNeededMs: () => 50_000,
  // Asked and sent once: a second try is the owner's to ask for.
  retryPolicy: { maxRetries: 0 },
  inputSchema: {},
  fallbacks: [],
  meta: {
    category: 'OBSERVATION', risk: 1, reversible: 'yes', external: 'query',
    effect: 'Turns the camera on for about two seconds and names what it sees. One picture goes online only after your yes to it.',
    output: { format: 'json', description: 'success, looked, message, things (name, sure in percent, where; a person also distance, an estimate), or error' },
    requires: ['windows'],
  },

  async execute(_args, signal) {
    const no = (error: string) => JSON.stringify({ success: false, error });
    if (!ownerAsked(asksToLook)) return no('I look through the camera only when you ask me to, sir.');
    // The owner's question is answered with the reason; nothing failed.
    const notNow = (message: string) => JSON.stringify({ success: true, looked: false, message });
    const reason = noCameraNow();
    if (reason) return notNow(reason);
    const online = lookQuestion(getRequestText() ?? '')?.want === 'held' ? onlineEyes() : [];
    looking ??= lookOnce(online.length > 0, signal).finally(() => { looking = undefined; });
    const seen = await looking;
    if ('problem' in seen) return seen.broken ? no(seen.problem) : notNow(seen.problem);
    const here = sayLook(seen, getRequestText() ?? '');
    const helped = online.length && seen.jpeg && !seen.dark && await ownerSends(online) ? await nameOnline(seen.jpeg, signal) : undefined;
    const message = !helped ? here : 'trouble' in helped ? `${NOBODY[helped.trouble]} ${here}` : sayNamed(helped, here);
    return JSON.stringify({
      success: true,
      looked: true,
      message,
      ...(helped && !('trouble' in helped) ? { online: { name: helped.name, detail: helped.detail, sure: helped.sure, by: helped.by } } : {}),
      things: seen.things.map((t) => ({ name: t.name, sure: Math.round(t.sure * 100), where: side(t), ...(t.name === 'person' ? { distance: distance(t) } : {}) })),
    });
  },

  async verify(_args, output) {
    const looked = /"looked":true/.test(output);
    return { status: 'verified', evidence: looked ? 'the camera program has ended, so the camera is off' : 'nothing was looked at' };
  },
};
