/**
 * core/tools/modelSettingsTool.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * model_settings: which model each specialist uses (core/modelSelection.ts).
 * The one path for the owner's model choices from CMD (core/modelCommands.ts),
 * and later voice and the Control Center, so every change goes through
 * toolRegistryV2.execute: its risk check, rate limit and audit.
 *
 *   status          every specialist, its default, choice and current model
 *   list            one specialist's approved models
 *   set / reset     the owner's choice / back to the default
 *
 * Reading is open. A change is refused unless it comes from the owner's own
 * command (asOwner in core/modelSelection.ts): a model offered every tool
 * (core/reflectionEngine.ts) cannot change a model. It is never given to an
 * agent (AGENT_DENIED_TOOLS in core/agents/permissions.ts). The metadata is
 * declared here, so core/toolCatalog.ts is not changed.
 */

import type { AgentTool } from '../toolRegistryV2.js';
import type { Verification } from '../verifiers.js';
import { ModelSelectionStore, SPECIALISTS, modelSelection, ownerSource, specialistFor } from '../modelSelection.js';

const ACTIONS = ['status', 'list', 'set', 'reset'] as const;
type Action = typeof ACTIONS[number];

/**
 * After a change: the saved file, read again by a fresh store (on a copy of
 * the settings, so nothing is applied twice), holds the choice, and the
 * specialist's calls are routed to that model now.
 */
async function verifyChange(args: Record<string, unknown>, output: string): Promise<Verification> {
  const action = String(args['action'] ?? '').toLowerCase();
  if (action !== 'set' && action !== 'reset') return { status: 'verified', evidence: 'read only, nothing to check' };
  let r: { ok?: boolean; changed?: boolean };
  try { r = JSON.parse(output) as typeof r; } catch { return { status: 'unverifiable', evidence: 'the reply could not be read' }; }
  if (!r.changed) return { status: 'verified', evidence: 'nothing was changed' };
  const id = specialistFor(String(args['specialist'] ?? ''))?.id;
  const now = modelSelection.status().find((s) => s.id === id);
  const reread = new ModelSelectionStore({ file: modelSelection.filePath(), env: { ...process.env } });
  reread.load();
  const saved = reread.status().find((s) => s.id === id);
  if (!now || !saved) return { status: 'unverifiable', evidence: 'the specialist was not found' };
  if (action === 'set') {
    return now.selected && saved.selected?.id === now.selected.id && now.current === now.selected.id
      ? { status: 'verified', evidence: `${now.label} is saved and routed to ${now.current}` }
      : { status: 'failed', evidence: `${now.label} is routed to ${now.current}, saved choice ${saved.selected?.id ?? 'none'}` };
  }
  return !now.selected && !saved.selected
    ? { status: 'verified', evidence: `${now.label} is back on its default, ${now.current}` }
    : { status: 'failed', evidence: `${now.label} still has a saved choice` };
}

export const modelSettingsTool: AgentTool = {
  name: 'model_settings',
  description:
    'Shows which model each JARVIS specialist uses (conversation: Gemini, research: GPT, coding: Claude, camera and camera backup) and the ' +
    'approved models for one (action status or list). Changing a model is only for the owner\'s own command ' +
    '("model set …" in CMD); a set or reset asked for by a model is refused.',
  riskLevel: 'low',
  inputSchema: {
    action: { type: 'string', description: 'status | list | set | reset', required: true, enum: [...ACTIONS] },
    specialist: { type: 'string', description: 'conversation | research | coding | camera | camera_backup (list, set, reset)', required: false },
    model: { type: 'string', description: 'the model\'s name or id from the list (set)', required: false },
  },
  fallbacks: [],
  // A choice is saved once; asking again is the owner's decision, not a retry's.
  retryPolicy: { maxRetries: 0 },
  verify: verifyChange,
  meta: {
    category: 'SYSTEM',
    risk: 1,
    reversible: 'yes',
    external: 'none',
    effect: 'Shows or changes which approved model a JARVIS specialist uses. A change is saved and can be reset.',
    output: { format: 'json', description: 'ok, changed, text; status: specialists[] (default, choice, current, choices) and fixed[]' },
    actions: {
      status: { risk: 0, reversible: 'yes', effect: 'Reads which model each specialist uses.' },
      list: { risk: 0, reversible: 'yes', effect: "Reads a specialist's approved models." },
      set: { risk: 1, reversible: 'yes', effect: "Chooses a specialist's model until the owner changes it." },
      reset: { risk: 1, reversible: 'yes', effect: "Returns a specialist to its default model." },
    },
  },

  // The owner's mistakes (an unknown name) come back as ok:false, not as a tool
  // failure, so they never open a self-healing issue. Only the refusal of a
  // change that is not the owner's own command is an error ("refused": not a tool fault).
  async execute(args) {
    const action = String(args['action'] ?? '').toLowerCase() as Action;
    if (!ACTIONS.includes(action)) return JSON.stringify({ ok: false, changed: false, text: `Unknown action "${String(args['action'])}": use status, list, set or reset.` });
    const specialist = String(args['specialist'] ?? '').trim();

    if (action === 'status') {
      return JSON.stringify({ ok: true, specialists: modelSelection.status(), fixed: modelSelection.fixedModels(), problem: modelSelection.problem() ?? null, warnings: modelSelection.warnings() });
    }
    if (action === 'list') {
      const entry = specialistFor(specialist) ? modelSelection.status().find((s) => s.id === specialistFor(specialist)!.id) : undefined;
      if (!entry) return JSON.stringify({ ok: false, changed: false, text: `There is no specialist called "${specialist}", sir. The specialists are ${SPECIALISTS.map((s) => s.label.toLowerCase()).join(', ')}.` });
      return JSON.stringify({ ok: true, specialist: entry, choices: entry.choices });
    }

    // A change: only the owner's own command.
    const source = ownerSource();
    if (!source) throw new Error('Refused by safety policy: only the owner\'s own command ("model set …" in CMD) can change a specialist\'s model.');
    const result = action === 'set'
      ? modelSelection.set(specialist, String(args['model'] ?? ''), source)
      : modelSelection.reset(specialist, source);
    return JSON.stringify(result);
  },
};
