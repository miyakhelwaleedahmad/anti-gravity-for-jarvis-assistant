/**
 * core/selfPicture.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * What the self-aware layer (interface/mind) concluded about JARVIS, for the
 * answers and the screen that show it. Without the layer, or when its picture
 * is old, there is none, and every answer is as it was before the layer.
 */

import type { MindPart, MindPicture, Standing } from '../system/mindFeed.js';

export type SelfPicture = MindPicture & { at: number };

let source: (() => SelfPicture | undefined) | undefined;

/** Set by the Control Center while it serves the layer. */
export function knowSelfPicture(from: (() => SelfPicture | undefined) | undefined): void { source = from; }
export function selfPicture(): SelfPicture | undefined { return source?.(); }

export const PART_NAMES: Record<MindPart, string> = {
  wake_word: 'wake word', hearing: 'hearing', voice: 'voice', language_model: 'language model',
};

export interface ToolsKnown {
  total: number;
  /** It worked at least once, and is not failing now. */
  worked: number;
  failing: string[];
  neverTried: number;
  /** It cannot run on this computer. */
  off: number;
}

export function toolsKnown(p: SelfPicture): ToolsKnown {
  const count = (...s: Standing[]) => p.tools.filter((t) => s.includes(t.standing)).length;
  return {
    total: p.tools.length,
    worked: count('works', 'worked_before'),
    failing: p.tools.filter((t) => t.standing === 'fails').map((t) => t.name),
    neverTried: count('never_tried'),
    off: count('off', 'blocked'),
  };
}

/** Up to three names as they are said, and how many more. */
export function sayTools(names: string[]): string {
  const said = names.slice(0, 3).map((n) => n.replace(/_/g, ' '));
  if (names.length > 3) said.push(`${names.length - 3} more`);
  return said.length <= 1 ? said.join('') : `${said.slice(0, -1).join(', ')} and ${said[said.length - 1]}`;
}

/** "Of my 86 tools, 9 have worked, 1 fails (web search) and 76 were not tried yet." */
export function toolsSentence(p: SelfPicture): string {
  const k = toolsKnown(p);
  if (k.total === 0) return '';
  const parts = [
    `${k.worked} ${k.worked === 1 ? 'has' : 'have'} worked`,
    ...(k.failing.length ? [`${k.failing.length} ${k.failing.length === 1 ? 'fails' : 'fail'} (${sayTools(k.failing)})`] : []),
    ...(k.neverTried ? [`${k.neverTried} ${k.neverTried === 1 ? 'was' : 'were'} not tried yet`] : []),
    ...(k.off ? [`${k.off} cannot run on this computer`] : []),
  ];
  const all = parts.length === 1 ? parts[0] : `${parts.slice(0, -1).join(', ')} and ${parts[parts.length - 1]}`;
  return `Of my ${k.total} tools, ${all}.`;
}
