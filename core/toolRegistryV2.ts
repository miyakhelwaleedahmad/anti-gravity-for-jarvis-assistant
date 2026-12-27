/**
 * core/toolRegistryV2.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * Advanced modular tool registry with schema validation, fallback chains,
 * and structured ToolResult outputs.
 *
 * Replaces:
 *   - core/toolRegistry.ts       (static OpenAI definitions only)
 *   - core/toolExecutor.ts       (hard-coded switch/case)
 *   - execution/toolExecutor.ts  (cache wrapper with switch/case)
 *
 * Usage:
 *   // Register a tool
 *   toolRegistryV2.register(myTool);
 *
 *   // Execute with full validation + fallback handling
 *   const result = await toolRegistryV2.execute('web_search', { query: 'TypeScript' });
 *
 *   // Get OpenAI-compatible definitions for LLM context
 *   const defs = toolRegistryV2.getLLMDefinitions();
 */

// ─── Types ────────────────────────────────────────────────────────────────────

import { toolExecutionSandbox } from './toolExecutionSandbox.js';
import { permissionSession } from '../control/permissionSession.js';
import { securityAuditLogger } from '../security/securityAuditLogger.js';
import { TOOL_CATALOG, deriveMeta } from './toolCatalog.js';
import { assessRisk, callLabel, decide, level2Policy, type RiskAssessment, type RiskDecision } from '../security/riskEngine.js';
import { approvalGate } from '../security/approvalGate.js';
import { currentApproval, isSameCall, runApproved, withoutApproval, type ApprovedCall } from '../security/approvalScope.js';
import { runsWithoutAsking } from '../security/ownerTrust.js';
import { getAgentIds, getAgentPath, getGoalContext, getRepairReason, getRequestSource, getRequestText } from './traceContext.js';
import { buildApprovalRequest } from '../security/approvalRequest.js';
import { redact, redactDeep } from '../security/redactor.js';
import { verifyCall, type Verification, type Verifier } from './verifiers.js';
import { healthLedger, isToolFault, LEDGER_PIPELINES } from '../monitoring/healthLedger.js';
import { recordFailure } from './issueStore.js';
import { unmetRequirement, type Requirement } from './capabilities.js';
import type { FailureSignature } from './failureSignature.js';
import { isOutcomeUnknown } from './outcomeUnknown.js';

/** Execution risk: drives sandboxing, caching and queueing (not permissions). */
export type RiskLevel = 'low' | 'medium' | 'high';

// ─── Capability metadata (docs/upgrade/TOOL_REGISTRY.md) ─────────────────────

export type ToolCategory =
  | 'OBSERVATION' | 'BROWSER' | 'COMPUTER' | 'FILESYSTEM' | 'TERMINAL' | 'DEVELOPMENT'
  | 'NETWORK' | 'COMMUNICATION' | 'SCHEDULING' | 'MEMORY' | 'SYSTEM';

/** Display order of categories. */
export const TOOL_CATEGORIES: readonly ToolCategory[] = [
  'OBSERVATION', 'BROWSER', 'COMPUTER', 'FILESYSTEM', 'TERMINAL', 'DEVELOPMENT',
  'NETWORK', 'COMMUNICATION', 'SCHEDULING', 'MEMORY', 'SYSTEM',
];

/** Risk of one call: 0 observe, 1 low, 2 moderate, 3 high, 4 critical (docs/upgrade/PERMISSION_MODEL.md). */
export type RiskTier = 0 | 1 | 2 | 3 | 4;
export type Reversibility = 'yes' | 'partial' | 'no';
/** `query`: sends data out to get information; `change`: changes something outside the PC. */
export type ExternalEffect = 'none' | 'query' | 'change';
/** Derived from risk: 0–1 none, 2 by the user's policy, 3–4 always. */
export type ApprovalNeed = 'none' | 'policy' | 'required';

export interface ActionMeta {
  risk: RiskTier;
  reversible?: Reversibility;
  /** Expected effect, shown in approval requests. */
  effect?: string;
}

export interface ToolMeta {
  category: ToolCategory;
  /** For tools with actions: the highest action risk. */
  risk: RiskTier;
  reversible: Reversibility;
  external: ExternalEffect;
  effect: string;
  output: { format: 'text' | 'json'; description: string };
  /** Per value of the tool's `action` argument. */
  actions?: Record<string, ActionMeta>;
  /** What the tool needs to run at all (phase A5e, TRA-09): core/capabilities.ts. */
  requires?: readonly Requirement[];
}

export interface CapabilityEntry {
  name: string;
  summary: string;
  /** Lowest and highest risk over the tool's actions. */
  risk: [RiskTier, RiskTier];
  approval: ApprovalNeed;
  reversible: Reversibility;
  external: ExternalEffect;
  actions?: string[];
  /** Whether it can run on this computer (phase A5e), and why not. */
  available: boolean;
  unavailableBecause?: string;
}

export interface CapabilityGroup {
  category: ToolCategory;
  tools: CapabilityEntry[];
}

export function approvalNeedFor(risk: RiskTier): ApprovalNeed {
  return risk >= 3 ? 'required' : risk === 2 ? 'policy' : 'none';
}

export interface ToolSchemaProperty {
  type: 'string' | 'number' | 'boolean' | 'object' | 'array';
  description: string;
  required: boolean;
  enum?: string[];
}

export interface ToolResult {
  success: boolean;
  output: string;
  error?: string;
  tool: string;
  durationMs: number;
  fromFallback?: string;
  fromCache?: boolean;
  /** Phase 5: which retry attempt produced this result (0 = first attempt) */
  attemptNumber?: number;
  /** P5: the check of the call's real effect (core/verifiers.ts). */
  verification?: Verification;
  /**
   * A failed check (VERIFICATION_FAILED): the tool's own output as it returned it (already redacted, step 4 of
   * execute), kept because `output` then holds one sentence (A9, owner-approved 2026-12-19).
   */
  details?: string;
}

/**
 * Phase 5: Per-tool retry policy.
 * Overrides registry defaults for individual tools.
 */
export interface RetryPolicy {
  /** Max retry attempts after initial failure (default: 2) */
  maxRetries: number;
  /** Base delay in ms between retries — doubled per attempt (exponential backoff) */
  baseDelayMs: number;
  /** If true, do NOT retry on AbortError/timeout (default: true) */
  skipRetryOnTimeout: boolean;
}

