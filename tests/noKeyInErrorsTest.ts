/**
 * tests/noKeyInErrorsTest.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * PC run 2026-12-24: the owner typed "approve" while the backup model was
 * still writing a reply. The request was cancelled, and the console showed the
 * whole axios error: the request, with its Authorization header (the API key,
 * twice) and the conversation. The log was then shared.
 *
 *   1. bridge/openaiProvider.ts: an error of any kind (refused, server error,
 *      cancelled, timed out, not reachable) holds neither the key nor the
 *      request, however deep it is printed. The kind it is put in
 *      (bridge/llmStatus.ts), its message, status and code stay as they were.
 *   2. The owner's case through the orchestrator and the real router: nothing
 *      printed holds the key. Also when the backup model fails.
 *
 * The backup model is a local stand-in; the keys here are made up.
 */
import * as fs from 'fs';
import * as http from 'http';
import type { AddressInfo } from 'net';
import * as os from 'os';
import * as path from 'path';
import { format, inspect } from 'util';
import { installFakeTts } from './fakeTts.js';

const workspace = fs.mkdtempSync(path.join(os.tmpdir(), 'jarvis-no-key-'));
for (const dir of ['memory', 'data']) fs.mkdirSync(path.join(workspace, dir), { recursive: true });

/** Shaped like a real key, and one no pattern knows. */
const KEYS = [`sk-or-v1-${'0f'.repeat(32)}`, 'plain-local-key-7731'];
const PRIVATE = 'the owner lives at a private place';

/** What the stand-in does with the next requests. */
let mode: 'hang' | number = 'hang';
let tools: { name: string; args: unknown }[] | undefined;
let waiting = 0;
const server = http.createServer((req, res) => {
  let text = '';
  req.on('data', (d) => { text += d; });
  req.on('end', () => {
    const body = JSON.parse(text);
    res.setHeader('content-type', 'application/json');
    if (body.tools?.length && tools) {
      const calls = tools; tools = undefined;
      res.end(JSON.stringify({ choices: [{ message: { content: null, tool_calls: calls.map((t, i) => ({ id: `c${i}`, type: 'function', function: { name: t.name, arguments: JSON.stringify(t.args) } })) }, finish_reason: 'tool_calls' }] }));
      return;
    }
    if (mode === 'hang') { waiting++; return; }
    res.statusCode = mode;
    res.end(JSON.stringify(mode === 200 ? { choices: [{ message: { content: 'Fine, sir.' }, finish_reason: 'stop' }] } : { error: { message: 'refused' } }));
  });
});
await new Promise<void>((r) => server.listen(0, '127.0.0.1', () => r()));
const url = `http://127.0.0.1:${(server.address() as AddressInfo).port}/v1`;

process.env['JARVIS_WORKSPACE_ROOT'] = workspace;
process.env['JARVIS_DATA_ROOT'] = workspace;
process.env['JARVIS_FALLBACK_BASE_URL'] = url;
process.env['JARVIS_FALLBACK_MODEL'] = 'stand-in';
process.env['JARVIS_FALLBACK_API_KEY'] = KEYS[0]!;
process.env['JARVIS_LLM_TIMEOUT_MS'] = '1500';
process.env['NO_PROXY'] = '127.0.0.1';
process.env['no_proxy'] = '127.0.0.1';
process.chdir(workspace);

let passed = 0;
let failed = 0;
const realLog = console.log.bind(console);
/** Never prints what it was given when a key is in it. */
const safe = (s: string) => KEYS.reduce((t, k) => t.split(k).join('<KEY>'), s).slice(0, 200);
function ok(label: string, condition: boolean, detail = ''): void {
  if (condition) { realLog(`  PASS: ${label}${detail ? ` (${safe(detail)})` : ''}`); passed++; }
  else { realLog(`  FAIL: ${label}${detail ? ` (${safe(detail)})` : ''}`); failed++; }
}
const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));
const until = async (cond: () => boolean, ms = 8_000) => { const t0 = Date.now(); while (!cond() && Date.now() - t0 < ms) await sleep(20); return cond(); };

const { OpenAICompatibleProvider } = await import('../bridge/openaiProvider.js');
const { classifyLLMError } = await import('../bridge/llmStatus.js');

