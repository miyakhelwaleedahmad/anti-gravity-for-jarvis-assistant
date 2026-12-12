/**
 * core/tools/browserSettingsTool.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * browser_settings (Phase B, owner's decision of 2026-12-11): which Chrome
 * JARVIS uses when a request names none.
 *
 *   status  "Which browser is my default?": the default, and honestly what
 *           JARVIS can and cannot do in each Chrome.
 *   set     "Set my everyday Chrome as default browser" / "Set JARVIS Chrome
 *           as default browser" / "Set Obscura as default browser" (Phase F;
 *           only when Obscura is set up): saved in the existing settings file
 *           (core/browserChoice.ts); kept across restarts.
 *
 * A change comes only from the owner's own request: never from an agent, and
 * never without a request (a goal or a background task). The metadata is the
 * tool's own (core/toolCatalog.ts is protected).
 */

import type { AgentTool } from '../toolRegistryV2.js';
import type { Verification } from '../verifiers.js';
import { getAgentPath, getRequestSource } from '../traceContext.js';
import { BROWSER_NAMES, browserFromWord, defaultBrowser, setDefaultBrowser, type BrowserId } from '../browserChoice.js';
import { obscuraCommand } from '../../control/obscura/obscuraConfig.js';

const ACTIONS = ['status', 'set'] as const;
type Action = typeof ACTIONS[number];

const CAN_DO: Readonly<Record<BrowserId, string>> = {
  everyday: 'I can open pages there, but I can\'t read, search or click in it yet; for that, say "in JARVIS Chrome"',
  jarvis: 'I can open, read, search and click there; say "in my Chrome" to open a page in your everyday Chrome',
  obscura: 'I can open and read public pages there in the background, without your sign-ins; it has no window, so a page you ask to see on screen opens in your everyday Chrome, and I say so',
};

/** Why Obscura cannot be the default on this PC, or undefined when it is set up. */
function obscuraNotSetUp(): string | undefined {
  try { obscuraCommand(process.env); return undefined; } catch (err) { return err instanceof Error ? err.message : String(err); }
}

function statusText(): string {
  const d = defaultBrowser();
  return `Your default browser is ${BROWSER_NAMES[d]}, sir. ${CAN_DO[d]}.`;
}

/** A change is checked by reading the settings file again. */
async function verifyChange(args: Record<string, unknown>, output?: string): Promise<Verification> {
  const action = String(args['action'] ?? '').toLowerCase();
  if (action !== 'set') return { status: 'unverifiable', evidence: 'nothing was changed' };
  // Refused on purpose (Obscura not set up, …): nothing was meant to change.
  try { if (JSON.parse(String(output ?? '{}'))?.ok === false) return { status: 'unverifiable', evidence: 'nothing was changed' }; } catch { /* not JSON */ }
  const wanted = browserFromWord(args['browser']);
  if (!wanted) return { status: 'unverifiable', evidence: 'no known browser was named' };
  const saved = defaultBrowser();
  return saved === wanted
    ? { status: 'verified', evidence: `the saved default is ${BROWSER_NAMES[saved]}` }
    : { status: 'failed', evidence: `the saved default is ${BROWSER_NAMES[saved]}, not ${BROWSER_NAMES[wanted]}` };
}

export const browserSettingsTool: AgentTool = {
  name: 'browser_settings',
  description:
    'Use for "which browser is my default?" (action status) and "set my everyday Chrome as default browser" / ' +
    '"set JARVIS Chrome as default browser" / "set Obscura as default browser" (action set, browser everyday, jarvis ' +
    'or obscura). The default is the browser JARVIS uses when a request names none; "… in my Chrome", "… in JARVIS ' +
    'Chrome" or "… in Obscura" always wins.',
  riskLevel: 'low',
  inputSchema: {
    action: { type: 'string', description: 'status | set', required: true, enum: [...ACTIONS] },
    browser: { type: 'string', description: 'everyday (the owner\'s own Chrome), jarvis (JARVIS Chrome) or obscura (JARVIS\'s research browser, no window), for set', required: false, enum: ['everyday', 'jarvis', 'obscura'] },
  },
  fallbacks: [],
  // A choice is saved once; asking again is the owner's decision, not a retry's.
  retryPolicy: { maxRetries: 0 },
  verify: verifyChange,
  meta: {
    category: 'SYSTEM',
    risk: 1,
    reversible: 'yes',
    external: 'none',
    effect: 'Shows or changes which browser JARVIS uses when a request names none. A change is saved.',
    output: { format: 'json', description: 'ok, changed, default, text' },
    actions: {
      status: { risk: 0, reversible: 'yes', effect: 'Reads the default browser.' },
      set: { risk: 1, reversible: 'yes', effect: 'Sets the default browser until the owner changes it.' },
    },
  },

  // The owner's mistakes (an unknown browser) come back as ok:false, not as a tool
  // failure. A change that is not the owner's own request is refused.
  async execute(args) {
    const action = String(args['action'] ?? '').toLowerCase() as Action;
    if (!ACTIONS.includes(action)) return JSON.stringify({ ok: false, changed: false, text: `Unknown action "${String(args['action'])}": use status or set.` });
    if (action === 'status') return JSON.stringify({ ok: true, changed: false, default: defaultBrowser(), text: statusText() });

    if (getAgentPath() || !getRequestSource()) {
      throw new Error('Refused by safety policy: only the owner\'s own request can change the default browser.');
    }
    const wanted = browserFromWord(args['browser']);
    if (!wanted) {
      return JSON.stringify({ ok: false, changed: false, default: defaultBrowser(), text: `"${String(args['browser'] ?? '')}" is not a browser I know, sir: it is your everyday Chrome, JARVIS Chrome or Obscura. Nothing was changed.` });
    }
    if (wanted === 'obscura') {
      const why = obscuraNotSetUp();
      if (why) return JSON.stringify({ ok: false, changed: false, default: defaultBrowser(), text: `Obscura isn't set up on this PC, sir, so the default is still ${BROWSER_NAMES[defaultBrowser()]}. ${why.replace(/^Obscura is not set up: s/, 'S')}` });
    }
    if (defaultBrowser() === wanted) return JSON.stringify({ ok: true, changed: false, default: wanted, text: `${BROWSER_NAMES[wanted]} is already your default browser, sir.` });
    const error = setDefaultBrowser(wanted, getRequestSource() ?? 'owner');
    if (error) return JSON.stringify({ ok: false, changed: false, default: defaultBrowser(), text: `The choice could not be saved (${error}), so the default is still ${BROWSER_NAMES[defaultBrowser()]}, sir.` });
    return JSON.stringify({ ok: true, changed: true, default: wanted, text: `${BROWSER_NAMES[wanted].replace(/^your/, 'Your')} is now your default browser, sir. ${CAN_DO[wanted]}.` });
  },
};
