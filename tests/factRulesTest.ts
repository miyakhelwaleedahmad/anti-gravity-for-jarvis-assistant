/**
 * tests/factRulesTest.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * The rules about remembered facts (memory/factRules.ts): what a new fact
 * replaces, which facts answer a question, and when none does. Forty questions
 * against one small memory; no model and no search index.
 */

import { changesFact, fits, LEAST_FIT, oneValue, rankFacts } from '../memory/factRules.js';

let passed = 0;
let failed = 0;
function ok(label: string, condition: boolean, detail = ''): void {
  if (condition) { console.log(`  PASS: ${label}`); passed++; }
  else { console.error(`  FAIL: ${label}${detail ? ` (${detail})` : ''}`); failed++; }
}

console.log('\n--- 1. A new value replaces the old one ---');
for (const [newer, older] of [
  ['User LIVES_IN Karachi', 'User LIVES_IN Lahore'], ['I live in Karachi', 'User LIVES_IN Lahore'], ['User moved to Islamabad', 'I live in Karachi'],
  ['User NAME_IS Bilal', 'User IS_NAMED Ahmad'], ['User STUDIES_AT NUST', 'User studies at Punjab University'], ['User HAS_BIRTHDAY 5 May', 'User BORN_ON 4 May'],
  ['My favourite colour is blue', 'User FAVOURITE_COLOUR_IS red'], ['User FAVORITE_COLOR green', 'User HAS_FAVOURITE_COLOUR blue'], ['User FAVOURITE_COLOUR green', 'my favorite color is blue'],
  ['User HOME_CITY Karachi', 'User LIVES_IN Lahore'], ['User BIRTHDAY 5 May', 'User BORN_ON 4 May'], ['User NAME Bilal', 'User IS_NAMED Ahmad'], ['User AGE 21', 'User IS_AGED 20'], ['User IS_NOT vegetarian', 'User IS vegetarian'],
] as const) ok(`"${newer}" replaces "${older}"`, !!changesFact(newer, older), JSON.stringify([oneValue(newer), oneValue(older)]));
console.log('\n--- 2. Both can be true ---');
for (const [newer, older] of [
  ['User LIKES tea', 'User LIKES coffee'], ['User LOVES blue', 'User LOVES red'], ['Ali LIVES_IN Karachi', 'User LIVES_IN Lahore'], ['User LIVES_IN Lahore, Pakistan', 'User LIVES_IN Lahore'],
  ['User BORN_IN Lahore', 'User BORN_ON 4 May'], ['User BORN_IN 2003', 'User BORN_IN Lahore'], ['User LIVED_IN Multan', 'User LIVES_IN Lahore'], ['User WANTS_TO_LIVE_IN Dubai', 'User LIVES_IN Lahore'],
  ['User LIVES_AT 5 Mall Road', 'User LIVES_IN Lahore'], ['User STUDIES_IN 5th semester', 'User STUDIES_AT NUST'], ['User SCHOOL City School', 'User UNIVERSITY NUST'], ['I was born in Lahore', 'I was born on 4 May'],
  ['User FAVORITE_FOOD biryani', 'User FAVORITE_COLOR blue'], ['User FAVORITE_BOOK Dune', 'User LIKES Dune'], ['Ali FAVORITE_COLOR red', 'User FAVORITE_COLOR blue'],
  ['User WORKS_ON JARVIS', 'User WORKS_ON the attendance system'], ['User wants to live in Dubai', 'User LIVES_IN Lahore'], ['User used to live in Multan', 'User LIVES_IN Lahore'],
  ['User will move to Karachi', 'User LIVES_IN Lahore'], ['My favourite food is biryani', 'My favourite colour is blue'], ['User LIVES_IN Lahore', 'User LIVES_IN Lahore'],
  ['User HAS_A dog', 'User HAS_A cat'], ['User KNOWS Ahmad', 'User KNOWS Bilal'],
] as const) ok(`"${newer}" beside "${older}"`, changesFact(newer, older) === undefined, String(changesFact(newer, older)));

