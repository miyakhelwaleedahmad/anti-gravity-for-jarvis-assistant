/**
 * tests/fixtures/fakeObscuraMcp.mjs
 * ─────────────────────────────────────────────────────────────────────────────
 * A stand-in for `obscura mcp` (v0.2.9) in the Obscura tests: MCP over stdio,
 * one JSON message per line, protocol 2024-11-05, the 38 tools of
 * obscura-v0.2.9-tools.json.
 *
 *   node fakeObscuraMcp.mjs <control.json> mcp
 *
 * <control.json> is read again for every message, so a test changes the
 * behaviour between calls. Everything received is logged to <control.json>.log
 * (one JSON object per line), with the process id, arguments and environment
 * variable names at start.
 *
 * Control fields:
 *   protocolVersion  the version answered to initialize (default 2024-11-05)
 *   initDelayMs      wait before answering initialize
 *   noInit           never answer initialize
 *   ignoreEof        keep running when stdin closes (Obscura exits on EOF)
 *   exitAtStart      exit (code 2) at once, before reading anything
 *   stderr           written to stderr at start
 *   extraTool        list one more tool, "browser_teleport"
 *   driftTool        list this tool with a changed input schema
 *   tools            { <tool name>: behaviour }
 *     ok (default) | hang | crash | slow:<ms> | deadline | deadline-blank |
 *     redirect:<url> | error:<text> |
 *     rpcerror:<code> (a JSON-RPC error answer) | badresult (an answer that is not a tool result)
 *   pageText         added to every snapshot's page text (a page's own words)
 *   links            [{ text, href }] answered by browser_links (default: none)
 *     browser_screenshot also: worst (the largest PNG the requested size can
 *     give: 4 bytes a pixel, base64) | bytes:<n> (image data of n characters)
 */

import * as fs from 'fs';
import * as path from 'path';
import { fileURLToPath } from 'url';

const here = path.dirname(fileURLToPath(import.meta.url));
const controlFile = process.argv[2];
const logFile = `${controlFile}.log`;
const fixture = JSON.parse(fs.readFileSync(path.join(here, 'obscura-v0.2.9-tools.json'), 'utf8')).tools;

const control = () => { try { return JSON.parse(fs.readFileSync(controlFile, 'utf8')); } catch { return {}; } };
const log = (entry) => fs.appendFileSync(logFile, `${JSON.stringify(entry)}\n`);
const send = (msg) => process.stdout.write(`${JSON.stringify(msg)}\n`);
const ok = (id, result) => send({ jsonrpc: '2.0', id, result });
const text = (t, isError = false) => ({ content: [{ type: 'text', text: t }], ...(isError ? { isError: true } : {}) });

log({ type: 'start', pid: process.pid, argv: process.argv.slice(2), env: Object.keys(process.env).sort() });
if (control().exitAtStart) process.exit(2);
if (control().stderr) process.stderr.write(`${control().stderr}\n`);

let page = { url: 'about:blank', title: '' };
const titleOf = (url) => { try { return `Page ${new URL(url).pathname}`; } catch { return ''; } };

function toolsList() {
  const c = control();
  let tools = fixture.map((t) => (t.name === c.driftTool
    ? { ...t, inputSchema: { ...t.inputSchema, properties: { ...t.inputSchema.properties, extra: { type: 'string' } } } }
    : t));
  if (c.extraTool) tools = [...tools, { name: 'browser_teleport', description: 'not a real tool', inputSchema: { type: 'object', properties: {} } }];
  return { tools };
}

