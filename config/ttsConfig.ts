/**
 * config/ttsConfig.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * Gemini text-to-speech through OpenRouter (POST /api/v1/audio/speech): which
 * models speak, in which order, with which voice. Read on each call, so a
 * change in the environment applies at once. The chain itself is
 * core/tts/ttsChain.ts; the request core/tts/openRouterTts.ts.
 *
 * Verified on 2026-12-05 from OpenRouter's speech model API and TTS guide:
 *   google/gemini-3.8-flash-lite-tts   $0.50/M input, $6/M audio tokens
 *   google/gemini-3.8-flash-tts        $0.50/M input, $9/M audio tokens
 *   both: providers Google AI Studio and Google Vertex; response_format pcm or
 *   wav (mp3 is refused); the same 30 voices; `instructions` accepted;
 *   language detected from the text.
 *
 * Order (the owner's choice): Gemini primary, Gemini secondary, then
 * edge-tts and the offline PC voice in voice/tts.py, as today.
 *
 *   JARVIS_TTS_GEMINI              "on" to use Gemini TTS (default off: it costs money)
 *   JARVIS_TTS_MODE                economy (default): Flash-Lite, then Flash
 *                                  quality: Flash, then Flash-Lite
 *   JARVIS_TTS_GEMINI_FLASH_LITE   "off" leaves Flash-Lite out
 *   JARVIS_TTS_GEMINI_FLASH        "off" leaves Flash out
 *   JARVIS_TTS_FAILOVER            "off": only the primary, then edge-tts / offline
 *   JARVIS_TTS_GEMINI_VOICE        one of the 30 Gemini voices (default Charon)
 *   JARVIS_TTS_GEMINI_STYLE        delivery instructions, never spoken
 *   JARVIS_TTS_ZDR                 Zero Data Retention endpoints only (default true)
 *   JARVIS_TTS_GEMINI_TIMEOUT_MS   one request's time limit (default 8000)
 *   JARVIS_TTS_RECOVERY_S          after a model fails, skip it this long (default 300)
 *   JARVIS_TTS_API_KEY             the voice's own OpenRouter key; when empty,
 *                                  OPENROUTER_API_KEY, then JARVIS_JEV_API_KEY. Never
 *                                  logged. A Windows variable wins over .env (dotenv
 *                                  does not override), and the owner's PC has an
 *                                  OPENROUTER_API_KEY for an account without credit:
 *                                  a name Windows does not set keeps .env in charge.
 */

export type GeminiTtsTier = 'flash-lite' | 'flash';

export const GEMINI_TTS_DEFAULT_MODELS: Readonly<Record<GeminiTtsTier, string>> = {
  'flash-lite': 'google/gemini-3.8-flash-lite-tts',
  flash: 'google/gemini-3.8-flash-tts',
};

/** The 30 voices OpenRouter lists for both models (speech model API, 2026-12-05). */
export const GEMINI_TTS_VOICES: readonly string[] = [
  'Zephyr', 'Puck', 'Charon', 'Kore', 'Fenrir', 'Leda', 'Orus', 'Aoede', 'Callirrhoe', 'Autonoe',
  'Enceladus', 'Iapetus', 'Umbriel', 'Algieba', 'Despina', 'Erinome', 'Algenib', 'Rasalgethi', 'Laomedeia', 'Achernar',
  'Alnilam', 'Schedar', 'Gacrux', 'Pulcherrima', 'Achird', 'Zubenelgenubi', 'Vindemiatrix', 'Sadachbia', 'Sadaltager', 'Sulafat',
];

export const GEMINI_TTS_DEFAULT_VOICE = 'Charon';
export const GEMINI_TTS_DEFAULT_STYLE = 'Speak as JARVIS, a calm, clear and polite assistant, at a natural pace.';

export interface TtsConfig {
  /** JARVIS_TTS_GEMINI=on and a key. */
  enabled: boolean;
  /** Why Gemini is not used, when it is not. */
  offReason?: string;
  mode: 'economy' | 'quality';
  /** The Gemini models to try, in order (after the on/off switches and failover). */
  order: GeminiTtsTier[];
  failover: boolean;
  models: Record<GeminiTtsTier, string>;
  apiKey: string;
  /** Which setting gave the key (never the key itself). */
  keySource: 'JARVIS_TTS_API_KEY' | 'OPENROUTER_API_KEY' | 'JARVIS_JEV_API_KEY' | 'none';
  baseURL: string;
  voice: string;
  /** Set when JARVIS_TTS_GEMINI_VOICE named a voice the models do not list. */
  voiceProblem?: string;
  style: string;
  zdr: boolean;
  timeoutMs: number;
  recoveryMs: number;
}

