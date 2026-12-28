/**
 * core/tools/photoTool.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * "Take my picture": one photo, kept in the owner's Pictures folder under
 * JARVIS (the owner's decision, 2026-12-28). It is the only time a camera
 * picture is kept. jarvis-camera.exe (interface/camera, Rust) takes and writes
 * it, always as a new file; no picture reaches JARVIS or leaves this PC.
 *
 * As for a look (cameraTool.ts), only the owner's own words turn the camera on.
 */

import * as fs from 'fs';
import * as path from 'path';
import { asksForPhoto } from '../cameraWords.js';
import type { AgentTool } from '../toolRegistryV2.js';
import { askCamera, noCameraNow, ownerAsked } from './cameraTool.js';

const DARK = ' It is nearly black, though. Is something in front of the camera?';
const PROBLEMS: Record<string, string> = {
  no_folder: 'Windows names no Pictures folder, sir, so I took no picture.',
  not_saved: 'I could not save the picture, sir. Is the disk full, or the Pictures folder locked?',
};

/** The file named in the tool's own answer. */
function fileOf(output: string): string | undefined {
  try {
    const file: unknown = JSON.parse(output).file;
    return typeof file === 'string' ? file : undefined;
  } catch { return undefined; }
}

export const photoTool: AgentTool = {
  name: 'take_photo',
  description:
    'Takes one photo with the owner\'s camera and keeps it in their Pictures folder under JARVIS ("take my picture", "take a selfie"). ' +
    'It stays on this PC. Not for the screen (screenshot) and not for saying what is seen (look_through_camera).',
  riskLevel: 'low',
  inputSchema: {},
  fallbacks: [],
  meta: {
    category: 'COMPUTER', risk: 1, reversible: 'yes', external: 'none', effect: 'Turns the camera on for about two seconds and saves one photo.',
    output: { format: 'json', description: 'success, taken, message, file, or error' },
    requires: ['windows'],
  },

  async execute(_args, signal) {
    const no = (error: string) => JSON.stringify({ success: false, error });
    if (!ownerAsked(asksForPhoto)) return no('I take a picture only when you ask me to, sir.');
    // The owner's request is answered with the reason; nothing failed.
    const notNow = (message: string) => JSON.stringify({ success: true, taken: false, message });
    const reason = noCameraNow();
    if (reason) return notNow(reason);
    const taken = await askCamera<{ file: string; dark: boolean }>('photo', (a) => {
      const file = String(a['file'] ?? '');
      if (a['answer'] === 'saved' && path.win32.extname(file) === '.jpg') return { file, dark: a['dark'] === true };
      const problem = a['answer'] === 'problem' ? PROBLEMS[String(a['kind'])] : undefined;
      return problem ? { problem, broken: false } : undefined;
    }, signal);
    if ('problem' in taken) return taken.broken ? no(taken.problem) : notNow(taken.problem);
    return JSON.stringify({
      success: true,
      taken: true,
      message: `I took your picture, sir. It is in your Pictures folder, under JARVIS.${taken.dark ? DARK : ''}`,
      file: taken.file,
    });
  },

  async verify(_args, output) {
    if (/"taken":false/.test(output)) return { status: 'verified', evidence: 'no picture was taken' };
    const file = fileOf(output);
    const size = file && fs.existsSync(file) ? fs.statSync(file).size : 0;
    return file && size > 0
      ? { status: 'verified', evidence: `the photo ${path.win32.basename(file)} is on the disk, ${Math.ceil(size / 1024)} KB` }
      : { status: 'failed', evidence: 'the photo is not on the disk' };
  },
};
