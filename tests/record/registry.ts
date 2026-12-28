/** How a call of a tool is let through, run, tried again and checked (core/toolRegistryV2.ts, core/toolExecutionSandbox.ts), with made-up tools: tests/record/recorder.ts. */

import * as fs from 'fs';
import * as path from 'path';
import { plain, type Case, type Recording } from './recorder.js';

/** What a tool does when it is run: a text, a failure, or a time it takes. */
type Does = string | { throws: string } | { takes: number; then: string; heeds?: boolean };
type Check = { status: 'verified' | 'failed' | 'unverifiable'; evidence: string } | { throws: string };
interface Tool { name: string; risk: number; level?: 'low' | 'medium' | 'high'; floor?: number; needs?: string[]; may?: string[]; kinds?: Record<string, string>; choices?: Record<string, string[]>; fallbacks?: string[]; fallbackArgs?: Record<string, Record<string, string>>; cacheable?: boolean; retry?: Record<string, unknown>; external?: 'none' | 'query' | 'change'; actions?: Record<string, number>; requires?: string[]; asks?: boolean }
interface Call { tool: string; args?: Record<string, unknown>; owner?: boolean; policy?: 'session' | 'ask' | 'trust'; stopped?: boolean; together?: Call[] }
interface Scene { about: string; tools: Tool[]; does?: Record<string, Does[]>; checks?: Record<string, Check[]>; calls: Call[]; settings?: Record<string, string>; system?: string }

const reads = (name: string, more: Partial<Tool> = {}): Tool => ({ name, risk: 0, ...more });
const acts = (name: string, more: Partial<Tool> = {}): Tool => ({ name, risk: 1, level: 'medium', ...more });
const J = (o: unknown) => JSON.stringify(o);
const broken: Does = { throws: 'the service answered 500' };

