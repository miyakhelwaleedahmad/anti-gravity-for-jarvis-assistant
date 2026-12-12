/**
 * control/obscura/obscuraAllowlist.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * Which of Obscura v0.2.9's tools JARVIS may call (Phase D, owner-approved
 * 2026-12-11). Kept on its own so that both the adapter (obscuraTools.ts) and
 * the supervisor (obscuraSupervisor.ts) check it: a call that bypasses the
 * adapter is still refused (PR #70 review, issue 7).
 *
 * The 38 standard tools: 22 available + 7 disabled + 9 deferred. web_search is
 * Obscura's optional 39th tool (listed only with OBSCURA_WEB_SEARCH=keenable,
 * which JARVIS never sets); it is disabled too.
 */

export type Kind = 'navigate' | 'read' | 'wait' | 'view' | 'tabs';
export interface Schema { type: string; properties: Record<string, Prop>; required?: string[]; additionalProperties?: boolean }
export interface Prop { type?: string; enum?: string[]; minimum?: number; exclusiveMinimum?: number; maximum?: number; description?: string }
export interface AllowedTool { readonly name: string; readonly obscura: string; readonly kind: Kind; readonly schema: Schema }

/** The 22 tools, with their input schemas exactly as Obscura v0.2.9 lists them. */
export const OBSCURA_ALLOWED: readonly AllowedTool[] = Object.freeze([
  { name: 'obscura_navigate', obscura: 'browser_navigate', kind: 'navigate', schema: {"type": "object", "properties": {"url": {"type": "string", "description": "URL to navigate to"}, "waitUntil": {"type": "string", "enum": ["load", "domcontentloaded", "networkidle0"], "description": "Navigation wait condition (default: load)"}}, "required": ["url"]} },
  { name: 'obscura_back', obscura: 'browser_back', kind: 'navigate', schema: {"type": "object", "properties": {}} },
  { name: 'obscura_forward', obscura: 'browser_forward', kind: 'navigate', schema: {"type": "object", "properties": {}} },
  { name: 'obscura_reload', obscura: 'browser_reload', kind: 'navigate', schema: {"type": "object", "properties": {}} },
  { name: 'obscura_close', obscura: 'browser_close', kind: 'navigate', schema: {"type": "object", "properties": {}} },
  { name: 'obscura_snapshot', obscura: 'browser_snapshot', kind: 'read', schema: {"type": "object", "properties": {"max_chars": {"type": "number", "minimum": 0, "description": "Character budget shared by whole control descriptions and visible body text (default: 4000); URL and title are separately capped at 256 characters each"}}, "additionalProperties": false} },
  { name: 'obscura_markdown', obscura: 'browser_markdown', kind: 'read', schema: {"type": "object", "properties": {"max_chars": {"type": "number", "description": "Truncate to this many characters (default 4000)"}}} },
  { name: 'obscura_links', obscura: 'browser_links', kind: 'read', schema: {"type": "object", "properties": {"limit": {"type": "number", "description": "Max number of links to return (default 100)"}, "internal_only": {"type": "boolean", "description": "If true, only return links on the same origin as the current page"}}} },
  { name: 'obscura_interactive_elements', obscura: 'browser_interactive_elements', kind: 'read', schema: {"type": "object", "properties": {"limit": {"type": "number", "description": "Max number of elements (default 100)"}}} },
  { name: 'obscura_detect_forms', obscura: 'browser_detect_forms', kind: 'read', schema: {"type": "object", "properties": {}} },
  { name: 'obscura_get_attribute', obscura: 'browser_get_attribute', kind: 'read', schema: {"type": "object", "properties": {"ref": {"type": "string"}, "selector": {"type": "string"}, "attribute": {"type": "string", "description": "Attribute name (e.g. href, value, src)"}}, "required": ["attribute"]} },
  { name: 'obscura_count', obscura: 'browser_count', kind: 'read', schema: {"type": "object", "properties": {"selector": {"type": "string"}}, "required": ["selector"]} },
  { name: 'obscura_extract', obscura: 'browser_extract', kind: 'read', schema: {"type": "object", "properties": {"schema": {"type": "object", "description": "Map of field_name to CSS selector. Suffix selector with '@attr' for attribute, suffix field name with '[]' for array."}}, "required": ["schema"]} },
  { name: 'obscura_search', obscura: 'browser_search', kind: 'read', schema: {"type": "object", "properties": {"query": {"type": "string"}, "case_sensitive": {"type": "boolean"}, "limit": {"type": "number", "description": "Max matches to return (default 10)"}, "context_chars": {"type": "number", "description": "Chars on each side of the match (default 80)"}}, "required": ["query"]} },
  { name: 'obscura_wait_for', obscura: 'browser_wait_for', kind: 'wait', schema: {"type": "object", "properties": {"selector": {"type": "string", "description": "CSS selector to wait for"}, "timeout": {"type": "number", "description": "Timeout in seconds (default: 30)"}}, "required": ["selector"]} },
  { name: 'obscura_wait_for_text', obscura: 'browser_wait_for_text', kind: 'wait', schema: {"type": "object", "properties": {"text": {"type": "string"}, "timeout": {"type": "number", "description": "Seconds (default 30)"}}, "required": ["text"]} },
  { name: 'obscura_scroll', obscura: 'browser_scroll', kind: 'view', schema: {"type": "object", "properties": {"direction": {"type": "string", "enum": ["top", "bottom", "up", "down", "left", "right"]}, "amount": {"type": "number", "description": "Pixels (default: one viewport)"}, "ref": {"type": "string", "description": "Optional element to scroll into view"}, "selector": {"type": "string"}}} },
  { name: 'obscura_screenshot', obscura: 'browser_screenshot', kind: 'view', schema: {"type": "object", "properties": {"width": {"type": "number", "exclusiveMinimum": 0, "maximum": 32768, "description": "Optional CSS-pixel capture width"}, "height": {"type": "number", "exclusiveMinimum": 0, "maximum": 32768, "description": "Optional CSS-pixel capture height"}}, "additionalProperties": false} },
  { name: 'obscura_tab_new', obscura: 'browser_tab_new', kind: 'tabs', schema: {"type": "object", "properties": {"url": {"type": "string", "description": "Optional URL to navigate the new tab to"}}} },
  { name: 'obscura_tab_list', obscura: 'browser_tab_list', kind: 'tabs', schema: {"type": "object", "properties": {}} },
  { name: 'obscura_tab_switch', obscura: 'browser_tab_switch', kind: 'tabs', schema: {"type": "object", "properties": {"tab_id": {"type": "string"}}, "required": ["tab_id"]} },
  { name: 'obscura_tab_close', obscura: 'browser_tab_close', kind: 'tabs', schema: {"type": "object", "properties": {"tab_id": {"type": "string"}}} },
] as AllowedTool[]);

/** Never used (owner's rule): 7 standard tools (JavaScript, cookies, storage), and web_search, the optional 39th tool. */
export const OBSCURA_DISABLED: readonly string[] = Object.freeze([
  'browser_evaluate', 'browser_wait_for_function',
  'browser_get_cookies', 'browser_set_cookie', 'browser_clear_cookies', 'browser_storage_state', 'browser_set_storage_state',
  'web_search',
]);

/** Left for the Phase E review: they change pages, can submit forms, or may show tokens. */
export const OBSCURA_DEFERRED: readonly string[] = Object.freeze([
  'browser_click', 'browser_fill', 'browser_type', 'browser_press_key', 'browser_select_option', 'browser_fill_form',
  'browser_network_requests', 'browser_console_messages', 'browser_pdf',
]);

/** The Obscura names of the 22 allowed tools: the only names the supervisor sends. */
export const OBSCURA_ALLOWED_NAMES: ReadonlySet<string> = new Set(OBSCURA_ALLOWED.map((t) => t.obscura));
