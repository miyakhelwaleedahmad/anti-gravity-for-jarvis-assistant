/**
 * core/replyText.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * What JARVIS says about a result: the spoken replies built from tool output
 * (desktop and YouTube actions, trending videos, system and server status,
 * terminal commands, repairs) and the capability summaries. Moved out of
 * core/orchestrator.ts unchanged (ARCH-01, step 3); tests/replyGoldenTest.ts
 * records the replies for fixed inputs and fails on any difference.
 *
 * Text only: nothing here runs a tool or speaks.
 */

import { sayTools, selfPicture, toolsKnown } from './selfPicture.js';
import { toolRegistryV2, type ToolCategory, type ToolResult } from './toolRegistryV2.js';
import { APPROVAL_DENIED_REPLY, isPermissionDenial } from '../control/permissionDenial.js';
import { describeSnapshot } from '../perception/systemProbe.js';
import { describeServers } from '../perception/devProbe.js';
import { parseItems } from './agents/behaviors/news.js';

const CATEGORY_PHRASES: Record<ToolCategory, string> = {
  OBSERVATION: 'check the state of your PC',
  BROWSER: 'work with browser tabs',
  COMPUTER: 'control your apps and windows',
  FILESYSTEM: 'read and write files',
  TERMINAL: 'run approved terminal commands',
  DEVELOPMENT: 'read code for you',
  NETWORK: 'look things up online',
  COMMUNICATION: 'send messages',
  SCHEDULING: 'manage your schedule',
  MEMORY: 'remember facts and search documents',
  SYSTEM: 'manage processes and services',
};

/** What JARVIS says after a YouTube or site search on screen: what it saw, not only what it did. */
export function desktopReply(type: string, d: Record<string, string>, result: ToolResult | undefined): string {
  const r = (result?.output ? parseJson(result.output) : null) as {
    success?: boolean; did?: string; error?: string; check?: { status: string; evidence: string };
    results?: { title: string; channel?: string }[]; chosen?: { title: string; channel?: string };
  } | null;
  if (!r) return result?.error === 'APPROVAL_DENIED' ? APPROVAL_DENIED_REPLY : 'I could not do that, sir.';
  if (!r.success) return `I could not do that, sir. ${(r.error ?? '').slice(0, 160)}`;
  // Phase F: shown in the everyday Chrome and read separately by Obscura (core/everydaySearch.ts).
  const shown = r as { shown?: { browser?: string }; spoken?: unknown };
  if (shown.shown?.browser === 'everyday' && typeof shown.spoken === 'string') return shown.spoken;
  const status = r.check?.status;
  const evidence = (r.check?.evidence ?? '').replace(/\.$/, '');
  if (status === 'unverifiable') return `I opened it in your browser, sir, but I could not check it: ${evidence.slice(0, 160)}.`;
  if (type === 'youtube_search') {
    if (r.chosen) {
      const who = r.chosen.channel ? ` by ${r.chosen.channel}` : '';
      return status === 'verified' ? `Playing "${r.chosen.title.slice(0, 90)}"${who}, sir.` : `I opened "${r.chosen.title.slice(0, 90)}"${who}, sir, but ${evidence}.`;
    }
    if (status === 'verified' && r.results?.length) return `Here are the YouTube results for "${(d['query'] ?? '').slice(0, 60)}", sir. The first is "${r.results[0]!.title.slice(0, 90)}".`;
    return `I opened YouTube for "${(d['query'] ?? '').slice(0, 60)}", sir, but ${evidence || 'I could not read the results'}.`;
  }
  if (type === 'youtube_play') return status === 'verified' ? (d['action'] === 'pause' ? 'Paused, sir.' : 'Playing, sir.') : `I tried, sir, but ${evidence}.`;
  return status === 'verified' ? `Here are the ${d['site']} results for "${(d['query'] ?? '').slice(0, 60)}", sir.` : `I opened ${d['site']}, sir, but ${evidence || 'could not check the page'}.`;
}

