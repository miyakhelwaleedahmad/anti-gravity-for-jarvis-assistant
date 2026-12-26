/**
 * core/tools/improvementsTool.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * "What should you improve?" (core/improvements.ts): what fails again and
 * again, and whether earlier repairs helped. It can write a proposal down for
 * whoever repairs it. It changes no code; a repair by JARVIS is
 * propose_code_repair, with the owner's typed approval.
 */

import * as fs from 'fs';
import { improvements, sayImprovements } from '../improvements.js';
import type { AgentTool } from '../toolRegistryV2.js';
import { getAgentPath } from '../traceContext.js';

const ACTIONS = ['list', 'write', 'not_now', 'done'];
const change = (effect: string) => ({ risk: 1 as const, reversible: 'yes' as const, effect });

export const improvementsTool: AgentTool = {
  name: 'improvements',
  description:
    'What JARVIS should improve in itself, and whether earlier repairs helped. "What should you improve?", "what keeps failing?", "did the repair help?" → list; ' +
    '"write that proposal down" → write; "not now", "leave that one" → not_now; "that one is repaired" → done. It repairs nothing.',
  riskLevel: 'low',
  inputSchema: {
    action: { type: 'string', description: ACTIONS.join(' | '), required: true, enum: ACTIONS },
    id: { type: 'string', description: 'The problem (iss-…); default: the first of the list', required: false },
  },
  fallbacks: [],
  meta: {
    category: 'SYSTEM', risk: 1, reversible: 'yes', external: 'none', effect: 'Shows what fails again and again; can write a proposal into JARVIS\'s data folder.',
    output: { format: 'json', description: 'success, message, items or path' },
    actions: {
      list: { risk: 0, reversible: 'yes', effect: 'Reads what fails again and again.' },
      write: change('Writes a proposal as a text file in JARVIS\'s data folder.'),
      not_now: change('Hides a proposal for 30 days.'), done: change('Notes that a problem is repaired and begins to count again.'),
    },
  },

  async execute(args) {
    const action = String(args['action'] ?? 'list');
    const list = improvements.view();
    if (action === 'list') return JSON.stringify({ success: true, message: sayImprovements(list), items: list.slice(0, 10).map((i) => ({ id: i.id, part: i.part, why: i.why, times: i.times, repair: i.repair?.result ?? null })) });
    if (getAgentPath()) return JSON.stringify({ success: false, error: 'Only the owner can change this.' });
    const id = String(args['id'] ?? '').trim() || list[0]?.id;
    if (!id || !list.some((i) => i.id === id)) return JSON.stringify({ success: false, error: 'There is no such proposal.' });
    if (action === 'write') {
      const path = improvements.write(id);
      console.log(`[Improvements] The proposal for ${id} is in ${path}`);
      return JSON.stringify({ success: true, id, path, message: 'The proposal is written down, sir. The path is in the console.' });
    }
    if (action === 'not_now') { improvements.notNow(id); return JSON.stringify({ success: true, id, message: 'I will leave that for 30 days, sir.' }); }
    if (action === 'done') { improvements.done(id); return JSON.stringify({ success: true, id, message: 'Good, sir. I will count whether it still happens.' }); }
    return JSON.stringify({ success: false, error: `Unknown action "${action.slice(0, 20)}"` });
  },

  async verify(args, output) {
    const action = String(args['action'] ?? 'list');
    if (action === 'list') return { status: 'verified', evidence: 'it was only read' };
    const { id = '', path: file } = JSON.parse(output) as { id?: string; path?: string };
    const kept = improvements.onDisk(id);
    const done = action === 'write' ? !!file && fs.existsSync(file) && fs.readFileSync(file, 'utf8').includes(id)
      : action === 'not_now' ? (kept?.notBefore ?? 0) > Date.now() : !!kept?.repairedAt && Date.now() - kept.repairedAt < 60_000;
    return done ? { status: 'verified', evidence: 'it is on disk' } : { status: 'failed', evidence: 'it is not on disk' };
  },
};
