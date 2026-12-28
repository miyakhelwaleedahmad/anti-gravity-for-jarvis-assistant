/**
 * core/modelSelection.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * The owner chooses which model each specialist uses (model selection, Phase 1,
 * owner-approved 2026-12-10). No Auto Router and no model call decides it.
 *
 *   specialist     family            setting(s) it fills
 *   conversation   Gemini            JARVIS_MODEL_CONVERSATION
 *   research       GPT (OpenRouter)  JARVIS_MODEL_AGENT_RESEARCH_AGENT
 *   coding         Claude (OpenRouter) JARVIS_MODEL_CODING, JARVIS_MODEL_AGENT_CODING_AGENT
 *   camera         sees pictures (OpenRouter)  JARVIS_CAMERA_MODEL
 *   camera backup  the same                    JARVIS_CAMERA_BACKUP_MODEL
 *
 * A choice is one of the specialist's approved models (built in, or the
 * owner's own list in JARVIS_MODEL_CHOICES_<SPECIALIST>="name=id, …"), and
 * always of the specialist's family: a GPT model never becomes the coding
 * model, a Claude model never the research model. Choices are saved in
 * <data root>/data/models/model-selection.json and written into the same
 * settings the .env file uses, so routeFor() (bridge/modelCategories.ts), the
 * one place every model call is routed, follows them with no second router.
 * Layers, highest first: the owner's choice, the .env value, the built-in
 * route. Reset restores the .env value exactly.
 *
 * Fixed, shown but never chosen here: Jev (decisions, core/decisions/jevClient.ts)
 * and Gemini's backup (JARVIS_FALLBACK_MODEL, Qwen).
 *
 * The camera's two models (owner, 2026-12-27) are not routed by routeFor():
 * core/onlineEyes.ts asks them itself, one after the other (cameraModels()).
 *
 * Research and coding need the OpenRouter clients of Phase 2: until then they
 * are listed with their approved models but cannot be chosen.
 *
 * Only the owner's own command changes a choice: CMD now; voice and the
 * Control Center later. Their handlers run the change inside asOwner(); a
 * model that is offered every tool (core/reflectionEngine.ts) cannot change a
 * model through the model_settings tool (core/tools/modelSettingsTool.ts).
 */

import { AsyncLocalStorage } from 'node:async_hooks';
import * as fs from 'fs';
import * as path from 'path';
import { llmConfig } from '../config/llmconfig.js';
import { routeFor, type ModelRoute } from '../bridge/modelCategories.js';
import { dataRoot, getWorkspaceRoot } from './workspaceRoot.js';

type Env = Record<string, string | undefined>;

export type ModelFamily = 'gemini' | 'openai' | 'anthropic' | 'seeing';
export type SpecialistId = 'conversation' | 'research' | 'coding' | 'camera' | 'camera_backup';

export interface ModelChoice {
  /** The name the owner says or types, e.g. "terra". */
  name: string;
  /** The model id sent to the provider, e.g. "openai/gpt-6.1-terra". */
  id: string;
}

export interface SpecialistDef {
  id: SpecialistId;
  label: string;
  family: ModelFamily;
  /** The settings a choice fills; the first one is shown as the default. */
  keys: readonly string[];
  /** Other words for the specialist in a command. */
  aliases: readonly string[];
  defaultChoices: readonly ModelChoice[];
}

const FAMILY_NAME: Record<ModelFamily, string> = { gemini: 'Gemini', openai: 'GPT', anthropic: 'Claude', seeing: 'picture-reading' };

/** An id of the family, without a ":variant" (":batch", ":free"), which is another way of serving it. */
const FAMILY_ID: Record<ModelFamily, RegExp> = {
  gemini: /^gemini-[a-z0-9.-]+$/i,
  openai: /^openai\/[a-z0-9.-]+$/i,
  anthropic: /^anthropic\/[a-z0-9.-]+$/i,
  seeing: /^(?:anthropic|openai|google)\/[a-z0-9.-]+$/i,
};

/**
 * The camera's online models, and no others (owner, 2026-12-28): `opus` is asked
 * first, `sol` is the backup. Both take a picture, by their pages at OpenRouter.
 */