/** The trending answer: the source, then the first three, from the tool's own text. */
export function trendingReply(result: ToolResult | undefined): string {
  const out = result?.output ?? '';
  if (!result?.success || /^\s*Error/.test(out)) return `I can't get trending videos right now, sir. ${out.replace(/^\s*Error:\s*/, '').slice(0, 200)}`;
  const items = parseItems(out);
  if (!items.length) return out.split('\n')[0]!.slice(0, 200);
  const official = /mostPopular/.test(out.split('\n')[0] ?? '');
  const region = /region (\w{2})/.exec(out)?.[1] ?? '';
  const top = items.slice(0, 3).map((i) => `${i.n}. ${i.title.slice(0, 70)}${i.meta.split(' · ')[0] ? ` by ${i.meta.split(' · ')[0]}` : ''}`).join('; ');
  return official
    ? `On YouTube's most-popular chart${region ? ` for ${region}` : ''} right now, sir: ${top}. The full list is in the console.`
    : `I don't have YouTube's own chart without a YouTube API key, sir. Video search shows these recent popular videos: ${top}. That is search order, not a ranking; the list is in the console.`;
}

/** Why a repair step did not run, or failed, in words. */
export function repairFailure(result: ToolResult | undefined): string {
  if (result?.error === 'APPROVAL_DENIED') return 'it was not approved';
  if (result?.error === 'RATE_LIMITED') return 'too many actions ran in the last minute';
  if (isPermissionDenial(result?.error ?? '') || isPermissionDenial(result?.output ?? '')) {
    return 'it needs full control mode; say "enable full control mode" and ask again';
  }
  if (result?.error === 'RISK_REFUSED') {
    return `the safety policy refused it (${(result.output ?? '').replace(/^Refused by safety policy:\s*/, '').slice(0, 120)})`;
  }
  return `that failed: ${(result?.verification?.evidence ?? result?.output ?? 'no result').slice(0, 120)}`;
}

export function parseJson(text: string): any {
  try { return JSON.parse(text); } catch { return null; }
}

/** The spoken summary of a system_overview result. */
export function systemStatusReply(output: string): string {
  try {
    return describeSnapshot(JSON.parse(output));
  } catch {
    return 'I could not read the system state, sir.';
  }
}

/** The spoken summary of a dev_status result. */
export function devStatusReply(output: string): string {
  try {
    return describeServers(JSON.parse(output).ports ?? []);
  } catch {
    return 'I could not check the local servers, sir.';
  }
}

function joinWords(items: string[]): string {
  if (items.length <= 1) return items.join('');
  return `${items.slice(0, -1).join(', ')}, and ${items[items.length - 1]}`;
}

/** "what can you do" / "who are you", from the registry's metadata. */
export function capabilitiesReply(withIdentity = false): string {
  const groups = toolRegistryV2.describeCapabilities();
  const count = groups.reduce((n, g) => n + g.tools.length, 0);
  const lead = withIdentity ? 'I am JARVIS, your assistant, sir. ' : '';
  if (count === 0) return `${lead}My tools are still loading, sir.`;
  const things = joinWords(groups.map((g) => CATEGORY_PHRASES[g.category]));
  return `${lead}I have ${count} tools: I can ${things}.${failingTools()} Say "list your tools" for each tool and its risk.`;
}

/** The tools that fail now: having a tool is not proof that it works. */
function failingTools(): string {
  const picture = selfPicture();
  if (picture) {
    const { failing, neverTried } = toolsKnown(picture);
    const fails = failing.length ? ` But ${sayTools(failing)} ${failing.length === 1 ? 'fails' : 'fail'} at the moment.` : '';
    return `${fails}${neverTried ? ` I have not tried ${neverTried} of them yet.` : ''}`;
  }
  // Without the self-aware layer: three failures or more in a row in this run.
  const failing = toolRegistryV2.getMetrics().filter((m) => m.consecutiveFailures >= 3);
  if (failing.length === 0) return '';
  const names = failing.slice(0, 3).map((m) => m.tool.replace(/_/g, ' '));
  if (failing.length === 1) return ` But ${names[0]} failed the last ${failing[0]!.consecutiveFailures} times I used it.`;
  const more = failing.length > 3 ? [`${failing.length - 3} more`] : [];
  const all = [...names, ...more];
  return ` But ${all.slice(0, -1).join(', ')} and ${all[all.length - 1]} failed the last times I used them.`;
}

export function capabilityListReply(): string {
  const groups = toolRegistryV2.describeCapabilities();
  const count = groups.reduce((n, g) => n + g.tools.length, 0);
  const needApproval = groups.flatMap((g) => g.tools).filter((t) => t.approval === 'required').length;
  return `I have ${count} tools in ${groups.length} groups, sir; ${needApproval} of them include high-risk actions. ` +
    'The full list with the risk of each is in the console.';
}

/**
 * What to say after get_weather (skills/weather/skill.ts): one sentence from
 * its multi-line report. The report used to be spoken as "Task completed,
 * sir." (PC run 2026-11-29), so the weather was never said. null when the
 * text is not a weather report (an error is spoken as it is).
 */
