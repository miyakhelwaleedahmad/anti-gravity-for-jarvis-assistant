/**
 * core/tools/faceTool.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * The owner's face (camera eyes, step 5.5): "learn my face", "do you recognise
 * me", "forget my face". jarvis-camera.exe (interface/camera/src/owner.rs,
 * Rust) does it all on this PC. It keeps numbers and no picture, in the owner's
 * own Windows folder and locked with their Windows account; neither those
 * numbers nor a picture reach JARVIS, and nothing goes online.
 *
 * A photo of the owner looks like the owner. So the answer is only said: it
 * never approves, unlocks or allows anything, and nobody else is ever named.
 */

import { approvalGate } from '../../security/approvalGate.js';
import { buildApprovalRequest } from '../../security/approvalRequest.js';
import { faceQuestion, ownerFace, type FaceQuestion } from '../faceWords.js';
import type { AgentTool } from '../toolRegistryV2.js';
import { getRequestSource, getRequestText } from '../traceContext.js';
import { askCamera, noCameraNow, ownerAsked, TOO_DARK } from './cameraTool.js';

/**
 * Said as the camera goes on. Without it nothing was heard after the yes: the
 * owner said "approve Jarvis" again, and that stopped the learning (owner's PC,
 * 2026-12-28). Tests put a stand-in here.
 */
export const faceCue = {
  /** The voice needs about this long to begin. */
  waitMs: 3_000,
  async say(text: string): Promise<void> {
    console.log(`[Face] ${text}`);
    try {
      (await import('../../bridge/nodeBridge.js')).nodeBridge.speakToClients(text, { allowRepeat: true });
    } catch { /* no bridge: the line above is there to read */ }
  },
};
const LOOK_NOW = 'Look at the camera now, sir, and turn your head slowly to both sides until I speak again.';

/** How long the owner has to say yes; no answer is a no. */
const ANSWER_SECONDS = 25;

const PROBLEMS: Record<string, string> = {
  not_learned: 'I do not know your face yet, sir. Say "learn my face" when you sit in front of the camera.',
  unreadable: 'I cannot open what I learned of your face, sir. The file is damaged, or it belongs to another Windows account. Say "learn my face" again.',
  no_face: 'I did not see your face clearly enough, sir, so I learned nothing. Look at the camera with light on your face, and ask me again.',
  two_faces: 'I saw more than one face, sir, so I learned nothing. Ask me again when you are alone in front of the camera.',
  too_far: 'You are too far from the camera, sir, so I learned nothing. Come closer and ask me again.',
  dark: 'It is too dark, sir, so I learned nothing. Is something in front of the camera?',
  not_one_person: 'The faces I saw were not alike enough, sir, so I learned nothing. Turn your head only a little, and ask me again.',
  not_saved: 'I could not save your face, sir, so I do not know it. Is the disk full?',
  not_deleted: 'I could not delete your face, sir. It is still there. Ask me again after a restart of the PC.',
  no_folder: 'Windows names no folder for it, sir, so I learned nothing.',
};

interface Who { dark: boolean; faces: number; owner: 'yes' | 'unsure' | 'no'; like: number }
interface Done { message: string; more?: Record<string, unknown> }

function sayWho(w: Who): string {
  if (w.dark) return TOO_DARK;
  if (!w.faces) return 'I see no face, sir. Look at the camera and ask me again.';
  if (w.owner === 'yes') return `It is you, sir${w.faces === 1 ? '' : `, and ${w.faces === 2 ? 'somebody' : 'other people'} I do not know`}.`;
  if (w.owner === 'unsure') return 'It may be you, sir, but I am not sure. Look straight at the camera, with light on your face.';
  return w.faces === 1 ? 'I see somebody I do not know, sir.' : 'I see more than one person, sir, and I know none of them.';
}

