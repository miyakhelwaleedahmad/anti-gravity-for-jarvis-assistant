/**
 * core/tools/historyTool.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * action_history: what JARVIS did recently — its last tool calls and approval
 * decisions — without credentials, so "what did you just do?" has a factual
 * answer. With a day or a subject: the tasks of that day or about it, from the
 * log of past tasks (data/episodes.jsonl), which outlives a restart.
 */

import * as fs from 'node:fs';
import * as path from 'node:path';
import { toolRegistryV2, type AgentTool } from '../toolRegistryV2.js';
import { approvalGate } from '../../security/approvalGate.js';
import { redactDeep } from '../../security/redactor.js';
import { fits, leastFit } from '../../memory/factRules.js';
import { dataRoot, getWorkspaceRoot } from '../workspaceRoot.js';

/** Of the log only the latest part is read: about 3000 tasks. */
const READ_AT_MOST = 1_500_000;
const dayOf = (t: number): string => new Date(t).toLocaleDateString('en-CA');

/** "today", "yesterday" or "2026-12-24" as a day of the owner; null for anything else. */
export function dayAsked(text: string, now = Date.now()): string | null {
  const t = text.trim().toLowerCase();
  if (t === 'today') return dayOf(now);
  if (t === 'yesterday') { const d = new Date(now); d.setDate(d.getDate() - 1); return dayOf(d.getTime()); }
  return /^\d{4}-\d\d-\d\d$/.test(t) && !Number.isNaN(Date.parse(t)) ? t : null;
}

export interface PastTask { at: number; ended: string; asked: string }

/** The tasks in the log, the latest first. A damaged line is left out. */
export function pastTasks(want: { day?: string; about?: string }, limit: number, file = path.join(dataRoot(getWorkspaceRoot()), 'data', 'episodes.jsonl')): PastTask[] {
  let text = '';
  let fd: number | undefined;
  try {
    fd = fs.openSync(file, 'r');
    const { size } = fs.fstatSync(fd);
    const from = Math.max(0, size - READ_AT_MOST);
    const part = Buffer.alloc(size - from);
    text = part.toString('utf8', 0, fs.readSync(fd, part, 0, part.length, from));
    if (from > 0) text = text.slice(text.indexOf('\n') + 1);
  } catch (err) {
    if ((err as NodeJS.ErrnoException).code === 'ENOENT') return [];
    throw err;
  } finally {
    if (fd !== undefined) fs.closeSync(fd);
  }
  const found: PastTask[] = [];
  for (const line of text.split('\n').reverse()) {
    if (found.length >= limit) break;
    let e: { timestamp?: unknown; summary?: unknown; data?: { goal?: unknown; outcome?: unknown } };
    try { e = JSON.parse(line); } catch { continue; }
    const asked = e?.data?.goal;
    if (typeof e?.timestamp !== 'number' || typeof asked !== 'string' || !asked) continue;
    if (want.day && dayOf(e.timestamp) !== want.day) continue;
    if (want.about && fits(want.about, asked) < leastFit(want.about)) continue;
    found.push({ at: e.timestamp, ended: String(e.data?.outcome ?? 'unknown'), asked: asked.slice(0, 200) });
  }
  return found;
}

export const actionHistoryTool: AgentTool = {
  name: 'action_history',
  description:
    'Use to answer what JARVIS did recently. Returns the last tool calls (tool, arguments, success, error, time) ' +
    'and the last approval decisions (action, target, approved, by whom), oldest first. ' +
    'For an earlier day or a subject give day and/or about: returns the tasks the owner asked for then, latest first, with how each ended. ' +
    'Optional parameters: limit (1-50, default 10), day, about. Read-only.',
  riskLevel: 'low',
  inputSchema: {
    limit: { type: 'number', description: 'How many calls and decisions to list (1-50, default 10).', required: false },
    day: { type: 'string', description: '"today", "yesterday" or a date as YYYY-MM-DD.', required: false },
    about: { type: 'string', description: 'What the tasks were about, in a few words.', required: false },
  },
  fallbacks: [],

  async execute(args) {
    const asked = Number(args['limit'] ?? 10);
    const limit = Number.isFinite(asked) ? Math.max(1, Math.min(50, Math.round(asked))) : 10;
    const day = String(args['day'] ?? '').trim();
    const about = String(args['about'] ?? '').trim();
    if (day || about) {
      const on = day ? dayAsked(day) : undefined;
      if (on === null) return 'Error: action_history needs day as "today", "yesterday" or YYYY-MM-DD.';
      const tasks = pastTasks({ ...(on ? { day: on } : {}), ...(about ? { about } : {}) }, limit);
      const what = [on && `on ${on}`, about && `about "${about}"`].filter(Boolean).join(' ');
      if (!tasks.length) return `No task ${what} is in the log. Say that you have no record of it; do not guess.`;
      return JSON.stringify(redactDeep({ tasks: tasks.map((t) => ({ at: `${dayOf(t.at)} ${new Date(t.at).toTimeString().slice(0, 5)}`, asked: t.asked, ended: t.ended })) }), null, 2);
    }
    const calls = toolRegistryV2.getHistory(limit).map((r) => ({
      tool: r.tool,
      args: r.args,
      success: r.success,
      ...(r.error ? { error: r.error.slice(0, 200) } : {}),
      at: new Date(r.timestamp).toISOString(),
      durationMs: r.durationMs,
    }));
    const approvals = approvalGate.recentDecisions(limit).map((d) => ({
      action: d.action,
      target: d.target,
      risk: d.risk,
      approved: d.approved,
      by: d.by,
      at: new Date(d.at).toISOString(),
    }));
    return JSON.stringify(redactDeep({ calls, approvals }), null, 2);
  },
};