export interface AgentTool {
  name: string;
  description: string;
  riskLevel: RiskLevel;
  /**
   * The tool may ask the owner a question while it runs (approvalGate): it runs
   * under the sandbox's pausable call budget even when its risk is low, so the
   * question does not count against its time, and a stopped call withdraws it
   * (review INDEPENDENT_REVIEW_SAVE_RELATION_CONFIRM.md M-2).
   */
  asksOwner?: boolean;
  /** The time this call needs, in ms, when its risk level's budget is too short for it (core/toolExecutionSandbox.ts). */
  timeNeededMs?(args: Record<string, unknown>): number | undefined;
  /**
   * Minimum permission level required to dispatch this tool (JARVIS-005).
   *
   * Enforced by `execute()` before any dispatch, as defence in depth — the
   * fine-grained checks inside `control/*` remain the primary authority and are
   * deliberately NOT removed.
   *
   * Omitted means "no dispatch-layer requirement" (level 0). It is NOT derived
   * from `riskLevel`, because that mapping is unsafe in this codebase:
   *   - `enable_full_control_session` is riskLevel 'high' but is the very tool
   *     that grants level 2, so requiring level 2 to run it deadlocks elevation;
   *   - `open_app` is 'medium' and must stay usable at the default level 0;
   *   - `run_command` is 'high' and legitimately serves allow-listed developer
   *     commands at level 0.
   * Tools that need a floor declare one explicitly instead.
   */
  requiredLevel?: number;
  inputSchema: Record<string, ToolSchemaProperty>;
  fallbacks: string[];
  /**
   * How a fallback gets an argument the primary calls by another name:
   * { fallback: { fallbackArg: primaryArg } }, e.g. deep_search's
   * { web_search: { query: 'topic' } }. An argument the call already has is kept.
   */
  fallbackArgs?: Record<string, Record<string, string>>;
  /**
   * Low-risk tools only: identical calls within 30 s reuse the last result.
   * Opt-in, because most low-risk tools read state that changes ("is notepad
   * open?") or act ("disable full control"), and a cached answer is wrong
   * for them.
   */
  cacheable?: boolean;
  /** Phase 5: optional per-tool retry policy (overrides registry default) */
  retryPolicy?: Partial<RetryPolicy>;
  /**
   * Category, risk per action, reversibility, external effect, output. Taken
   * from core/toolCatalog.ts at registration unless the tool declares it.
   */
  meta?: ToolMeta;
  /**
   * P5: a check of the call's real effect, run after a reported success.
   * Without one, core/verifiers.ts has the check or the reason there is none.
   */
  verify?: Verifier;
  execute(args: Record<string, unknown>, signal?: AbortSignal): Promise<string>;
}

/**
 * Phase 5: Per-tool health and metrics tracking.
 */
export interface ToolMetrics {
  tool: string;
  totalCalls: number;
  successCount: number;
  failureCount: number;
  /** Running average execution duration in ms */
  avgDurationMs: number;
  /** Consecutive failure count — resets on any success */
  consecutiveFailures: number;
  /** True if the tool has been automatically degraded due to repeated failures */
  degraded: boolean;
  lastFailureReason?: string;
  lastSuccessAt?: number;
  lastFailureAt?: number;
}

/** Phase 5: Execution history entry */
export interface ExecutionRecord {
  tool: string;
  args: Record<string, unknown>;
  success: boolean;
  durationMs: number;
  error?: string;
  attemptNumber: number;
  timestamp: number;
}

// OpenAI-compatible definition shape (used in LLM API calls)
export interface LLMToolDefinition {
  type: 'function';
  function: {
    name: string;
    description: string;
    parameters: {
      type: 'object';
      properties: Record<string, { type: string; description: string; enum?: string[] }>;
      required: string[];
    };
  };
}

/**
 * open_app and the control_* skills answer with JSON carrying their own
 * "success" field. Only "Error:"-prefixed text used to count as a failure, so
 * a refused or failed action was reported as done ("Opening paint, sir.").
 */
export function reportedFailure(output: string): { failed: boolean; reason?: string } {
  const text = output.trimStart();
  if (!text.startsWith('{')) return { failed: false };
  try {
    const parsed = JSON.parse(text);
    if (parsed && typeof parsed === 'object' && parsed.success === false) {
      const reason = typeof parsed.error === 'string' && parsed.error.trim() ? parsed.error.trim() : undefined;
      return reason ? { failed: true, reason } : { failed: true };
    }
  } catch {
    // Not JSON: judged by the text prefix as before.
  }
  return { failed: false };
}

// ─── Tool Registry V2 ─────────────────────────────────────────────────────────

/** Calls per tool per minute at risk level 0–4 (JARVIS_TOOL_RATE_LIMITS overrides; 0 = no limit). */
const DEFAULT_RATE_LIMITS = [120, 60, 20, 10, 10] as const;
const RATE_WINDOW_MS = 60_000;

export function rateLimitFor(level: number, env: Record<string, string | undefined> = process.env): number {
  const configured = (env['JARVIS_TOOL_RATE_LIMITS'] ?? '').split(',').map((v) => v.trim());
  const value = Number(configured[level]);
  if (configured[level] !== undefined && configured[level] !== '' && Number.isFinite(value) && value >= 0) return value;
  return DEFAULT_RATE_LIMITS[Math.max(0, Math.min(4, level))] ?? 10;
}

/** A tool result with credentials replaced in what it says. */
function redactResult(result: ToolResult): ToolResult {
  const output = redact(result.output);
  const error = result.error === undefined ? undefined : redact(result.error);
  if (output === result.output && error === result.error) return result;
  return { ...result, output, ...(error !== undefined ? { error } : {}) };
}

export class ToolRegistryV2 {
  private tools = new Map<string, AgentTool>();
  /** Tools registered without catalogue or declared metadata. */
  private _derivedMeta = new Set<string>();
  private resultCache = new Map<string, { result: string; expiresAt: number }>();
  private readonly CACHE_TTL_MS = 30_000;
  private readonly EXECUTION_TIMEOUT_MS = 25_000;
  private executionQueue = Promise.resolve<any>(null);

  private _llmDefCache: LLMToolDefinition[] | null = null;
  private _singleDefMap = new Map<string, { def: LLMToolDefinition; tokens: number }>();

  // Phase 5 additions
  private _metrics = new Map<string, ToolMetrics>();
  /** Execution history ring buffer (max 200 entries) */
  private _history: ExecutionRecord[] = [];
  /** Per tool, the signature and issue of its latest faulty call (core/issueStore.ts). */
  private _lastFault = new Map<string, { signature: FailureSignature; issueId: string; at: number }>();
  /** When each tool was last dispatched, for the per-minute limits. */
  private _callTimes = new Map<string, number[]>();
  private readonly HISTORY_MAX = 200;
  /** Consecutive failures before a tool is auto-degraded */
  private readonly DEGRADE_THRESHOLD = 5;
  /** Default retry policy for all tools (can be overridden per-tool) */
  private readonly DEFAULT_RETRY: RetryPolicy = {
    maxRetries: 2,
    baseDelayMs: 500,
    skipRetryOnTimeout: true,
  };