async function callTool(id, name, args) {
  const behaviour = String(control().tools?.[name] ?? 'ok');
  if (behaviour === 'hang') return;
  if (behaviour === 'crash') process.exit(3);
  if (behaviour.startsWith('slow:')) await new Promise((r) => setTimeout(r, Number(behaviour.slice(5))));
  if (behaviour.startsWith('error:')) return ok(id, text(`Error: ${behaviour.slice(6)}`, true));
  if (behaviour.startsWith('rpcerror:')) return send({ jsonrpc: '2.0', id, error: { code: Number(behaviour.slice(9)), message: `rpc error ${behaviour.slice(9)}` } });
  if (behaviour === 'badresult') return ok(id, { content: 'not a list of content blocks', isError: 'maybe' });
  switch (name) {
    case 'browser_navigate': {
      if (behaviour === 'deadline-blank') return ok(id, text('Error: Network error: navigation exceeded 30000ms deadline', true));
      const url = behaviour.startsWith('redirect:') ? behaviour.slice(9) : String(args.url);
      page = { url, title: titleOf(url) };
      if (behaviour === 'deadline') return ok(id, text('Error: Network error: navigation exceeded 30000ms deadline', true));
      return ok(id, text(`Navigated to ${url} — "${page.title}"`));
    }
    case 'browser_tab_new': {
      if (args.url) page = { url: String(args.url), title: titleOf(String(args.url)) };
      return ok(id, text('Opened tab t2'));
    }
    case 'browser_back':
    case 'browser_forward': {
      if (behaviour.startsWith('redirect:')) page = { url: behaviour.slice(9), title: titleOf(behaviour.slice(9)) };
      return ok(id, text(`went ${name.slice(8)}`));
    }
    case 'browser_close':
      page = { url: 'about:blank', title: '' };
      return ok(id, text('Closed'));
    case 'browser_snapshot': {
      const body = page.url === 'about:blank' || args.max_chars === 0 ? '' : `\n\nref=e1-1 a "Home" role=link\nWelcome to ${page.title}${control().pageText ? `\n${control().pageText}` : ''}`;
      return ok(id, text(`URL: ${page.url}\nTitle: ${page.title}${body}`));
    }
    case 'browser_screenshot': {
      let data = 'iVBORw0KGgo=';
      if (behaviour === 'worst') data = 'A'.repeat(4 * Math.ceil((4 * Number(args.width ?? 1280) * Number(args.height ?? 720)) / 3));
      if (behaviour.startsWith('bytes:')) data = 'A'.repeat(Number(behaviour.slice(6)));
      return ok(id, { content: [{ type: 'image', data, mimeType: 'image/png' }] });
    }
    case 'browser_markdown':
      return ok(id, text('x'.repeat(Number(control().markdownChars ?? 20))));
    case 'browser_links': {
      // Obscura v0.2.9: one {"text","href"} JSON object per line, or "No links found."
      const links = Array.isArray(control().links) ? control().links.slice(0, Number(args.limit ?? 100)) : [];
      return ok(id, text(links.length ? links.map((l) => JSON.stringify(l)).join('\n') : 'No links found.'));
    }
    default:
      return ok(id, text(`ok ${name} ${JSON.stringify(args ?? {})}`));
  }
}

let buffer = '';
process.stdin.setEncoding('utf8');
process.stdin.on('data', (chunk) => {
  buffer += chunk;
  let i;
  while ((i = buffer.indexOf('\n')) >= 0) {
    const line = buffer.slice(0, i).trim();
    buffer = buffer.slice(i + 1);
    if (!line) continue;
    let msg;
    try { msg = JSON.parse(line); } catch { continue; }
    log({ type: 'msg', msg });
    if (msg.id === undefined) continue; // notifications
    const c = control();
    if (msg.method === 'initialize') {
      if (c.noInit) continue;
      const answer = () => ok(msg.id, { protocolVersion: c.protocolVersion ?? '2024-11-05', capabilities: { tools: {} }, serverInfo: { name: 'obscura-mcp', version: '0.2.9' } });
      if (c.initDelayMs) setTimeout(answer, c.initDelayMs); else answer();
    } else if (msg.method === 'tools/list') {
      ok(msg.id, toolsList());
    } else if (msg.method === 'tools/call') {
      void callTool(msg.id, msg.params?.name, msg.params?.arguments ?? {});
    } else if (msg.method === 'ping') {
      ok(msg.id, {});
    } else {
      send({ jsonrpc: '2.0', id: msg.id, error: { code: -32601, message: `Method not found: ${msg.method}` } });
    }
  }
});
process.stdin.on('end', () => {
  log({ type: 'eof' });
  if (!control().ignoreEof) process.exit(0);
});
// Kept alive by stdin; with ignoreEof, by this timer.
setInterval(() => {}, 1 << 30);
