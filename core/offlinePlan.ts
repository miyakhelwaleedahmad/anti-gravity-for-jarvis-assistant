/**
 * core/offlinePlan.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * What JARVIS can still answer about itself and its owner when no language
 * model answers. On the owner's PC (2026-12-27) Gemini said "high demand" and
 * the backup had no credit: "what should you improve" and "what is my blood
 * group" ended in "I'm experiencing difficulty", though JARVIS knows both
 * without a model.
 *
 * Fixed words only. It chooses a tool that reads, the switch for speaking
 * first, one look through the camera, one photo, the owner's face (learning it asks the owner), opening or closing the Camera app or the notifications of Windows (the
 * registry decides whether to ask, as for every app), or saving one plain
 * fact, which asks the owner as always. Everything
 * else still says that no model can be reached.
 */

import { nowPicture } from './nowPicture.js';
import { asksForPhoto, asksToLook } from './cameraWords.js';
import { faceQuestion } from './faceWords.js';
import { ABOUT_THE_OWNER, IMPROVE_WORDS, oneAppAction, QUIET_WORDS } from './planningToolSelection.js';

export type OfflinePlan = { tool: string; args: Record<string, unknown> } | { say: string };

const NOW = /\bwhat(?: am|'m| m) i (?:doing|working on|looking at|using|busy with)\b|\bwhat(?:'s| is|s) (?:going on|in front)\b/;
const EARLIER_DAY = /\bwhat did (?:i|we) (?:ask|say|do|tell)\b.*?\b(today|yesterday)\b/;
/** "remember that my favourite colour is blue": one thing, one short value, nothing after it. */
const PLAIN_FACT = /^(?:please )?remember (?:that )?my (favou?rite [a-z ]{2,24}|name|birthday|age|university|home city|city) is ([\p{L}\p{N}][\p{L}\p{N} '-]{0,40})$/iu;
const PLAIN_HOME = /^(?:please )?remember (?:that )?i live in ([\p{L}][\p{L} '-]{1,40})$/iu;

/**
 * The owner's own words for the camera: their face, a photo, one look. The
 * orchestrator uses this also when a model answers. Offered the one tool for
 * it, a model said "I know you, sir" and never looked (owner's PC, 2026-12-28).
 */
export function cameraPlan(input: string): { tool: string; args: Record<string, unknown> } | undefined {
  // A plan made anew after a failure: not the same step once more.
  if (input.includes('[SYSTEM NOTE:')) return undefined;
  const asked = input.trim().replace(/[.!?]+$/, '').trim();
  if (faceQuestion(asked)) return { tool: 'owner_face', args: {} };
  if (/\b(?:and|then)\b/i.test(asked)) return undefined;
  if (asksForPhoto(asked)) return { tool: 'take_photo', args: {} };
  return asksToLook(asked) ? { tool: 'look_through_camera', args: {} } : undefined;
}

export async function offlinePlan(input: string): Promise<OfflinePlan | undefined> {
  const asked = input.trim().replace(/[.!?]+$/, '').trim();
  const clean = asked.toLowerCase().replace(/’/g, "'");
  const fact = PLAIN_FACT.exec(asked);
  if (fact) return { tool: 'save_relation', args: { entity1: 'User', relation: fact[1]!.trim().toUpperCase().replace(/\s+/g, '_'), entity2: fact[2]!.trim() } };
  const home = PLAIN_HOME.exec(asked);
  if (home) return { tool: 'save_relation', args: { entity1: 'User', relation: 'LIVES_IN', entity2: home[1]!.trim() } };
  const app = oneAppAction(asked);
  if (app) return { tool: 'control_app', args: app };
  const camera = cameraPlan(input);
  if (camera) return camera;
  // "Do not", "write", "forget": a change needs the words understood, not only found.
  if (IMPROVE_WORDS.test(clean) && !/\bwrite\b/.test(clean)) return { tool: 'improvements', args: { action: 'list' } };
  if (QUIET_WORDS.test(clean.replace(/'/g, ' '))) {
    const off = /\b(?:be quiet|(?:do not|don'?t|never) (?:you )?(?:speak|talk)|quiet mode(?: on)?$|turn off speak)/.test(clean) && !/\bquiet mode off\b/.test(clean);
    return { tool: 'speak_first', args: { action: off ? 'off' : 'status' } };
  }
  const day = EARLIER_DAY.exec(clean)?.[1];
  if (day) return { say: await sayTasks(day) };
  if (NOW.test(clean)) return { say: await sayNow() };
  if (ABOUT_THE_OWNER.test(clean.replace(/'/g, ''))) return { tool: 'search_memory', args: { query: asked } };
  return undefined;
}

async function sayTasks(day: string): Promise<string> {
  // Loaded only when asked: the tool loads the registry, and this file is loaded with the orchestrator.
  const { dayAsked, pastTasks } = await import('./tools/historyTool.js');
  const tasks = pastTasks({ day: dayAsked(day)! }, 50);
  if (!tasks.length) return `I have no record of a task ${day}, sir.`;
  const said = tasks.slice(0, 3).map((t) => `"${t.asked.slice(0, 60)}"`).join(', ');
  return `I have ${tasks.length} task${tasks.length === 1 ? '' : 's'} from ${day}, sir. The latest: ${said}.`;
}

async function sayNow(): Promise<string> {
  const { facts, goals } = await nowPicture();
  const of = (what: string) => facts.find((f) => f.what === what)?.value;
  const front = of('In front');
  const said = [front ? `In front is ${front === 'Nothing' ? 'nothing' : front}` : 'I cannot see which program is in front'];
  if (goals[0]) said.push(`your next goal is "${goals[0].title.slice(0, 80)}"`);
  return `${said.join(', and ')}, sir.`;
}