export function describeWeatherResult(result: string): string | null {
  const place = /Weather for ([^,:\n]+)/.exec(result)?.[1]?.trim();
  const condition = /Condition:\s*([^\n]+)/.exec(result)?.[1]?.trim();
  const temp = /Temperature:\s*(-?[\d.]+)\s*(°[CF])(?:\s*\(feels like (-?[\d.]+)\s*°[CF]\))?/.exec(result);
  if (!place || !temp) return null;
  const [, now, unit, feels] = temp;
  const what = condition && condition !== 'Unknown' ? ` and ${condition.toLowerCase()}` : '';
  const feel = feels !== undefined && feels !== now ? `, feels like ${feels}${unit}` : '';
  return `In ${place} it is ${now}${unit}${what}${feel}, sir.`;
}

/** Verbs a relation may be stored with as they are said to the owner ("User LIKE Tea"). */
const PLAIN_VERBS = new Set(['like', 'love', 'hate', 'dislike', 'prefer', 'enjoy', 'want', 'need', 'have', 'own', 'use', 'work', 'worked',
  'live', 'lived', 'study', 'studied', 'speak', 'play', 'know', 'can', 'cannot', 'will']);
const IRREGULAR: Record<string, string> = { is: 'are', was: 'were', has: 'have', does: 'do', goes: 'go', isnt: 'are not', doesnt: 'do not', dont: 'do not' };
const PREPOSITION = /^(?:of|to|with|in|at|by|from|for|on)$/;
/** One fact or note is said up to this many characters. */
const SPOKEN_FACT_CHARS = 220;
const SPOKEN_FACTS = 4;

/** "likes" → "like", as said to the owner; null when the word is not a verb this knows. */
function verbForYou(verb: string): string | null {
  if (IRREGULAR[verb]) return IRREGULAR[verb]!;
  if (PLAIN_VERBS.has(verb)) return verb;
  return /[^s]s$/.test(verb) ? verb.replace(/ies$/, 'y').replace(/(ch|sh|ss|x)es$/, '$1').replace(/([^s])s$/, '$1') : null;
}

/** "User LIVES_IN Lahore" → "you live in Lahore"; null when the text is not a stored relation (relationFact()). */
export function sayRelation(fact: string): string | null {
  const [, who, relation, what] = /^(\S.*?) ([A-Z]+(?:_[A-Z]+)*) (\S.*)$/.exec(fact) ?? [];
  if (!who || !relation || !what) return null;
  const words = relation.toLowerCase().split('_');
  const isA = relation === 'IS_A' || relation === 'IS_AN';
  const rest = isA ? `${/^(?:an?|the) /i.test(what) ? '' : /^[aeiou]/i.test(what) ? 'an ' : 'a '}${what}` : [...words.slice(1), what].join(' ');
  if (!/^(?:the )?(?:user|owner)$/i.test(who)) {
    // Capitals alone are not a relation here: "The PDF failed".
    return words.length > 1 || /s$/.test(words[0]!) ? `${who} ${words[0]} ${rest}` : null;
  }
  // "NEVER_EATS", "NO_LONGER_LIKES", "NOT_LIKES", "NOT".
  const not = /^(never|no longer|not)\b ?(.*)$/.exec(words.join(' '));
  if (not) {
    const [verb = '', ...after] = (not[2] ?? '').split(' ');
    const said = verbForYou(verb);
    return ['you', not[1] === 'not' ? (said && said !== 'are' ? 'do not' : 'are not') : not[1], said === 'are' && not[1] === 'not' ? '' : said ?? verb, ...after, what].filter(Boolean).join(' ');
  }
  const said = verbForYou(words[0]!);
  if (said) return `you ${said} ${rest}`;
  // No verb: "ALLERGIC_TO nuts", "FAVORITE_COLOR blue".
  return PREPOSITION.test(words[words.length - 1]!) ? `you are ${words.join(' ')} ${what}` : `your ${words.join(' ')} is ${what}`;
}

/** Cut at a word, with "…", when it is too long to say. */
function sayable(text: string): string {
  const line = text.replace(/\s+/g, ' ').trim().replace(/[.\s]+$/, '');
  return line.length <= SPOKEN_FACT_CHARS ? line : `${line.slice(0, SPOKEN_FACT_CHARS + 1).replace(/\s+\S*$/, '')}…`;
}

