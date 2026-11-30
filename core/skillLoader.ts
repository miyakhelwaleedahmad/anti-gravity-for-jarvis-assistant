/**
 * core/skillLoader.ts  (v2 — real AgentTool integration)
 * ─────────────────────────────────────────────────────────────────────────────
 * Scans the skills/ folder, loads each skill's description.json,
 * wraps it as an AgentTool, and registers it directly into toolRegistryV2.
 *
 * Each skill directory must contain:
 *   - description.json  { id, name, description, parameters }
 *   - skill.js          (compiled output) with a default export: SkillModule
 *
 * SkillModule shape:
 *   { execute: (args: Record<string, unknown>, signal?: AbortSignal) => Promise<string> }
 */

import * as fs from 'fs';
import * as path from 'path';
import { fileURLToPath, pathToFileURL } from 'url';
import { toolRegistryV2 } from './toolRegistryV2.js';
import type { AgentTool, ToolMeta } from './toolRegistryV2.js';
import { readTrustList, untrustedReason, type TrustList } from './skillTrust.js';

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);

export interface SkillDescription {
  id: string;
  name: string;
  description: string;
  riskLevel?: 'low' | 'medium' | 'high';
  /** Minimum permission level to dispatch this skill (JARVIS-005). Omitted = 0. */
  requiredLevel?: number;
  /** Low-risk skills only: reuse an identical call's result for 30 s. */
  cacheable?: boolean;
  /** Category, risks, effects; overrides core/toolCatalog.ts for this skill. */
  meta?: ToolMeta;
  parameters?: Record<string, {
    type: 'string' | 'number' | 'boolean' | 'object' | 'array';
    description: string;
    required?: boolean;
    enum?: string[];
  }>;
  fallbacks?: string[];
  /** { fallback: { fallbackArg: thisSkillArg } } (see AgentTool.fallbackArgs). */
  fallbackArgs?: Record<string, Record<string, string>>;
}

/** What a call says when its skill's first load is still running (spoken; short). */
export function skillStillLoading(name: string): string {
  return `${name} is still loading on this PC; ask me again in a moment.`;
}

export function isSkillStillLoading(text: string): boolean {
  return /^.+ is still loading on this PC; ask me again in a moment\.$/.test(text);
}

export interface SkillModule {
  execute(args: Record<string, unknown>, signal?: AbortSignal): Promise<string>;
}

export class SkillLoader {
  private skillsDir: string;
  private loadedCount = 0;
  private failedCount = 0;
  private metadataCache = new Map<string, SkillDescription>();
  private moduleCache = new Map<string, SkillModule>();
  /** Imports still running: a call made after a timed-out wait joins the same import. */
  private pendingImports = new Map<string, Promise<SkillModule | null>>();
  /** Phase 5: tracks skills that failed to load so callers get a clear error */
  private degradedSkills = new Set<string>();
  /**
   * Phase 5: max ms one call waits for a skill module import(). The import is
   * not cancelled and the skill is not degraded when the wait runs out: on a
   * busy PC the first load can take longer, and the next call waits for it.
   */
  private readonly IMPORT_TIMEOUT_MS = 5_000;
  /** skills/trusted-skills.json, read once per load (SEC-16). */
  private trust: TrustList | null = null;
  /** Folders refused because they are not trusted. */
  readonly refused: string[] = [];

  constructor(skillsDir: string) {
    this.skillsDir = skillsDir;
  }

  async loadSkills(): Promise<number> {
    if (!fs.existsSync(this.skillsDir)) {
      console.warn(`[SkillLoader] Skills directory not found: ${this.skillsDir}`);
      return 0;
    }

    const entries = fs.readdirSync(this.skillsDir, { withFileTypes: true });
    // Links count too: untrustedReason() refuses them with a reason.
    const subDirs = entries.filter(e => e.isDirectory() || e.isSymbolicLink()).map(e => path.join(this.skillsDir, e.name));
    this.trust = readTrustList(this.skillsDir);

    await Promise.all(subDirs.map(dirPath => this.loadSkillFromDirectory(dirPath)));

    if (this.refused.length > 0) {
      console.warn(`[SkillLoader] ⛔ ${this.refused.length} skill folder(s) not trusted, not loaded: ${this.refused.join(', ')}.`);
    }
    if (this.failedCount > 0) {
      console.warn(`[SkillLoader] ⚠️  ${this.failedCount} skill(s) failed to load and are marked degraded.`);
    }
    console.log(`[SkillLoader] ✅ Loaded ${this.loadedCount} skill(s) into ToolRegistry.`);
    return this.loadedCount;
  }

