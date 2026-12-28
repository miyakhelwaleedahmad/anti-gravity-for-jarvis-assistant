/**
 * core/faceWords.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * "Learn my face", "do you recognise me", "forget my face" (camera eyes, step
 * 5.5; docs/implementation/JARVIS_CAMERA_PLAN.md). Whole sentences only: the
 * camera goes on, and a face is learned or deleted, for these words alone.
 */

import * as fs from 'fs';
import * as path from 'path';
import { normalizeVoiceInput } from './voiceInput.js';

export type FaceQuestion = 'learn' | 'who' | 'forget';

/** The file jarvis-camera keeps (interface/camera/src/owner.rs). JARVIS never reads what is in it; tests put a stand-in here. */
export const ownerFace = {
  file: (): string | undefined => (process.env['LOCALAPPDATA'] ? path.join(process.env['LOCALAPPDATA'], 'JARVIS', 'owner-face.bin') : undefined),
  known(): boolean { const file = this.file(); return !!file && fs.existsSync(file); },
};

const whole = (words: string) => new RegExp(`^(?:(?:hey |ok )?jarvis )?(?:please )?(?:(?:can|could|will) you )?(?:please )?(?:${words})(?: (?:now|again|please|jarvis))*$`);
const FACE = 'my face(?: data)?';
const LEARN = whole(`(?:learn|remember|memori[sz]e|register|save|store|scan|add) ${FACE}|(?:learn|remember) (?:how|what) i look(?: like)?|learn to (?:recogni[sz]e|know) (?:me|${FACE})`);
const FORGET = whole(`(?:forget|delete|remove|erase|clear) (?:${FACE}|(?:how|what) i look(?: like)?)`);
const WHO = whole(`(?:do you )?recogni[sz]e (?:me|${FACE})|do you know ${FACE}|(?:check|look at) ${FACE}|is (?:it|this|that) me|who do you see|who(?: is|s) (?:there )?in front of you`);
/** Also questions for the memory or for one look. They go to the camera only when it knows a face. */
const WHO_WHEN_KNOWN = whole('(?:tell me )?who (?:am i|i am)|do you know (?:me|who i am)|who is in front of (?:the|my|your) (?:camera|webcam)');

/** What the owner wants with their face; undefined: this is not about it. */
export function faceQuestion(input: string): FaceQuestion | undefined {
  const clean = normalizeVoiceInput(input).toLowerCase().replace(/[?!.,'’]+/g, ' ').replace(/\s+/g, ' ').trim();
  if (LEARN.test(clean)) return 'learn';
  if (FORGET.test(clean)) return 'forget';
  return WHO.test(clean) || (WHO_WHEN_KNOWN.test(clean) && ownerFace.known()) ? 'who' : undefined;
}