const SEEING: readonly ModelChoice[] = [
  { name: 'opus', id: 'anthropic/claude-opus-5.6' },
  { name: 'sol', id: 'openai/gpt-6.2-sol' },
];
const CAMERA_KEYS = { camera: ['JARVIS_CAMERA_MODEL', 'anthropic/claude-opus-5.6'], camera_backup: ['JARVIS_CAMERA_BACKUP_MODEL', 'openai/gpt-6.2-sol'] } as const;

/** The camera's online models in the order they are asked: the owner's choice, the .env value, or the built-in one. */
export function cameraModels(env: Env = process.env): string[] {
  return [...new Set(Object.values(CAMERA_KEYS).map(([key, builtIn]) => env[key]?.trim() || builtIn))];
}

/**
 * The approved models (owner, 2026-12-10), copied from OpenRouter's catalogue
 * of 2026-12-09. No "-pro" (same model, far more reasoning spent), ":batch",
 * Astra or Fable unless the owner adds them in .env.
 */
export const SPECIALISTS: readonly SpecialistDef[] = [
  {
    id: 'conversation', label: 'Conversation', family: 'gemini',
    keys: ['JARVIS_MODEL_CONVERSATION'],
    aliases: ['conversation', 'talking', 'talk', 'chat', 'speaking'],
    defaultChoices: [{ name: 'flash', id: 'gemini-3.5-flash' }, { name: 'flash lite', id: 'gemini-3.5-flash-lite' }],
  },
  {
    id: 'research', label: 'Research', family: 'openai',
    keys: ['JARVIS_MODEL_AGENT_RESEARCH_AGENT'],
    aliases: ['research', 'researcher', 'investigation'],
    defaultChoices: [
      { name: 'luna', id: 'openai/gpt-6-luna' },
      { name: 'terra', id: 'openai/gpt-6.1-terra' },
      { name: 'sol', id: 'openai/gpt-6.2-sol' },
    ],
  },
  {
    id: 'coding', label: 'Coding', family: 'anthropic',
    keys: ['JARVIS_MODEL_CODING', 'JARVIS_MODEL_AGENT_CODING_AGENT'],
    aliases: ['coding', 'code', 'development', 'developer'],
    defaultChoices: [
      { name: 'haiku', id: 'anthropic/claude-haiku-5.5' },
      { name: 'sonnet', id: 'anthropic/claude-sonnet-5.5' },
      { name: 'opus', id: 'anthropic/claude-opus-5.5' },
    ],
  },
  { id: 'camera', label: 'Camera', family: 'seeing', keys: [CAMERA_KEYS.camera[0]], aliases: ['camera', 'eyes', 'webcam'], defaultChoices: SEEING },
  { id: 'camera_backup', label: 'Camera backup', family: 'seeing', keys: [CAMERA_KEYS.camera_backup[0]], aliases: ['camera backup', 'backup camera', 'eyes backup'], defaultChoices: SEEING },
];

/** Words for the fixed models, so a request to change them gets a clear answer. */
const FIXED_WORDS = /^(?:fallback|backup|qwen|decision|decisions|jev|goal checks?)$/i;

/** Lower case, with runs of spaces, dashes and underscores as one space. */
function norm(s: string): string {
  return s.trim().toLowerCase().replace(/[\s_-]+/g, ' ');
}

export function specialistFor(word: string): SpecialistDef | undefined {
  const w = norm(word);
  return SPECIALISTS.find((s) => s.id === w || s.aliases.includes(w));
}

// ─── The owner's own command ─────────────────────────────────────────────────

export type OwnerSource = 'cli' | 'voice' | 'control_center';
const owner = new AsyncLocalStorage<OwnerSource>();

/** Runs `fn` as the owner's own command (CMD, voice or Control Center handler). */
export function asOwner<T>(source: OwnerSource, fn: () => T): T {
  return owner.run(source, fn);
}

/** Which owner channel the current call came from, or undefined. */
export function ownerSource(): OwnerSource | undefined {
  return owner.getStore();
}

