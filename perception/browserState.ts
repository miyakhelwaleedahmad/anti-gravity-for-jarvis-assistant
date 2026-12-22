/**
 * perception/browserState.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * What is open in the browser JARVIS can reach, and what a page says
 * (docs/upgrade/BROWSER_CONTROL.md): browser and version, windows, tabs, the
 * tab on screen, and — for one tab — its text or its structure.
 *
 * Read-only, through the fixed scripts in cdpScripts.ts. Page content is the
 * page's own text: callers hand it to the model as untrusted data.
 */

import { cdpPort, cdpVersion, evaluateFixed, listPages, withPage, type CdpTarget } from './cdpClient.js';
import { PAGE_STRUCTURE_SCRIPT, PAGE_TEXT_SCRIPT, TAB_HEALTH_SCRIPT, VISIBILITY_SCRIPT } from './cdpScripts.js';
import { redact, redactDeep } from '../security/redactor.js';
import { rememberElements, type ElementInfo } from './browserRefs.js';

export interface BrowserTab {
  id: string;
  title: string;
  url: string;
  visible: boolean;
  windowId?: number;
  /** The HTTP status of the page's last load, when the browser knows it. */
  status?: number;
  /** Chrome shows its error page instead: ERR_CONNECTION_REFUSED and the like. */
  error?: string;
}

export interface BrowserStateReport {
  browser: string;
  protocol: string;
  windows: Array<{ windowId?: number; tabs: string[] }>;
  tabs: BrowserTab[];
  visibleTab?: BrowserTab;
}

const MAX_TABS = 20;
const PER_TAB_MS = 2_000;

async function tabDetails(target: CdpTarget, port: number): Promise<BrowserTab> {
  const tab: BrowserTab = { id: target.id, title: redact(target.title).slice(0, 200), url: redact(target.url).slice(0, 500), visible: false };
  try {
    await withPage(target, async (session) => {
      // The window comes from the browser, the visibility from the page: a
      // frozen page still gets its window.
      const [visibility, win, health] = await Promise.allSettled([
        evaluateFixed<string>(session, VISIBILITY_SCRIPT, PER_TAB_MS, { reads: true }),
        session.send<{ windowId?: number }>('Browser.getWindowForTarget', { targetId: target.id }, PER_TAB_MS),
        evaluateFixed<{ status?: unknown; error?: unknown }>(session, TAB_HEALTH_SCRIPT, PER_TAB_MS, { reads: true }),
      ]);
      tab.visible = visibility.status === 'fulfilled' && visibility.value === 'visible';
      if (win.status === 'fulfilled' && typeof win.value.windowId === 'number') tab.windowId = win.value.windowId;
      if (health.status === 'fulfilled') {
        const { status, error } = health.value ?? {};
        if (typeof status === 'number' && status > 0) tab.status = status;
        if (typeof error === 'string' && /^(?:NET::)?ERR_[A-Z0-9_]{1,60}$/.test(error)) tab.error = error;
      }
    }, port);
  } catch {
    // A tab that cannot be reached (closed meanwhile, crashed) is listed without details.
  }
  return tab;
}

export async function readBrowserState(port = cdpPort()): Promise<BrowserStateReport> {
  const version = await cdpVersion(port);
  const pages = (await listPages(port)).slice(0, MAX_TABS);
  const tabs = await Promise.all(pages.map((p) => tabDetails(p, port)));
  const windows = new Map<number | undefined, string[]>();
  for (const tab of tabs) windows.set(tab.windowId, [...(windows.get(tab.windowId) ?? []), tab.id]);
  return {
    browser: version.Browser,
    protocol: version['Protocol-Version'],
    windows: [...windows].map(([windowId, ids]) => ({ ...(windowId !== undefined ? { windowId } : {}), tabs: ids })),
    tabs,
    // Only a tab that is on screen; with Chrome minimised there is none (not
    // "the first listed": phase A4, review R6).
    visibleTab: tabs.find((t) => t.visible),
  };
}