const SCENES: Scene[] = [
  { about: 'no such tool', tools: [reads('look'), reads('see')], calls: [{ tool: 'fly' }] },
  { about: 'arguments', tools: [reads('look', { needs: ['where'], may: ['many'], kinds: { many: 'number' }, choices: { where: ['Here', 'there'] } })], does: { look: ['a', 'b'] }, calls: [{ tool: 'look' }, { tool: 'look', args: { where: 5 } }, { tool: 'look', args: { where: 'HERE' } }, { tool: 'look', args: { where: 'up' } }, { tool: 'look', args: { where: 'there', many: 'x' } }, { tool: 'look', args: { where: 'there', many: 2, more: true } }, { tool: 'look', args: { where: null } }, { tool: 'look', args: { where: ['here'] } }] },
  { about: 'a key in the answer', tools: [reads('look')], does: { look: ['password: correct-horse-battery', { throws: 'password: correct-horse-battery is wrong, timeout' }] }, calls: [{ tool: 'look' }, { tool: 'look' }] },
  { about: 'answers that are failures', tools: [reads('look')], does: { look: ['Error: nothing there', 'error: small', 'Tool "x" is not here', J({ success: false, error: ' no window ' }), J({ success: false }), J({ success: true, error: 'x' }), `  ${J({ success: false, error: 'indented' })}`, '{"success": false', '[]', ''] }, calls: Array.from({ length: 10 }, () => ({ tool: 'look' })) },
  { about: 'tried again: it only reads', tools: [reads('look')], does: { look: [broken, 'there it is', broken, broken, broken, { throws: 'the request had a timeout' }, 'not reached', { throws: 'This was aborted' }, 'nor this'] }, calls: [{ tool: 'look' }, { tool: 'look' }, { tool: 'look' }, { tool: 'look' }, { tool: 'look' }] },
  { about: 'not tried again: it changes something', tools: [reads('note', { risk: 1 }), reads('ask', { risk: 1, external: 'query' }), reads('send', { risk: 0, external: 'change' }), acts('press')], does: { note: [broken, 'x'], ask: [broken, 'asked'], send: [broken, 'x'], press: [broken, 'x'] }, calls: [{ tool: 'note' }, { tool: 'ask' }, { tool: 'send', policy: 'ask', owner: true }, { tool: 'press' }] },
  { about: 'a rule of its own for trying again', tools: [reads('once', { retry: { maxRetries: 0 } }), reads('note', { risk: 1, retry: { maxRetries: 1, baseDelayMs: 1 } }), reads('late', { retry: { maxRetries: 1, baseDelayMs: 1, skipRetryOnTimeout: false } })], does: { once: [broken, 'x'], note: [broken, 'noted'], late: [{ throws: 'timeout' }, 'late, but there'] }, calls: [{ tool: 'once' }, { tool: 'note' }, { tool: 'late' }] },
  { about: 'another tool instead', tools: [reads('second', { needs: ['what'] }), reads('third'), reads('first', { needs: ['what'], fallbacks: ['second', 'nobody', 'third'] })], does: { first: ['Error: no', broken, broken, broken, 'Error: no'], second: ['the second', 'the second again', 'Error: neither'], third: ['the third'] }, calls: [{ tool: 'first', args: { what: 'x' } }, { tool: 'first', args: { what: 'x' } }, { tool: 'first', args: { what: 'x' } }] },
  { about: 'another tool instead, that needs other words', tools: [reads('second', { needs: ['query'] }), reads('first', { needs: ['topic'], fallbacks: ['second'], fallbackArgs: { second: { query: 'topic' } } }), reads('other', { needs: ['topic'], fallbacks: ['second'] })], does: { first: ['Error: no', 'Error: no'], other: ['Error: no'], second: ['found', 'found its own'] }, calls: [{ tool: 'first', args: { topic: 'cats' } }, { tool: 'first', args: { topic: 'cats', query: 'dogs' } }, { tool: 'other', args: { topic: 'cats' } }] },
  { about: 'another tool instead, but riskier for this action', tools: [reads('second', { risk: 2, actions: { read: 0, remove: 2 } }), reads('first', { risk: 2, actions: { read: 0, remove: 2, look: 0 }, fallbacks: ['second'] })], does: { first: ['Error: no', 'Error: no'], second: ['read by the second', 'x'] }, calls: [{ tool: 'first', args: { action: 'read' } }, { tool: 'first', args: { action: 'look' } }] },
  { about: 'nothing is left', tools: [reads('second'), reads('first', { fallbacks: ['second'] })], does: { first: [broken, broken, broken], second: [broken, broken, broken] }, calls: [{ tool: 'first' }] },
  { about: 'it may have happened: never again', tools: [reads('second'), reads('first', { fallbacks: ['second'] })], does: { first: ['Error: TIMEOUT (outcome unknown): it may still finish.', { throws: 'TIMEOUT (outcome unknown): stopped' }], second: ['x', 'x'] }, calls: [{ tool: 'first' }, { tool: 'first' }] },
  { about: 'the same answer again', tools: [reads('look', { may: ['where'], cacheable: true }), reads('see'), acts('press', { cacheable: true })], does: { look: ['1', '2', 'Error: no', '3'], see: ['1', '2'], press: ['1', '2'] }, calls: [{ tool: 'look' }, { tool: 'look' }, { tool: 'look', args: { where: 'here' } }, { tool: 'look', args: { where: 'there' } }, { tool: 'look', args: { where: 'there' } }, { tool: 'see' }, { tool: 'see' }, { tool: 'press' }, { tool: 'press' }] },
  { about: 'looked at afterwards', tools: [reads('look', { risk: 1, cacheable: true }), reads('second', { risk: 1 }), reads('first', { risk: 1, fallbacks: ['second'] })], does: { look: ['1', '2', '3', '4', 'Error: no'], first: ['Error: no'], second: ['the second'] }, checks: { look: [{ status: 'failed', evidence: 'nothing is there, password: correct-horse-battery' }, { status: 'unverifiable', evidence: 'nobody can see it' }], first: [{ status: 'failed', evidence: 'the wrong one was asked' }], second: [{ status: 'verified', evidence: 'the second did it' }] }, calls: [{ tool: 'look', args: { a: 1 } }, { tool: 'look', args: { a: 1 } }, { tool: 'first' }] },
  { about: 'a look that fails', tools: [reads('look', { risk: 1 })], does: { look: ['1'] }, checks: { look: [{ throws: 'no eyes' }] }, calls: [{ tool: 'look' }] },
  { about: 'the level it needs', tools: [acts('press', { floor: 1 }), acts('switch', { floor: 3, level: 'high' })], does: { press: ['1', '2', '3'], switch: ['x'] }, calls: [{ tool: 'press', policy: 'session' }, { tool: 'press', policy: 'ask', owner: false }, { tool: 'press', policy: 'ask', owner: true }, { tool: 'press', policy: 'trust' }, { tool: 'switch', policy: 'trust', owner: true }, { tool: 'press', policy: 'session', args: { a: 1 } }] },
  { about: 'the owner is asked', tools: [acts('remove', { risk: 2, actions: { list: 0, remove: 2 } }), acts('pay', { risk: 3, level: 'high' }), acts('ruin', { risk: 4, level: 'high' })], does: { remove: ['listed', 'removed', 'removed by the rule'], pay: ['paid'], ruin: ['x'] }, calls: [{ tool: 'remove', args: { action: 'list' } }, { tool: 'remove', args: { action: 'remove' }, policy: 'ask', owner: false }, { tool: 'remove', args: { action: 'remove' }, policy: 'ask', owner: true }, { tool: 'remove', args: { action: 'remove' }, policy: 'session' }, { tool: 'remove', args: { action: 'nonsense' }, policy: 'ask', owner: false }, { tool: 'pay', policy: 'trust', owner: false }, { tool: 'pay', policy: 'trust', owner: true }, { tool: 'ruin', policy: 'trust', owner: true }] },
  { about: 'too often in a minute', tools: [reads('look'), reads('see', { cacheable: true })], does: { look: ['1', '2', '3'], see: ['1'] }, settings: { JARVIS_TOOL_RATE_LIMITS: '2' }, calls: [{ tool: 'look' }, { tool: 'look' }, { tool: 'look' }, { tool: 'see' }, { tool: 'see' }, { tool: 'see' }, { tool: 'see' }] },
  { about: 'no limit', tools: [reads('look')], does: { look: ['1', '2', '3'] }, settings: { JARVIS_TOOL_RATE_LIMITS: '0' }, calls: [{ tool: 'look' }, { tool: 'look' }, { tool: 'look' }] },
  { about: 'another computer', tools: [reads('look', { requires: ['windows'] }), reads('see')], does: { look: ['x'], see: ['1'] }, system: 'linux', calls: [{ tool: 'look' }, { tool: 'see' }] },
  { about: 'stopped before it starts', tools: [reads('look'), acts('press')], does: { look: ['x'], press: ['x'] }, calls: [{ tool: 'look', stopped: true }, { tool: 'press', stopped: true }] },
  { about: 'broken, and well again', tools: [reads('look')], does: { look: ['Error: 1', 'Error: 2', 'Error: 3', 'Error: 4', 'Error: 5', 'well'] }, calls: Array.from({ length: 6 }, () => ({ tool: 'look' })) },
  { about: 'too slow, and it stops', tools: [acts('press'), acts('ruin', { level: 'high' })], does: { press: [{ takes: 400, then: 'x', heeds: true }, { takes: 5, then: 'in time' }], ruin: [{ takes: 400, then: 'x', heeds: true }] }, settings: { JARVIS_TOOL_BUDGET_MEDIUM_MS: '40', JARVIS_TOOL_BUDGET_HIGH_MS: '40', JARVIS_TOOL_STOP_GRACE_MS: '100' }, calls: [{ tool: 'press' }, { tool: 'press' }, { tool: 'ruin' }] },
  { about: 'too slow, and it does not stop', tools: [acts('press'), acts('ruin', { level: 'high' })], does: { press: [{ takes: 500, then: 'done after all' }, 'the next one is not held up'], ruin: [{ takes: 500, then: 'x' }, { takes: 500, then: 'x' }, 'x'] }, settings: { JARVIS_TOOL_BUDGET_MEDIUM_MS: '40', JARVIS_TOOL_BUDGET_HIGH_MS: '40', JARVIS_TOOL_STOP_GRACE_MS: '20' }, calls: [{ tool: 'press' }, { tool: 'press' }, { tool: 'ruin' }, { tool: 'ruin' }, { tool: 'ruin' }] },
  { about: 'finished in the time it has left to stop', tools: [acts('press')], does: { press: [{ takes: 120, then: 'done, but late' }] }, settings: { JARVIS_TOOL_BUDGET_MEDIUM_MS: '40', JARVIS_TOOL_STOP_GRACE_MS: '2000' }, calls: [{ tool: 'press' }] },
  { about: 'two at once', tools: [acts('press', { may: ['n'] }), reads('look', { may: ['n'] })], does: { press: [{ takes: 60, then: 'one' }, 'two'], look: [{ takes: 60, then: 'one' }, 'two'] }, calls: [{ tool: 'press', together: [{ tool: 'press', args: { n: 1 } }, { tool: 'press', args: { n: 2 } }] }, { tool: 'look', together: [{ tool: 'look', args: { n: 1 } }, { tool: 'look', args: { n: 2 } }] }] },
  { about: 'a fallback riskier than its tool', tools: [reads('second', { risk: 2 }), reads('first', { fallbacks: ['second'] })], calls: [] },
  { about: 'a fallback riskier than its tool, known later', tools: [reads('first', { fallbacks: ['second'] }), reads('second', { floor: 1 })], calls: [] },
];

