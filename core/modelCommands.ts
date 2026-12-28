/**
 * core/modelCommands.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * The owner's model commands, typed in CMD (model selection, Phase 1,
 * owner-approved 2026-12-10). jarvis.ts calls it before the orchestrator,
 * after the self-healing commands. Voice and the Control Center come in later
 * phases and use the same tool.
 *
 *   model status   (also "models", "model")    which model each specialist uses
 *   model list <specialist>                    its approved models
 *   model set <specialist> <name or id>        until you change it again
 *   model reset <specialist>                   back to its default
 *   model help
 *
 * Specialists: conversation (Gemini), research (GPT), coding (Claude), camera
 * and camera backup (models that read pictures).
 * Every command runs model_settings through toolRegistryV2.execute, as the
 * owner's own command (asOwner). Any other sentence that starts with "model"
 * ("model trains near me") is left to the orchestrator.
 */

import { asOwner, type OwnerSource, type SpecialistStatus } from './modelSelection.js';

export type ModelCommand =
  | { kind: 'status' }
  | { kind: 'list'; specialist: string }
  | { kind: 'set'; specialist: string; model: string }
  | { kind: 'reset'; specialist: string }
  | { kind: 'help'; reason?: string };

export function parseModelCommand(text: string): ModelCommand | undefined {
  const t = text.trim().replace(/[.!?]+$/, '').replace(/\s+/g, ' ');
  if (/^models?$/i.test(t)) return { kind: 'status' };
  const m = /^model (status|list|set|reset|help)(?: (.*))?$/i.exec(t);
  if (!m) return undefined;
  const verb = m[1]!.toLowerCase();
  // "camera backup" is one specialist.
  const rest = (m[2] ?? '').trim().replace(/^(camera|eyes) backup\b/i, '$1-backup');
  const [specialist = '', ...words] = rest.split(' ').filter(Boolean);
  // Extra words after the specialist (two commands pasted on one line) are not
  // "no specialist": say that list and reset take one, and what was read.
  const oneOnly = (cmd: string) => ({ kind: 'help' as const, reason: `"model ${cmd}" takes one specialist; I read "${rest}". For example: model ${cmd} conversation.` });
  switch (verb) {
    case 'status': return rest ? undefined : { kind: 'status' };
    case 'help': return { kind: 'help' };
    case 'list': return !specialist ? { kind: 'help', reason: 'Say which specialist: model list research.' } : words.length ? oneOnly('list') : { kind: 'list', specialist };
    case 'reset': return !specialist ? { kind: 'help', reason: 'Say which specialist: model reset research.' } : words.length ? oneOnly('reset') : { kind: 'reset', specialist };
    default: // set
      return specialist && words.length ? { kind: 'set', specialist, model: words.join(' ') } : { kind: 'help', reason: 'Say the specialist and the model: model set research terra.' };
  }
}

const HELP = [
  'Model commands:',
  '  model status                         which model each specialist uses',
  '  model list <specialist>              its approved models',
  '  model set <specialist> <model>       e.g. model set conversation flash',
  '  model reset <specialist>             back to its default',
  'Specialists: conversation (Gemini), research (GPT), coding (Claude), camera and camera backup (Claude or GPT).',
].join('\n');

function statusText(r: { specialists?: SpecialistStatus[]; fixed?: { label: string; model: string; note: string }[]; problem?: string | null; warnings?: string[] }): string {
  const lines = ['Models, sir:'];
  for (const s of r.specialists ?? []) {
    const choice = s.selected ? `your choice (${s.selected.name}, set ${s.selected.at.slice(0, 16).replace('T', ' ')} by ${s.selected.by})` : 'default';
    lines.push(`  ${s.label} (${s.family}): ${s.current}, ${choice}. Default: ${s.defaultModel}.`);
    if (s.unavailable) lines.push(`    Not choosable yet: ${s.unavailable}.`);
    lines.push(`    Approved: ${s.choices.map((c) => `${c.name} (${c.id})`).join(', ') || 'none'}.`);
  }
  for (const f of r.fixed ?? []) lines.push(`  ${f.label}: ${f.model} (${f.note}).`);
  if (r.problem) lines.push(`  ⚠️ ${r.problem}`);
  for (const w of r.warnings ?? []) lines.push(`  ⚠️ ${w}`);
  return lines.join('\n');
}

/** Runs a model command; undefined when the text is not one. */
export async function handleModelCommand(text: string, ctx: { source: OwnerSource }): Promise<{ text: string } | undefined> {
  const cmd = parseModelCommand(text);
  if (!cmd) return undefined;
  if (cmd.kind === 'help') return { text: cmd.reason ? `${cmd.reason}\n${HELP}` : HELP };

  const args: Record<string, unknown> = { action: cmd.kind };
  if (cmd.kind !== 'status') args['specialist'] = cmd.specialist;
  if (cmd.kind === 'set') args['model'] = cmd.model;
  let res: Awaited<ReturnType<typeof import('./toolRegistryV2.js')['toolRegistryV2']['execute']>>;
  try {
    const { toolRegistryV2 } = await import('./toolRegistryV2.js');
    res = await asOwner(ctx.source, () => toolRegistryV2.execute('model_settings', args));
  } catch (err) {
    // The prompt must come back whatever happens: nothing was changed.
    return { text: `The model command could not run, sir (${err instanceof Error ? err.message : String(err)}); nothing was changed.` };
  }
  if (!res.success) return { text: `The model setting was not changed, sir: ${res.error && res.error !== 'RISK_REFUSED' ? res.error : res.output}` };

  let out: Record<string, unknown>;
  try { out = JSON.parse(res.output) as Record<string, unknown>; } catch { return { text: res.output }; }
  if (cmd.kind === 'status') return { text: statusText(out as Parameters<typeof statusText>[0]) };
  if (cmd.kind === 'list' && out['ok']) {
    const s = out['specialist'] as SpecialistStatus;
    const lines = [`${s.label} (${s.family}) uses ${s.current}${s.selected ? ` (your choice: ${s.selected.name})` : ' (default)'}. Approved models:`];
    for (const c of s.choices) lines.push(`  ${c.name}: ${c.id}${c.id === s.selected?.id ? '  ← chosen' : ''}`);
    if (s.unavailable) lines.push(`Not choosable yet: ${s.unavailable}.`);
    return { text: lines.join('\n') };
  }
  return { text: String(out['text'] ?? res.output) };
}