/** The numbered lines of one search_memory result (core/tools/memoryTool.ts); null for any other text. */
function parseMemoryResult(result: string): { origin: string; fact: string }[] | null {
  const found: { origin: string; fact: string }[] = [];
  for (const line of result.split(/\r?\n/)) {
    const [, n, origin, fact] = /^(\d+)\. \[importance: [^,\]]*, id: [^,\]]*, ([^\]]*)\] (.*)$/.exec(line) ?? [];
    // Only the next number starts a fact: a line break inside a note does not.
    if (origin !== undefined && Number(n) === found.length + 1) found.push({ origin, fact: fact ?? '' });
    else if (found.length) found[found.length - 1]!.fact += ` ${line}`;
    else return null;
  }
  return found;
}

/**
 * What to say after search_memory: the facts in words ("you are a
 * Vegetarian"), without their importance and id; how many more there are, when
 * the console has them. A result over 150 characters used to be only printed,
 * and a shorter one was read out with its id (PC run 2026-12-24). Research and
 * other notes are counted, and said only when nothing else was found, as not
 * checked. The search returns the closest facts, whether or not they answer
 * the question, so the reply says where they are from: "In my memory".
 * What was true before is said as such, with the day it ended.
 * null when the text is not a search_memory result (an error is spoken as it is).
 */
export function describeMemoryResult(...results: string[]): string | null {
  const found: { origin: string; fact: string }[] = [];
  for (const result of results) {
    if (/^No relevant facts found/.test(result)) continue;
    const list = parseMemoryResult(result);
    if (!list) return null;
    found.push(...list);
  }
  if (!found.length) return results.length ? 'I found nothing about that in my memory, sir.' : null;

  const facts: string[] = [];
  const notes: string[] = [];
  for (const { origin, fact } of found) {
    // A fact changed by a similar later one: "A (Update: B)" (memoryManager).
    const parts = fact.split(/ \(Update: /).map((p, i) => (i ? p.replace(/\)$/, '') : p).trim());
    const said = parts.map(sayRelation);
    const until = /^before: .* until (\d{4}-\d\d-\d\d)$/.exec(origin)?.[1];
    if (until) facts.push(`until ${until}: ${parts.map((p, i) => said[i] ?? p).join(', later: ')}`);
    else if (!origin.startsWith('from research') && (origin === 'from you' || said[0])) facts.push(parts.map((p, i) => said[i] ?? p).join(', later: '));
    else notes.push(fact);
  }

  // Distinct: two searches of one request may find the same fact.
  const about = [...new Set(facts)];
  const other = [...new Set(notes)];
  const now = about.length ? about.slice(0, SPOKEN_FACTS).map(sayable) : [sayable(other[0]!.replace(/^Research \([\d-]+\) ".*?": /, ''))];
  const counted = (n: number, what: string): string => (n > 0 ? `${n} more ${what}${n === 1 ? '' : 's'}` : '');
  const left = about.length ? [about.length - now.length, other.length] : [0, other.length - 1];
  const more = [counted(left[0]!, 'fact'), counted(left[1]!, 'note')].filter(Boolean).join(' and ');
  const where = more ? ` ${more} ${left[0]! + left[1]! === 1 ? 'is' : 'are'} in the console.`
    : now.some((s) => s.endsWith('…')) ? ' The rest is in the console.' : '';
  const lead = about.length ? 'In my memory, sir: ' : 'The closest I have is a note from research or my own work, sir, not checked: ';
  const text = now.join('; ');
  return `${lead}${text}${/[…!?]$/.test(text) ? '' : '.'}${where}`;
}

/**
 * What to say after run_command. Its output starts "Exit code: N"; a failed
 * command with long output used to be reported as "Task completed, sir."
 */
export function describeCommandResult(result: string): string {
  const match = /^Exit code: (-?\d+|null)(?:\s*Output:)?([\s\S]*)$/.exec(result.trim());
  if (!match) return result.length < 150 ? result : 'Done, sir. The output is in the console.';
  const [, code, rest = ''] = match;
  const output = rest.trim();
  const firstLine = output.split('\n').map((l) => l.trim()).find((l) => l && l !== '(no output)') ?? '';
  if (code === '0') {
    if (!firstLine) return 'Done, sir.';
    return output.length < 150 ? `Done, sir. ${firstLine}` : 'Done, sir. The output is in the console.';
  }
  const why = firstLine && firstLine.length <= 120 ? ` ${firstLine}` : ' The output is in the console.';
  return code === 'null'
    ? `The command did not finish normally, sir.${why}`
    : `The command failed with exit code ${code}, sir.${why}`;
}