console.log('\n--- 3. Forty questions ---');
const NOW = Date.now();
const f = (fact: string, importance = 6, owner = true, days = 20) => ({ fact, importance, owner, timestamp: NOW - days * 86_400_000, lastAccessed: NOW - days * 86_400_000 });
const memory = [
  f('User LIVES_IN Lahore'), f('User LOVES red'), f('User IS vegetarian'), f('User WORKS_ON JARVIS'), f('User STUDIES_AT NUST'), f('User HAS_BROTHER Bilal'), f('User DRIVES Honda Civic'),
  f('User IS_ALLERGIC_TO peanuts'), f('User BORN_ON 4 May 2001'), f('User NAME_IS Ahmad'), f('User PLAYS cricket'), f('User HATES loud music'), f('User SPEAKS Pashto'), f('User HAS_CAT Mano'),
  f('User WAKES_UP_AT 6 am'), f('User BANK_IS Meezan'), f('Research "laptops": the ThinkPad X is popular', 10, false, 0), f('A lesson: port 7790 was busy', 10, false, 0), f('User prefers short answers', 10, true, 0),
];
const best = (q: string) => rankFacts(q, memory.map((fact) => ({ fact, score: 0 })), (x) => x.owner, NOW)[0]?.fact.fact;
const KNOWN: [string, string][] = [
  ['where do I live', 'Lahore'], ['which city is my home', 'Lahore'], ['what is my address city', 'Lahore'], ['what colour do I love', 'red'], ['am I vegetarian', 'vegetarian'], ['do I eat a vegetarian diet', 'vegetarian'],
  ['what am I working on', 'JARVIS'], ['which university do I study at', 'NUST'], ['where am I studying', 'NUST'], ['who is my brother', 'Bilal'], ['what car do I drive', 'Honda'], ['what am I allergic to', 'peanuts'],
  ['do I have an allergy', 'peanuts'], ['when is my birthday', '4 May'], ['when was I born', '4 May'], ['what is my name', 'Ahmad'], ['what do they call me', 'Ahmad'], ['do I play cricket', 'cricket'], ['what do I hate', 'loud music'],
  ['what music do I dislike', 'loud music'], ['do I speak Pashto', 'Pashto'], ['what is my cat called', 'Mano'], ['when do I wake up', '6 am'], ['which bank do I use', 'Meezan'], ['what laptops did the research find', 'ThinkPad'],
];
const UNKNOWN = [
  'when is my exam', 'what is my wife\'s name again in Urdu script', 'who won the match yesterday', 'what is my shoe size', 'how tall am I', 'what is my passport number', 'which gym do I go to', 'what did the doctor say',
  'what is my father\'s job', 'where did I park', 'what is the wifi password', 'when does my visa expire', 'which medicine do I take', 'what is my blood group', 'who is my dentist',
];
let right = 0;
for (const [q, want] of KNOWN) { const got = best(q); const good = !!got?.includes(want); if (good) right++; ok(`${q}? → ${want}`, good, String(got)); }
for (const q of UNKNOWN) { const got = best(q); const good = got === undefined; if (good) right++; ok(`${q}? → I don't know`, good, String(got)); }
console.log(`  ${right} of ${KNOWN.length + UNKNOWN.length} right`);

console.log('\n--- 4. What comes first ---');
const often = { ...f('User LOVES tea', 10, true, 0) };
const asked = f('User LIVES_IN Lahore', 2, true, 300);
ok('the fact that was asked for, not the one used most', rankFacts('where do I live', [{ fact: often, score: 0.2 }, { fact: asked, score: 0.6 }], () => true, NOW)[0]?.fact === asked);
const mine = f('User LIKES tea', 5), found = f('people in Pakistan like tea', 9, false);
ok('the owner\'s word before a found one', rankFacts('do I like tea', [{ fact: found, score: 0.7 }, { fact: mine, score: 0.7 }], (x) => x.owner, NOW)[0]?.fact === mine);
ok('close in meaning is enough without the same words', rankFacts('what is my occupation', [{ fact: f('User WORKS_AS engineer'), score: 0.6 }], () => true, NOW).length === 1);
ok('only the nearest text is not an answer', rankFacts('when is my exam', memory.map((fact) => ({ fact, score: 0.3 })), () => true, NOW).length === 0);
ok('a question about nothing in particular fits all', fits('what do you know about me', 'User LOVES red') >= LEAST_FIT);

console.log(`\nResults: ${passed} passed, ${failed} failed`);
process.exit(failed > 0 ? 1 : 0);