  // ── Registration ──────────────────────────────────────────────────────────

  register(tool: AgentTool): void {
    if (this.tools.has(tool.name)) {
      const existing = this.tools.get(tool.name);
      if (existing === tool) {
        return; // Exact duplicate reference, skip
      }
      // If description and schema are identical, skip overwriting
      if (existing && existing.description === tool.description && JSON.stringify(existing.inputSchema) === JSON.stringify(tool.inputSchema)) {
        return;
      }
      console.log(`[ToolRegistry] Updating registered tool: "${tool.name}"`);
    }
    // JARVIS-005: a high-risk tool with no declared floor is authorised only by
    // whatever controller it happens to call. That is the gap P1-04 describes,
    // so make it visible at registration rather than leaving it implicit.
    if (tool.riskLevel === 'high' && typeof tool.requiredLevel !== 'number') {
      console.warn(
        `[ToolRegistry] ⚠️  High-risk tool "${tool.name}" declares no requiredLevel — ` +
        'dispatch-layer authorization is not enforced for it; it relies entirely on ' +
        'its own controller checks.',
      );
    }

    // Category, risks and effects. A tool the catalogue does not know gets
    // derived defaults (never risk 0) and a warning.
    this._derivedMeta.delete(tool.name);
    if (!tool.meta) {
      const catalogued = TOOL_CATALOG[tool.name];
      if (catalogued) {
        tool.meta = catalogued;
      } else {
        tool.meta = deriveMeta(tool);
        this._derivedMeta.add(tool.name);
        console.warn(
          `[ToolRegistry] ⚠️  Tool "${tool.name}" has no metadata in core/toolCatalog.ts — ` +
          `using derived defaults (risk ${tool.meta.risk}).`,
        );
      }
    }

    // SEC-09: a fallback runs with the primary's arguments, after the primary's
    // checks. One riskier than its primary is refused here.
    this.checkFallbackRisk(tool);

    this.tools.set(tool.name, tool);
    this._llmDefCache = null; // Invalidate cached definitions

    // Pre-build single tool definition & pre-compute estimated tokens
    const def: LLMToolDefinition = {
      type: 'function' as const,
      function: {
        name: tool.name,
        description: tool.description,
        parameters: {
          type: 'object' as const,
          properties: Object.fromEntries(
            Object.entries(tool.inputSchema).map(([key, prop]) => [
              key,
              {
                type: prop.type,
                description: prop.description,
                ...(prop.enum ? { enum: prop.enum } : {}),
              },
            ])
          ),
          required: Object.entries(tool.inputSchema)
            .filter(([, prop]) => prop.required)
            .map(([key]) => key),
        },
      },
    };

    const estTokens = Math.ceil(JSON.stringify(def).length / 4);
    this._singleDefMap.set(tool.name, { def, tokens: estTokens });

    for (const fallback of tool.fallbacks) {
      if (!this.tools.has(fallback)) {
        console.warn(`[ToolRegistry] ⚠️  Tool "${tool.name}" declares fallback "${fallback}" which is not yet registered.`);
      }
    }

    // Debug log only if explicitly enabled
    if (process.env.JARVIS_VERBOSE_LOGS === 'true') {
      console.log(`[ToolRegistry] Registered: "${tool.name}" [risk: ${tool.riskLevel}]`);
    }
  }

  registerMany(tools: AgentTool[]): void {
    for (const tool of tools) {
      this.register(tool);
    }
    console.log(`[ToolRegistry] ✅ Registered ${tools.length} tool(s) into registry.`);
  }

  get(name: string): AgentTool | undefined {
    return this.tools.get(name);
  }

  getAll(): AgentTool[] {
    return [...this.tools.values()];
  }

  has(name: string): boolean {
    return this.tools.has(name);
  }

  names(): string[] {
    return [...this.tools.keys()];
  }

  // ── Capabilities ──────────────────────────────────────────────────────────

  getMeta(name: string): ToolMeta | undefined {
    return this.tools.get(name)?.meta;
  }

  /** Whether repeating this call after a thrown error cannot do anything twice (REL-06). */
  safeToRepeat(tool: AgentTool, args: Record<string, unknown>): boolean {
    const meta = tool.meta;
    if (!meta) return false;
    const risk = this.riskOf(tool.name, args);
    // Reads the PC, or only sends a query out (a web search): nothing changes.
    return risk === 0 || (meta.external === 'query' && risk <= 1);
  }

  /** A tool's highest risk over all its actions (4 without metadata). */
  private maxRiskOf(tool: AgentTool | undefined): number {
    const meta = tool?.meta;
    if (!meta) return 4;
    const risks = meta.actions ? [meta.risk, ...Object.values(meta.actions).map((a) => a.risk)] : [meta.risk];
    const max = Math.max(...risks);
    return meta.external === 'change' ? Math.max(2, max) : max;
  }

  /**
   * Throws when `tool` is a fallback riskier than a primary that names it, or
   * names a fallback riskier than itself: higher highest risk, or a higher
   * permission floor. Either may be registered first.
   */
  private checkFallbackRisk(tool: AgentTool): void {
    const pairs: Array<[AgentTool, AgentTool]> = [];
    for (const name of tool.fallbacks ?? []) {
      const fallback = this.tools.get(name);
      if (fallback) pairs.push([tool, fallback]);
    }
    for (const other of this.tools.values()) {
      if (other.name !== tool.name && other.fallbacks?.includes(tool.name)) pairs.push([other, tool]);
    }
    for (const [primary, fallback] of pairs) {
      const riskier = this.maxRiskOf(fallback) > this.maxRiskOf(primary);
      const higherFloor = (fallback.requiredLevel ?? 0) > (primary.requiredLevel ?? 0);
      if (riskier || higherFloor) {
        throw new Error(
          `Tool "${primary.name}" cannot fall back to "${fallback.name}": the fallback is riskier ` +
          `(risk ${this.maxRiskOf(fallback)} vs ${this.maxRiskOf(primary)}, permission level ` +
          `${fallback.requiredLevel ?? 0} vs ${primary.requiredLevel ?? 0}) and would run without its own checks.`,
        );
      }
    }
  }

  /**
   * Whether a fallback may run for this call: its risk for these arguments is
   * no higher than the level the call was cleared at (SEC-09).
   */
  private fallbackAllowed(primary: AgentTool, name: string, args: Record<string, unknown>, level: number): boolean {
    const fallback = this.tools.get(name);
    if (!fallback) return false;
    try {
      const fbLevel = assessRisk({ tool: name, args, baseRisk: this.riskOf(name, args) }).level;
      if (fbLevel <= level && (fallback.requiredLevel ?? 0) <= (primary.requiredLevel ?? 0)) return true;
      console.warn(`[ToolRegistry] ⛔ Fallback "${name}" for "${primary.name}" is level ${fbLevel} for this call (cleared at ${level}) — not used.`);
    } catch (err) {
      console.warn(`[ToolRegistry] ⛔ Fallback "${name}" for "${primary.name}": risk check failed (${err instanceof Error ? err.message : String(err)}) — not used.`);
    }
    return false;
  }