export const registry = (work: string): Recording => ({
  name: 'registry',
  about: 'Every way a call of a tool can go: refused, asked about, run, tried again, given to another tool, too slow, checked, counted',
  async cases() {
    const { ToolRegistryV2 } = await import('../../core/toolRegistryV2.js') as any;
    const { approvalGate } = await import('../../security/approvalGate.js') as any;
    const { toolExecutionSandbox } = await import('../../core/toolExecutionSandbox.js');
    const { capabilityHost } = await import('../../core/capabilities.js');
    const real = { ask: approvalGate.requestApproval, platform: capabilityHost.platform };
    const actions = path.join(work, 'logs', 'jarvis-actions.jsonl');
    const audit = path.join(work, 'data', 'logs', 'tool_audit.log');
    const lines = (file: string) => (fs.existsSync(file) ? fs.readFileSync(file, 'utf8').trim().split('\n').filter(Boolean).map((l) => JSON.parse(l)) : []);
    const cases: Case[] = [];
    for (const scene of SCENES) {
      const reg = new ToolRegistryV2();
      reg.DEFAULT_RETRY.baseDelayMs = 2;
      let happened: unknown[] = [];
      let owner: boolean | undefined;
      const left = Object.fromEntries(Object.entries(scene.does ?? {}).map(([k, v]) => [k, [...v]]));
      const looks = Object.fromEntries(Object.entries(scene.checks ?? {}).map(([k, v]) => [k, [...v]]));
      approvalGate.requestApproval = async (r: any) => { happened.push({ asked: { action: r.action, target: r.target, risk: r.risk, effect: r.expectedEffect ?? r.effect } }); return owner ?? false; };
      if (scene.system) capabilityHost.platform = () => scene.system as NodeJS.Platform;
      Object.assign(process.env, scene.settings ?? {});
      const [before, beforeAudit] = [lines(actions).length, lines(audit).length];
      const refused: string[] = [];
      for (const t of scene.tools) {
        const inputs = [...(t.needs ?? []), ...(t.may ?? [])];
        try {
          reg.register({
            name: t.name, description: `It can ${t.name}.`, riskLevel: t.level ?? 'low', fallbacks: t.fallbacks ?? [],
            ...(t.floor ? { requiredLevel: t.floor } : {}), ...(t.fallbackArgs ? { fallbackArgs: t.fallbackArgs } : {}), ...(t.cacheable ? { cacheable: true } : {}), ...(t.retry ? { retryPolicy: t.retry } : {}),
            inputSchema: Object.fromEntries(inputs.map((k) => [k, { type: t.kinds?.[k] ?? (k === 'n' ? 'number' : 'string'), description: k, required: !!t.needs?.includes(k), ...(t.choices?.[k] ? { enum: t.choices[k] } : {}) }])),
            meta: { category: 'SYSTEM', risk: t.risk, reversible: 'yes', external: t.external ?? 'none', effect: `It will ${t.name}.`, output: { format: 'text', description: 'x' }, ...(t.actions ? { actions: Object.fromEntries(Object.entries(t.actions).map(([k, risk]) => [k, { risk }])) } : {}), ...(t.requires ? { requires: t.requires } : {}) },
            ...(looks[t.name] ? { verify: async () => { const c = looks[t.name]!.shift(); if (!c) return { status: 'verified', evidence: 'seen' }; if ('throws' in c) throw new Error(c.throws); return c; } } : {}),
            execute: async (args: unknown, signal?: AbortSignal) => {
              const does = left[t.name]?.shift();
              happened.push({ ran: t.name, args });
              if (does === undefined) return 'nothing is written for this';
              if (typeof does === 'string') return does;
              if ('throws' in does) throw new Error(does.throws);
              await new Promise<void>((done, fail) => { const wait = setTimeout(done, does.takes); if (does.heeds) signal?.addEventListener('abort', () => { clearTimeout(wait); fail(new Error('stopped as asked')); }); });
              happened.push({ ended: t.name, args });
              return does.then;
            },
          });
        } catch (e) { refused.push((e as Error).message); }
      }
      const one = async (call: Call): Promise<unknown> => {
        const stop = new AbortController();
        if (call.stopped) stop.abort();
        const { durationMs: _d, ...result } = await reg.execute(call.tool, { ...(call.args ?? {}) }, stop.signal);
        return { ...result, output: result.output.replace(/after \d+ seconds?/, 'after <seconds>') };
      };
      const out: unknown[] = [];
      for (const call of scene.calls) {
        happened = [];
        owner = call.owner;
        process.env['JARVIS_LEVEL2_POLICY'] = call.policy ?? 'ask';
        out.push({ got: call.together ? await Promise.all(call.together.map(one)) : await one(call), happened: [...happened] });
      }
      if (scene.about.startsWith('too slow')) await new Promise((r) => setTimeout(r, 1_200)); // until the late ones have ended
      await toolExecutionSandbox.flushAudit();
      const logged = lines(actions).slice(before).map(({ type, tool, reason, result, detail }) => ({ type, tool, reason, result, detail }));
      const audited = lines(audit).slice(beforeAudit).map(({ tool, risk, args, success }) => ({ tool, risk, args, success }));
      const numbers = reg.getMetrics().map((m: any) => ({ tool: m.tool, calls: m.totalCalls, good: m.successCount, bad: m.failureCount, badInARow: m.consecutiveFailures, broken: m.degraded, last: m.lastFailureReason }));
      const history = reg.getHistory().map((h: any) => ({ tool: h.tool, args: h.args, success: h.success, error: h.error, attempt: h.attemptNumber }));
      for (const k of Object.keys(scene.settings ?? {})) delete process.env[k];
      capabilityHost.platform = real.platform;
      cases.push({ in: scene, out: JSON.parse(JSON.stringify(plain({ ...(refused.length ? { refused } : {}), calls: out, numbers, history, ...(logged.length ? { logged } : {}), ...(audited.length ? { audited } : {}) }, work))) });
    }
    approvalGate.requestApproval = real.ask;
    process.env['JARVIS_LEVEL2_POLICY'] = 'ask';
    return cases;
  },
});
