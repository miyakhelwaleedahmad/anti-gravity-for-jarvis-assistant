/** Which problems belong together and what may be behind them, for many mixes of problems (core/issueRelations.ts): tests/record/recorder.ts. */

import type { Case, Recording } from './recorder.js';

const NOW = Date.UTC(2026, 11, 28, 12);
const MIN = 60_000;

export const related = (): Recording => ({
  name: 'related',
  about: 'which problems belong together, and what may be behind them',
  async cases(): Promise<Case[]> {
    const { relatedIssues, commonCauses } = await import('../../core/issueRelations.js');
    let seed = 20261229;
    const next = (n: number) => { seed = (seed * 1103515245 + 12345) % 2147483648; return Math.floor((seed / 2147483648) * n); };
    const one = <T>(of: readonly T[]): T => of[next(of.length)]!;
    const iso = (ms: number) => new Date(ms).toISOString();
    const words = ['fetch failed: ECONNRESET', 'timed out', 'getaddrinfo ENOTFOUND a.example', "No module named 'cv2'", 'ffmpeg is not recognized as a command', 'KeyError: 7', 'not from here', 'the window hung', 'Process exited with code 1'];
    const parts = [['service:tts', 'brain_to_tts'], ['service:stt', 'stt_to_brain'], ['service:wakeword', 'wake_to_stt'], ['tool:files', 'tool_execution'], ['tool:web_search', 'tool_execution'], ['orchestrator', undefined], ['brain_to_llm', 'brain_to_llm']] as const;
    const files = ['core/a.ts', 'core/b.ts', 'voice/tts.py'];
    const place = () => {
      const file = one(files); const caller = one(files);
      if (!next(3)) return { status: 'UNKNOWN', reason: 'no trace', frames: [], commit: 'abc' };
      const frame = (f: string) => ({ file: f, line: 3 + next(9), inRepo: true });
      return { status: 'KNOWN', file, line: 3 + next(9), frames: [frame(file), ...(next(3) ? [frame(caller)] : [])], commit: 'abc' };
    };
    const runs = new Map([['run-1', { runId: 'run-1', status: 'RESOLVED', startedAt: iso(NOW - 60 * MIN), attempts: [{ action: 'restart TTS', result: 'done' }] }], ['run-2', { runId: 'run-2', status: 'FAILED', startedAt: iso(NOW), attempts: [{ action: 'look', result: 'nothing' }] }]]);
    const cases: Case[] = [];
    for (let n = 0; n < 60; n++) {
      const issues = Array.from({ length: 3 + next(5) }, (_, i) => {
        const [component, pipeline] = one(parts);
        const status = one(['OPEN', 'OPEN', 'OPEN', 'REOPENED', 'BLOCKED', 'RESOLVED', 'CANCELLED', 'DUPLICATE']);
        const id = `iss-${String(i + 1).padStart(12, '0')}`;
        const recent = Array.from({ length: 1 + next(2) }, (_, k) => {
          const at = iso(NOW - next(3) * 4 * MIN - next(2) * 600 * MIN);
          return { occurrenceId: `occ-${i}-${k}`, issueId: id, signature: `sig-${i}`, at, correlationId: 'UNKNOWN', component, ...(pipeline ? { pipeline } : {}), category: 'unknown', message: one(words), source: place() };
        });
        return {
          issueId: id, signature: `sig-${i}`, normalized: 'x', status, severity: 'medium', category: one(['permission', 'external', 'environment', 'environment', 'code_defect', 'runtime', 'unknown']),
          component, ...(pipeline ? { pipeline } : {}), summary: one(words), firstSeen: iso(NOW - 900 * MIN), lastSeen: recent.at(-1)!.at, occurrenceCount: recent.length, recurrenceCount: one([0, 0, 0, 3, 5]),
          correlationIds: next(2) ? ['UNKNOWN'] : [`req-${next(3)}`], sourceLocation: place(), recent, diagnosis: { facts: [], hypotheses: [], confidence: 'none', reproduced: 'not_tried' },
          runIds: one([[], ['run-1'], ['run-1', 'run-2'], ['run-9']]), history: [],
          ...(status === 'RESOLVED' ? { resolvedAt: iso(NOW - MIN), verification: { passed: !!next(4), evidence: 'it played', at: iso(NOW - MIN) } } : {}),
        };
      });
      cases.push(JSON.parse(JSON.stringify({ in: issues, out: { related: issues.map((i) => relatedIssues(i as never, issues as never)), causes: commonCauses(issues as never, { runs: (id) => runs.get(id), recurrenceLimit: 3 }) } })));
    }
    return cases;
  },
});