  /** True when this call's arguments give the fallback every argument it requires; otherwise the reason goes to `skipped`. */
  private fallbackHasArgs(primary: AgentTool, name: string, args: Record<string, unknown>, skipped: string[]): boolean {
    const fallback = this.tools.get(name);
    if (!fallback) return true;   // reported as "not registered" where the chain runs
    const missing = this.validateArgs(fallback, args);
    if (missing === null) return true;
    skipped.push(`[ToolRegistry] Fallback "${name}" for "${primary.name}" not used: ${missing}.`);
    return false;
  }

  /** This call's arguments for a fallback: the primary's, plus any the primary's fallbackArgs map (kept when already given). */
  private argsForFallback(primary: AgentTool, name: string, args: Record<string, unknown>): Record<string, unknown> {
    const map = primary.fallbackArgs?.[name];
    if (!map) return args;
    const out: Record<string, unknown> = { ...args };
    for (const [target, source] of Object.entries(map)) {
      if (out[target] === undefined && args[source] !== undefined) out[target] = args[source];
    }
    return out;
  }

  /** Tools registered with derived metadata because the catalogue has no entry. */
  derivedMetaTools(): string[] {
    return [...this._derivedMeta];
  }

  /**
   * Risk of one call. For a tool with actions, the requested action's risk; an
   * unknown or missing action gets the tool's highest risk, never a lower one.
   * An unregistered tool is 4.
   */
  riskOf(name: string, args: Record<string, unknown> = {}): RiskTier {
    const meta = this.getMeta(name);
    if (!meta) return 4;
    const action = typeof args['action'] === 'string' ? args['action'].toLowerCase() : '';
    const risk = meta.actions ? meta.actions[action]?.risk ?? meta.risk : meta.risk;
    // Changing something outside the PC (sending, posting) is never below 2.
    return meta.external === 'change' ? (Math.max(2, risk) as RiskTier) : risk;
  }

  /** What JARVIS can do, grouped by category, optionally filtered. */
  describeCapabilities(filter: { category?: string; maxRisk?: number } = {}): CapabilityGroup[] {
    const wanted = filter.category?.trim().toUpperCase();
    const groups = new Map<ToolCategory, CapabilityEntry[]>();
    for (const tool of this.tools.values()) {
      const meta = tool.meta;
      if (!meta || (wanted && meta.category !== wanted)) continue;
      const risks = meta.actions ? Object.values(meta.actions).map((a) => a.risk) : [meta.risk];
      const min = Math.min(...risks) as RiskTier;
      const max = Math.max(...risks) as RiskTier;
      if (filter.maxRisk !== undefined && min > filter.maxRisk) continue;
      const entries = groups.get(meta.category) ?? [];
      const unmet = unmetRequirement(tool.name, meta.requires);
      entries.push({
        name: tool.name,
        summary: meta.effect,
        risk: [min, max],
        approval: approvalNeedFor(max),
        reversible: meta.reversible,
        external: meta.external,
        ...(meta.actions ? { actions: Object.keys(meta.actions) } : {}),
        available: !unmet,
        ...(unmet ? { unavailableBecause: unmet } : {}),
      });
      groups.set(meta.category, entries);
    }
    return TOOL_CATEGORIES
      .filter((category) => groups.has(category))
      .map((category) => ({
        category,
        tools: groups.get(category)!.sort((a, b) => a.name.localeCompare(b.name)),
      }));
  }

  /** Why a registered tool cannot run on this computer, or undefined when it can (phase A5e). */
  unavailableBecause(name: string): string | undefined {
    const tool = this.tools.get(name);
    return tool ? unmetRequirement(name, tool.meta?.requires) : undefined;
  }

  /** One line per category with its tools, e.g. for the console. */
  capabilitySummary(): string {
    return this.describeCapabilities()
      .map((group) => `${group.category}: ${group.tools.map((t) => t.name).join(', ')}`)
      .join('\n');
  }

  // ── LLM Definitions ───────────────────────────────────────────────────────

  /**
   * Returns OpenAI-compatible tool definitions to pass in LLM API calls.
   * Cached per tool for maximum planning performance.
   */
  getLLMDefinitions(toolNames?: string[]): LLMToolDefinition[] {
    if (toolNames && toolNames.length > 0) {
      const defs: LLMToolDefinition[] = [];
      for (const name of toolNames) {
        const cached = this._singleDefMap.get(name);
        if (cached) defs.push(cached.def);
      }
      return defs;
    }

    if (this._llmDefCache) {
      return this._llmDefCache;
    }

    const defs: LLMToolDefinition[] = [];
    for (const entry of this._singleDefMap.values()) {
      defs.push(entry.def);
    }

    this._llmDefCache = defs;
    return defs;
  }

  /**
   * Fast token estimation for selected tools without JSON.stringify overhead.
   */
  getToolTokensEstimate(toolNames?: string[]): number {
    if (toolNames && toolNames.length > 0) {
      let total = 0;
      for (const name of toolNames) {
        const cached = this._singleDefMap.get(name);
        if (cached) total += cached.tokens;
      }
      return total;
    }

    let total = 0;
    for (const entry of this._singleDefMap.values()) {
      total += entry.tokens;
    }
    return total;
  }

  // ── Validation ────────────────────────────────────────────────────────────

  private validateArgs(
    tool: AgentTool,
    args: Record<string, unknown>
  ): string | null {
    for (const [key, schema] of Object.entries(tool.inputSchema)) {
      if (schema.required && !(key in args)) {
        return `Missing required argument: "${key}"`;
      }
      if (key in args) {
        const val = args[key];
        const actualType = Array.isArray(val) ? 'array' : typeof val;
        if (actualType !== schema.type) {
          return `Argument "${key}" expects type "${schema.type}" but got "${actualType}"`;
        }
        // Skills lower-case the value themselves, so "Close" is accepted as "close".
        if (schema.enum && typeof val === 'string' && !schema.enum.some((e) => e.toLowerCase() === val.toLowerCase())) {
          return `Argument "${key}" must be one of: ${schema.enum.join(', ')}`;
        }
      }
    }
    return null; // valid
  }

  // ── Cache ─────────────────────────────────────────────────────────────────

  private isCacheable(tool: AgentTool): boolean {
    return tool.cacheable === true && tool.riskLevel === 'low';
  }

  private getCacheKey(name: string, args: Record<string, unknown>): string {
    return `${name}::${JSON.stringify(args)}`;
  }