// ─── The store ───────────────────────────────────────────────────────────────

const SCHEMA = 1;

interface Selection { model: string; by: string; at: string }
interface SelectionFile {
  schemaVersion: number;
  selections: Partial<Record<SpecialistId, Selection>>;
  changes: { at: string; specialist: SpecialistId; from?: string; to?: string; by: string }[];
}

export interface SelectionResult { ok: boolean; changed: boolean; text: string }

export interface SpecialistStatus {
  id: SpecialistId;
  label: string;
  family: string;
  /** The model used when nothing is chosen (.env value or built-in route). */
  defaultModel: string;
  /** The owner's choice, if any. */
  selected?: { name: string; id: string; by: string; at: string };
  /** The model the specialist's calls are routed to now. */
  current: string;
  /** Why it cannot be chosen now, when it cannot. */
  unavailable?: string;
  choices: ModelChoice[];
}

export interface SelectionStoreOptions {
  /** The selections file (tests); default <data root>/data/models/model-selection.json. */
  file?: string;
  /** The settings routeFor() reads; default process.env. */
  env?: Env;
  /** The main provider; default llmConfig.primary. */
  primaryProvider?: string;
  now?: () => number;
}

export class ModelSelectionStore {
  private loaded = false;
  private data: SelectionFile = { schemaVersion: SCHEMA, selections: {}, changes: [] };
  /** The .env values of the settings a choice fills, as they were before any choice. */
  private envDefaults = new Map<string, string | undefined>();
  private loadProblem: string | undefined;
  private lists = new Map<SpecialistId, ModelChoice[]>();
  private listWarnings: string[] = [];

  constructor(private readonly opts: SelectionStoreOptions = {}) {}

  private get env(): Env { return this.opts.env ?? process.env; }
  private now(): number { return this.opts.now?.() ?? Date.now(); }
  private primary(): string { return this.opts.primaryProvider ?? llmConfig.primary; }

  filePath(): string {
    return this.opts.file ?? path.join(dataRoot(getWorkspaceRoot()), 'data', 'models', 'model-selection.json');
  }

  /** Reads the saved choices and applies them. Safe to call again: the .env defaults are taken once. */
  load(): void {
    if (!this.loaded) {
      for (const s of SPECIALISTS) for (const k of s.keys) this.envDefaults.set(k, this.env[k]);
      this.buildLists();
      this.loaded = true;
    }
    this.loadProblem = undefined;
    this.data = { schemaVersion: SCHEMA, selections: {}, changes: [] };
    let text: string | undefined;
    try { text = fs.readFileSync(this.filePath(), 'utf8'); } catch { /* no file: no choices */ }
    if (text !== undefined) {
      try {
        const f = JSON.parse(text) as Partial<SelectionFile>;
        if (f?.schemaVersion !== SCHEMA || typeof f.selections !== 'object' || f.selections === null) throw new Error(`schema version ${String(f?.schemaVersion)}`);
        for (const s of SPECIALISTS) {
          const v = (f.selections as Record<string, unknown>)[s.id] as Partial<Selection> | undefined;
          if (!v || typeof v.model !== 'string') continue;
          // A saved model no longer on the list, or of another family, is not used.
          if (!this.choiceFor(s, v.model)) { this.listWarnings.push(`${s.label}: the saved model ${v.model} is not on its list now; its default is used.`); continue; }
          this.data.selections[s.id] = { model: v.model, by: String(v.by ?? 'unknown'), at: String(v.at ?? '') };
        }
        this.data.changes = Array.isArray(f.changes) ? f.changes.slice(-20) : [];
      } catch (err) {
        this.loadProblem = `${this.filePath()} could not be read (${(err as Error).message}); the default models are used and the file was left as it is.`;
        console.warn(`[ModelSelection] ⚠️ ${this.loadProblem}`);
      }
    }
    this.applyAll();
  }

  private ensureLoaded(): void { if (!this.loaded) this.load(); }

  /** The problem reading the saved file, if there was one. */
  problem(): string | undefined { this.ensureLoaded(); return this.loadProblem; }

