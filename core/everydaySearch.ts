/**
 * core/everydaySearch.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * A site's search results on screen when the request's browser is not JARVIS
 * Chrome (Phase F, owner's decisions 2–4 of 2026-12-12):
 *
 *   1. The results page JARVIS built is shown in the owner's everyday Chrome
 *      (control/everydayChrome.ts). With Obscura as the browser, the everyday
 *      Chrome is used because Obscura has no window, and the reply says so.
 *   2. Obscura then reads that address on its own, so JARVIS can say what the
 *      results are. That is a separate copy: no sign-in, no cookies, nothing of
 *      Chrome's; Obscura is given the address only. The reply says it is
 *      Obscura's copy and that the Chrome window may show different results;
 *      it never says they are the same.
 *
 * The read-back has its own limit (READ_BACK_MS): site_search and youtube_search
 * run in the registry's sandbox with a 20 s budget (core/toolExecutionSandbox.ts),
 * and a GitHub page took Obscura about 19 s on the owner's PC. Past the limit
 * the page stays shown and the reply says it could not be read in time; the
 * Obscura call still finishes (or times out) on its own, and Obscura's next
 * call waits for it.
 *
 * JARVIS cannot read the everyday Chrome, so the check is "unverifiable".
 * Agents never come here (the callers keep their old path): they do not open
 * pages in the owner's Chrome and do not use Obscura.
 */

import { openShownPage } from '../control/everydayChrome.js';
import { callObscuraTool } from '../control/obscura/obscuraTools.js';
import { noteTaskBrowser, OBSCURA_NO_WINDOW } from './browserChoice.js';
import { obscuraToolDeps } from './tools/obscuraBrowserTools.js';
import { untrusted } from '../security/untrustedText.js';

/** What the reply and the result say about what Obscura read. */
export const OBSCURA_COPY_NOTE =
  'Read separately by Obscura, without your sign-in or anything of your Chrome\'s; your Chrome window may show different results.';

export type SiteKey = 'github' | 'youtube' | 'other';

/** Opening Chrome (up to 1.5 s) and this together stay under the sandbox's 20 s budget. */
export const READ_BACK_MS = 14_000;
/** Seam for the tests. */
export const everydaySearchDeps = { readBackMs: READ_BACK_MS };

export interface EverydaySearchRequest {
  /** The site as said: "GitHub", "YouTube", "Wikipedia" … */
  site: string;
  key: SiteKey;
  query: string;
  /** The address JARVIS built for the site's results. */
  url: string;
  /** The hosts JARVIS builds addresses for (the launcher refuses any other). */
  hosts: readonly string[];
  /** Obscura was the request's browser; it has no window. */
  obscuraHadNoWindow: boolean;
  /** "Play …": a video cannot be picked or played in the everyday Chrome. */
  playRequested?: boolean;
}

const GITHUB_NOT_REPOS = new Set([
  'about', 'apps', 'collections', 'contact', 'customer-stories', 'enterprise', 'events', 'explore', 'features', 'github', 'login',
  'marketplace', 'new', 'notifications', 'orgs', 'organizations', 'pricing', 'pulls', 'issues', 'readme', 'resources', 'search',
  'security', 'settings', 'signup', 'site', 'solutions', 'sponsors', 'team', 'topics', 'trending', 'codespaces', 'join', 'premium-support',
]);

const clean = (s: string, n: number) => s.replace(/[\u0000-\u001f\u007f]+/g, ' ').replace(/\s+/g, ' ').trim().slice(0, n);

/** The results a site's links name, in page order (at most five). */
export function resultNames(key: SiteKey, linksText: string): string[] {
  const out: string[] = [];
  for (const line of linksText.split('\n')) {
    let link: { text?: unknown; href?: unknown };
    try { link = JSON.parse(line); } catch { continue; }
    const text = clean(String(link.text ?? ''), 100);
    let u: URL;
    try { u = new URL(String(link.href ?? '')); } catch { continue; }
    if (!text) continue;
    if (key === 'github') {
      const parts = u.pathname.split('/').filter(Boolean);
      if (u.hostname !== 'github.com' || parts.length !== 2 || u.search || GITHUB_NOT_REPOS.has(parts[0]!.toLowerCase())) continue;
    } else if (key === 'youtube') {
      if (!/(^|\.)youtube\.com$/.test(u.hostname) || u.pathname !== '/watch' || !u.searchParams.get('v')) continue;
    } else {
      continue;
    }
    if (!out.includes(text)) out.push(text);
    if (out.length === 5) break;
  }
  return out;
}