  private getFromCache(name: string, args: Record<string, unknown>): string | null {
    const key = this.getCacheKey(name, args);
    const entry = this.resultCache.get(key);
    if (!entry) return null;
    if (Date.now() > entry.expiresAt) {
      this.resultCache.delete(key);
      return null;
    }
    return entry.result;
  }

  private setCache(name: string, args: Record<string, unknown>, result: string): void {
    const key = this.getCacheKey(name, args);
    this.resultCache.set(key, { result, expiresAt: Date.now() + this.CACHE_TTL_MS });
  }

  // ── Execution ─────────────────────────────────────────────────────────────

  /**
   * Execute a tool by name.
   * Pipeline:
   *   1. Tool exists check
   *   2. Schema validation
   *   3. Cache lookup
   *   4. Execute with AbortSignal + timeout
   *   5. On failure: try fallback tools in order
   *   6. Return structured ToolResult
   */
  async execute(
    name: string,
    args: Record<string, unknown>,
    externalSignal?: AbortSignal
  ): Promise<ToolResult> {
    // A different call made from inside an approved one (a skill calling the
    // registry) does not run under that approval: no level grant, and it asks
    // for its own (SEC-08).
    const outer = currentApproval();
    if (outer && !isSameCall(outer, name, args)) {
      return withoutApproval(() => this.execute(name, args, externalSignal));
    }
    const start = Date.now();

    // 1. Tool exists?
    const tool = this.tools.get(name);
    if (!tool) {
      return {
        success: false,
        output: `Tool "${name}" is not registered. Available: ${this.names().join(', ')}`,
        error: `Unknown tool: ${name}`,
        tool: name,
        durationMs: Date.now() - start,
      };
    }

    // 1b. Can it run on this computer at all (phase A5e, TRA-09)? Refused before
    // the approval and permission checks, so nothing is asked for a call that
    // cannot run. RISK_REFUSED and the usual refusal wording, so it is final
    // (not retried), spoken with its reason, and not counted as a tool fault.
    const unmet = this.unavailableBecause(name);
    if (unmet) {
      console.log(`[ToolRegistry] ⛔ Not available here: ${unmet}.`);
      return {
        success: false,
        output: `Refused by safety policy: ${unmet}.`,
        error: 'RISK_REFUSED',
        tool: name,
        durationMs: Date.now() - start,
      };
    }

    // 2. Authorization gate (JARVIS-005).
    // Runs before schema validation, so an unauthorized caller gets
    // PERMISSION_DENIED rather than learning the tool's argument schema from a
    // validation error. Also before the cache, so a denied call is never served
    // a cached result, and before dispatch, so a tool that does not route
    // through a control/* controller still inherits a gate.
    let belowFloor = false;
    if (typeof tool.requiredLevel === 'number' && tool.requiredLevel > 0) {
      if (!permissionSession.checkPermission(tool.requiredLevel, name)) {
        // Policy `ask`: an approval can stand in for full control mode, so the
        // risk engine below decides — still before anything runs.
        if (level2Policy() !== 'session' && tool.requiredLevel <= 2) {
          belowFloor = true;
        } else {
          securityAuditLogger.denied(
            name,
            'HIGH_RISK',
            `Dispatch denied: requires permission level ${tool.requiredLevel}`,
            name,
          );
          return {
            success: false,
            output:
              `Tool "${name}" requires permission level ${tool.requiredLevel}. ` +
              'Enable a full-control session first, sir.',
            error: 'PERMISSION_DENIED',
            tool: name,
            durationMs: Date.now() - start,
          };
        }
      }
    }

    // 3. Schema validation
    const validationError = this.validateArgs(tool, args);
    if (validationError) {
      return {
        success: false,
        output: `Invalid arguments for tool "${name}": ${validationError}`,
        error: validationError,
        tool: name,
        durationMs: Date.now() - start,
      };
    }

    // Check abort signal first
    if (externalSignal?.aborted) {
      return {
        success: false,
        output: `Execution of tool "${name}" was aborted: Error: ABORTED`,
        error: 'ABORTED',
        tool: name,
        durationMs: Date.now() - start,
      };
    }

    // 3b. Risk engine (docs/upgrade/PERMISSION_MODEL.md): run, ask, or refuse
    // this concrete call. It runs after the checks above and never lets
    // through what they refuse.
    let assessment: RiskAssessment;
    let decision: RiskDecision;
    try {
      assessment = assessRisk({ tool: name, args, baseRisk: this.riskOf(name, args) });
      decision = decide(assessment, {
        sessionLevel: permissionSession.getCurrentLevel(),
        policy: level2Policy(),
        floor: belowFloor ? tool.requiredLevel : 0,
        trusted: level2Policy() === 'trust' && runsWithoutAsking({
          tool: name, args, request: getRequestText(),
          direct: !!getRequestSource() && !getAgentPath() && !getGoalContext() && !getRepairReason(),
        }, assessment),
      });
    } catch (err) {
      // Fail closed: a call whose risk cannot be assessed does not run.
      const message = `Refused by safety policy: the risk check failed (${err instanceof Error ? err.message : String(err)}).`;
      console.error(`[ToolRegistry] ⛔ ${message}`);
      securityAuditLogger.denied(name, 'LEVEL_4', message, name);
      return { success: false, output: message, error: 'RISK_REFUSED', tool: name, durationMs: Date.now() - start };
    }
    if (decision.outcome === 'deny') {
      console.warn(`[ToolRegistry] ⛔ ${decision.message}`);
      securityAuditLogger.denied(name, `LEVEL_${assessment.level}`, decision.message, name);
      return { success: false, output: decision.message, error: decision.code, tool: name, durationMs: Date.now() - start };
    }

    // Per-minute limit by the call's risk, before anyone is asked to approve it.
    const overLimit = this.overRateLimit(name, assessment.level);
    if (overLimit) {
      console.warn(`[ToolRegistry] ⛔ ${overLimit}`);
      securityAuditLogger.denied(name, `LEVEL_${assessment.level}`, overLimit, name);
      return { success: false, output: overLimit, error: 'RATE_LIMITED', tool: name, durationMs: Date.now() - start };
    }
    let approvedCall: ApprovedCall | undefined;
    if (decision.outcome === 'trust' && (assessment.level >= 2 || decision.grantsLevel > 0)) {
      console.log(`[ToolRegistry] ✓ ${callLabel(name, assessment.action)}: done without asking (JARVIS_LEVEL2_POLICY=trust).`);
      approvedCall = {
        tool: name, args, level: assessment.level, grantsLevel: decision.grantsLevel, approvedAt: Date.now(), byRule: true,
        ...(assessment.action ? { action: assessment.action } : {}),
        ...(assessment.target ? { target: assessment.target } : {}),
      };
    }
    if (decision.outcome === 'approve') {
      const label = callLabel(name, assessment.action);
      const actionMeta = assessment.action ? tool.meta?.actions?.[assessment.action] : undefined;
      const effect = actionMeta?.effect ?? tool.meta?.effect;
      const reversible = actionMeta?.reversible ?? tool.meta?.reversible;
      const request = buildApprovalRequest({
        tool: name,
        ...(assessment.action ? { action: assessment.action } : {}),
        target: assessment.target ?? JSON.stringify(args),
        // A repair shows the failure it repairs as WHY (core/stepRecovery.ts).
        ...(getRepairReason() ? { reason: getRepairReason() } : { request: getRequestText(), reason: assessment.reasons[0] }),
        risk: assessment.level,
        // The rule that set the level, when it was an argument and not the metadata.
        ...(assessment.reasons.length > 1 ? { riskDetail: assessment.reasons[assessment.reasons.length - 1] } : {}),
        ...(effect ? { effect } : {}),
        ...(reversible ? { reversible } : {}),
        source: getRequestSource() ?? 'cli',
        // A call made by a background agent says which one (core/agents).
        ...(getAgentPath() ? { agent: getAgentPath() } : {}),
        ...(getAgentIds() ? { agentIds: getAgentIds() } : {}),
        ...(getGoalContext() ? { goal: getGoalContext() } : {}),
      });
      const approved = await approvalGate.requestApproval(request);
      if (!approved) {
        return {
          success: false,
          output: `Action cancelled by user: ${label} was not approved.`,
          error: 'APPROVAL_DENIED',
          tool: name,
          durationMs: Date.now() - start,
        };
      }
      approvedCall = {
        tool: name, args, level: assessment.level, grantsLevel: decision.grantsLevel,
        approvedAt: Date.now(), requestId: request.id,
        ...(request.action ? { action: request.action } : {}),
        target: request.target,
      };
    }

    const dispatch = (): Promise<ToolResult> => this.dispatch(tool, args, externalSignal, start, assessment.level);
    return approvedCall ? runApproved(approvedCall, dispatch) : dispatch();
  }

