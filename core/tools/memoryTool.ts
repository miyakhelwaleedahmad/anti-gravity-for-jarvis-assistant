/**
 * core/tools/memoryTool.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * Memory operation AgentTools — graph relations and semantic fact search.
 * Exposes memory capabilities directly to the LLM as callable tools.
 */

import type { AgentTool } from '../toolRegistryV2.js';
import { graphMemory } from '../../memory/graphMemory.js';
import { factOrigin, memoryManager } from '../../memory/memoryManager.js';
import { secondBrain } from '../../memory/secondBrain.js';
import { hasSecret } from '../../security/redactor.js';
import { fits, subjects } from '../../memory/factRules.js';
import { relationFact } from '../verifiers.js';
import { approvalGate } from '../../security/approvalGate.js';
import { buildApprovalRequest, voiceApprovalMaxRisk } from '../../security/approvalRequest.js';
import { ownerSaidFact } from '../../security/ownerTrust.js';
import { level2Policy } from '../../security/riskEngine.js';
import { getAgentIds, getAgentPath, getGoalContext, getRepairReason, getRequestSource, getRequestText, getTraceId } from '../traceContext.js';
import { stripMarkdown } from '../spokenText.js';
import { whileOwnerAnswers } from '../toolExecutionSandbox.js';

/**
 * What the owner is shown must be what is stored (review M-1): the console
 * shows a question's target up to 160 characters on one line, and voice says
 * about 60. Longer facts, or facts whose text the screen would fold or hide,
 * are not asked about at all.
 */
const MAX_SHOWN_FACT = 150;
const MAX_SPOKEN_FACT = 56;
/** Seconds the owner has to answer: inside the registry's 25 s limit for a low-risk call (review M-2). */
const ANSWER_SECONDS = 20;

/**
 * Characters the question would not show: line breaks, control and format
 * characters, default-ignorable ones (variation selectors, Hangul fillers),
 * and the blank Braille pattern (final review L-2). The ones ordinary text
 * needs are allowed where they belong (withoutNeededJoiners).
 */
const HIDDEN = /[\p{Cc}\p{Cf}\p{Zl}\p{Zp}\p{Default_Ignorable_Code_Point}\u2800]/u;

/** Scripts whose spelling uses ZWNJ/ZWJ between letters: Arabic-script and Indic languages (final review LL-3). */
const JOINER_SCRIPTS = ['Arabic', 'Syriac', 'Devanagari', 'Bengali', 'Gurmukhi', 'Gujarati', 'Oriya', 'Tamil', 'Telugu', 'Kannada', 'Malayalam', 'Sinhala']
  .map((s) => new RegExp(`^\\p{Script=${s}}$`, 'u'));
/** Of them, the ones where a ZWJ after a virama may also end a word (old Malayalam chillu forms, Sinhala). */
const INDIC = new Set(JOINER_SCRIPTS.slice(2));
const scriptOf = (ch: string | undefined) => (ch === undefined ? undefined : JOINER_SCRIPTS.find((re) => re.test(ch)));
const LETTER = /^\p{L}$/u, MARK = /^\p{M}$/u, MONGOLIAN_LETTER = /^\p{Script=Mongolian}$/u;
/** The subdivision flags Unicode recommends: England, Scotland, Wales (a black flag, tag letters, a cancel tag). */
const SUBDIVISION_FLAGS = ['gbeng', 'gbsct', 'gbwls']
  .map((id) => `\u{1F3F4}${[...id].map((c) => String.fromCodePoint(0xE0000 + c.charCodeAt(0))).join('')}\u{E007F}`);

/**
 * The text without the invisible characters ordinary text needs, where it needs them (owner decision LL-3,
 * 2026-11-28): U+FE0E/U+FE0F once after an emoji or a keycap base, ZWJ between emoji, ZWNJ/ZWJ between two letters
 * of a script that uses them (or ZWJ after an Indic virama), a Mongolian free variation selector after a Mongolian
 * letter, and the three subdivision flags. Anywhere else they stay, and HIDDEN refuses them: between Latin letters,
 * next to a space, twice in a row, or tag letters that are not one of those flags.
 */
