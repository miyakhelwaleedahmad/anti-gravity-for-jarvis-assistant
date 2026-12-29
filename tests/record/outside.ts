/**
 * tests/record/outside.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * The whole JARVIS from outside (phase 1 of the Rust brain): the program is
 * started as the owner starts it, and only its two ports, its console and its
 * end are looked at. Hearing, wake word, speaking and the model are stand-ins.
 * Whatever program answers the same way can take its place.
 *
 * It runs from a copy in an empty folder: no .env, no voice programs, no
 * window, no notes of the owner. Nothing in the script opens or changes
 * anything on the PC, and no model is asked.
 *
 *   JARVIS_BRAIN_UNDER_TEST='["C:\\…\\jarvis-brain.exe"]'   another program instead of today's brain
 */

import { spawn, type ChildProcess } from 'child_process';
import * as fs from 'fs';
import * as http from 'http';
import * as net from 'net';
import * as path from 'path';
import { fileURLToPath } from 'url';
import { WebSocket } from 'ws';

const REPO = path.join(path.dirname(fileURLToPath(import.meta.url)), '..', '..');
const LEFT_OUT = new Set(['node_modules', '.git', '.venv', '.env', '_legacy', 'ai_workflows', 'data', 'docs', 'interface', 'logs', 'tests']);
const TOKEN = 'outside-bridge';
export const WINDOW_TOKEN = 'outside-window';

export type Role = 'wakeword' | 'stt' | 'tts';
/** One thing that happens to JARVIS, or a moment to wait for. */
export type Step =
  | ['wake', { has_command?: boolean; partial_command?: string }?]
  | ['heard', string, { from?: Role; via?: string }?]
  | ['nothing heard', string?]
  | ['speech over the voice']
  | ['type', string]
  | ['until said', string] | ['until asked model', number] | ['until', Role, string]
  | ['wait', number]
  | ['leaves', Role] | ['comes', Role];
export type Reply = string | { tools: Array<[string, Record<string, unknown>]> } | { fails: number };
export interface Scene { about: string; model?: Reply[]; /** Milliseconds the model thinks. */ thinks?: number; /** Milliseconds a reply is spoken. */ speaks?: number; steps: Step[] }

const sleep = (ms: number) => new Promise<void>((r) => { setTimeout(r, ms); });
const freePort = () => new Promise<number>((resolve) => { const s = net.createServer().listen(0, '127.0.0.1', () => { const { port } = s.address() as net.AddressInfo; s.close(() => resolve(port)); }); });

/** The stand-in for the model's server: answers from the script, in order. */
class ModelServer {
  replies: Reply[] = [];
  thinks = 0;
  asked = 0;
  private server = http.createServer((req, res) => {
    let body = '';
    req.on('data', (c) => { body += c; });
    req.on('end', () => { void this.answer(req, res, body); });
  });
  async start(): Promise<number> { await new Promise<void>((r) => { this.server.listen(0, '127.0.0.1', r); }); return (this.server.address() as net.AddressInfo).port; }
  stop(): void { this.server.closeAllConnections(); this.server.close(); }
  private async answer(req: http.IncomingMessage, res: http.ServerResponse, body: string): Promise<void> {
    const json = (status: number, o: unknown) => { res.writeHead(status, { 'Content-Type': 'application/json' }); res.end(JSON.stringify(o)); };
    if (req.method === 'GET') return json(200, { data: [{ id: 'models/gemini-stand-in' }, { id: 'models/gemini-stand-in-fast' }] });
    this.asked++;
    const reply = this.replies.shift() ?? { fails: 401 };
    if (this.thinks) await sleep(this.thinks);
    if (res.destroyed) return;
    if (typeof reply === 'object' && 'fails' in reply) return json(reply.fails, { error: { message: 'scripted' } });
    const message = typeof reply === 'string' ? { content: reply } : { content: '', tool_calls: reply.tools.map(([name, args], i) => ({ id: `c${i}`, type: 'function', function: { name, arguments: JSON.stringify(args) } })) };
    if (!JSON.parse(body).stream) return json(200, { choices: [{ finish_reason: 'stop', message }] });
    res.writeHead(200, { 'Content-Type': 'text/event-stream' });
    for (const piece of String(message.content).match(/[\s\S]{1,12}/g) ?? []) res.write(`data: ${JSON.stringify({ choices: [{ delta: { content: piece } }] })}\n\n`);
    res.end('data: [DONE]\n\n');
  }
}

export class Outside {
  readonly model = new ModelServer();
  readonly ports = { bridge: 0, health: 0, window: 0 };
  /** What each stand-in was told since the scene began. */
  told: Record<Role, string[]> = { wakeword: [], stt: [], tts: [] };
  speaks = 40;
  output = '';
  /** When the program was started. */
  startedAt = 0;
  private program!: ChildProcess;
  private clients = new Map<Role, WebSocket>();
  private speaking: Array<{ id: string; timer: NodeJS.Timeout }> = [];
  private lastEvent = 0;
  private exit: Promise<number | null> = Promise.resolve(null);