realLog('\n=== An error never shows the API key ===\n');
realLog('--- 1. The backup provider\'s errors ---');
{
  const everything = (e: unknown) => [inspect(e, { depth: Infinity, showHidden: true, maxStringLength: Infinity, maxArrayLength: Infinity }), format('failed:', e), JSON.stringify(e), String((e as Error)?.stack)].join('\n');
  const fail = async (key: string, m: typeof mode, at = url, abortAfter?: number): Promise<any> => {
    mode = m;
    const stop = new AbortController();
    if (abortAfter !== undefined) setTimeout(() => stop.abort(), abortAfter);
    try {
      await new OpenAICompatibleProvider(at, key, 'stand-in').chat({ messages: [{ role: 'user', content: PRIVATE }], ...(abortAfter !== undefined ? { signal: stop.signal } : {}) } as any);
      return undefined;
    } catch (e) { return e; }
  };
  const closed = await new Promise<string>((r) => { const s = http.createServer(); s.listen(0, '127.0.0.1', () => { const p = (s.address() as AddressInfo).port; s.close(() => r(`http://127.0.0.1:${p}/v1`)); }); });
  for (const key of KEYS) {
    for (const [what, err, want] of [
      ['cancelled', await fail(key, 'hang', url, 100), { kind: 'unknown', message: /^canceled$/, code: 'ERR_CANCELED', name: 'CanceledError' }],
      ['timed out', await fail(key, 'hang'), { kind: 'timeout', message: /timeout of 1500ms exceeded/, code: 'ECONNABORTED' }],
      ['no credits (402)', await fail(key, 402), { kind: 'bad_request', message: /status code 402/, status: 402 }],
      ['wrong key (401)', await fail(key, 401), { kind: 'auth', message: /status code 401/, status: 401 }],
      ['too many requests (429)', await fail(key, 429), { kind: 'rate_limit', message: /status code 429/, status: 429 }],
      ['server error (503)', await fail(key, 503), { kind: 'server', message: /status code 503/, status: 503 }],
      ['not reachable', await fail(key, 'hang', closed), { kind: 'network', message: /ECONNREFUSED/, code: 'ECONNREFUSED' }],
    ] as [string, any, any][]) {
      const all = everything(err);
      const label = `1. ${key === KEYS[0] ? 'OpenRouter-shaped key' : 'other key'}, ${what}`;
      ok(`${label}: an error, without the key`, err instanceof Error && !all.includes(key) && !/Authorization/i.test(all));
      ok(`${label}: without the conversation`, err instanceof Error && !all.includes(PRIVATE));
      ok(`${label}: still the same error`, classifyLLMError(err).kind === want.kind && want.message.test(err?.message ?? '') && (want.status === undefined || err?.status === want.status)
        && (want.code === undefined || err?.code === want.code) && (want.name === undefined || err?.name === want.name), `${classifyLLMError(err).kind}: ${err?.name} ${err?.code} ${err?.status} ${err?.message}`);
    }
  }
  mode = 200;
  const fine = await new OpenAICompatibleProvider(url, KEYS[0]!, 'stand-in').chat({ messages: [{ role: 'user', content: 'x' }] } as any);
  ok('1. an answer still arrives', fine.content === 'Fine, sir.', fine.content);
}

realLog('\n--- 2. The owner\'s case ---');
{
  const { registerAllTools } = await import('../core/tools/index.js');
  const { toolRegistryV2 } = await import('../core/toolRegistryV2.js');
  const { orchestrator } = await import('../core/orchestrator.js');
  const { modelRouter } = await import('../bridge/modelRouter.js');
  const { nodeBridge } = await import('../bridge/nodeBridge.js');
  await (await import('../memory/memoryManager.js')).memoryManager.init();
  await (await import('../core/goalManager.js')).goalManager.init();
  registerAllTools();
  await (orchestrator as any).skillsReady;
  const down = async () => { throw new Error('LLM_TIMEOUT after 10000ms'); };
  (modelRouter as any).registerProvider((modelRouter as any).primary, { isConfigured: () => true, chat: down, streamChat: async function* () { await down(); yield ''; } });
  installFakeTts(orchestrator, nodeBridge, 5, [], true);
  (toolRegistryV2.get('list_capabilities')! as any).execute = async () => JSON.stringify({ success: true, groups: ['apps'] });

  // Everything written to the console, as the console writes it.
  let printed = '';
  for (const how of ['log', 'warn', 'error', 'info', 'debug'] as const) (console as any)[how] = (...a: unknown[]) => { printed += `${format(...a)}\n`; };
  const clean = () => !KEYS.some((k) => printed.includes(k)) && !/Authorization/i.test(printed);

  mode = 'hang'; waiting = 0; tools = [{ name: 'list_capabilities', args: {} }];
  const first = orchestrator.process('approved approved approved', 'voice');
  const inReply = await until(() => waiting > 0, 1_200);
  mode = 200;
  await orchestrator.process('tell me about the printing press', 'cli');
  await first;
  await sleep(100);
  ok('2. a new request cancels the reply being written, and the error is printed', inReply && /Synthesis error/.test(printed), `${/Synthesis error/.test(printed)}`);
  ok('2. …without the key', clean());
  ok('2. …and without the conversation', !/untrusted_context/.test(printed));

  printed = ''; mode = 402; tools = [{ name: 'list_capabilities', args: {} }];
  await orchestrator.process('start the dev server on port 3456', 'cli');
  await sleep(100);
  ok('2. the backup model fails: printed, without the key', /402/.test(printed) && clean(), `${/402/.test(printed)}`);
}

realLog(`\n=== Results: ${passed} passed, ${failed} failed ===`);
server.closeAllConnections();
server.close();
process.chdir(os.tmpdir());
try { fs.rmSync(workspace, { recursive: true, force: true }); } catch { /* a temp folder */ }
process.exit(failed > 0 ? 1 : 0);