  /** Cache lookup, then execution: low-risk tools directly, others one at a time. */
  private async dispatch(
    tool: AgentTool,
    args: Record<string, unknown>,
    externalSignal: AbortSignal | undefined,
    start: number,
    level: number,
  ): Promise<ToolResult> {
    const name = tool.name;

    // 4. Cache lookup (cacheable low-risk tools only)
    if (this.isCacheable(tool)) {
      const cached = this.getFromCache(name, args);
      if (cached !== null) {
        return {
          success: true,
          output: cached,
          tool: name,
          durationMs: Date.now() - start,
          fromCache: true,
        };
      }
    }

    this.noteCall(name, level);
    const runUnderLock = async () => {
      // 4. Execute with timeout + abort signal. What a tool returns goes on to
      // the LLM, memory and logs, so credentials in it are replaced here.
      const reported: { success?: ExecutionRecord } = {};
      const ran = redactResult(await this.executeWithFallbacks(tool, args, externalSignal, start, level, reported));
      // A reported success counts once its effect has been checked.
      const result = ran.success ? await this.verifyResult(tool, args, ran) : ran;
      if (reported.success) {
        this._record(result.success ? reported.success
          : { ...reported.success, success: false, error: `VERIFICATION_FAILED: ${result.verification?.evidence ?? 'not confirmed'}` });
      }

      // 5. Cache successful results of cacheable tools
      if (result.success && this.isCacheable(tool)) {
        this.setCache(name, args, result.output);
      }
      return result;
    };

    if (tool.riskLevel === 'low') {
      return runUnderLock();
    }

    // Queue medium/high risk executions sequentially
    const queuedResult = new Promise<ToolResult>((resolve) => {
      this.executionQueue = this.executionQueue.then(async () => {
        try {
          const res = await runUnderLock();
          resolve(res);
        } catch (err: any) {
          resolve({
            success: false,
            output: redact(`Queue execution error: ${err.message}`),
            error: redact(String(err.message)),
            tool: tool.name,
            durationMs: Date.now() - start,
          });
        }
      });
    });

    return queuedResult;
  }