/** The program's answer as a sentence; undefined when it is not right. */
function readAnswer(a: Record<string, unknown>): Done | { problem: string; broken: false } | undefined {
  switch (a['answer']) {
    case 'learned':
      return { message: `I know your face${a['again'] === true ? ' anew' : ' now'}, sir. I kept only numbers, on this PC, and no picture. It never unlocks anything, because a photo of you could fool me.` };
    case 'forgotten':
      return { message: a['had'] === true ? 'I forgot your face, sir. What I had kept is deleted.' : 'I had not learned your face, sir. There is nothing to forget.' };
    case 'who': {
      const w = { dark: a['dark'] === true, faces: a['faces'], owner: a['owner'], like: a['like'] };
      const right = Number.isInteger(w.faces) && (w.faces as number) >= 0 && typeof w.like === 'number' && w.like >= 0 && w.like <= 1.001 && /^(?:yes|unsure|no)$/.test(String(w.owner));
      return right ? { message: sayWho(w as Who), more: { faces: w.faces, owner: w.owner, like: Math.round((w.like as number) * 100) / 100 } } : undefined;
    }
    case 'problem': {
      const problem = PROBLEMS[String(a['kind'])];
      return problem ? { problem, broken: false } : undefined;
    }
    default: return undefined;
  }
}

/** The owner's yes to learning the face. JARVIS_LEVEL2_POLICY=trust does not answer it. */
function ownerAllows(): Promise<boolean> {
  return approvalGate.requestApproval(buildApprovalRequest({
    tool: 'owner_face',
    action: 'save',
    title: 'Learn your face',
    target: ownerFace.known() ? 'this PC only, in place of the face I know now' : 'this PC only',
    request: getRequestText() ?? '',
    // Cut off after 160 characters by the question itself.
    effect: 'The camera is on for about ten seconds: look at it and turn your head slowly a little to both sides. I keep numbers and no picture.',
    risk: 2,
    reversible: 'yes',
    source: getRequestSource() ?? 'cli',
  }), '', undefined, undefined, ANSWER_SECONDS);
}

export const faceTool: AgentTool = {
  name: 'owner_face',
  description:
    'The owner\'s own face, on this PC only: learns it ("learn my face"), says whether it is the owner in front of the camera ("do you recognise me", "who am I"), ' +
    'or forgets it ("forget my face"). It takes no arguments: the owner\'s words say which. It names nobody else and never approves anything.',
  riskLevel: 'low',
  // Its question to the owner does not count against its time.
  asksOwner: true,
  timeNeededMs: () => 50_000,
  // Asked once: a second try is the owner's to ask for.
  retryPolicy: { maxRetries: 0 },
  inputSchema: {},
  fallbacks: [],
  meta: {
    category: 'OBSERVATION', risk: 1, reversible: 'yes', external: 'none',
    effect: 'Turns the camera on for a few seconds to know your face. It is learned only after your yes, and kept on this PC as numbers.',
    output: { format: 'json', description: 'success, message, did (learn, who or forget); for who also faces, owner (yes, unsure, no) and like (0 to 1), or error' },
    requires: ['windows'],
  },

  async execute(_args, signal) {
    const no = (error: string) => JSON.stringify({ success: false, error });
    if (!ownerAsked((request) => faceQuestion(request) !== undefined)) return no('I look at your face only when you ask me to, sir.');
    const want = faceQuestion(getRequestText()!) as FaceQuestion;
    const say = (message: string, more: Record<string, unknown> = {}) => JSON.stringify({ success: true, message, ...more });
    const reason = noCameraNow(want !== 'forget');
    if (reason) return say(reason);
    if (want === 'learn') {
      if (!(await ownerAllows())) return say('Then I do not learn your face, sir.');
      await faceCue.say(LOOK_NOW);
      await new Promise((r) => { setTimeout(r, faceCue.waitMs); });
    }
    const got = await askCamera<Done>(want, readAnswer, signal);
    if ('problem' in got) return got.broken ? no(got.problem) : say(got.problem);
    return say(got.message, { did: want, ...got.more });
  },

  async verify(_args, output) {
    const did = /"did":"(learn|who|forget)"/.exec(output)?.[1];
    if (did === 'learn' || did === 'forget') {
      const kept = ownerFace.known();
      return { status: kept === (did === 'learn') ? 'verified' : 'failed', evidence: kept ? 'a learned face is on this PC' : 'no learned face is on this PC' };
    }
    return { status: 'verified', evidence: did ? 'the camera program has ended, so the camera is off' : 'nothing was learned or forgotten' };
  },
};