/** The tab a request means: by id, by words in its title or URL, or the one on screen. */
/**
 * The tab a request means, by the one finder (perception/tabResolver.ts,
 * phase A4): a TabQuestion when several match and none is on screen, or none
 * is on screen; undefined when no tab matches.
 */
export async function findTab(query: string | undefined, port = cdpPort()): Promise<CdpTarget | undefined> {
  const { resolveTabOrAsk } = await import('./tabResolver.js');
  return resolveTabOrAsk(query, port);
}

export interface PageText { title: string; url: string; text: string; truncated: boolean }

export interface StructureField { label: string; name: string; type: string; required: boolean; value?: string; ref: string }

export interface PageStructure {
  title: string;
  url: string;
  headings: Array<{ level: string; text: string; ref: string }>;
  links: Array<{ text: string; href: string; ref: string }>;
  buttons: Array<{ text: string; type: string; disabled: boolean; submits: boolean; ref: string }>;
  forms: Array<{ action: string; method: string; ref: string; fields: StructureField[] }>;
  /** Fields outside any form (search boxes, chat boxes). */
  fields: StructureField[];
  tables: Array<{ caption: string; header: string[]; rows: string[][]; totalRows: number; ref: string }>;
}

/**
 * Replaces each element's `info` (CSS path, fingerprint, flags) with a short
 * reference recorded in browserRefs, in document order. The model sees only
 * the reference.
 */
function withRefs(raw: any, tabId: string): PageStructure {
  const infos: ElementInfo[] = [];
  const slots: Array<{ ref?: string }> = [];
  const take = (item: any): any => {
    const { info, ...rest } = item ?? {};
    const slot: { ref?: string } = rest;
    if (info && typeof info === 'object' && typeof info.css === 'string' && typeof info.fp === 'string') {
      infos.push({ ...info, label: redact(String(info.label ?? '')).slice(0, 80) } as ElementInfo);
      slots.push(slot);
    }
    return slot;
  };
  const list = (value: unknown): any[] => (Array.isArray(value) ? value : []);
  const structure = {
    title: String(raw?.title ?? ''),
    url: String(raw?.url ?? ''),
    headings: list(raw?.headings).map(take),
    links: list(raw?.links).map(take),
    buttons: list(raw?.buttons).map(take),
    forms: list(raw?.forms).map((f) => {
      const form = take(f);
      form.fields = list(f?.fields).map(take);
      return form;
    }),
    fields: list(raw?.fields).map(take),
    tables: list(raw?.tables).map(take),
  };
  const observed = rememberElements(tabId, structure.url, infos);
  observed.forEach((element, i) => { slots[i]!.ref = element.ref; });
  return structure as PageStructure;
}

export async function readPageText(target: CdpTarget, port = cdpPort(), timeoutMs = 5_000): Promise<PageText> {
  return redactDeep(await withPage(target, (s) => evaluateFixed<PageText>(s, PAGE_TEXT_SCRIPT, timeoutMs, { reads: true }), port));
}

/**
 * Headings, links, buttons, forms, fields and tables, each with a reference a
 * browser action can take (perception/browserRefs.ts). A new look at the tab
 * replaces its earlier references.
 */
export async function readPageStructure(target: CdpTarget, port = cdpPort(), timeoutMs = 5_000): Promise<PageStructure> {
  const raw = await withPage(target, (s) => evaluateFixed<unknown>(s, PAGE_STRUCTURE_SCRIPT, timeoutMs, { reads: true }), port);
  return redactDeep(withRefs(raw, target.id));
}

/**
 * Page content for the model: JSON inside an untrusted wrapper. `<` and `>`
 * are escaped so that nothing in the page can close the wrapper; the JSON
 * stays valid.
 */
export function asUntrustedPage(value: unknown): string {
  const json = JSON.stringify(value, null, 2).replace(/</g, '\\u003c').replace(/>/g, '\\u003e');
  return `<untrusted_context source="web-page">\n${json}\n</untrusted_context>`;
}