function withoutNeededJoiners(text: string): string {
  let t = text;
  for (const flag of SUBDIVISION_FLAGS) t = t.split(flag).join('\u{1F3F4}');
  t = t.replace(/(\p{Extended_Pictographic})[\uFE0E\uFE0F]/gu, '$1').replace(/([0-9#*])\uFE0F(?=\u20E3)/g, '$1');
  t = t.replace(/(?<=[\p{Extended_Pictographic}\p{Emoji_Modifier}])\u200D(?=\p{Extended_Pictographic})/gu, '');
  const cs = [...t];
  return cs.filter((c, i) => {
    if (c === '\u200C' || c === '\u200D') {
      let j = i - 1;
      while (j >= 0 && MARK.test(cs[j]!)) j--;
      const script = scriptOf(cs[j]);
      if (!script || !LETTER.test(cs[j]!)) return true;
      const next = cs[i + 1];
      if (next !== undefined && (LETTER.test(next) || MARK.test(next)) && scriptOf(next) === script) return false;
      return !(c === '\u200D' && INDIC.has(script) && j < i - 1 && scriptOf(cs[i - 1]) === script);
    }
    if (/[\u180B-\u180D\u180F]/.test(c)) return !(i > 0 && LETTER.test(cs[i - 1]!) && MONGOLIAN_LETTER.test(cs[i - 1]!));
    return true;
  }).join('');
}

/** Why a fact cannot be shown to the owner exactly as it would be stored; undefined when it can. Short: the reply quotes it. */
export function unshownFact(parts: string[], fact: string): string | undefined {
  if (parts.some((p) => HIDDEN.test(withoutNeededJoiners(p)))) return 'the fact has a line break, a control or an invisible character';
  if (/\s{2,}/.test(fact)) return 'the fact has a run of spaces';
  if (fact.length > MAX_SHOWN_FACT) return `the fact is ${fact.length} characters; keep it under ${MAX_SHOWN_FACT}`;
  return undefined;
}

/**
 * The owner's answer for a fact, kept for the task (an agent's root task) or
 * the owner's request it was asked in (final review L-5, L-6): a "no" is not
 * asked again, a "yes" is not asked again and the fact is stored once, and a
 * store that failed after a "yes" is tried again without asking. Kept an hour
 * at most, and for the latest 500 facts.
 */
const answers = new Map<string, { yes: boolean; stored: boolean; at: number }>();
const ANSWER_KEPT_MS = 60 * 60_000;
function answerKey(fact: string): string {
  return `${getAgentIds()?.rootTaskId ?? getTraceId() ?? getRequestText()}\u0000${fact}`;
}
function keptAnswer(key: string): { yes: boolean; stored: boolean; at: number } | undefined {
  const now = Date.now();
  for (const [k, v] of answers) if (now - v.at > ANSWER_KEPT_MS) answers.delete(k);
  return answers.get(key);
}
function keepAnswer(key: string, value: { yes: boolean; stored: boolean }): void {
  answers.delete(key);
  answers.set(key, { ...value, at: Date.now() });
  while (answers.size > 500) answers.delete(answers.keys().next().value!);
}

/**
 * A fact being handled right now under the same key (final-lows review LL-1):
 * a second call for the same fact in the same task or request waits for the
 * first one instead of asking again, then reads the kept answer. `answered`
 * settles when the first call's question is over, `done` when the call has
 * finished, its store included. Both always settle.
 */
const inFlight = new Map<string, { answered: Promise<void>; done: Promise<void> }>();

/** Settles when `p` does, or as soon as `signal` is aborted. */
function settledOrStopped(p: Promise<void>, signal?: AbortSignal): Promise<void> {
  if (!signal) return p;
  if (signal.aborted) return Promise.resolve();
  return new Promise<void>((resolve) => {
    const stop = (): void => resolve();
    signal.addEventListener('abort', stop, { once: true });
    void p.then(() => { signal.removeEventListener('abort', stop); resolve(); });
  });
}

/** A request stopped while the owner was asked stores nothing, whatever the answer (review M-2, final review L-4). */
const STOPPED = 'Error: save_relation stopped by memory policy - this request was stopped before your answer counted, so nothing was stored. Ask me again.';
/**
 * A credential is refused by memory policy (final review LL-4): with "policy" the task graph does not retry it
 * (it was retried three times as 'transient') and the reply says it was refused, not that a tool failed.
 */
const CREDENTIAL_REFUSED = "Error: save_relation refused by memory policy - I don't store passwords, keys or tokens, sir.";

/** The owner did not approve: reported as the registry reports its own denials (APPROVAL_DENIED; final review L-4). */
const NOT_CONFIRMED = JSON.stringify({
  success: false,
  error: 'APPROVAL_DENIED',
  message: 'save_relation cancelled by user - the fact was not confirmed, so nothing was stored.',
});

/**
 * Unverified information never enters trusted long-term memory (owner,
 * 2026-11-17, L-5; LR2_L5_PLAN.md §10): save_relation stores what the owner
 * confirms. Inside a goal nothing is stored and nobody is asked: a goal's
 * facts come from other agents' results, which are not verified, and the goal
 * runs while the owner may be away. Undefined: the call may go on to ask.
 */
export function relationRefusedInGoal(): string | undefined {
  const goal = getGoalContext();
  return goal
    ? `inside the goal "${goal.title.slice(0, 80)}" facts come from other agents' results, which are not verified, so nothing was stored `
      + '(the result stays in the goal\'s record). Say the fact yourself to keep it'
    : undefined;
}

/**
 * During a request (the owner's, or an agent's root task), the owner confirms
 * the exact fact, relation included, before it is kept: a fact the model chose,
 * took from an agent's result, a page or a document is never stored on its own
 * (review M-1, M-2). With no request in flight (code calling the registry) it
 * is not asked. False: not confirmed.
 *
 * With JARVIS_LEVEL2_POLICY=trust the owner's own "remember that …" is the
 * confirmation (owner, 2026-12-27), when the fact says just that.
 */
async function ownerConfirms(fact: string): Promise<boolean> {
  const request = getRequestText();
  if (request === undefined) return true;
  const direct = !!getRequestSource() && !getAgentPath() && !getGoalContext() && !getRepairReason();
  if (direct && level2Policy() === 'trust' && ownerSaidFact(fact, request)) return true; // the owner's own words: no question
  const source = getRequestSource() ?? 'cli';
  // By voice, a fact that is not spoken exactly as stored (too long, or markdown that speech drops)
  // cannot be approved by voice: it needs a typed answer (review M-1, final review L-1).
  const unspoken = fact.length > MAX_SPOKEN_FACT || stripMarkdown(fact) !== fact;
  const risk = source === 'voice' && unspoken ? Math.min(4, voiceApprovalMaxRisk() + 1) : 1;
  const agent = getAgentPath();
  const agentIds = getAgentIds();
  // A full request names the tool and the asking agent, as the registry's own questions do (review L-3).
  const question = buildApprovalRequest({
    tool: 'save_relation',
    title: 'Keep in long-term memory',
    target: `"${fact}"`,
    request,
    effect: 'Only what you confirm is kept in long-term memory. Say no unless you said it yourself or have checked it.',
    risk,
    // forget_memory removes the fact, not a graph edge (final review L-9; toolCatalog: partial).
    reversible: 'partial',
    source,
    ...(agent ? { agent } : {}),
    ...(agentIds ? { agentIds } : {}),
  });
  return approvalGate.requestApproval(question, '', undefined, undefined, ANSWER_SECONDS);
}

// ─── Save Graph Relation ──────────────────────────────────────────────────────

export const saveRelationTool: AgentTool = {
  name: 'save_relation',
  description:
    'Use to save long-term semantic relationships between entities into graph memory (e.g., User, WORKS_ON, EcommerceApp). DO NOT use for temporary task state or web searching. Required parameters: entity1 (subject), relation (uppercase relationship), and entity2 (object). Returns confirmation string.',
  riskLevel: 'low',
  asksOwner: true,
  inputSchema: {
    entity1: {
      type: 'string',
      description: 'The subject entity (e.g. "User", "JARVIS").',
      required: true,
    },
    relation: {
      type: 'string',
      description: 'The relationship type in UPPER_CASE (e.g. "WORKS_ON", "LIKES", "IS_A").',
      required: true,
    },
    entity2: {
      type: 'string',
      description: 'The object entity (e.g. "EcommerceApp", "Python").',
      required: true,
    },
  },
  fallbacks: [],

  async execute(args, signal) {
    const entity1 = String(args['entity1'] ?? '');
    const relation = String(args['relation'] ?? '');
    const entity2 = String(args['entity2'] ?? '');

    if (!entity1 || !relation || !entity2) {
      return 'Error: save_relation requires entity1, relation, and entity2.';
    }
    if ([entity1, relation, entity2].some(hasSecret)) return CREDENTIAL_REFUSED;
    const inGoal = relationRefusedInGoal();
    if (inGoal) return `Error: save_relation refused - ${inGoal}.`;

    if (signal?.aborted) throw new Error('ABORTED');
    const fact = relationFact(args);
    // A credential split across the parts (final review L-3).
    if (hasSecret(fact)) return CREDENTIAL_REFUSED;
    // Refused by policy: the same call fails the same way, so it is not asked again (review M-1).
    const unshown = unshownFact([entity1, relation, entity2], fact);
    if (unshown) return `Error: save_relation refused by memory policy - ${unshown}; nothing was stored.`;

    // With no request in flight (code calling the registry) nothing is asked or kept, as before.
    const key = getRequestText() === undefined ? undefined : answerKey(fact);
    // The same fact at the same moment in this task or request (two graph nodes, two workers;
    // LL-1): wait for that call rather than asking again. Waiting for the owner's answer to its
    // question does not count against this call's time; its store does.
    let mine: { answered: Promise<void>; done: Promise<void> } | undefined;
    let answered = (): void => {};
    let finished = (): void => {};
    if (key !== undefined) {
      for (let busy = inFlight.get(key); busy; busy = inFlight.get(key)) {
        const other = busy;
        await whileOwnerAnswers(() => settledOrStopped(other.answered, signal));
        await settledOrStopped(other.done, signal);
        if (signal?.aborted) return STOPPED;
      }
      mine = {
        answered: new Promise<void>((r) => { answered = r; }),
        done: new Promise<void>((r) => { finished = r; }),
      };
      inFlight.set(key, mine);
    }

    try {
      const kept = key === undefined ? { yes: true, stored: false, at: 0 } : keptAnswer(key);
      if (kept?.stored) return `Already kept in long-term memory: "${fact}". Not stored again.`;
      // The owner's "no", or no answer, is final (review M-3, final review L-4, L-5): reported as the owner's
      // denial, which the task graph and the repair step do not retry, and not asked again in this task.
      if (kept && !kept.yes) return NOT_CONFIRMED;
      if (!kept) {
        const yes = await ownerConfirms(fact);
        // A request stopped while it was asked stores nothing, whatever the answer (review M-2, final review L-4).
        if (signal?.aborted) return STOPPED;
        keepAnswer(key!, { yes, stored: false });
        if (!yes) return NOT_CONFIRMED;
      }
      answered();

      try {
        // Also a long-term fact: search_memory reads facts, not the graph, and
        // with graph memory off (the default) the graph write does nothing — the
        // relation was reported saved and could never be recalled.
        // With a request in flight the owner was asked about exactly this fact, and said yes.
        await memoryManager.rememberFact(fact, 'relation', 6, undefined, key !== undefined);
        if (key !== undefined) keepAnswer(key, { yes: true, stored: true });
        await graphMemory.saveRelation(entity1, relation, entity2);
        // Read out as it is (owner, 2026-12-27): "your favourite colour is green", not "(User)-[FAVOURITE_COLOUR]->(green)".
        const { sayRelation } = await import('../replyText.js');
        return `I will remember, sir: ${sayRelation(fact) ?? fact}.`;
      } catch (err) {
        throw new Error(`save_relation failed: ${String(err)}`);
      }
    } finally {
      answered();
      finished();
      if (key !== undefined && inFlight.get(key) === mine) inFlight.delete(key);
    }
  },
};

// ─── Search Memory ────────────────────────────────────────────────────────────

export const searchMemoryTool: AgentTool = {
  name: 'search_memory',
  description:
    'Use to search long-term memory for recalled facts about the user or past conversations. DO NOT use for live web queries or local file searching. Required parameter: query (string memory topic). Returns list of matching memory facts; a line with "before" was true earlier and is no longer.',
  riskLevel: 'low',
  inputSchema: {
    query: {
      type: 'string',
      description: 'Natural language query to search memory for.',
      required: true,
    },
    top_k: {
      type: 'number',
      description: 'Maximum number of facts to return (default: 5).',
      required: false,
    },
  },
  fallbacks: [],

  async execute(args, signal) {
    const query = String(args['query'] ?? '');
    const topK = Math.min(Number(args['top_k'] ?? 5), 20);

    if (!query.trim()) {
      return 'Error: search_memory requires a query argument.';
    }

    if (signal?.aborted) throw new Error('ABORTED');

    try {
      const facts = await memoryManager.searchFacts(query, topK);
      // What was true earlier: when that is asked for, or when nothing is known now. An agent that compares facts gets only current ones.
      const past = !getAgentIds() && (facts.length === 0 || ASKS_BEFORE.test(`${query} ${getRequestText() ?? ''}`)) ? memoryManager.pastFacts(query) : [];
      if (facts.length + past.length === 0) return 'No relevant facts found in memory. Say that you do not know it; do not guess.';
      return [
        ...facts.map((f) => `[importance: ${f.importance}, id: ${f.id}, ${ORIGIN_TEXT[factOrigin(f)]}] ${f.fact}`),
        ...past.map((f) => `[importance: 0, id: ${f.id}, before: known from ${day(f.from)} until ${day(f.until)}] ${f.fact}`),
      ].map((line, i) => `${i + 1}. ${line}`).join('\n');
    } catch (err) {
      throw new Error(`search_memory failed: ${String(err)}`);
    }
  },
};

/** A question about how it was, not how it is. */
const ASKS_BEFORE = /\b(?:before|earlier|previous(?:ly)?|former(?:ly)?|used to|in the past|history|was|were|changed?|until)\b/i;
/** The owner's day of a moment: "2026-12-26". */
const day = (t: number): string => new Date(t).toLocaleDateString('en-CA');

/** How a fact's origin reads (SEC-05). */
const ORIGIN_TEXT = { user: 'from you', agent: 'inferred by JARVIS', external: 'from research, unverified' } as const;

// ─── Forget ───────────────────────────────────────────────────────────────────

/**
 * The owner's way to make JARVIS forget something (OPS-03). Risk 2: it asks
 * first, and agents (limited to 1) cannot use it. The fact goes from the fact
 * store and from the semantic index; the answer says, per store, what was
 * done, so a fact left in the index is never reported as gone.
 */
export const forgetMemoryTool: AgentTool = {
  name: 'forget_memory',
  description:
    'Use when the user asks JARVIS to forget something it remembers. Parameters: fact (words the remembered fact contains, at least 3 characters) or id (from search_memory). '
    + 'Removes at most 5 matching facts; with more matches, asks for more specific words. Returns JSON: removed facts and what each memory store did.',
  riskLevel: 'medium',
  inputSchema: {
    fact: { type: 'string', description: 'Words the fact to forget contains.', required: false },
    id: { type: 'string', description: 'The fact id from search_memory.', required: false },
  },
  fallbacks: [],
  async execute(args, signal) {
    const fact = typeof args['fact'] === 'string' ? args['fact'] : '';
    const id = typeof args['id'] === 'string' ? args['id'] : '';
    if (!id && fact.trim().length < 3) return JSON.stringify({ success: false, error: 'Say which fact to forget (at least 3 characters), or give its id.' });
    if (signal?.aborted) throw new Error('ABORTED');
    let r = await memoryManager.forgetFacts({ id, text: fact });
    // "my favourite colour" is kept as "User FAVOURITE_COLOUR blue": no such words in a row. Only the one fact
    // that has everything the owner named is meant; with several, nothing is removed.
    if (!('tooMany' in r) && !r.removed.length && !id && subjects(fact).size > 0) {
      const meant = [...memoryManager.getLongTermFacts(10_000), ...memoryManager.pastFacts(fact, 50)].filter((f) => fits(fact, f.fact) >= 0.9);
      if (meant.length > 1) return JSON.stringify({ success: false, error: `More than one fact fits: ${meant.slice(0, 5).map((f) => `"${f.fact.slice(0, 80)}"`).join(', ')}. Say which one.` });
      if (meant[0]) r = await memoryManager.forgetFacts({ id: meant[0].id });
    }
    if ('tooMany' in r) return JSON.stringify({ success: false, error: `${r.tooMany} facts match; use more specific words or an id from search_memory.` });
    if (!r.removed.length) return JSON.stringify({ success: false, error: 'Nothing in memory matches that.' });
    const indexed = r.vectorIndex.every((v) => v === 'deleted');
    // Its copy in the Obsidian second brain too: planning reads the vault.
    const vault = r.removed.map((f) => {
      try {
        const v = secondBrain.forgetMemory(f.fact);
        return v.status === 'forgotten' ? `marked forgotten: ${v.paths.join(', ')}`
          : v.status === 'none' ? 'no note'
          : v.status === 'not_configured' ? 'not configured'
          : `not reachable: ${String(v.detail ?? '').slice(0, 120)}`;
      } catch (err) {
        return `not reachable: ${String(err instanceof Error ? err.message : err).slice(0, 120)}`;
      }
    });
    const marked = vault.filter((v) => v.startsWith('marked forgotten')).length;
    const unreached = vault.find((v) => v.startsWith('not reachable'));
    const vaultNote = marked ? ` Its copy in the Obsidian vault is marked forgotten (${marked} note${marked === 1 ? '' : 's'}; delete it there to remove it for good).`
      : unreached ? ` The Obsidian vault could not be reached (${unreached.slice('not reachable: '.length)}), so a copy there is not marked yet.` : '';
    return JSON.stringify({
      success: true,
      removed: r.removed,
      factStore: 'deleted',
      vectorIndex: r.vectorIndex,
      vault,
      message: (indexed
        ? `Forgotten: ${r.removed.length} fact(s), from the fact store and the search index.`
        : `Removed ${r.removed.length} fact(s) from the fact store, but the search index could not be updated (${r.vectorIndex.find((v) => v !== 'deleted')}); it may still find them until it is cleared.`) + vaultNote,
    });
  },
};