  private async loadSkillFromDirectory(dirPath: string): Promise<void> {
    const descPath = path.join(dirPath, 'description.json');

    if (!fs.existsSync(descPath)) return;

    // SEC-16: only folders the owner trusts become tools (core/skillTrust.ts).
    const distrust = untrustedReason(this.skillsDir, dirPath, this.trust);
    if (distrust) {
      console.warn(`[SkillLoader] ⛔ Skill folder "${path.basename(dirPath)}" not loaded: ${distrust}`);
      this.refused.push(path.basename(dirPath));
      return;
    }

    let desc: SkillDescription;
    if (this.metadataCache.has(descPath)) {
      desc = this.metadataCache.get(descPath)!;
    } else {
      try {
        const raw = fs.readFileSync(descPath, 'utf-8');
        desc = JSON.parse(raw);
        if (!desc.id || !desc.name) {
          console.warn(`[SkillLoader] Skipping ${dirPath}: description.json missing 'id' or 'name'`);
          return;
        }
        this.metadataCache.set(descPath, desc);
      } catch (err) {
        console.error(`[SkillLoader] Failed to parse description.json in ${dirPath}:`, err);
        return;
      }
    }

    // Determine target module file path
    const jsPath = path.join(dirPath, 'skill.js');
    const tsPath = path.join(dirPath, 'skill.ts');
    let targetPathToImport = '';

    const isTypeScriptMode = process.execArgv.some(arg => arg.includes('ts-node') || arg.includes('tsx')) || 
                             process.argv[1]?.endsWith('.ts') || 
                             import.meta.url.endsWith('.ts');

    if (isTypeScriptMode && fs.existsSync(tsPath)) {
      targetPathToImport = tsPath;
    } else if (fs.existsSync(jsPath)) {
      targetPathToImport = jsPath;
    } else if (fs.existsSync(tsPath)) {
      targetPathToImport = tsPath;
    } else {
      console.warn(`[SkillLoader] ${desc.name}: no skill.js or skill.ts found in ${dirPath}. Skipping.`);
      return;
    }

    // Lazy load handler function with Phase 5 import timeout
    const skillName = desc.name;
    // One import per module. Only a module that fails to load or has no
    // execute() is degraded; a slow one is not.
    const startImport = (): Promise<SkillModule | null> => {
      const pending = (async (): Promise<SkillModule | null> => {
        let mod: any;
        try {
          mod = await import(pathToFileURL(targetPathToImport).href);
        } catch (err) {
          console.warn(`[SkillLoader] ${skillName}: failed to import skill module:`, err);
          this.degradedSkills.add(skillName);
          return null;
        }

        let skillModule: SkillModule | null = null;
        if (typeof mod?.default?.execute === 'function') {
          skillModule = mod.default as SkillModule;
        } else if (typeof mod?.execute === 'function') {
          skillModule = mod as SkillModule;
        }
        if (skillModule) {
          this.moduleCache.set(targetPathToImport, skillModule);
          return skillModule;
        }
        console.warn(`[SkillLoader] ${skillName}: module loaded but missing execute() export.`);
        this.degradedSkills.add(skillName);
        return null;
      })().finally(() => this.pendingImports.delete(targetPathToImport));
      this.pendingImports.set(targetPathToImport, pending);
      return pending;
    };
    const getOrImportModule = async (): Promise<SkillModule | null | 'loading'> => {
      const cached = this.moduleCache.get(targetPathToImport);
      if (cached) return cached;

      // Phase 5: race the import against a timeout so a call never hangs on it
      const pending = this.pendingImports.get(targetPathToImport) ?? startImport();
      let timer: ReturnType<typeof setTimeout> | undefined;
      const waitedOut = new Promise<'loading'>((resolve) => {
        timer = setTimeout(() => resolve('loading'), this.IMPORT_TIMEOUT_MS);
      });
      try {
        const mod = await Promise.race([pending, waitedOut]);
        if (mod === 'loading') {
          console.warn(`[SkillLoader] ${skillName}: still loading after ${this.IMPORT_TIMEOUT_MS} ms; the load goes on and the next call waits for it.`);
        }
        return mod;
      } finally {
        clearTimeout(timer);
      }
    };

    // Phase 5: capture degradedSkills by closure reference (execute() has its own `this`)
    const degradedSkillsRef = this.degradedSkills;

    // Build AgentTool from description with lazy module resolution
    const tool: AgentTool = {
      name: desc.id,
      description: desc.description || desc.name,
      riskLevel: desc.riskLevel ?? 'medium',
      ...(typeof desc.requiredLevel === 'number' ? { requiredLevel: desc.requiredLevel } : {}),
      ...(desc.cacheable === true ? { cacheable: true } : {}),
      ...(desc.meta ? { meta: desc.meta } : {}),
      inputSchema: Object.fromEntries(
        Object.entries(desc.parameters ?? {}).map(([key, p]) => [
          key,
          {
            type: p.type,
            description: p.description,
            required: p.required ?? false,
            // The allowed actions: without them the model saw only free text
            // and guessed action names the skill does not have.
            ...(Array.isArray(p.enum) && p.enum.length > 0 ? { enum: p.enum } : {}),
          },
        ])
      ),
      fallbacks: desc.fallbacks ?? [],
      ...(desc.fallbackArgs ? { fallbackArgs: desc.fallbackArgs } : {}),

      async execute(args: Record<string, unknown>, signal?: AbortSignal): Promise<string> {
        // Phase 5: fast-fail for degraded skills
        if (degradedSkillsRef.has(skillName)) {
          return `Error: Skill "${skillName}" is degraded and cannot execute. Check logs for import errors.`;
        }
        const mod = await getOrImportModule();
        if (mod === 'loading') {
          // Short, so a voice reply can say it (core/orchestrator.ts failureReply).
          return JSON.stringify({ success: false, error: skillStillLoading(desc.name) });
        }
        if (!mod) {
          return `Error: Skill "${desc.name}" module could not be loaded.`;
        }
        return mod.execute(args, signal);
      },
    };

    try {
      toolRegistryV2.register(tool);
    } catch (err) {
      // Refused by the registry (a fallback riskier than the skill, SEC-09):
      // this skill is not loaded; the others are.
      console.error(`[SkillLoader] ${desc.name} not loaded: ${err instanceof Error ? err.message : String(err)}`);
      return;
    }
    this.loadedCount++;
  }

  /** Phase 5: check if a skill is degraded by name */
  private _isSkillDegraded(name: string): boolean {
    return this.degradedSkills.has(name);
  }

  /** Phase 5: returns a summary of skill health */
  getHealthSummary(): { loaded: number; failed: number; degraded: string[] } {
    return {
      loaded: this.loadedCount,
      failed: this.failedCount,
      degraded: [...this.degradedSkills],
    };
  }
}