  /** Entries dropped from the owner's lists, and saved choices no longer usable. */
  warnings(): string[] { this.ensureLoaded(); return [...this.listWarnings]; }

  private buildLists(): void {
    for (const s of SPECIALISTS) {
      const raw = this.env[`JARVIS_MODEL_CHOICES_${s.id.toUpperCase()}`]?.trim();
      if (!raw) { this.lists.set(s.id, [...s.defaultChoices]); continue; }
      const list: ModelChoice[] = [];
      for (const part of raw.split(',').map((p) => p.trim()).filter(Boolean)) {
        const eq = part.indexOf('=');
        const id = (eq >= 0 ? part.slice(eq + 1) : part).trim();
        const name = norm(eq >= 0 ? part.slice(0, eq) : part);
        if (!FAMILY_ID[s.family].test(id)) {
          this.listWarnings.push(`${s.label}: ${id} was left out: only ${FAMILY_NAME[s.family]} models can do this work.`);
          continue;
        }
        list.push({ name, id });
      }
      this.lists.set(s.id, list);
    }
    for (const w of this.listWarnings) console.warn(`[ModelSelection] ⚠️ ${w}`);
  }

  /** The specialist's approved models. */
  choices(id: string): ModelChoice[] {
    this.ensureLoaded();
    const s = specialistFor(id);
    return s ? [...(this.lists.get(s.id) ?? [])] : [];
  }

  private choiceFor(s: SpecialistDef, nameOrId: string): ModelChoice | undefined {
    const n = norm(nameOrId);
    return (this.lists.get(s.id) ?? []).find((c) => c.name === n || c.id.toLowerCase() === nameOrId.trim().toLowerCase());
  }

  /** Why the specialist cannot be given a model now, or undefined when it can. */
  unavailable(s: SpecialistDef): string | undefined {
    if (s.family === 'seeing') return undefined;
    if (s.family === 'gemini') {
      return this.primary() === 'gemini' ? undefined : `its choices are Gemini models, but the main provider is ${this.primary()}`;
    }
    return `${FAMILY_NAME[s.family]} models are reached through OpenRouter, whose client is added in Phase 2; until then ${s.label.toLowerCase()} keeps its current model`;
  }

  /** The setting value a choice is written as: a bare model for the main provider, or provider:model. */
  private settingValue(s: SpecialistDef, choice: ModelChoice): string {
    return s.family === 'gemini' || s.family === 'seeing' ? choice.id : `openrouter:${choice.id}`;
  }

  private applyAll(): void {
    for (const s of SPECIALISTS) {
      const sel = this.data.selections[s.id];
      const choice = sel ? this.choiceFor(s, sel.model) : undefined;
      for (const k of s.keys) {
        if (choice) this.env[k] = this.settingValue(s, choice);
        else {
          const d = this.envDefaults.get(k);
          if (d === undefined) delete this.env[k]; else this.env[k] = d;
        }
      }
    }
  }

  private save(next: SelectionFile, movedAside: { done?: string }): string | undefined {
    const file = this.filePath();
    try {
      fs.mkdirSync(path.dirname(file), { recursive: true });
      if (this.loadProblem && fs.existsSync(file)) {
        const aside = path.join(path.dirname(file), `model-selection.bad-${new Date(this.now()).toISOString().replace(/[:.]/g, '-')}.json`);
        fs.renameSync(file, aside);
        movedAside.done = path.basename(aside);
      }
      // The file also holds other settings (the default browser, core/browserChoice.ts):
      // read now, not at load, so a change made since is kept, never overwritten.
      let others: Record<string, unknown> = {};
      if (!movedAside.done) {
        try {
          const current = JSON.parse(fs.readFileSync(file, 'utf8')) as Record<string, unknown>;
          others = Object.fromEntries(Object.entries(current).filter(([k]) => !['schemaVersion', 'selections', 'changes'].includes(k)));
        } catch { /* no file yet, or unreadable: nothing to keep */ }
      }
      const tmp = `${file}.${process.pid}.tmp`;
      fs.writeFileSync(tmp, JSON.stringify({ ...others, ...next }, null, 2));
      fs.renameSync(tmp, file);
      return undefined;
    } catch (err) {
      return (err as Error).message;
    }
  }