  /**
   * Attempts the primary tool then falls through to each fallback in order.
   * Phase 5: applies per-tool retry policy with exponential backoff,
   * records metrics and execution history on every attempt, except a success:
   * that is left in `reported`, for the caller to record after its check.
   */
  private async executeWithFallbacks(
    tool: AgentTool,
    args: Record<string, unknown>,
    externalSignal: AbortSignal | undefined,
    startTime: number,
    level: number,
    reported: { success?: ExecutionRecord },
  ): Promise<ToolResult> {
    // Fallbacks run with this call's arguments and approval, so only those no
    // riskier for them than the call itself (SEC-09), and only those those
    // arguments are enough for: get_weather's { location } gave web_search no
    // query, and its error hid the real one (owner's PC, 2026-11-29).
    // The fallbacks left out are reported only when the primary fails, not on every call.
    const skipped: string[] = [];
    const reportSkipped = () => { for (const line of skipped.splice(0)) console.warn(line); };
    const chain = [tool.name, ...tool.fallbacks.filter((name) => this.fallbackAllowed(tool, name, this.argsForFallback(tool, name, args), level) && this.fallbackHasArgs(tool, name, this.argsForFallback(tool, name, args), skipped))];

    for (let i = 0; i < chain.length; i++) {
      const toolName = chain[i]!;
      const currentTool = this.tools.get(toolName);
      const callArgs = i === 0 ? args : this.argsForFallback(tool, toolName, args);

      if (!currentTool) {
        console.warn(`[ToolRegistry] Fallback tool "${toolName}" not registered. Skipping.`);
        continue;
      }

      // Phase 5: warn if degraded but still attempt (degraded != disabled)
      const metrics = this._ensureMetrics(toolName);
      if (metrics.degraded) {
        console.warn(`[ToolRegistry] ⚠️ Tool "${toolName}" is degraded (${metrics.consecutiveFailures} consecutive failures). Attempting anyway.`);
      }

      // Phase 5: resolve retry policy (per-tool overrides default). REL-06:
      // a call that changes something is not repeated by itself — a thrown
      // error may come after the change was made. Only calls that read
      // (risk 0, or a fetch/query) get the default retries; a tool that knows
      // its changes are safe to repeat says so with its own retryPolicy.
      const policy: RetryPolicy = {
        ...this.DEFAULT_RETRY,
        ...(this.safeToRepeat(currentTool, callArgs) ? {} : { maxRetries: 0 }),
        ...(currentTool.retryPolicy ?? {}),
      };

      let lastErr: string | undefined;
      let attemptNumber = 0;

      // Retry loop for this tool in the chain
      for (let attempt = 0; attempt <= policy.maxRetries; attempt++) {
        attemptNumber = attempt;
        const attemptStart = Date.now();

        // Backoff before retry (not before first attempt)
        if (attempt > 0) {
          const delay = policy.baseDelayMs * Math.pow(2, attempt - 1);
          console.log(`[ToolRegistry] Retry ${attempt}/${policy.maxRetries} for "${toolName}" in ${delay}ms...`);
          await new Promise(r => setTimeout(r, delay));
        }

        try {
          // Phase 5: route through sandbox for medium/high risk tools
          let output: string;
          if (currentTool.riskLevel === 'low' && !currentTool.asksOwner) {
            output = await this._executeRaw(currentTool, callArgs, externalSignal);
          } else {
            output = await toolExecutionSandbox.run(currentTool, callArgs, externalSignal);
          }
          const durationMs = Date.now() - attemptStart;

          const failure = reportedFailure(output);
          const isError = output.toLowerCase().startsWith('error:') ||
                          output.toLowerCase().startsWith('tool "') ||
                          failure.failed;

          // Record metrics and history
          const attemptRecord: ExecutionRecord = { tool: toolName, args: callArgs, success: !isError, durationMs, error: isError ? output : undefined, attemptNumber, timestamp: Date.now() };
          if (isError) this._record(attemptRecord);
          else reported.success = attemptRecord;

          // It may have happened (B4): returned at once, never repeated by a
          // retry or a fallback tool.
          if (!isError || i === chain.length - 1 || isOutcomeUnknown(output)) {
            if (isError) reportSkipped();
            return {
              success: !isError,
              output,
              ...(failure.reason ? { error: failure.reason } : {}),
              tool: toolName,
              durationMs: Date.now() - startTime,
              attemptNumber,
              ...(i > 0 ? { fromFallback: toolName } : {}),
            };
          }

          reportSkipped();
          console.warn(`[ToolRegistry] Tool "${toolName}" returned error, trying fallback...`);
          break; // move to next in chain

        } catch (err: unknown) {
          const errMsg = err instanceof Error ? err.message : String(err);
          const durationMs = Date.now() - attemptStart;
          lastErr = errMsg;

          // It may have happened (B4): no retry and no fallback tool.
          if (isOutcomeUnknown(errMsg)) {
            this._recordMetric(toolName, false, durationMs, errMsg);
            this._pushHistory({ tool: toolName, args: callArgs, success: false, durationMs, error: errMsg, attemptNumber, timestamp: Date.now() }, err);
            return { success: false, output: errMsg, error: errMsg, tool: toolName, durationMs: Date.now() - startTime, attemptNumber };
          }

          // Phase 5: skip retry on timeout/abort if policy says so
          const isTimeout = errMsg.includes('AbortError') || errMsg.includes('aborted') || errMsg.includes('timeout');
          if (isTimeout && policy.skipRetryOnTimeout) {
            console.warn(`[ToolRegistry] Tool "${toolName}" timed out — no retry per policy.`);
            this._recordMetric(toolName, false, durationMs, errMsg);
            this._pushHistory({ tool: toolName, args: callArgs, success: false, durationMs, error: errMsg, attemptNumber, timestamp: Date.now() }, err);
            break;
          }

          this._recordMetric(toolName, false, durationMs, errMsg);
          this._pushHistory({ tool: toolName, args: callArgs, success: false, durationMs, error: errMsg, attemptNumber, timestamp: Date.now() }, err);

          if (attempt < policy.maxRetries) {
            console.warn(`[ToolRegistry] Tool "${toolName}" threw (attempt ${attempt + 1}/${policy.maxRetries + 1}): ${errMsg}. Retrying...`);
          }
        }
      } // end retry loop

      // If we've exhausted retries for this chain entry, try next fallback
      reportSkipped();
      if (i < chain.length - 1) {
        console.warn(`[ToolRegistry] Tool "${toolName}" exhausted retries. Trying next fallback...`);
      } else {
        // All options exhausted
        return {
          success: false,
          output: `All tool attempts failed for "${tool.name}". Last error: ${lastErr ?? 'unknown'}`,
          error: lastErr,
          tool: toolName,
          durationMs: Date.now() - startTime,
          attemptNumber,
        };
      }
    }

    return {
      success: false,
      output: `No tools available for "${tool.name}"`,
      error: 'All tools unavailable',
      tool: tool.name,
      durationMs: Date.now() - startTime,
    };
  }

  /** Direct execution with global timeout — used for low-risk tools only.
   *  Medium/high risk tools go through toolExecutionSandbox.run() instead. */
  private async _executeRaw(
    tool: AgentTool,
    args: Record<string, unknown>,
    externalSignal?: AbortSignal
  ): Promise<string> {
    const ac = new AbortController();

    // Chain external abort signal
    if (externalSignal) {
      externalSignal.addEventListener('abort', () => ac.abort(), { once: true });
    }

    const timeoutId = setTimeout(() => ac.abort(), this.EXECUTION_TIMEOUT_MS);

    try {
      const result = await tool.execute(args, ac.signal);
      return result;
    } finally {
      clearTimeout(timeoutId);
    }
  }

  // ── Discovery ─────────────────────────────────────────────────────────────

  /**
   * Find tools that could handle a given capability description.
   * Simple keyword matching — good enough for dynamic tool selection.
   */
  findByCapability(capability: string): AgentTool[] {
    const lower = capability.toLowerCase();
    return [...this.tools.values()].filter(tool =>
      tool.description.toLowerCase().includes(lower) ||
      tool.name.toLowerCase().includes(lower)
    );
  }

  getStats(): Record<string, unknown> {
    return {
      totalTools: this.tools.size,
      cacheSize: this.resultCache.size,
      tools: this.names(),
    };
  }

  // ── Phase 5: Metrics, Health, History, Rollback ───────────────────────────

  private _ensureMetrics(name: string): ToolMetrics {
    if (!this._metrics.has(name)) {
      this._metrics.set(name, {
        tool: name, totalCalls: 0, successCount: 0, failureCount: 0,
        avgDurationMs: 0, consecutiveFailures: 0, degraded: false,
      });
    }
    return this._metrics.get(name)!;
  }

  /** One finished attempt: the tool's numbers, the history, and what follows from it. */
  private _record(record: ExecutionRecord): void {
    this._recordMetric(record.tool, record.success, record.durationMs, record.error);
    this._pushHistory(record);
  }

