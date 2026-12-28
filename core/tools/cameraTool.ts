/**
 * core/tools/cameraTool.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * "What do you see?", "am I near or far?", "where is my bottle?": one look
 * through the camera (camera eyes, steps 5.1, 5.2 and 5.4;
 * docs/implementation/JARVIS_CAMERA_PLAN.md).
 *
 * The camera belongs to jarvis-camera.exe (interface/camera, Rust): it goes on
 * for about two seconds, and it is off when that program has ended. The things
 * are found on this PC; no picture is kept or sent, and none reaches JARVIS:
 * it gets the names, the places and how sure the model is.
 *
 * Only the owner's own question turns it on: not an agent, not a goal, and not
 * a text JARVIS reads that says "use the camera".
 */

import * as fs from 'fs';
import * as path from 'path';
import { fileURLToPath } from 'url';
import { placesOf, switchedOn } from '../../system/ownProgram.js';
import { runProcess } from '../../system/processRunner.js';
import { asksToLook, lookQuestion } from '../cameraWords.js';
import type { AgentTool } from '../toolRegistryV2.js';
import { getAgentPath, getGoalContext, getRepairReason, getRequestText, getTraceId } from '../traceContext.js';

const REPO = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..', '..');
/** The program ends by itself after 15 s; this is for one that does not. */
const LONGEST_MS = 18_000;
/** From here on it is "I see", below "I think I see". */
const SURE = 0.7;

/** Finds and runs the camera program; tests put a stand-in here. */
export const cameraProgram = {
  find: (): string | undefined => placesOf('jarvis-camera.exe').map((p) => path.join(REPO, p)).find((file) => fs.existsSync(file)),
  run: (program: string, signal?: AbortSignal) => runProcess(program, ['look'], { cwd: REPO, timeoutMs: LONGEST_MS, ...(signal ? { signal } : {}) }),
};

const DID_NOT_WORK = 'The camera did not work, sir.';
/** What the owner can put right. */
const REASONS: Record<string, string> = {
  in_use: 'Another program is using the camera, sir, or my own camera screen is on. Close it and ask me again.',
  no_camera: 'Windows finds no camera, sir.',
  not_allowed: 'Windows does not let programs use the camera, sir. Allow desktop apps in Settings, Privacy, Camera.',
};
const TOO_LONG = 'The camera took too long, sir, so I turned it off.';
const broke = (problem = DID_NOT_WORK): Look => ({ problem, broken: true });

/** The box is in parts of the picture, from 0 to 1. */
interface Thing { name: string; sure: number; left: number; top: number; right: number; bottom: number }
/** `broken`: the camera or its program failed. Otherwise the owner can put it right, and saying so is the answer. */
type Look = { dark: boolean; things: Thing[] } | { problem: string; broken: boolean };

function read(stdout: string): Look {
  try {
    const a = JSON.parse(stdout.trim().split('\n').at(-1) ?? '');
    if (a.answer === 'problem') {
      const reason = REASONS[String(a.kind)];
      return reason ? { problem: reason, broken: false } : broke(a.kind === 'slow' ? TOO_LONG : DID_NOT_WORK);
    }
    if (a.answer !== 'seen' || !Array.isArray(a.things)) return broke();
    const things: Thing[] = a.things.map((t: Record<string, unknown>) => ({
      name: String(t['name']), sure: Number(t['sure']), left: Number(t['left']), top: Number(t['top']), right: Number(t['right']), bottom: Number(t['bottom']),
    }));
    const part = (v: number) => v >= 0 && v <= 1;
    if (things.some((t) => !/^[a-z][a-z ]{1,30}$/.test(t.name) || ![t.sure, t.left, t.top, t.right, t.bottom].every(part) || t.left > t.right || t.top > t.bottom)) return broke();
    return { dark: a.dark === true, things };
  } catch {
    return broke();
  }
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
  if (look.dark) return 'The picture is nearly black, sir. Is something in front of the camera?';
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
let looking: Promise<Look> | undefined;
/** A camera that failed is not turned on again for the same request: a failed step is tried three times. */
let failedFor: { request: string; look: Look } | undefined;

async function look(program: string, signal?: AbortSignal): Promise<Look> {
  const r = await cameraProgram.run(program, signal);
  if (r.cancelled) return { problem: 'I stopped, sir. The camera is off.', broken: false };
  return r.timedOut ? broke(TOO_LONG) : read(r.stdout);
}

export const cameraTool: AgentTool = {
  name: 'look_through_camera',
  description:
    'Looks once through the owner\'s camera and names the everyday things it sees, with their side ("what do you see?", "what am I holding?"), ' +
    'how many people are there and whether they are near or far ("am I near or far?"), or where one thing is ("where is my bottle?"). ' +
    'It works on this PC; no picture is kept or sent. Not for the screen (windows_overview, screenshot) and not for opening the Camera app (control_app).',
  riskLevel: 'low',
  inputSchema: {},
  fallbacks: [],
  meta: {
    category: 'OBSERVATION', risk: 1, reversible: 'yes', external: 'none', effect: 'Turns the camera on for about two seconds and names what it sees.',
    output: { format: 'json', description: 'success, looked, message, things (name, sure in percent, where; a person also distance, an estimate), or error' },
    requires: ['windows'],
  },

  async execute(_args, signal) {
    const no = (error: string) => JSON.stringify({ success: false, error });
    const request = getRequestText();
    if (!request || getAgentPath() || getGoalContext() || getRepairReason() || !asksToLook(request)) return no('I look through the camera only when you ask me to, sir.');
    // The owner's question is answered with the reason; nothing failed.
    const notNow = (message: string) => JSON.stringify({ success: true, looked: false, message });
    if (!switchedOn('JARVIS_CAMERA')) return notNow('My camera is switched off, sir (JARVIS_CAMERA=off in .env).');
    const program = cameraProgram.find();
    if (!program) return notNow('My camera program is not on this PC, sir: interface\\dist\\jarvis-camera.exe is missing.');
    const id = getTraceId() ?? request;
    if (failedFor?.request !== id) {
      looking ??= look(program, signal).catch(() => broke()).finally(() => { looking = undefined; });
    }
    const seen = failedFor?.request === id ? failedFor.look : await looking!;
    failedFor = 'problem' in seen && seen.broken ? { request: id, look: seen } : undefined;
    if ('problem' in seen) return seen.broken ? no(seen.problem) : notNow(seen.problem);
    return JSON.stringify({
      success: true,
      looked: true,
      message: sayLook(seen, request),
      things: seen.things.map((t) => ({ name: t.name, sure: Math.round(t.sure * 100), where: side(t), ...(t.name === 'person' ? { distance: distance(t) } : {}) })),
    });
  },

  async verify(_args, output) {
    const looked = /"looked":true/.test(output);
    return { status: 'verified', evidence: looked ? 'the camera program has ended, so the camera is off' : 'nothing was looked at' };
  },
};
