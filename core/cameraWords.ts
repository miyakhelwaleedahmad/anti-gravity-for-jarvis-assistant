/**
 * core/cameraWords.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * What the owner wants from a look through the camera (camera eyes, steps 5.1,
 * 5.2 and 5.4; docs/implementation/JARVIS_CAMERA_PLAN.md). The camera goes on
 * only for these words, so a question that is not clearly one stays out.
 */

import { normalizeVoiceInput } from './voiceInput.js';

export type LookQuestion =
  | { want: 'see' }
  | { want: 'held' }
  /** Who is there, and where: near or far, on which side. */
  | { want: 'people' }
  /** One thing. `kinds`: the camera model's names for it. */
  | { want: 'thing'; said: string; kinds: readonly string[] };

/** The one list of words for "through the camera". */
const EYES = '(?:the|my|your) (?:camera|webcam)';
const NOW = '(?= *$| (?:now|right now|here)\\b)';
const anyOf = (words: string[]) => new RegExp(words.map((w) => `(?:${w})`).join('|'));

/** "What do you see", "what am I holding". */
const LOOK_WORDS = anyOf([
  'what (?:do|can) you see(?= *$| (?:now|right now|here|in front of (?:you|the camera)|around|through|with the camera|in (?:my|the) room))',
  '^(?:can you |do you )?see (?:me|us)(?= *$| (?:now|right now|here))', // "can you" is taken off as politeness
  'look at (?:me|us|this|my hands?)(?= *$| (?:now|and|with|through))',
  `(?:look|see) (?:through|with|from) ${EYES}`,
  `use ${EYES}`,
  `in front of ${EYES}`,
  'what (?:am i|im|i am) holding',
  'what(?: ?s| is) (?:this )?in my hands?',
  '^(?:please )?(?:recogni[sz]e|identify) (?:this|it|what i am holding)(?: thing)?(?= *$| (?:now|please|for me))',
  '^what(?: ?s| is) this thing(?= *$| (?:here|now|i am holding))',
]);

const PLACE = '(?:here|there|in (?:the|my|this) room|in front of (?:you|the camera)|behind me|with me|around me)';
const FROM_JARVIS = '(?: (?:to|from) (?:you|the camera|the pc|the computer))?';
const PEOPLE_WORDS = anyOf([
  `how many (?:people|persons) (?:(?:do|can) you see(?: ${PLACE})?|(?:are|is) (?:there )?${PLACE})${NOW}`,
  `(?:is|are) (?:there )?(?:anyone|anybody|someone|somebody)(?: else)? ${PLACE}${NOW}`,
  `where am i(?: (?:sitting|standing|in the picture))?${NOW}`,
  `am i (?:too )?(?:near|close|far)(?: (?:or|and) (?:near|close|far))?(?: away)?${FROM_JARVIS}${NOW}`,
  `how (?:near|close|far)(?: away)? am i${FROM_JARVIS}${NOW}`,
]);

/** Things in a room that the camera model knows, as people call them. Not all 80: "where is the train" is no question for a camera. */
const THINGS: Readonly<Record<string, readonly string[]>> = {
  ...Object.fromEntries([
    'cat', 'dog', 'bird', 'backpack', 'umbrella', 'handbag', 'tie', 'suitcase', 'baseball bat', 'tennis racket', 'skateboard', 'bottle',
    'wine glass', 'cup', 'fork', 'knife', 'spoon', 'bowl', 'banana', 'apple', 'sandwich', 'orange', 'carrot', 'pizza', 'donut', 'cake', 'chair',
    'couch', 'potted plant', 'bed', 'tv', 'laptop', 'mouse', 'remote', 'keyboard', 'cell phone', 'book', 'clock', 'vase', 'scissors',
    'teddy bear', 'hair drier', 'toothbrush',
  ].map((name) => [name, [name]])),
  'water bottle': ['bottle'], mug: ['cup'], glass: ['wine glass', 'cup'], ball: ['sports ball'], bag: ['backpack', 'handbag', 'suitcase'],
  'school bag': ['backpack'], purse: ['handbag'], sofa: ['couch'], plant: ['potted plant'], television: ['tv'], 'computer mouse': ['mouse'],
  'remote control': ['remote'], 'tv remote': ['remote'], phone: ['cell phone'], mobile: ['cell phone'], 'mobile phone': ['cell phone'],
  smartphone: ['cell phone'], teddy: ['teddy bear'], 'hair dryer': ['hair drier'],
};
const THING = `(?:my|the) (${Object.keys(THINGS).sort((a, b) => b.length - a.length).join('|')})`;
const THING_WORDS = [
  `where(?: ?s| is| are| did i (?:put|leave)) ${THING}`,
  `where ${THING} (?:is|are)`,
  `(?:(?:can|do) you )?see ${THING}`,
].map((w) => new RegExp(`^(?:(?:hey |ok )?jarvis )?(?:please )?(?:tell me )?${w}(?: (?:now|right now|here|anywhere|please))?$`));

const NOT_LOOK = /\b(?:dont|don ?t|do not|never|not|stop|screen|display|monitor|desktop|page|website|tabs?|window|code|file|folder|document)\b/;

/** What the owner asks the camera for; undefined: this is no question for the camera. */
export function lookQuestion(input: string): LookQuestion | undefined {
  const clean = normalizeVoiceInput(input).toLowerCase().replace(/[?!.,'’]+/g, ' ').replace(/\s+/g, ' ').trim();
  if (NOT_LOOK.test(clean)) return undefined;
  for (const words of THING_WORDS) {
    const said = words.exec(clean)?.[1];
    if (said) return { want: 'thing', said, kinds: THINGS[said]! };
  }
  if (PEOPLE_WORDS.test(clean)) return { want: 'people' };
  if (!LOOK_WORDS.test(clean)) return undefined;
  return { want: /\bhold|\bhands?\b|\b(?:recogni[sz]e|identify)\b|\bthis thing\b|\blook at this\b/.test(clean) ? 'held' : 'see' };
}

const PICTURE = '(?:picture|photo|photograph|pic|selfie)';
const OF_ME = ' of (?:me|mine|myself|us)';
/** "Take my picture". "Click a picture" is said too; "click the picture" is a button on a page. */
const PHOTO_WORDS = new RegExp(`\\b(?:(?:take|capture|snap) (?:(?:a|an|one|my|our|the|another) )?${PICTURE}(?:${OF_ME})?|click (?:(?:a|my|our) )?${PICTURE}${OF_ME}|click a ${PICTURE})(?= *$| (?:now|right now|please|again|and|then|with (?:the|my|your) (?:camera|webcam))\\b)`);

/** "How do I take a picture", "remind me to take a photo": no photo now. */
const NOT_NOW = /\b(?:how|why|when|who|should|did|would|if|after|before|later|tomorrow|remind|remember|learn|can i|could i|may i)\b/;

/** Whether the owner asks for a photo that is kept. */
export function asksForPhoto(input: string): boolean {
  const clean = normalizeVoiceInput(input).toLowerCase().replace(/[?!.,'’]+/g, ' ').replace(/\s+/g, ' ').trim();
  return PHOTO_WORDS.test(clean) && !NOT_LOOK.test(clean) && !NOT_NOW.test(clean);
}

/** Whether the owner asks JARVIS to look through the camera. */
export function asksToLook(input: string): boolean {
  return lookQuestion(input) !== undefined;
}