  constructor(private readonly folder: string) {}

  get pid(): number { return this.program.pid!; }

  /** `prepare`: changes the copy before it is started (scripts/measureJarvis.ts). */
  async start(prepare: (copy: string) => void = () => {}): Promise<void> {
    const copy = path.join(this.folder, 'jarvis');
    for (const name of fs.readdirSync(REPO)) if (!LEFT_OUT.has(name) && !name.startsWith('.')) fs.cpSync(path.join(REPO, name), path.join(copy, name), { recursive: true });
    // The voice programs would open the microphone: the stand-ins take their place, and these only wait.
    for (const name of ['tts', 'stt', 'wakeWords']) fs.writeFileSync(path.join(copy, 'voice', `${name}.py`), 'import time\ntime.sleep(300)\n');
    fs.symlinkSync(fs.realpathSync(path.join(REPO, 'node_modules')), path.join(copy, 'node_modules'), 'junction');
    prepare(copy);
    const model = await this.model.start();
    Object.assign(this.ports, { bridge: await freePort(), health: await freePort(), window: await freePort() });
    const other = process.env['JARVIS_BRAIN_UNDER_TEST'];
    const [command, ...args] = other ? JSON.parse(other) as string[] : [process.execPath, path.join(copy, 'node_modules', 'tsx', 'dist', 'cli.mjs'), 'jarvis.ts'];
    const system = Object.fromEntries(Object.entries(process.env).filter(([k]) => /^(?:path|pathext|systemroot|windir|comspec|temp|tmp|tmpdir|home|homedrive|homepath|userprofile|appdata|localappdata|programdata|programfiles.*|os|number_of_processors|processor_.*|lang)$/i.test(k)));
    this.startedAt = performance.now();
    this.program = spawn(command!, args, {
      cwd: copy, stdio: ['pipe', 'pipe', 'pipe'],
      env: {
        ...system, TZ: 'UTC', LOCALAPPDATA: path.join(this.folder, 'local'), JARVIS_WORKSPACE_ROOT: copy, JARVIS_DATA_ROOT: copy, JARVIS_PROJECT_DIRS: path.join(this.folder, 'projects'),
        JARVIS_LLM_PROVIDER: 'gemini', GEMINI_API_KEY: 'not-a-real-key-'.repeat(3), GEMINI_API_URL: `http://127.0.0.1:${model}/v1beta`, JARVIS_BRAIN_MODEL: 'gemini-stand-in', JARVIS_FAST_MODEL: 'gemini-stand-in-fast',
        BRIDGE_HOST: '127.0.0.1', BRIDGE_PORT: String(this.ports.bridge), HEALTH_PORT: String(this.ports.health), JARVIS_BRIDGE_TOKEN: TOKEN,
        JARVIS_CONTROL_CENTER: '1', JARVIS_CONTROL_CENTER_PORT: String(this.ports.window), JARVIS_CONTROL_CENTER_TOKEN: WINDOW_TOKEN,
        REDIS_URL: 'redis://127.0.0.1:1', REDIS_PORT: '1', JARVIS_VISION: 'off', JARVIS_LEVEL2_POLICY: 'ask', JARVIS_BACKUP_INTERVAL_HOURS: '0', JARVIS_FOLLOWUP_SECONDS: '15',
        ...(other ? { JARVIS_BRAIN_ENGINE: 'rust' } : {}),
      },
    });
    const note = (c: Buffer) => { this.output += c.toString(); };
    this.program.stdout!.on('data', note);
    this.program.stderr!.on('data', note);
    this.exit = new Promise((resolve) => { this.program.once('exit', (code) => resolve(code)); });
  }

  /** Waits for `ready` to be true; an error with what was seen when it does not come. */
  async until(what: string, ready: () => boolean, ms = 20_000): Promise<void> {
    const end = Date.now() + ms;
    while (!ready()) {
      if (Date.now() > end) throw new Error(`waited ${ms / 1000} s for: ${what}; told ${JSON.stringify(this.told).slice(0, 600)}`);
      await sleep(10);
    }
  }

  connect(options: { origin?: string } = {}): WebSocket { return new WebSocket(`ws://127.0.0.1:${this.ports.bridge}`, options); }

  /** A stand-in connects, as often as it takes: the port opens a moment after "online" is written. */
  async comes(role: Role, ms = 90_000): Promise<void> {
    const end = Date.now() + ms;
    let ws: WebSocket;
    for (;;) {
      ws = this.connect();
      const told = (raw: unknown) => this.hear(role, JSON.parse(String(raw)));
      ws.on('message', told);
      const problem = await new Promise<Error | undefined>((resolve) => { ws.once('open', () => resolve(undefined)); ws.on('error', resolve); });
      if (!problem) break;
      if (Date.now() > end || this.program.exitCode !== null) throw problem;
      await sleep(100);
    }
    this.clients.set(role, ws);
    ws.send(JSON.stringify({ type: 'client_ready', payload: { role, token: TOKEN } }));
  }

