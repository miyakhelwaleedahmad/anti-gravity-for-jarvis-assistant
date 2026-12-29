/**
 * Documents, the models of the specialists, full control mode, and what JARVIS can do: tests/record/recorder.ts.
 * The search by meaning is a stand-in, and the files are only those of the test's own folder.
 */

import * as fs from 'fs';
import * as path from 'path';
import { answer, type Case, type Recording } from './recorder.js';

const long = (word: string, n: number) => Array.from({ length: n }, (_, i) => `${word}${i}`).join(' ');
const TEXTS: Record<string, string> = {
  empty: '', spaces: ' \n\n \t', one: 'one line', windows: 'one\r\n\r\ntwo\r\n\r\n\r\nthree', small: Array.from({ length: 60 }, (_, i) => `Part ${i}. ${long('w', 20)}`).join('\n\n'),
  large: long('word', 900), mixed: `Begin\n\n${long('x', 700)}\n\nEnd`, exact: 'a'.repeat(2048), over: 'b'.repeat(2049), two: `${'c'.repeat(1500)}\n\n${'d'.repeat(545)}\n\n${'e'.repeat(3)}`, signs: '😀 '.repeat(1100),
};
const FILES: Record<string, string> = {
  'docs/tea.md': '# Tea\n\nGreen tea needs 80 degrees.\n\n```js\nlet secret = 1;\n```\n\n## Time\nThree minutes.', 'docs/deep/log.txt': `Start\n\n${long('entry', 500)}`, 'docs/data.JSON': '{"a": 1}', 'docs/empty.csv': ' \n',
  'docs/.hidden.md': 'no', 'docs/node_modules/x.md': 'no', 'docs/passwords.txt': 'no', 'docs/paper.pdf': '%PDF', 'docs/run.exe': 'MZ', 'nothing/x.pdf': '%PDF', 'refused/bad.md': 'this one is refused', 'plain.txt': 'a plain text',
};
interface Step { tool: string; args: Record<string, unknown>; near?: Array<[string, number]> | 'broken'; env?: Record<string, string>; file?: unknown; owner?: boolean; primary?: string }
const ingest = (p: unknown): Step => ({ tool: 'ingest_documents', args: p === undefined ? {} : { path: p } });
const search = (query: unknown, near: Step['near'] = [], more: Record<string, unknown> = {}): Step => ({ tool: 'search_documents', args: { query, ...more }, near });
const DOCUMENTS: Step[] = [
  search('tea'), search('tea', 'broken'), ingest(''), ingest(undefined), ingest('../outside'), ingest('nowhere'), ingest('nothing'), ingest('docs/paper.pdf'), ingest('docs/run.exe'), ingest('docs/passwords.txt'), ingest('refused'),
  ingest('docs'), ingest('plain.txt'), ingest('docs/tea.md'), search(''), search('tea', []), search('tea', [['tea', 0.9], ['fact', 0.95], ['unknown', 0.8], ['log', 0.5], ['log1', 0.24]]), search('tea', [['tea', 0.9], ['log', 0.5], ['log1', 0.45]], { topK: 2 }), search('tea', [['tea', 0.2]], { topK: 'x' }), search('tea', [['tea', 0.255]], { topK: -1 }), search('tea', 'broken'),
];