  private change(s: SpecialistDef, sel: Selection | undefined, by: string): { error?: string; aside?: string } {
    const prev = this.data.selections[s.id];
    const next: SelectionFile = {
      schemaVersion: SCHEMA,
      selections: { ...this.data.selections },
      changes: [...this.data.changes, { at: new Date(this.now()).toISOString(), specialist: s.id, ...(prev ? { from: prev.model } : {}), ...(sel ? { to: sel.model } : {}), by }].slice(-20),
    };
    if (sel) next.selections[s.id] = sel; else delete next.selections[s.id];
    const moved: { done?: string } = {};
    const error = this.save(next, moved);
    if (error) return { error };
    this.data = next;
    this.loadProblem = undefined;
    this.applyAll();
    console.log(`[ModelSelection] ${s.label}: ${prev?.model ?? 'default'} → ${sel?.model ?? 'default'} (by ${by}).`);
    return moved.done ? { aside: moved.done } : {};
  }

  /** The specialist's model until the owner changes it again. */
  set(specialist: string, nameOrId: string, by: string): SelectionResult {
    this.ensureLoaded();
    if (FIXED_WORDS.test(norm(specialist))) return { ok: false, changed: false, text: this.fixedText() };
    const s = specialistFor(specialist);
    if (!s) return { ok: false, changed: false, text: `There is no specialist called "${specialist}", sir. The specialists are ${SPECIALISTS.map((x) => x.id).join(', ')}.` };
    // A model that is not on the list is refused first, with the family rule, so
    // asking for a GPT model for coding is answered as that, never as "not yet".
    const choice = this.choiceFor(s, nameOrId);
    if (!choice) {
      const family = FAMILY_ID[s.family].test(nameOrId.trim()) ? '' : ` Only ${FAMILY_NAME[s.family]} models can do ${s.label.toLowerCase()} work.`;
      return { ok: false, changed: false, text: `"${nameOrId}" is not one of ${s.label.toLowerCase()}'s models, sir.${family} The choices are: ${this.listText(s)}. Nothing was changed.` };
    }
    const why = this.unavailable(s);
    if (why) return { ok: false, changed: false, text: `${s.label} cannot be given a model yet, sir: ${why}.` };
    if (this.data.selections[s.id]?.model === choice.id) return { ok: true, changed: false, text: `${s.label} already uses ${choice.id}, sir.` };
    const r = this.change(s, { model: choice.id, by, at: new Date(this.now()).toISOString() }, by);
    if (r.error) return { ok: false, changed: false, text: `The choice could not be saved (${r.error}), so it is not used either, sir. ${s.label} keeps ${this.currentModel(s)}.` };
    return { ok: true, changed: true, text: `${s.label} now uses ${choice.id} (${choice.name}) until you change it, sir.${r.aside ? ` The damaged settings file was kept as ${r.aside}.` : ''}` };
  }

  /** Back to the default model (.env value, else the built-in route). */
  reset(specialist: string, by: string): SelectionResult {
    this.ensureLoaded();
    if (FIXED_WORDS.test(norm(specialist))) return { ok: false, changed: false, text: this.fixedText() };
    const s = specialistFor(specialist);
    if (!s) return { ok: false, changed: false, text: `There is no specialist called "${specialist}", sir.` };
    if (!this.data.selections[s.id]) return { ok: true, changed: false, text: `${s.label} already uses its default model, ${this.defaultModel(s)}, sir.` };
    const r = this.change(s, undefined, by);
    if (r.error) return { ok: false, changed: false, text: `The reset could not be saved (${r.error}); ${s.label} keeps ${this.currentModel(s)}, sir.` };
    return { ok: true, changed: true, text: `${s.label} is back on its default model, ${this.defaultModel(s)}, sir.` };
  }