const off = (v: string | undefined) => /^(off|false|0|no)$/i.test((v ?? '').trim());
const on = (v: string | undefined) => /^(on|true|1|yes)$/i.test((v ?? '').trim());

function intSetting(raw: string | undefined, fallback: number, min: number, max: number): number {
  const n = Number((raw ?? '').trim());
  return raw?.trim() && Number.isFinite(n) && n >= min && n <= max ? Math.floor(n) : fallback;
}

export function ttsConfig(env: Record<string, string | undefined> = process.env): TtsConfig {
  const mode: TtsConfig['mode'] = (env['JARVIS_TTS_MODE'] ?? '').trim().toLowerCase() === 'quality' ? 'quality' : 'economy';
  const preferred: GeminiTtsTier[] = mode === 'quality' ? ['flash', 'flash-lite'] : ['flash-lite', 'flash'];
  const failover = !off(env['JARVIS_TTS_FAILOVER']);
  let order = preferred.filter((t) => !off(env[t === 'flash' ? 'JARVIS_TTS_GEMINI_FLASH' : 'JARVIS_TTS_GEMINI_FLASH_LITE']));
  if (!failover) order = order.slice(0, 1);

  const voiceKey = (env['JARVIS_TTS_API_KEY'] ?? '').trim();
  const ownKey = (env['OPENROUTER_API_KEY'] ?? '').trim();
  const jevKey = (env['JARVIS_JEV_API_KEY'] ?? '').trim();
  const apiKey = voiceKey || ownKey || jevKey;
  const keySource: TtsConfig['keySource'] = voiceKey ? 'JARVIS_TTS_API_KEY' : ownKey ? 'OPENROUTER_API_KEY' : jevKey ? 'JARVIS_JEV_API_KEY' : 'none';

  const askedVoice = (env['JARVIS_TTS_GEMINI_VOICE'] ?? '').trim();
  const known = GEMINI_TTS_VOICES.find((v) => v.toLowerCase() === askedVoice.toLowerCase());
  const voice = known ?? GEMINI_TTS_DEFAULT_VOICE;

  const switchedOn = on(env['JARVIS_TTS_GEMINI']);
  const offReason = !switchedOn ? 'JARVIS_TTS_GEMINI is not "on"'
    : !apiKey ? 'no OpenRouter key (JARVIS_TTS_API_KEY, OPENROUTER_API_KEY or JARVIS_JEV_API_KEY)'
      : !order.length ? 'both Gemini models are turned off'
        : undefined;

  return {
    enabled: !offReason,
    ...(offReason ? { offReason } : {}),
    mode,
    order,
    failover,
    models: {
      'flash-lite': (env['JARVIS_TTS_FLASH_LITE_MODEL'] ?? '').trim() || GEMINI_TTS_DEFAULT_MODELS['flash-lite'],
      flash: (env['JARVIS_TTS_FLASH_MODEL'] ?? '').trim() || GEMINI_TTS_DEFAULT_MODELS.flash,
    },
    apiKey,
    keySource,
    baseURL: ((env['JARVIS_TTS_BASE_URL'] ?? '').trim() || 'https://openrouter.ai/api').replace(/\/+$/, ''),
    voice,
    ...(askedVoice && !known ? { voiceProblem: `"${askedVoice.slice(0, 40)}" is not a Gemini voice; using ${GEMINI_TTS_DEFAULT_VOICE}` } : {}),
    style: (env['JARVIS_TTS_GEMINI_STYLE'] ?? '').trim() || GEMINI_TTS_DEFAULT_STYLE,
    zdr: !off(env['JARVIS_TTS_ZDR']),
    timeoutMs: intSetting(env['JARVIS_TTS_GEMINI_TIMEOUT_MS'], 8_000, 1_000, 60_000),
    recoveryMs: intSetting(env['JARVIS_TTS_RECOVERY_S'], 300, 0, 86_400) * 1_000,
  };
}

/** One line for the start-up log and the Control Center: never the key. */
export function describeTtsConfig(c: TtsConfig): string {
  if (!c.enabled) return `Gemini TTS off (${c.offReason}); edge-tts, then the offline voice.`;
  const names = c.order.map((t) => (t === 'flash' ? 'Gemini Flash' : 'Gemini Flash-Lite'));
  return `${c.mode} mode: ${[...names, 'edge-tts', 'offline voice'].join(' → ')}; voice ${c.voice}${c.zdr ? ', ZDR only' : ''}; key from ${c.keySource}.`;
}
