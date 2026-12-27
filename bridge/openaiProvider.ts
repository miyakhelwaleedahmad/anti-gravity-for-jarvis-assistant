/**
 * bridge/openaiProvider.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * A provider for any OpenAI-compatible chat-completions endpoint — OpenAI
 * itself, Together, OpenRouter, Ollama's compatibility layer, or a local
 * llama.cpp server.
 *
 * Exists so the reasoning path is not a single point of failure: the router had
 * exactly one provider registered, which made a Groq outage a total reasoning
 * outage (JARVIS-016). This provider stays dormant unless
 * JARVIS_FALLBACK_API_KEY (or JARVIS_FALLBACK_BASE_URL for a keyless local
 * server) is configured.
 *
 * Deliberately dependency-free: it uses the same axios client already present
 * for Groq rather than adding an SDK.
 */

import axios, { type AxiosInstance } from 'axios';
import { redact } from '../security/redactor.js';
import type { ILLMProvider, ILLMRequest, ILLMResponse, ILLMToolCall, ProviderCapabilities } from './llmTypes.js';
import { classifyLLMError } from './llmStatus.js';
import { healthLedger, LEDGER_PIPELINES } from '../monitoring/healthLedger.js';

const DEFAULT_TIMEOUT_MS = Number(process.env['JARVIS_LLM_TIMEOUT_MS'] ?? 10_000);

/**
 * Tokens asked for on top of the caller's limit (2026-12-23). A model that thinks first spends the limit on
 * thinking: with a spoken reply's 200 the owner heard half a sentence, or nothing. JARVIS_FALLBACK_THINKING_TOKENS.
 */
function thinkingRoom(): number {
  const raw = (process.env['JARVIS_FALLBACK_THINKING_TOKENS'] ?? '').trim();
  return /^\d+$/.test(raw) ? Number(raw) : 1_000;
}

/** The text without the model's thinking, also when it was cut off inside it. */
const withoutThinking = (text: string) => text.replace(/<think>[\s\S]*?(?:<\/think>|$)/g, '').trim();

