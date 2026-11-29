/**
 * tests/contentPartsL6Test.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * Review INDEPENDENT_REVIEW.md L6, tracker MM-1A-P5 (owner approval
 * 2026-11-28 for bridge/modelRouter.ts): a provider is sent only the message
 * parts it can take. Before, the router checked images and tools only; an
 * audio, document or file part went to the provider, and the Claude adapter
 * dropped it without a word (bridge/anthropicProvider.ts textOf).
 *
 *   A  text parts are sent as before
 *   B  an audio part is refused by a provider without audio input, and sent
 *      to one that declares it
 *   C  a document, file or unknown part is refused by any provider that
 *      declares its capabilities: no adapter sends such parts
 *   D  the provider is not called; failover cannot reach a provider that
 *      would drop the part; a streamed request is refused the same way
 *   E  unchanged: images, tools, and a provider that declares nothing
 *
 * Scripted providers; no network.
 */

for (const name of ['GROQ_API_KEY', 'GEMINI_API_KEY', 'JARVIS_LLM_PROVIDER', 'JARVIS_FALLBACK_BASE_URL', 'JARVIS_FALLBACK_API_KEY', 'ANTHROPIC_API_KEY']) process.env[name] = '';
for (const k of Object.keys(process.env)) if (k.startsWith('JARVIS_MODEL_') || k.startsWith('JARVIS_PROVIDER_')) delete process.env[k];

const { ModelRouter } = await import('../bridge/modelRouter.js');

let passed = 0;
let failed = 0;
function ok(label: string, condition: boolean, detail = ''): void {
  if (condition) { console.log(`  PASS: ${label}${detail ? ` (${detail})` : ''}`); passed++; }
  else { console.error(`  FAIL: ${label}${detail ? ` (${detail})` : ''}`); failed++; }
}
const settle = <T>(p: Promise<T>) => p.then((v) => ({ ok: true as const, v }), (e) => ({ ok: false as const, e: String((e as Error)?.message ?? e) }));

/** `caps`: what it declares on top of the defaults (no image, no audio); null: it declares nothing. */
function provider(name: string, caps: Partial<Record<string, boolean>> | null = {}) {
  const c = { calls: 0, provider: undefined as unknown as Record<string, unknown> };
  const full = caps ? { streaming: true, toolCalling: true, structuredOutput: false, imageInput: false, audioInput: false, audioOutput: false, webSearch: false, reportsUsage: true, reportsStreamUsage: false, cancellation: true, ownBreaker: false, ...caps } : undefined;
  c.provider = {
    isConfigured: () => true,
    async chat() { c.calls++; return { content: `${name} answered` }; },
    async *streamChat() { c.calls++; yield `${name} streamed`; },
    ...(full ? { capabilities: () => full } : {}),
  };
  return c;
}
function routerWith(order: string[], providers: Record<string, Record<string, unknown>>) {
  const r = new ModelRouter(order[0]!);
  for (const [n, p] of Object.entries(providers)) r.registerProvider(n, p as never);
  (r as any).failoverOrder = (name?: string) => (name ? [name] : order);
  return r;
}
const ask = (...parts: unknown[]) => ({ messages: [{ role: 'user' as const, content: [{ type: 'text', text: 'Please look at this.' }, ...parts] }] });
const AUDIO = { type: 'input_audio', input_audio: { data: 'UklGRg==', format: 'wav' } };
const PARTS: Record<string, unknown> = {
  'an Anthropic document': { type: 'document', source: { type: 'base64', media_type: 'application/pdf', data: 'JVBERi0=' } },
  'an OpenAI file': { type: 'file', file: { file_id: 'file-1' } },
  'a Responses input_file': { type: 'input_file', file_id: 'file-1' },
  'an unknown part type': { type: 'video', url: 'x' },
  'a part with no type': { data: 'x' },
};

console.log('\n=== A provider is sent only the parts it can take (L6) ===\n');

console.log('--- A. Text parts are sent as before ---');
{
  const p = provider('a');
  const r = routerWith(['a'], { a: p.provider });
  const res = await settle(r.chat(ask({ type: 'text', text: 'and this' }, { type: 'input_text', text: 'and this too' })));
  ok('A  text and input_text parts: answered', res.ok && res.v.content === 'a answered', res.ok ? res.v.content : res.e);
  const s = await settle(r.chat({ messages: [{ role: 'user' as const, content: 'plain string' }, { role: 'assistant' as const, content: null }] }));
  ok('A  string and null content: answered', s.ok, s.ok ? '' : s.e);
}