const list = (names: string[]) => names.length === 1 ? `"${names[0]}"`
  : `${names.slice(0, -1).map((n) => `"${n}"`).join(', ')} and "${names[names.length - 1]}"`;

/** Shows the results in the everyday Chrome, then reads them separately with Obscura. */
export async function showSearchInEverydayChrome(req: EverydaySearchRequest): Promise<Record<string, unknown>> {
  const q = clean(req.query, 80);
  const shown = await openShownPage(req.url, req.hosts);
  if (!shown.ok) {
    return { success: false, action: 'search', query: req.query, url: req.url, error: shown.error ?? 'The page could not be opened in your everyday Chrome.' };
  }
  noteTaskBrowser('everyday');

  // Obscura's own copy: the address only, within its own time limit.
  let names: string[] = [];
  const readBack = async (): Promise<Record<string, unknown>> => {
    const nav = await callObscuraTool('obscura_navigate', { url: req.url }, obscuraToolDeps.supervisor);
    if (!nav.ok) return { read: false, why: clean(nav.text, 200) };
    const links = await callObscuraTool('obscura_links', { limit: 300 }, obscuraToolDeps.supervisor);
    if (!links.ok) return { read: false, why: clean(links.text, 200) };
    names = resultNames(req.key, links.text);
    return {
      read: true,
      note: OBSCURA_COPY_NOTE,
      ...(nav.page ? { address: nav.page.url, title: clean(nav.page.title, 160) } : {}),
      results: names,
      page_text: untrusted('obscura-page', names.length ? names.join('\n') : links.text, 4000),
    };
  };
  const limit = everydaySearchDeps.readBackMs;
  let timer: NodeJS.Timeout | undefined;
  const late = new Promise<Record<string, unknown>>((resolve) => {
    timer = setTimeout(() => resolve({ read: false, why: `Obscura did not finish reading it within ${Math.round(limit / 1000)} s` }), limit);
  });
  const obscura = await Promise.race([readBack().catch((err) => ({ read: false, why: clean(String((err as Error)?.message ?? err), 200) })), late]);
  clearTimeout(timer);
  if (obscura['read'] !== true) names = [];

  const where = `the ${req.site} search for "${q}" in your everyday Chrome, sir.`;
  const opened = req.obscuraHadNoWindow ? `Obscura has no window, so I opened ${where}` : `I opened ${where}`;
  const play = req.playRequested ? ' I can\'t pick or play a video in your Chrome, so please choose one there.' : '';
  const read = obscura['read'] !== true
    ? ` I could not read the results myself: ${String(obscura['why'] ?? 'Obscura did not answer').replace(/\.$/, '').slice(0, 120)}.`
    : names.length
      ? ` Separately, Obscura read that search without your sign-in; the first results it saw were ${list(names.slice(0, 3))}. Your Chrome may show different results.`
      : ' Separately, Obscura read that search without your sign-in but found no results it could name; your Chrome may show different results.';
  const spoken = `${opened}${play}${read}`;

  return {
    success: true,
    action: 'search',
    query: req.query,
    url: req.url,
    did: `opened ${req.site} results for "${q}" in the everyday Chrome`,
    shown: { browser: 'everyday', url: req.url, note: 'Shown in your everyday Chrome; JARVIS cannot read that window.' },
    ...(req.obscuraHadNoWindow ? { windowNote: OBSCURA_NO_WINDOW } : {}),
    obscura,
    check: { status: 'unverifiable', evidence: 'it is shown in your everyday Chrome, which JARVIS cannot read' },
    spoken,
    message: spoken,
  };
}