/** The text up to the end of its last whole sentence; '' when it has none. */
function wholeSentences(text: string): string {
  let end = 0;
  for (const m of text.matchAll(/[.!?…]+["'”’)\]*]*(?=\s|$)/g)) {
    const before = text.slice(0, m.index);
    const after = m.index + m[0].length;
    // "1." at the start of a line is a list number, and "2." at the very end may be the start of "2.5".
    if (/\d$/.test(before) && (/(?:^|\n)\s*\d+$/.test(before) || after === text.length)) continue;
    end = after;
  }
  return text.slice(0, end);
}

/**
 * The error without the request. An axios error carries the whole request: the
 * Authorization header with the API key, and the conversation. Printed with
 * console.error it showed both (owner's PC, 2026-12-24). Kept is what the router
 * and the status line read: name, message, HTTP status and code.
 */
function withoutRequest(err: unknown): Error {
  const e = err as { name?: unknown; message?: unknown; status?: unknown; code?: unknown; response?: { status?: unknown } } | null;
  const clean = new Error(redact(String(e?.message ?? err ?? 'unknown error'))) as Error & { status?: number; code?: string };
  if (typeof e?.name === 'string' && e.name) clean.name = e.name;
  const status = e?.status ?? e?.response?.status;
  if (typeof status === 'number') clean.status = status;
  if (typeof e?.code === 'string') clean.code = e.code;
  return clean;
}

export class OpenAICompatibleProvider implements ILLMProvider {
  private client: AxiosInstance | null = null;

  constructor(
    private readonly baseURL = process.env['JARVIS_FALLBACK_BASE_URL'] ?? 'https://api.openai.com/v1',
    private readonly apiKey = process.env['JARVIS_FALLBACK_API_KEY'] ?? '',
    private readonly model = process.env['JARVIS_FALLBACK_MODEL'] ?? 'gpt-4o-mini',
  ) {}

  /**
   * True when this provider has enough configuration to be worth trying.
   * A local endpoint may legitimately need no key, so a non-default base URL
   * is sufficient on its own.
   */
  isConfigured(): boolean {
    if (this.apiKey.trim()) return true;
    return this.baseURL !== 'https://api.openai.com/v1';
  }

  /** What this adapter passes through (bridge/llmTypes.ts): chat only, no stream, no images. */
  capabilities(): ProviderCapabilities {
    return {
      streaming: false, toolCalling: true, structuredOutput: false, imageInput: false, audioInput: false,
      audioOutput: false, webSearch: false, reportsUsage: true, reportsStreamUsage: false,
      cancellation: true, ownBreaker: false,
    };
  }

  private getClient(): AxiosInstance {
    if (!this.client) {
      this.client = axios.create({
        baseURL: this.baseURL,
        timeout: DEFAULT_TIMEOUT_MS,
        headers: {
          'Content-Type': 'application/json',
          ...(this.apiKey ? { Authorization: `Bearer ${this.apiKey}` } : {}),
        },
      });
    }
    return this.client;
  }

  /** Its outcome goes to the health record, as the backup's (monitoring/healthLedger.ts). A cancelled request is the caller's choice. */
  async chat(request: ILLMRequest): Promise<ILLMResponse> {
    try {
      const answer = await this.ask(request);
      healthLedger.recordBackup(LEDGER_PIPELINES.llm, true, `the backup model (${this.model}) answered`);
      return answer;
    } catch (err) {
      if (this.isConfigured() && !request.signal?.aborted) {
        const c = classifyLLMError(err);
        healthLedger.recordBackup(LEDGER_PIPELINES.llm, false, `the backup model (${this.model}): ${c.kind}: ${redact(String(c.message)).slice(0, 160)}`);
      }
      throw err;
    }
  }

  private async ask(request: ILLMRequest): Promise<ILLMResponse> {
    if (!this.isConfigured()) {
      throw new Error('[OpenAIProvider] Not configured — set JARVIS_FALLBACK_API_KEY or JARVIS_FALLBACK_BASE_URL.');
    }

    const maxTokens = request.max_tokens === undefined ? 1500 : request.max_tokens + thinkingRoom();
    const body: Record<string, unknown> = {
      // Always this provider's own model. request.model names a model of the
      // primary provider ("gemini-3.5-flash", "qwen/qwen3-32b"), which this
      // endpoint does not serve — sending it made every failover fail.
      model: this.model,
      // Gemini's own field (its signature on a tool call) means nothing here and may be refused.
      messages: request.messages.map((m) => (m.tool_calls ? { ...m, tool_calls: m.tool_calls.map(({ extra_content: _, ...call }) => call) } : m)),
      temperature: request.temperature ?? 0.7,
      max_tokens: maxTokens,
    };
    if (request.tools?.length) {
      body['tools'] = request.tools;
      body['tool_choice'] = request.tool_choice ?? 'auto';
    }

    const res = await this.getClient().post('/chat/completions', body, {
      ...(request.signal ? { signal: request.signal } : {}),
    }).catch((err: unknown) => { throw withoutRequest(err); });

    const choice = res.data?.choices?.[0];
    const message = choice?.message ?? {};
    const toolCalls: ILLMToolCall[] | undefined = message.tool_calls?.length
      ? message.tool_calls
      : undefined;

    let content: string = message.content ?? '';
    if (!toolCalls) {
      const cutOff = choice?.finish_reason === 'length';
      let said = withoutThinking(content);
      // A reply that is spoken never stops inside a sentence. Other text (a plan in JSON) is passed on as it came.
      if (cutOff && request.category === 'conversation') content = said = wholeSentences(said);
      // No text is not an answer: said as an error, as for the main provider, JARVIS can answer in its own words.
      if (!said) {
        throw new Error(cutOff
          ? `The backup model used the whole max_tokens budget (${maxTokens}) before answering. Raise JARVIS_FALLBACK_THINKING_TOKENS, or use a model that thinks less.`
          : `The backup model returned empty content (finish_reason=${choice?.finish_reason ?? 'none'}).`);
      }
    }

    return {
      content,
      // The model the endpoint reports it used (never the configured one copied over).
      ...(typeof res.data?.model === 'string' && res.data.model ? { model: res.data.model } : {}),
      ...(toolCalls ? { tool_calls: toolCalls } : {}),
      ...(res.data?.usage
        ? {
            usage: {
              promptTokens: res.data.usage.prompt_tokens ?? null,
              completionTokens: res.data.usage.completion_tokens ?? null,
              totalTokens: res.data.usage.total_tokens ?? null,
            },
          }
        : {}),
    };
  }
}

export const openaiProvider = new OpenAICompatibleProvider();
