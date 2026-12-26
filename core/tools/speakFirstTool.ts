/**
 * core/tools/speakFirstTool.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * The switch for speaking first (core/firstWords.ts), for the owner's words
 * and the buttons of the window. It changes nothing else: warnings, answers
 * and approvals are not affected.
 */

import { firstWords, MOST_A_DAY, type SpeakFirst } from '../firstWords.js';
import type { AgentTool } from '../toolRegistryV2.js';
import { getAgentPath } from '../traceContext.js';

const MODES: Record<string, string> = {
  off: 'I will not speak first, sir. Ask me, and I answer as always.',
  show: 'I will only show in the window what I would have said, sir.',
  speak: `I may speak first, sir: at most ${MOST_A_DAY} times a day, and never from ten at night to eight in the morning.`,
};
const ACTIONS = ['status', ...Object.keys(MODES), 'useful', 'unwanted'];
const change = (effect: string) => ({ risk: 1 as const, reversible: 'yes' as const, effect });

export const speakFirstTool: AgentTool = {
  name: 'speak_first',
  description:
    'Whether JARVIS may say something without being asked. "Be quiet", "don\'t speak unless I ask", "quiet mode" → off; ' +
    '"only show it in the window" → show; "you may speak first", "quiet mode off" → speak; "do you speak first?" → status. ' +
    'It does not stop what JARVIS is saying now.',
  riskLevel: 'low',
  inputSchema: {
    action: { type: 'string', description: ACTIONS.join(' | '), required: true, enum: ACTIONS },
    id: { type: 'string', description: 'For useful and unwanted: the message (the window gives it)', required: false },
  },
  fallbacks: [],
  meta: {
    category: 'SYSTEM', risk: 1, reversible: 'yes', external: 'none', effect: 'Changes whether JARVIS speaks without being asked.',
    output: { format: 'json', description: 'success, mode, message' },
    actions: {
      status: { risk: 0, reversible: 'yes', effect: 'Reads whether JARVIS may speak first.' },
      off: change('JARVIS does not speak first.'), show: change('JARVIS only shows what it would have said.'), speak: change('JARVIS may speak first, within its limits.'),
      useful: change('Notes that a message was useful.'), unwanted: change('Notes that a message was not wanted.'),
    },
  },

  async execute(args) {
    const action = String(args['action'] ?? 'status');
    if (action === 'status') return JSON.stringify({ success: true, mode: firstWords.mode(), message: MODES[firstWords.mode()] });
    // Only the owner decides this, not an agent working on a task.
    if (getAgentPath()) return JSON.stringify({ success: false, error: 'Only the owner can change this.' });
    if (action === 'useful' || action === 'unwanted') {
      const known = firstWords.judge(String(args['id'] ?? ''), action);
      return JSON.stringify(known ? { success: true, message: 'Noted, sir.' } : { success: false, error: 'There is no such message.' });
    }
    if (!(action in MODES)) return JSON.stringify({ success: false, error: `Unknown action "${action.slice(0, 20)}"` });
    firstWords.setMode(action as SpeakFirst);
    return JSON.stringify({ success: true, mode: action, message: MODES[action] });
  },

  // It must still be so after a restart: read back from the file.
  async verify(args) {
    const action = String(args['action'] ?? 'status');
    if (action === 'status') return { status: 'verified', evidence: 'it was only read' };
    const kept = firstWords.onDisk();
    const is = action in MODES ? kept?.mode : kept?.verdict(String(args['id'] ?? ''));
    return is === action
      ? { status: 'verified', evidence: `it is kept as "${action}"` }
      : { status: 'failed', evidence: `it was not saved (it reads "${is ?? 'nothing'}")` };
  },
};