const model = (action: unknown, more: Record<string, unknown> = {}, rest: Partial<Step> = {}): Step => ({ tool: 'model_settings', args: { action, ...more }, owner: true, ...rest });
const MODELS: Step[] = [
  model('status'), model('list', { specialist: 'coding' }), model('list', { specialist: 'the webcam' }), model('List', { specialist: 'backup camera' }), model('fly'), model(undefined), model('set', { specialist: 'camera', model: 'sol' }, { owner: false }), model('reset', { specialist: 'camera' }, { owner: false }),
  model('set', { specialist: 'camera', model: 'sol' }), model('status'), model('set', { specialist: 'eyes', model: 'openai/GPT-6.2-sol' }), model('set', { specialist: 'camera', model: 'terra' }), model('set', { specialist: 'camera', model: 'x/y' }), model('set', { specialist: 'cook', model: 'sol' }), model('set', { specialist: 'fallback', model: 'sol' }), model('set', { specialist: 'research', model: 'terra' }), model('set', { specialist: 'coding', model: 'openai/gpt-6-luna' }),
  model('set', { specialist: 'talk', model: 'flash lite' }, { primary: 'gemini' }), model('set', { specialist: 'talk', model: 'Flash-Lite' }, { primary: 'groq' }), model('status', {}, { primary: 'gemini' }), model('reset', { specialist: 'camera' }), model('reset', { specialist: 'camera' }), model('reset', { specialist: 'nobody' }), model('reset', { specialist: 'jev' }),
  model('status', {}, { file: 'broken' }), model('set', { specialist: 'camera_backup', model: 'opus' }, { file: 'broken' }), model('status', {}, { file: { schemaVersion: 1, selections: { camera: { model: 'openai/gone', by: 'cli', at: 'x' } }, changes: [], browser: { default: 'jarvis' } } }), model('set', { specialist: 'camera', model: 'sol' }, { file: { schemaVersion: 1, selections: {}, changes: [], browser: { default: 'jarvis' } } }),
  model('status', {}, { env: { JARVIS_MODEL_CHOICES_CAMERA: 'Best=google/gemini-9, bad=nobody/x', JARVIS_CAMERA_MODEL: 'google/gemini-9', JARVIS_AGENT_MODEL: 'agent-model', JARVIS_MODEL_CODING: 'openrouter:anthropic/x', JARVIS_FALLBACK_MODEL: 'qwen/q', JARVIS_JEV_MODEL: 'other/jev' } }), model('list', { specialist: 'camera' }, { env: { JARVIS_MODEL_CHOICES_CAMERA: 'google/gemini-9' } }),
];
const CATEGORIES = [undefined, 'BROWSER', 'browser', 'COMPUTER', 'NOTHING'];