console.log('\n--- B. Audio ---');
{
  const deaf = provider('deaf');
  const r = routerWith(['deaf'], { deaf: deaf.provider });
  const res = await settle(r.chat(ask(AUDIO)));
  ok('B  a provider without audio input is not called', deaf.calls === 0, `${deaf.calls} call(s)`);
  ok('B  …and the request fails with the reason', !res.ok && /no audio input/.test(res.e), res.ok ? `answered: ${res.v.content}` : res.e);
  const res2 = await settle(r.chat(ask({ type: 'audio', audio: { data: 'x' } })));
  ok('B  the same for a part of type "audio"', !res2.ok && /no audio input/.test(res2.e) && deaf.calls === 0, res2.ok ? 'answered' : res2.e);
  const hearing = provider('hearing', { audioInput: true });
  const deaf2 = provider('deaf');
  const r2 = routerWith(['deaf', 'hearing'], { deaf: deaf2.provider, hearing: hearing.provider });
  const res3 = await settle(r2.chat(ask(AUDIO)));
  ok('B  failover skips it and reaches a provider with audio input', res3.ok && res3.v.content === 'hearing answered' && deaf2.calls === 0, res3.ok ? res3.v.content : res3.e);
}

console.log('\n--- C. Documents, files and unknown parts ---');
for (const [what, part] of Object.entries(PARTS)) {
  const p = provider('a', { imageInput: true, audioInput: true });
  const r = routerWith(['a'], { a: p.provider });
  const res = await settle(r.chat(ask(part)));
  ok(`C  ${what}: not sent`, p.calls === 0, `${p.calls} call(s)`);
  ok(`C  …refused with the reason`, !res.ok && /cannot take this request/.test(res.e) && /part/.test(res.e), res.ok ? `answered: ${res.v.content}` : res.e);
}
{
  const p = provider('a');
  const r = routerWith(['a'], { a: p.provider });
  const res = await settle(r.chat({ messages: [{ role: 'system' as const, content: [{ type: 'document', source: { type: 'text', data: 'x' } }] }, { role: 'user' as const, content: 'hi' }] }));
  ok('C  a document part in the system message is refused too', !res.ok && p.calls === 0, res.ok ? 'answered' : res.e);
}

console.log('\n--- D. Not sent by any path ---');
{
  const a = provider('a');
  const b = provider('b');
  const r = routerWith(['a', 'b'], { a: a.provider, b: b.provider });
  const res = await settle(r.chat(ask(PARTS['an Anthropic document'])));
  ok('D  failover does not reach another provider that would drop it', !res.ok && a.calls === 0 && b.calls === 0, `${a.calls + b.calls} call(s); ${res.ok ? 'answered' : res.e}`);
  let text = '';
  const s = await settle((async () => { for await (const piece of r.streamChat(ask(AUDIO))) text += piece; })());
  ok('D  a streamed request with an audio part: not streamed, not answered', !s.ok && text === '' && a.calls === 0 && b.calls === 0, `${a.calls + b.calls} call(s); ${s.ok ? `streamed ${JSON.stringify(text)}` : s.e}`);
}

console.log('\n--- E. Unchanged ---');
{
  const p = provider('a');
  const r = routerWith(['a'], { a: p.provider });
  const img = await settle(r.chat(ask({ type: 'image_url', image_url: { url: 'data:image/png;base64,iVBORw0KGgo=' } })));
  ok('E  an image is still refused without image input', !img.ok && /no image input/.test(img.e) && p.calls === 0, img.ok ? 'answered' : img.e);
  const seeing = provider('seeing', { imageInput: true });
  const r2 = routerWith(['seeing'], { seeing: seeing.provider });
  const img2 = await settle(r2.chat(ask({ type: 'image', source: { type: 'base64', media_type: 'image/png', data: 'x' } })));
  ok('E  …and sent to a provider with image input', img2.ok && seeing.calls === 1, img2.ok ? img2.v.content : img2.e);
  const noTools = provider('noTools', { toolCalling: false });
  const r3 = routerWith(['noTools'], { noTools: noTools.provider });
  const t = await settle(r3.chat({ messages: [{ role: 'user' as const, content: 'x' }], tools: [{ type: 'function', function: { name: 'x', description: 'x', parameters: { type: 'object', properties: {} } } }] }));
  ok('E  tools are still refused without tool calling', !t.ok && /no tool calling/.test(t.e) && noTools.calls === 0, t.ok ? 'answered' : t.e);
  const plain = provider('plain', null);
  const r4 = routerWith(['plain'], { plain: plain.provider });
  const d = await settle(r4.chat(ask(PARTS['an Anthropic document'], AUDIO)));
  ok('E  a provider that declares nothing still gets every part (unknown is not "no")', d.ok && plain.calls === 1, d.ok ? d.v.content : d.e);
}

console.log(`\n=== Results: ${passed} passed, ${failed} failed ===`);
process.exit(failed > 0 ? 1 : 0);