  private _recordMetric(name: string, success: boolean, durationMs: number, error?: string): void {
    const m = this._ensureMetrics(name);
    m.totalCalls++;
    m.avgDurationMs = Math.round((m.avgDurationMs * (m.totalCalls - 1) + durationMs) / m.totalCalls);
    if (success) {
      m.successCount++;
      m.consecutiveFailures = 0;
      m.lastSuccessAt = Date.now();
      if (m.degraded) {
        console.log(`[ToolRegistry] ✅ Tool "${name}" recovered — marking healthy.`);
        m.degraded = false;
      }
    } else {
      m.failureCount++;
      m.consecutiveFailures++;
      m.lastFailureReason = error;
      m.lastFailureAt = Date.now();
      if (m.consecutiveFailures >= this.DEGRADE_THRESHOLD && !m.degraded) {
        console.warn(`[ToolRegistry] ⚠️ Tool "${name}" degraded after ${m.consecutiveFailures} consecutive failures.`);
        m.degraded = true;
      }
    }
  }

  private _callListeners: Array<(call: Omit<ExecutionRecord, 'args'>) => void> = [];

  /** Also hand each recorded attempt, without its arguments, to `fn`: the request trace (monitoring/traceWiring.ts). */
  onCall(fn: (call: Omit<ExecutionRecord, 'args'>) => void): void {
    this._callListeners.push(fn);
  }

  private _verificationListeners: Array<(check: { tool: string; status: 'verified' | 'failed'; evidence: string }) => void> = [];

  /** Also hand each check of a call's effect that ran (verified or failed) to `fn`: the trace and the action log (phase A6, TRA-13). */
  onVerification(fn: (check: { tool: string; status: 'verified' | 'failed'; evidence: string }) => void): void {
    this._verificationListeners.push(fn);
  }

  private _emitVerification(check: { tool: string; status: 'verified' | 'failed'; evidence: string }): void {
    for (const fn of this._verificationListeners) {
      try { fn(check); } catch { /* a listener must not break the call */ }
    }
  }

  /**
   * The signature and issue the registry recorded for the tool's latest faulty
   * call at or after `since`, so another layer (reflection) names the failure
   * the same way instead of re-deriving it from reworded text.
   */
  lastFault(tool: string, since = 0): { signature: FailureSignature; issueId: string; at: number } | undefined {
    const f = this._lastFault.get(tool);
    return f && f.at >= since ? f : undefined;
  }

  /** `thrown`: the exception, when the tool threw (its stack gives the source location). */
  private _pushHistory(record: ExecutionRecord, thrown?: unknown): void {
    if (this._history.length >= this.HISTORY_MAX) {
      this._history.shift(); // drop oldest
    }
    // Kept without credentials: action_history shows it, and arguments can
    // carry a token (a command line, a URL).
    const kept = {
      ...record,
      args: redactDeep(record.args),
      ...(record.error !== undefined ? { error: redact(record.error) } : {}),
    };
    this._history.push(kept);
    // Tool health from what happened: a call that ran, or one that crashed or
    // timed out. A refusal, a denied approval or bad input is not a tool fault.
    if (kept.success) healthLedger.record(LEDGER_PIPELINES.tools, true, `${kept.tool} ran`);
    else if (isToolFault(kept.error)) {
      healthLedger.record(LEDGER_PIPELINES.tools, false, `${kept.tool}: ${String(kept.error).slice(0, 160)}`);
      // The persistent record: every faulty call is an occurrence of its tool's issue.
      const issue = recordFailure({
        component: `tool:${kept.tool}`, tool: kept.tool, pipeline: LEDGER_PIPELINES.tools,
        message: String(kept.error), ...(thrown !== undefined ? { error: thrown } : {}),
      });
      if (issue) {
        this._lastFault.set(kept.tool, {
          signature: { id: issue.signature, component: issue.component, tool: kept.tool, category: issue.category, normalized: issue.normalized },
          issueId: issue.issueId,
          at: kept.timestamp,
        });
      }
    }
    const { args: _args, ...call } = kept;
    for (const fn of this._callListeners) {
      try { fn(call); } catch { /* a trace listener must not break the call */ }
    }
  }

  /** Returns metrics for all tools or a specific tool. */
  getMetrics(toolName?: string): ToolMetrics[] {
    if (toolName) {
      const m = this._metrics.get(toolName);
      return m ? [m] : [];
    }
    return [...this._metrics.values()];
  }

  /** P5: check the effect of a successful call; a failed check fails the call. */
  private async verifyResult(tool: AgentTool, args: Record<string, unknown>, result: ToolResult): Promise<ToolResult> {
    const ran = (result.fromFallback ? this.tools.get(result.fromFallback) : undefined) ?? tool;
    const verification = await verifyCall(ran.name, args, result.output, ran.verify);
    if (!verification) return result;
    if (verification.status !== 'failed') {
      if (verification.status === 'verified') {
        console.log(`[ToolRegistry] ✓ ${ran.name}: checked — ${verification.evidence}.`);
        this._emitVerification({ tool: ran.name, status: 'verified', evidence: redact(verification.evidence) });
      }
      return { ...result, verification };
    }
    const evidence = redact(verification.evidence);
    this._emitVerification({ tool: ran.name, status: 'failed', evidence });
    console.warn(`[ToolRegistry] ✗ ${ran.name} reported success, but ${evidence}.`);
    return {
      ...result,
      success: false,
      output: `${ran.name} reported success, but the check found that ${evidence}.`,
      error: 'VERIFICATION_FAILED',
      verification: { status: 'failed', evidence },
      details: result.output,
    };
  }

  /**
   * The limit message when `name` has run as often at this risk level as the
   * level's limit allows this minute. Calls are counted per level: ten plain
   * clicks do not use up the limit of a payment click, and the other way round.
   */
  private overRateLimit(name: string, level: number): string | null {
    const limit = rateLimitFor(level);
    if (limit <= 0) return null;
    const now = Date.now();
    const key = `${name}@${level}`;
    const recent = (this._callTimes.get(key) ?? []).filter((t) => now - t < RATE_WINDOW_MS);
    this._callTimes.set(key, recent);
    return recent.length >= limit
      ? `Rate limit: ${name} ran ${recent.length} times in the last minute (limit ${limit} at risk level ${level}). Try again in a minute.`
      : null;
  }

  private noteCall(name: string, level: number): void {
    const key = `${name}@${level}`;
    const times = this._callTimes.get(key) ?? [];
    times.push(Date.now());
    this._callTimes.set(key, times);
  }

  /** Returns recent execution history (newest last). */
  getHistory(limit = 50): ExecutionRecord[] {
    return this._history.slice(-limit);
  }

  /** Health report: lists degraded tools and overall registry health. */
  getHealthReport(): { healthy: boolean; degradedTools: string[]; metrics: ToolMetrics[] } {
    const metrics = [...this._metrics.values()];
    const degradedTools = metrics.filter(m => m.degraded).map(m => m.tool);
    return { healthy: degradedTools.length === 0, degradedTools, metrics };
  }

}

// ─── Singleton ────────────────────────────────────────────────────────────────

export const toolRegistryV2 = new ToolRegistryV2();