export const rest = (work: string): Recording => ({
  name: 'rest',
  about: "Documents, the specialists' models, and what JARVIS can do",
  notHere: () => (process.platform === 'win32' ? 'its folders were read on a Unix system' : undefined),
  async cases() {
    const { toolRegistryV2 } = await import('../../core/toolRegistryV2.js') as any;
    const { chunkText } = await import('../../rag/chunk.js');
    const { memoryManager } = await import('../../memory/memoryManager.js') as any;
    const { capabilityHost } = await import('../../core/capabilities.js') as any;
    const selection = await import('../../core/modelSelection.js') as any;
    const { llmConfig } = await import('../../config/llmconfig.js') as any;
    const real = { embed: memoryManager.embed, near: memoryManager.searchVector, platform: capabilityHost.platform, env: { ...process.env }, primary: llmConfig.primary, fast: llmConfig.fastModel };
    const cases: Case[] = [];
    const tidy = (value: unknown): unknown => {
      let v: any = value;
      try { v = JSON.parse(String(value)); } catch { /* not data */ }
      return JSON.parse(JSON.stringify(v ?? null).split(work).join('<work>').replace(/\d{4}-\d\d-\d\dT[\d:.-]+Z/g, '<when>'));
    };
    const parts = Object.values(TEXTS);
    for (const text of parts) cases.push({ in: { text }, out: chunkText(text).map((c) => ({ ...c, text: (c.text as any).toWellFormed() })) });
    const folder = path.join(work, 'documents'); fs.mkdirSync(folder, { recursive: true });
    for (const [name, text] of Object.entries(FILES)) { const at = path.join(folder, name); fs.mkdirSync(path.dirname(at), { recursive: true }); fs.writeFileSync(at, text); }
    const manifest = path.join(work, 'data', 'rag', 'manifest.json'); fs.rmSync(manifest, { force: true });
    const settings = selection.modelSelection.filePath();
    let step: Step = DOCUMENTS[0]!; let kept: unknown[] = [];
    try {
      memoryManager.embed = async (text: string, id: string) => { if (/refused/.test(text)) throw new Error('not running'); kept.push({ id, text }); };
      memoryManager.searchVector = async (_: string, most: number) => {
        kept.push({ most });
        if (step.near === 'broken') throw new Error('nobody answers');
        const known = fs.existsSync(manifest) ? Object.values(JSON.parse(fs.readFileSync(manifest, 'utf8')).chunks) as any[] : [];
        const id = (name: string) => known.find((c) => c.source.endsWith(name === 'tea' ? 'tea.md' : 'log.txt') && c.chunkIndex === (name === 'log1' ? 1 : 0))?.factId;
        return (step.near ?? []).map(([name, score]) => ({ text: name, score, ...(name === 'fact' ? {} : { fact_id: name === 'unknown' ? 'doc:000000000000:0' : id(name) }) }));
      };
      for (step of DOCUMENTS) {
        kept = [];
        const asked = typeof step.args['path'] === 'string' && step.args['path'] && !step.args['path'].startsWith('..') ? { ...step.args, path: `documents/${step.args['path']}` } : step.args;
        const got = await answer(() => toolRegistryV2.get(step.tool).execute(asked));
        cases.push({ in: step, out: { got: tidy(got), kept: tidy(kept) } });
      }
      const all = JSON.parse(fs.readFileSync(manifest, 'utf8'));
      cases.push({ in: 'what is kept of the documents', out: { version: all.version, chunks: Object.values(all.chunks).map(({ ingestedAt: _, ...c }: any) => c) } });

      const NAMES = Object.keys(process.env).filter((n) => /^JARVIS_(?:MODEL|CAMERA|AGENT_MODEL|FALLBACK_MODEL|JEV_MODEL)/.test(n));
      fs.rmSync(settings, { force: true });
      llmConfig.fastModel = 'fast-model';
      for (step of MODELS) {
        for (const n of [...NAMES, ...Object.keys(process.env).filter((x) => /^JARVIS_(?:MODEL|CAMERA)/.test(x))]) delete process.env[n];
        Object.assign(process.env, step.env); llmConfig.primary = step.primary ?? 'groq';
        if (step.file) { fs.mkdirSync(path.dirname(settings), { recursive: true }); fs.writeFileSync(settings, typeof step.file === 'string' ? step.file : JSON.stringify(step.file)); }
        // As after a start: a store that has read nothing yet.
        const fresh = new selection.ModelSelectionStore(); Object.assign(selection.modelSelection, { loaded: false, listWarnings: [], envDefaults: new Map(), lists: new Map(), data: fresh.data, loadProblem: undefined });
        const tool = toolRegistryV2.get(step.tool);
        const run = () => answer(() => tool.execute(step.args));
        const got = await (step.owner ? selection.asOwner('cli', run) : run());
        const check = typeof got === 'string' ? await tool.verify(step.args, got) : null;
        const file = fs.existsSync(settings) ? fs.readFileSync(settings, 'utf8') : null;
        cases.push({ in: step, out: { got: tidy(got), check, file: tidy(file) } });
        for (const f of fs.existsSync(path.dirname(settings)) ? fs.readdirSync(path.dirname(settings)) : []) if (f.includes('.bad-')) fs.rmSync(path.join(path.dirname(settings), f));
      }
      capabilityHost.platform = () => 'win32';
      for (const category of CATEGORIES) cases.push({ in: { list_capabilities: category ?? null }, out: tidy(await toolRegistryV2.get('list_capabilities').execute(category ? { category } : {})) });
    } finally {
      memoryManager.embed = real.embed; memoryManager.searchVector = real.near; capabilityHost.platform = real.platform; llmConfig.primary = real.primary; llmConfig.fastModel = real.fast;
      for (const n of Object.keys(process.env)) if (!(n in real.env)) delete process.env[n];
      Object.assign(process.env, real.env); fs.rmSync(settings, { force: true }); fs.rmSync(folder, { recursive: true, force: true }); fs.rmSync(path.dirname(manifest), { recursive: true, force: true });
      selection.modelSelection.load();
    }
    return cases;
  },
});