  /**
   * The model each part of a specialist really reaches. An agent with no model
   * setting is not routed: it sends the agent model (JARVIS_AGENT_MODEL, else
   * the fast model; core/agents/behaviors/common.ts agentModel()), not the
   * planning route's model.
   */
  private parts(s: SpecialistDef, env: Env): { part: string; model: string; provider: string; builtIn: boolean }[] {
    const routed = (part: string, route: ModelRoute, agent: boolean) => {
      const model = agent && route.source === 'default' ? env['JARVIS_AGENT_MODEL']?.trim() || llmConfig.fastModel : route.model;
      return { part, model, provider: route.provider === 'default' ? this.primary() : route.provider, builtIn: route.source === 'default' };
    };
    if (s.id === 'camera' || s.id === 'camera_backup') {
      const [key, builtIn] = CAMERA_KEYS[s.id];
      return [{ part: '', model: env[key]?.trim() || builtIn, provider: 'openrouter', builtIn: !env[key]?.trim() }];
    }
    if (s.id === 'conversation') return [routed('', routeFor('conversation', env), false)];
    if (s.id === 'research') return [routed('', routeFor('planning', env, 'research_agent'), true)];
    return [routed('code repair', routeFor('coding', env), false), routed('coding agent', routeFor('planning', env, 'coding_agent'), true)];
  }

  /** One model, or each part's when they differ ("X (code repair), Y (coding agent)"). */
  private describe(parts: ReturnType<ModelSelectionStore['parts']>, withProvider: boolean): string {
    const one = (p: (typeof parts)[number]) => (withProvider ? `${p.model} (${p.provider}${p.builtIn ? ', built-in' : ''})` : p.model);
    if (parts.every((p) => p.model === parts[0]!.model && p.provider === parts[0]!.provider)) return one(parts[0]!);
    return parts.map((p) => `${one(p)} for ${p.part}`).join(', ');
  }

  private defaultModel(s: SpecialistDef): string {
    const env: Env = { ...this.env };
    for (const k of s.keys) { const d = this.envDefaults.get(k); if (d === undefined) delete env[k]; else env[k] = d; }
    return this.describe(this.parts(s, env), true);
  }

  private currentModel(s: SpecialistDef): string {
    return this.describe(this.parts(s, this.env), false);
  }

  private listText(s: SpecialistDef): string {
    return (this.lists.get(s.id) ?? []).map((c) => `${c.name} (${c.id})`).join(', ') || 'none';
  }

  status(): SpecialistStatus[] {
    this.ensureLoaded();
    return SPECIALISTS.map((s) => {
      const sel = this.data.selections[s.id];
      const choice = sel ? this.choiceFor(s, sel.model) : undefined;
      const why = this.unavailable(s);
      return {
        id: s.id, label: s.label, family: FAMILY_NAME[s.family],
        defaultModel: this.defaultModel(s),
        ...(sel && choice ? { selected: { name: choice.name, id: choice.id, by: sel.by, at: sel.at } } : {}),
        current: this.currentModel(s),
        ...(why ? { unavailable: why } : {}),
        choices: [...(this.lists.get(s.id) ?? [])],
      };
    });
  }

  /** The models chosen elsewhere, shown for completeness. */
  fixedModels(): { label: string; model: string; note: string }[] {
    return [
      { label: 'Decisions and goal checks (Jev)', model: this.env['JARVIS_JEV_MODEL']?.trim() || 'typesafe/jev-1.13', note: 'fixed, set in .env as JARVIS_JEV_MODEL' },
      { label: "Gemini's backup (Qwen)", model: this.env['JARVIS_FALLBACK_MODEL']?.trim() || '(not set)', note: 'fixed, set in .env as JARVIS_FALLBACK_MODEL' },
    ];
  }

  private fixedText(): string {
    return `That model is not chosen here, sir: ${this.fixedModels().map((f) => `${f.label} uses ${f.model} (${f.note})`).join('; ')}.`;
  }
}

/** The store JARVIS uses (process.env, the data root). */
export const modelSelection = new ModelSelectionStore();

/** Applies the saved choices once at startup (core/tools/index.ts, before any model call). */
export function applySavedModelSelections(): void {
  try { modelSelection.load(); } catch (err) { console.warn(`[ModelSelection] ⚠️ Saved choices not applied: ${(err as Error).message}`); }
}