  private send(role: Role, type: string, payload: Record<string, unknown> = {}): void { this.clients.get(role)?.send(JSON.stringify({ type, payload })); }

  private hear(role: Role, msg: { type: string; payload?: Record<string, any> }): void {
    if (msg.type === 'status') return; // the greeting of the port
    this.lastEvent = Date.now();
    const { action, duration, text } = msg.payload ?? {};
    if (role === 'tts' && msg.type === 'tts') {
      this.told.tts.push(String(text));
      this.said();
      // As the speaking program: one after another, a start and an end for each.
      const id = String(msg.payload!['id']);
      const timer = setTimeout(() => {
        this.send('tts', 'speaking_start', { ids: [id] });
        this.speaking[0]!.timer = setTimeout(() => { this.speaking.shift(); this.lastEvent = Date.now(); this.send('tts', 'speaking_end', { ids: [id], outcome: 'played', engine: 'stand-in' }); }, this.speaks);
      }, 5 + this.speaking.length * (this.speaks + 10));
      this.speaking.push({ id, timer });
      return;
    }
    if (role === 'tts' && action === 'stop') {
      this.told.tts.push('(stop)');
      const ids = this.speaking.splice(0).map((s) => { clearTimeout(s.timer); return s.id; });
      if (ids.length) this.send('tts', 'speaking_end', { ids, outcome: 'interrupted' });
      return;
    }
    this.told[role].push(action ? `${action}${duration ? ` ${duration} s` : ''}` : msg.type);
  }

  /** Words as the wake-word program sends them, and the moment of the next words JARVIS says (for measuring). */
  hears(text: string): void { this.send('wakeword', 'stt_result', { text }); }
  nextWords(): Promise<void> { return new Promise((resolve) => { this.said = resolve; }); }
  private said: () => void = () => {};

  type(line: string): void { this.program.stdin!.write(`${line}\n`); }

  /** Nothing said, asked or told for a while. */
  async quiet(ms = 700): Promise<void> {
    this.lastEvent = Date.now();
    await this.until('quiet', () => !this.speaking.length && Date.now() - this.lastEvent > ms, 30_000);
  }

  async play(scene: Scene): Promise<Record<string, unknown>> {
    this.told = { wakeword: [], stt: [], tts: [] };
    Object.assign(this.model, { replies: [...(scene.model ?? [])], thinks: scene.thinks ?? 0, asked: 0 });
    this.speaks = scene.speaks ?? 40;
    for (const step of scene.steps) {
      const [what, a, b] = step as [string, any, any];
      if (what === 'wake') this.send('wakeword', 'wake_word', { detected: true, has_command: false, ...a });
      else if (what === 'heard') this.send(b?.from ?? 'wakeword', 'stt_result', { text: a, ...(b?.via ? { via: b.via } : {}) });
      else if (what === 'nothing heard') this.send('stt', 'stt_no_speech', { reason: a ?? 'no_speech' });
      else if (what === 'speech over the voice') this.send('wakeword', 'speech_detected');
      else if (what === 'type') this.type(a);
      else if (what === 'until said') await this.until(`"${a}" said`, () => this.told.tts.some((t) => t.includes(a)));
      else if (what === 'until asked model') await this.until(`the model asked ${a} times`, () => this.model.asked >= a);
      else if (what === 'until') await this.until(`${a} told ${b}`, () => this.told[a as Role].some((t) => t.startsWith(b)));
      else if (what === 'wait') await sleep(a);
      else if (what === 'leaves') { this.clients.get(a)?.close(); this.clients.delete(a); await sleep(100); }
      else if (what === 'comes') await this.comes(a);
    }
    await this.quiet();
    // The same word twice in a row changes nothing, and how often it comes hangs on the clock.
    return { said: this.told.tts, wakeword: this.told.wakeword.filter((w, i, all) => w !== all[i - 1]), hearing: this.told.stt, modelAsked: this.model.asked };
  }

  /** The program's end by itself, or after `ms` by force. */
  async ended(ms = 20_000): Promise<number | null | 'did not end'> {
    let timer: NodeJS.Timeout | undefined;
    const late = new Promise<'did not end'>((r) => { timer = setTimeout(() => r('did not end'), ms); });
    return Promise.race([this.exit, late]).finally(() => clearTimeout(timer));
  }

  async stop(): Promise<void> {
    for (const ws of this.clients.values()) ws.terminate();
    this.model.stop();
    if (this.program && this.program.exitCode === null) {
      this.program.kill('SIGTERM');
      if (await this.ended(8_000) === 'did not end') this.program.kill('SIGKILL');
    }
  }
}
