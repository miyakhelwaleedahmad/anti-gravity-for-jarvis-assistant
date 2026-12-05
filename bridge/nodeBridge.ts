import { WebSocketServer, WebSocket } from "ws";
import { EventEmitter } from "events";
import { pythonBridgeConfig } from "../config/llmconfig.js";
import { failureDetector } from "../self_healing/failureDetector.js";
import { pipelineRegistry } from "../self_healing/pipelineRegistry.js";
import { conversationBus } from "../core/conversationBus.js";
import { systemController } from "../core/stateShim.js";
import { agentStateMachine } from "../core/agentStateMachine.js";
import http from "http";
import { createHash, timingSafeEqual } from "crypto";
import { assertLoopbackBind } from "../security/remoteAccess.js";
import { healthLedger, LEDGER_PIPELINES } from "../monitoring/healthLedger.js";
import { stripMarkdown } from "../core/spokenText.js";
import * as fs from "fs";
import * as os from "os";
import * as path from "path";
import { geminiTtsChain, geminiEngineName } from "../core/tts/ttsChain.js";

/**
 * Where Gemini audio waits for tts.py (Step B). tts.py plays and removes only
 * files here, named tts-<pid>-<n>.wav.
 */
export const GEMINI_AUDIO_DIR = path.join(os.tmpdir(), "jarvis-gemini-tts");

const LOCALHOST_HOSTS = new Set(["127.0.0.1", "localhost", "::1"]);
const BRIDGE_DEV_MODE = process.env.JARVIS_BRIDGE_DEV_MODE === "true";
const BRIDGE_TOKEN = process.env.JARVIS_BRIDGE_TOKEN ?? "";
const DEBUG_LOGS = process.env.LOG_LEVEL?.toLowerCase() === "debug";
const STT_READY_TIMEOUT_MS = Number.parseInt(process.env.JARVIS_STT_READY_TIMEOUT_MS ?? "5000", 10);

/** Phase 4: Maximum pending TTS phrases while TTS client is not ready.
 *  Drops the middle item (keep head + tail) to avoid stale queue buildup. */
const MAX_PENDING_TTS = 3;
/** A repeat of the phrase just queued, sooner than this and before it finished playing, is dropped. */
const TTS_DEDUP_WINDOW_MS = 2_000;
/** Speech outcomes that count against speech health (VOICE-005). */
const SPEECH_FAILURES = new Set(["synthesis_failed", "no_audio_device", "playback_failed", "timed_out"]);
export function isSpeechFailure(outcome: string): boolean {
  return SPEECH_FAILURES.has(outcome);
}

export function getBridgeAuthStatus(): { requiresToken: boolean; devMode: boolean; tokenConfigured: boolean } {
  const isDev = (process.env.JARVIS_BRIDGE_DEV_MODE ?? "false").toLowerCase() === "true";
  const token = process.env.JARVIS_BRIDGE_TOKEN ?? BRIDGE_TOKEN;
  return {
    requiresToken: !isDev,
    devMode: isDev,
    tokenConfigured: token.length > 0,
  };
}

/** A token longer than this is refused before it is compared. */
const MAX_TOKEN_LENGTH = 512;

/**
 * Compared in constant time (SEC-11): both sides are hashed to the same
 * length first, so neither the length nor a common prefix shows in the time.
 */
function sameSecret(given: string, expected: string): boolean {
  const a = createHash("sha256").update(given, "utf8").digest();
  const b = createHash("sha256").update(expected, "utf8").digest();
  return timingSafeEqual(a, b);
}

export function isBridgeTokenValid(token: unknown): boolean {
  const isDev = (process.env.JARVIS_BRIDGE_DEV_MODE ?? "false").toLowerCase() === "true";
  // Dev mode skips the token only: a browser page is refused before this, at
  // the connection (bridgeOriginAllowed), in every mode (SEC-01).
  if (isDev) return true;
  const validToken = process.env.JARVIS_BRIDGE_TOKEN ?? BRIDGE_TOKEN;
  if (typeof token !== "string" || token.length === 0 || token.length > MAX_TOKEN_LENGTH) return false;
  if (!validToken) return false;
  return sameSecret(token, validToken);
}

/**
 * Whether a WebSocket connection may open, from its Origin header (SEC-01).
 *
 * JARVIS's clients are its own Python modules (voice/stt.py, tts.py,
 * wakeWords.py, vision/screen_capture.py); the websockets library sends no
 * Origin. A browser always sends one, so a web page that tried to reach
 * ws://127.0.0.1:9000 (to send commands or answer approvals) is refused here,
 * in token mode and in dev mode alike. JARVIS_BRIDGE_ALLOWED_ORIGINS
 * (comma-separated, exact) admits a trusted local page if one is ever needed.
 */
export function bridgeOriginAllowed(origin: string | undefined, env: Record<string, string | undefined> = process.env): boolean {
  if (origin === undefined || origin === "") return true;
  const allowed = (env.JARVIS_BRIDGE_ALLOWED_ORIGINS ?? "").split(",").map((o) => o.trim()).filter(Boolean);
  return allowed.includes(origin);
}

/** Largest message a client may send (vision frames are the largest). */
function maxPayloadBytes(): number {
  const mb = Number(process.env.JARVIS_BRIDGE_MAX_PAYLOAD_MB);
  return (Number.isFinite(mb) && mb > 0 ? mb : 16) * 1024 * 1024;
}




// ─── Types ────────────────────────────────────────────────────────────────────

export interface VisionFrameData {
  data: string;
  width: number;
  height: number;
  active_window: string;
  ocr_text: string;
}

export interface BridgeMessage {
  type: "tts" | "stt_result" | "stt_no_speech" | "wake_word" | "command" | "response" | "error" | "status" | "client_ready" | "hardware_error" | "speaking_start" | "speaking_end" | "speaking_delay" | "listen_start" | "vision_frame" | "vision_start" | "vision_stop";
  payload: any;
  id?: string;
}

type MessageHandler = (msg: BridgeMessage, ws: WebSocket) => void | Promise<void>;
type BridgeEvent = "client_connected" | "stt_text" | "stt_unavailable" | "speaking_start" | "speaking_end";

interface QueuedCommand {
  message: object;
  timestamp: number;
}

// ─── Node Bridge (WebSocket Server) ──────────────────────────────────────────

export class NodeBridge {
  public lastTtsText: string = "";
  public lastTtsTimestamp: number = 0;  // when last TTS was sent (for echo filter expiry)
  /** Phase 4: when TTS playback actually started (speaking_start from tts.py) */
  public ttsStartedMs: number = 0;
  /** When TTS playback finished (speaking_end) — the echo window runs from here. */
  public ttsEndedMs: number = 0;

  private wss: WebSocketServer | null = null;
  private clients: Set<WebSocket> = new Set();
  private authenticatedClients: Set<WebSocket> = new Set();
  private readyClients: Map<string, WebSocket> = new Map();
  private clientRoles: Map<WebSocket, string> = new Map();
  private commandQueue: Map<string, QueuedCommand[]> = new Map();
  private pendingListenStart: boolean = false;
  private pendingListenStartedAt: number | null = null;
  private pendingListenWarningTimer: ReturnType<typeof setTimeout> | null = null;
  private pendingTTS: string[] = [];
  /**
   * The phrase just queued, to drop a second copy queued at the same moment.
   * Forgotten when that phrase finishes playing (speaking_end), when TTS is
   * stopped, and after TTS_DEDUP_WINDOW_MS (VOICE-001: it used to be kept for
   * ever, so the same reply to a second request was never spoken and JARVIS
   * waited, deaf, for the 12 s SPEAKING watchdog).
   */
  private _lastQueuedTts: string = "";
  private _lastQueuedTtsAt = 0;
  /**
   * What tts.py did with the last reply, from speaking_end's outcome or a
   * hardware_error (VOICE-005). "Speech output" used to be recorded healthy
   * when the text was sent, so a reply that never played changed nothing.
   */
  lastSpeechOutcome: { outcome: string; detail: string; at: number; engine?: string } | null = null;
  /**
   * Which recogniser produced the last transcript (BUG-7): the wake-word
   * process uses Google STT (inline commands, follow-ups); stt.py uses Whisper.
   */
  lastTranscriptEngine: 'Google STT' | 'Whisper' | null = null;
  /**
   * Replies sent to tts.py and not ended yet, by request id (VOICE-005). Each
   * tts message carries its id and tts.py lists the ids a speaking_end covers,
   * so a late or repeated speaking_end cannot mark a newer reply as played or
   * close the turn that reply is still waiting on.
   */
  private _inFlight = new Map<string, number>();
  /**
   * Replies stopped while in flight. tts.py still reports their speaking_end;
   * with nothing newer in flight it ends the turn. It used to be ignored as
   * "no longer in flight", and the conversation bus stayed "speaking", with
   * the wake word paused, until its 12–40 s guard (owner's PC, 2026-11-29).
   */
  private _stoppedIds = new Set<string>();
  private _speechSeq = 0;
  /**
   * Gemini TTS (Step B): replies whose audio Gemini is making through
   * OpenRouter, one at a time and in order, each sent to tts.py with its
   * audio when ready. A stop aborts the one being made and drops the rest
   * (`_geminiGen` changes).
   */
  private _geminiQueue: Promise<void> = Promise.resolve();
  private _geminiWaiting = 0;
  private _geminiGen = 0;
  private _geminiAbort = new AbortController();

  // Bridge-level event emitter for internal events (client_connected, etc.)
  // Kept separate from the message-handler Map to avoid TypeScript conflicts.
  private readonly _bridgeEvents = new EventEmitter();

  // Commands expire after 30 seconds
  private readonly COMMAND_TTL_MS = 30000;

  private latestScreenFrame: VisionFrameData | null = null;
  private lastFrameTimestamp: number = 0;

  // Internal message-handler registry (separate from EventEmitter.on)
  private handlers: Map<string, MessageHandler[]> = new Map();

  constructor() {
    // NodeBridge does not extend any class; _bridgeEvents provides internal events.
  }

  getLatestScreenFrame(): VisionFrameData | null {
    // Consider frame outdated if older than 10 seconds
    if (Date.now() - this.lastFrameTimestamp > 10000) {
      return null;
    }
    return this.latestScreenFrame;
  }

  /** Whether the WebSocket server is up (voice clients can connect). */
  isListening(): boolean {
    return this.wss !== null;
  }

  getReadyClients(): string[] {
    return Array.from(this.readyClients.keys());
  }

  /** Whether a reply sent to tts.py has not ended yet. With none, nothing will end the speaking turn. */
  get speechInFlight(): boolean {
    return this._inFlight.size > 0;
  }

  isRoleReady(role: string): boolean {
    const client = this.readyClients.get(role);
    return !!client && client.readyState === WebSocket.OPEN;
  }

  start(): void {
    if (this.wss) {
      console.log('[NodeBridge] start() ignored — already started on existing singleton');
      return;
    }
    this.removeOldGeminiAudio();

    if (!LOCALHOST_HOSTS.has(pythonBridgeConfig.host)) {
      throw new Error(`[NodeBridge] Refusing to bind WebSocket bridge to non-localhost host: ${pythonBridgeConfig.host}`);
    }
    assertLoopbackBind(pythonBridgeConfig.host, 'The voice bridge');

    if (!BRIDGE_TOKEN && !BRIDGE_DEV_MODE) {
      throw new Error('[NodeBridge] JARVIS_BRIDGE_TOKEN is required. Set it in .env, or explicitly set JARVIS_BRIDGE_DEV_MODE=true for local insecure development.');
    }

    this.wss = new WebSocketServer({
      host: pythonBridgeConfig.host,
      port: pythonBridgeConfig.port,
      maxPayload: maxPayloadBytes(),
      // Refuse browser pages before any message is read (SEC-01).
      verifyClient: (info: { origin?: string; req: http.IncomingMessage }) => {
        if (bridgeOriginAllowed(info.origin || undefined)) return true;
        console.warn(`[NodeBridge] ⛔ Refused a WebSocket connection from a web page (Origin: ${String(info.origin).slice(0, 80)}).`);
        return false;
      },
    });

    const authStatus = BRIDGE_DEV_MODE ? "INSECURE DEV MODE (no token)" : "TOKEN PROTECTED (production)";
    console.log(
      `[NodeBridge] WebSocket server started on ws://${pythonBridgeConfig.host}:${pythonBridgeConfig.port} (Auth Mode: ${authStatus})`
    );

    // PART B-5: Add health status endpoint
    const healthPort = parseInt(process.env.HEALTH_PORT || "9001", 10);
    const healthServer = http.createServer((req, res) => {
      if (req.method === "GET" && req.url === "/health") {
        // Each pipeline's status only: no error text, paths or settings (SEC-11).
        const status = Object.fromEntries(Object.entries(pipelineRegistry.getHealth()).map(([name, p]) => [name, p.status]));
        res.writeHead(200, { "Content-Type": "application/json", "Cache-Control": "no-store" });
        res.end(JSON.stringify(status, null, 2));
      } else {
        res.writeHead(404);
        res.end("Not Found");
      }
    });
    
    healthServer.on("error", (err: any) => {
      if (err.code === "EADDRINUSE") {
        console.warn(`[NodeBridge] ⚠️  Health port ${healthPort} is already in use. Skipping health server startup.`);
      } else {
        console.error(`[NodeBridge] Health server error:`, err);
      }
    });

    healthServer.listen(healthPort, pythonBridgeConfig.host, () => {
      console.log(`[NodeBridge] Health endpoint started on http://${pythonBridgeConfig.host}:${healthPort}/health`);
    });

    // Internal handler: client_ready handshake
    this.on("client_ready", (msg, ws) => {
      // ✅ FIX: Support role in both msg.role and msg.payload.role
      const role = (msg.payload?.role as string | undefined)
        ?? ((msg as any).role as string | undefined)
        ?? "unknown";

      console.log(`[NodeBridge] RX type=client_ready role=${role}`);

      if (!this.authenticatedClients.has(ws)) {
        console.warn(`[NodeBridge] Rejected unauthenticated client_ready for role=${role}`);
        try {
          ws.close(1008, "Authentication required");
        } catch { /* socket already closing; the client is refused either way */ }
        return;
      }

      // Validate the role
      if (!["stt", "tts", "wakeword", "vision"].includes(role)) {
        console.warn(`[NodeBridge] ⚠️ WARNING: Unknown client role attempting ready handshake: ${role}`);
      }

      this.clientRoles.set(ws, role);

      // Remove stale entry if client reconnected
      this.readyClients.delete(role);

      // Register the new connection
      this.readyClients.set(role, ws);
      console.log(`[NodeBridge] ✅ READY client registered: ${role}`);
      console.log(`[NodeBridge] 📋 Ready clients: ${[...this.readyClients.keys()].join(", ")}`);

      // A (re)started service: earlier failures are history, but connecting
      // is not success. Recognition, wake word and speech output are recorded
      // working when they produce a transcript, a detection or a played reply
      // (healthLedger); this used to mark them healthy here.
      if (role === "wakeword") {
        pipelineRegistry.resetFailures("wake_to_stt");
      } else if (role === "stt") {
        pipelineRegistry.resetFailures("stt_to_brain");
      } else if (role === "tts") {
        pipelineRegistry.resetFailures("brain_to_tts");
        this.lastSpeechOutcome = null;
      }

      // Emit bridge-level event so jarvis.ts can refresh dashboard immediately
      this._bridgeEvents.emit('client_connected', role);

      // ✅ FIX: Flush queued TTS to the first TTS client that signals ready
      if ((role === "tts" || role === "all") && this.pendingTTS.length > 0) {
        console.log(`[NodeBridge] Flushing ${this.pendingTTS.length} queued TTS message(s).`);
        const flush = [...this.pendingTTS];
        this.pendingTTS = [];
        for (const text of flush) this.sendTts(ws, text);
      }

      // ✅ FIX: Flush queued listen_start to STT when it becomes ready
      if ((role === "stt" || role === "all") && this.pendingListenStart) {
        this.pendingListenStart = false;
        this.pendingListenStartedAt = null;
        this.clearPendingListenWarning();
        console.log(`[NodeBridge] STT ready; flushing queued listen_start`);
        if (ws.readyState === WebSocket.OPEN) {
          ws.send(JSON.stringify({ type: "listen_start" }));
        }
      }

      // Drain queued commands for this role
      const now = Date.now();
      const queued = this.commandQueue.get(role) ?? [];
      const validQueued = queued.filter(cmd => (now - cmd.timestamp) <= this.COMMAND_TTL_MS);

      if (validQueued.length > 0) {
        console.log(`[NodeBridge] 📤 Draining ${validQueued.length} queued command(s) for: ${role}`);
        for (const cmd of validQueued) {
          if (ws.readyState === WebSocket.OPEN) {
            ws.send(JSON.stringify(cmd.message));
          }
        }
      }
      this.commandQueue.delete(role);
    });

    // CRIT-4: Hardware error from Python voice module
    this.on("hardware_error", (msg) => {
      const device = msg.payload?.device as string | undefined;
      const error = String(msg.payload?.error ?? "");
      console.error(`[NodeBridge] ⚠️  Hardware error reported by: ${device ?? "unknown"}${error ? ` — ${error.slice(0, 160)}` : ""}`);
      if (device === "tts") this.noteSpeechOutcome("no_audio_device", error || "audio output device unavailable");
      if (device === "stt") healthLedger.record(LEDGER_PIPELINES.stt, false, `hardware_error: ${(error || "speech recognition unavailable").slice(0, 160)}`);
      if (device === "wakeword") healthLedger.record(LEDGER_PIPELINES.wake, false, `hardware_error: ${(error || "wake word unavailable").slice(0, 160)}`);
    });

    this.wss.on("connection", (ws, req) => {
      const clientId = Date.now().toString() + Math.random().toString(36).substring(7);
      (ws as any).clientId = clientId;
      
      const ip = req.socket.remoteAddress ?? "unknown";
      console.log(`[NodeBridge] Client ${clientId} connected from ${ip} (awaiting READY)`);
      this.clients.add(ws);

      ws.on("message", async (raw) => {
        try {
          const msg = JSON.parse(raw.toString()) as BridgeMessage;
          if (!this.authenticatedClients.has(ws)) {
            const token = msg.payload?.token ?? (msg as any).token;
            if (msg.type !== "client_ready" || !isBridgeTokenValid(token)) {
              console.warn(`[NodeBridge] Rejecting unauthenticated client message type=${msg.type}`);
              try {
                ws.send(JSON.stringify({ type: "error", payload: { error: "Authentication required" } }));
              } catch { /* socket already closing; it is closed on the next line */ }
              ws.close(1008, "Authentication required");
              return;
            }
            this.authenticatedClients.add(ws);
          }

          if (DEBUG_LOGS && msg.type !== "client_ready") {
            console.log(`[NodeBridge] ← [${msg.type}]`);
          }

          // CONV-GUARD: Update speaking state from tts.py playback signals
          if (msg.type === "speaking_start") {
            this.handleSpeakingLifecycleSignal("speaking_start", msg.payload);
            return;
          }
          if (msg.type === "speaking_end") {
            this.handleSpeakingLifecycleSignal("speaking_end", msg.payload);
            return;
          }
          // tts.py is retrying a synthesis that timed out: more time is needed.
          if (msg.type === "speaking_delay") {
            this.handleSpeakingDelay(msg.payload);
            return;
          }

          if (msg.type === "wake_word") {
            healthLedger.record(LEDGER_PIPELINES.wake, true, "wake word detected");
            console.log(`[NodeBridge] 🔍 Ready clients at wake word: ${[...this.readyClients.keys()].join(", ") || "NONE"}`);
          }

          if (msg.type === "stt_result" && msg.payload?.text) {
            const text = msg.payload.text;
            healthLedger.record(LEDGER_PIPELINES.stt, true, "transcript produced");
            const role = this.clientRoles.get(ws) || "unknown";
            if (role === "wakeword") this.lastTranscriptEngine = "Google STT";
            // stt.py says when Google STT stood in while Whisper loaded (BUG-17).
            else if (role === "stt") this.lastTranscriptEngine = msg.payload?.engine === "Google STT" ? "Google STT" : "Whisper";
            if (DEBUG_LOGS) {
              console.log(`[NodeBridge] RX type=stt_result role=${role} text="${text}"`);
              console.log(`[NodeBridge] Forwarding STT result to orchestrator.process(...)`);
            }
            this._bridgeEvents.emit("stt_text", text);
          }

          if (msg.type === "vision_frame") {
            // ✅ FIXED: Throttle vision frames to prevent memory overflow (max 1 frame per sec)
            const now = Date.now();
            if (now - this.lastFrameTimestamp < 1000) {
              return; // Ignore frames if received too fast
            }
            this.latestScreenFrame = msg.payload as VisionFrameData;
            this.lastFrameTimestamp = now;
            pipelineRegistry.recordSuccess("vision_to_bridge");
            console.log(`[NodeBridge] 👁️ Vision frame stored (size: ${msg.payload?.data?.length || 0} bytes)`);
            return;
          }

          const typeHandlers = this.handlers.get(msg.type);
          if (typeHandlers && typeHandlers.length > 0) {
            for (const handler of typeHandlers) {
              await handler(msg, ws);
            }
          } else {
            console.warn(`[NodeBridge] No handler for type: ${msg.type}`);
          }
        } catch (err) {
          failureDetector.reportWebSocketFailure(err, "message-handler");
          console.error("[NodeBridge] Message handling error:", err);
        }
      });

      ws.on("close", () => {
        const role = this.clientRoles.get(ws);
        // tts.py went away mid-reply: no speaking_end will come (VOICE-001).
        if (role === "tts" && this.readyClients.get("tts") === ws && this._inFlight.size > 0) {
          this._inFlight.clear();
          this.noteSpeechOutcome("not_connected", "tts.py disconnected before the reply ended");
          this.closeSpeakingTurn({ reason: "not_connected", outcome: "not_connected" });
        }
        this.clients.delete(ws);
        this.authenticatedClients.delete(ws);
        
        // ✅ FIXED: Phantom Client Bug - Match by exact socket identity and clientId
        for (const [r, client] of this.readyClients.entries()) {
          if (client === ws || (client as any).clientId === (ws as any).clientId) {
            this.readyClients.delete(r);
            console.log(`[NodeBridge] ⚠️ Client disconnected and removed: ${r} (${(ws as any).clientId})`);
            break;
          }
        }
        
        this.clientRoles.delete(ws);
        console.log(`[NodeBridge] Client disconnected (role: ${role ?? "unknown"}).`);
      });

      ws.on("error", (err) => {
        const role = this.clientRoles.get(ws);
        failureDetector.reportWebSocketFailure(err, "client-socket");
        this.clients.delete(ws);
        this.authenticatedClients.delete(ws);

        for (const [r, client] of this.readyClients.entries()) {
          if (client === ws) {
            this.readyClients.delete(r);
            console.log(`[NodeBridge] ⚠️ Client error and removed: ${r}`);
            break;
          }
        }

        this.clientRoles.delete(ws);
      });

      // Handshake: tell client it's connected; it must reply with client_ready
      this.send(ws, {
        type: "status",
        payload: { status: "connected", server: "Jarvis NodeBridge" },
      });
    });

    this.wss.on("error", (err: any) => {
      if (err.code === "EADDRINUSE") {
        console.error(`[NodeBridge] ⚠️ WARNING: Port ${pythonBridgeConfig.port} is already in use! WebSocket server failed to bind.`);
        console.error(`[NodeBridge] ⚠️ FIX: Run: Get-Process node,python | Stop-Process -Force  then restart.`);
        // ✅ CRITICAL FIX: Reset wss to null so start() idempotency guard
        // does not permanently block a retry after the old process is killed.
        this.wss = null;
      } else {
        failureDetector.reportWebSocketFailure(err, "server");
        console.error("[NodeBridge] Server error:", err);
      }
    });
  }

  on(type: BridgeMessage["type"], handler: MessageHandler): void {
    const existing = this.handlers.get(type) ?? [];
    existing.push(handler);
    this.handlers.set(type, existing);
  }

  onBridgeEvent(event: BridgeEvent, handler: (...args: any[]) => void): void {
    this._bridgeEvents.on(event, handler);
  }

  /** TTS needs more time (a synthesis retry): extend the SPEAKING watchdog and the mic guard. */
  handleSpeakingDelay(payload: any = {}): void {
    const extraMs = Number(payload?.extra_ms);
    const reason = typeof payload?.reason === "string" ? payload.reason.slice(0, 40) : "tts_delay";
    if (!Number.isFinite(extraMs) || extraMs <= 0) return;
    console.log(`[NodeBridge] RX type=speaking_delay role=tts (${reason}, +${Math.round(extraMs)} ms)`);
    agentStateMachine.noteSpeechDelayed(extraMs, reason);
    conversationBus.noteSpeechQueued();
  }

  /**
   * Records whether the speech turn was heard (VOICE-005). Only these count
   * against speech health; interrupted and cancelled (the user stopped it) and
   * not_connected (shown as the connection itself) are neither success nor
   * failure. An interrupted turn leaves the last outcome as it was.
   */
  private noteSpeechOutcome(outcome: string, detail = "", engine = ""): void {
    if (outcome === "interrupted") return;
    this.lastSpeechOutcome = { outcome, detail: detail.slice(0, 200), at: Date.now(), ...(engine ? { engine: engine.slice(0, 40) } : {}) };
    if (outcome === "played") {
      pipelineRegistry.recordSuccess("brain_to_tts");
      healthLedger.record(LEDGER_PIPELINES.tts, true, engine ? `played (${engine.slice(0, 40)})` : "played");
    } else if (SPEECH_FAILURES.has(outcome)) {
      healthLedger.record(LEDGER_PIPELINES.tts, false, `${outcome}${detail ? `: ${detail.slice(0, 120)}` : ""}`);
      pipelineRegistry.recordFailure("brain_to_tts", `reply not played: ${outcome}${detail ? ` (${detail.slice(0, 120)})` : ""}`);
    }
  }

  /** The speaking watchdog gave up on the replies in flight (VOICE-005). */
  noteSpeechTimedOut(): void {
    if (this._inFlight.size === 0) return;
    this._inFlight.clear();
    this.noteSpeechOutcome("timed_out", "no speaking_end within the speaking watchdog");
  }

  private sendTts(ws: WebSocket, text: string): void {
    this.sendTtsMessage(ws, text, this.registerTts());
  }

  /** A new reply id, in flight from now: the speaking turn waits for it. */
  private registerTts(): string {
    const id = `tts-${++this._speechSeq}`;
    this._inFlight.set(id, Date.now());
    return id;
  }

  private sendTtsMessage(ws: WebSocket, text: string, id: string, gemini?: { audio: string; engine: string }): void {
    ws.send(JSON.stringify({ type: "tts", payload: { text, id, ...(gemini ?? {}) } } satisfies BridgeMessage), (err) => {
      // The socket closed under the send: the close handler ends the turn.
      if (err) console.warn(`[NodeBridge] TTS send failed: ${err.message}`);
    });
  }

  /**
   * Sends a reply to tts.py. With the Gemini voice on (config/ttsConfig.ts),
   * the audio is made first through OpenRouter (core/tts/ttsChain.ts: the
   * primary model, then the secondary) and sent with the text; tts.py plays
   * it. When Gemini makes none, tts.py speaks the text as before (edge-tts,
   * then the offline voice), so each reply is spoken once, by one voice.
   * Replies stay in order: one waiting for Gemini holds back those after it,
   * so a sentence never overtakes or overlaps another. The key stays here,
   * out of the Python services (SEC-101).
   */
  private deliverTts(ws: WebSocket, text: string): void {
    if (geminiTtsChain.willTry() === 0 && this._geminiWaiting === 0) {
      this.sendTts(ws, text);
      return;
    }
    const id = this.registerTts();
    const gen = this._geminiGen;
    const signal = this._geminiAbort.signal;
    this._geminiWaiting++;
    this._geminiQueue = this._geminiQueue.then(async () => {
      // Stopped, or given up on by the watchdog, while waiting its turn.
      if (gen !== this._geminiGen || !this._inFlight.has(id)) return;
      let gemini: { audio: string; engine: string } | undefined;
      const tries = geminiTtsChain.willTry();
      if (tries > 0) {
        // Making the audio is not speech: allow each model's time limit.
        agentStateMachine.noteSpeechDelayed(tries * geminiTtsChain.config().timeoutMs, "gemini_synthesis");
        conversationBus.noteSpeechQueued();
        const r = await geminiTtsChain.speak(text, { signal });
        if (r.ok) {
          const file = path.join(GEMINI_AUDIO_DIR, `tts-${process.pid}-${id.slice(4)}.wav`);
          try {
            await fs.promises.mkdir(GEMINI_AUDIO_DIR, { recursive: true });
            await fs.promises.writeFile(file, r.wav);
            gemini = { audio: file, engine: geminiEngineName(r.tier) };
          } catch (err) {
            console.warn(`[NodeBridge] Gemini audio could not be saved (${err instanceof Error ? err.message : String(err)}); tts.py speaks the text.`);
          }
        }
      }
      const client = this.readyClients.get("tts");
      if (gen !== this._geminiGen || !this._inFlight.has(id) || !client || client.readyState !== WebSocket.OPEN) {
        if (gemini) await fs.promises.rm(gemini.audio, { force: true }).catch(() => undefined);
        return;
      }
      this.sendTtsMessage(client, text, id, gemini);
    }).catch((err) => {
      console.warn(`[NodeBridge] Gemini voice error: ${err instanceof Error ? err.message : String(err)}`);
    }).finally(() => { this._geminiWaiting--; });
  }

  /** Gemini audio left by an earlier run that stopped before tts.py played it. */
  private removeOldGeminiAudio(): void {
    try {
      const cutoff = Date.now() - 10 * 60_000;
      for (const name of fs.readdirSync(GEMINI_AUDIO_DIR)) {
        if (!/^tts-\d+-\d+\.wav$/.test(name)) continue;
        const file = path.join(GEMINI_AUDIO_DIR, name);
        try { if (fs.statSync(file).mtimeMs < cutoff) fs.rmSync(file, { force: true }); } catch { /* gone */ }
      }
    } catch { /* no folder yet */ }
  }

  /** Ends the speaking turn: the same path as tts.py's speaking_end. */
  private closeSpeakingTurn(payload: any = {}): void {
    this.ttsEndedMs = Date.now();
    this._lastQueuedTts = "";
    agentStateMachine.noteSpeechFinished();
    conversationBus.speakingEnded();
    this._bridgeEvents.emit("speaking_end", payload);
  }

  handleSpeakingLifecycleSignal(type: "speaking_start" | "speaking_end", payload: any = {}): void {
    if (type === "speaking_start") {
      console.log("[NodeBridge] RX type=speaking_start role=tts");
      // Phase 4: record when TTS playback actually began for barge-in detection
      this.ttsStartedMs = Date.now();
      conversationBus.speakingStarted();
      // The SPEAKING watchdog counts from now: synthesis time is not speech.
      agentStateMachine.notePlaybackStarted();
      this._bridgeEvents.emit("speaking_start", payload);
      return;
    }

    console.log("[NodeBridge] RX type=speaking_end role=tts");
    if (Array.isArray(payload?.ids)) {
      const ids: string[] = payload.ids.map(String);
      const covered = ids.filter((id: string) => this._inFlight.delete(id));
      if (covered.length === 0) {
        const stopped = ids.length > 0 && ids.every((id) => this._stoppedIds.has(id));
        for (const id of ids) this._stoppedIds.delete(id);
        if (stopped && this._inFlight.size === 0) {
          console.log(`[NodeBridge] speaking_end for stopped repl${ids.length === 1 ? "y" : "ies"} (${ids.join(", ").slice(0, 80)}) — speaking turn ends.`);
          this.closeSpeakingTurn(payload);
          return;
        }
        console.log(`[NodeBridge] speaking_end for replies no longer in flight (${ids.join(", ").slice(0, 80)}) — ignored.`);
        return;
      }
    } else {
      // A tts.py without ids: one speaking_end covers everything sent.
      this._inFlight.clear();
    }
    // No outcome (a turn stopped before anything was tried): nothing to record.
    if (payload?.outcome) this.noteSpeechOutcome(String(payload.outcome), String(payload?.detail ?? ""), String(payload?.engine ?? ""));
    if (this._inFlight.size > 0) {
      console.log(`[NodeBridge] ${this._inFlight.size} newer repl${this._inFlight.size === 1 ? "y" : "ies"} still in flight — speaking turn stays open.`);
      return;
    }
    this.closeSpeakingTurn(payload);
  }

  removeListener(type: BridgeMessage["type"], handler: MessageHandler): void {
    const existing = this.handlers.get(type);
    if (existing) {
      this.handlers.set(type, existing.filter(h => h !== handler));
    }
  }

  send(ws: WebSocket, msg: BridgeMessage): void {
    if (ws.readyState === WebSocket.OPEN) {
      ws.send(JSON.stringify(msg));
    }
  }

  broadcast(msg: BridgeMessage): void {
    const json = JSON.stringify(msg);
    for (const ws of this.clients) {
      if (ws.readyState === WebSocket.OPEN) {
        ws.send(json);
      }
    }
  }

  sendToRole(role: string, msg: BridgeMessage): void {
    if (role === 'tts' && msg.type === 'command' && msg.payload?.action === 'stop') {
      console.log('[NodeBridge] 🛑 Stop command for TTS received. Clearing pendingTTS queue.');
      this.pendingTTS = [];
      // Gemini audio still being made for these replies is not wanted any more.
      this._geminiGen++;
      this._geminiAbort.abort();
      this._geminiAbort = new AbortController();
      this._lastQueuedTts = "";
      if (this._inFlight.size > 0) {
        for (const id of this._inFlight.keys()) this._stoppedIds.add(id);
        while (this._stoppedIds.size > 32) this._stoppedIds.delete(this._stoppedIds.values().next().value as string);
        this._inFlight.clear();
        this.noteSpeechOutcome("cancelled", "stopped before it finished");
      }
      agentStateMachine.noteSpeechFinished();
    }

    let sent = false;
    const json = JSON.stringify(msg);
    for (const [r, ws] of this.readyClients.entries()) {
      if (
        (r === role || r === "all") &&
        ws.readyState === WebSocket.OPEN
      ) {
        ws.send(json);
        sent = true;
      }
    }

    if (!sent) {
      // ✅ FIXED: Prevent excessive queueing delays for transient wakeword commands
      if (role === "wakeword" && msg.type === "command") {
        const action = (msg.payload as any)?.action;
        if (["pause", "resume", "context_active"].includes(action)) {
          return; // Drop transient commands if wakeword is not ready
        }
      }

      console.log(`[NodeBridge] ⏳ ${role} not READY — queueing command`);
      const existing = this.commandQueue.get(role) ?? [];
      existing.push({ message: msg, timestamp: Date.now() });
      this.commandQueue.set(role, existing);
    }
  }

  /** `allowRepeat`: say it even if it is the same as the last phrase (a second approval request). */
  speakToClients(text: string, opts: { allowRepeat?: boolean } = {}): void {
    if (!systemController.can("tts_output")) {
      console.log("[NodeBridge] 🛑 TTS blocked due to active interrupt.");
      return;
    }

    // Every sender's text, as the voice says it: no thinking tags, no list
    // markers or **bold** (BUG-13: some senders do not use the orchestrator's cleanup).
    const cleanText = stripMarkdown(text);

    if (!cleanText) return;

    // Dedup: the same phrase queued twice while the first is still pending.
    if (cleanText === this._lastQueuedTts && !opts.allowRepeat && Date.now() - this._lastQueuedTtsAt < TTS_DEDUP_WINDOW_MS) {
      console.log(`[NodeBridge] TTS dedup: identical phrase already queued — skipping: "${cleanText.slice(0, 60)}"`);
      return;
    }
    this._lastQueuedTts = cleanText;
    this._lastQueuedTtsAt = Date.now();

    this.lastTtsText = cleanText;
    this.lastTtsTimestamp = Date.now();
    // Lets the SPEAKING watchdog allow for everything queued, not a fixed 12 s.
    agentStateMachine.noteSpeechQueued(cleanText);
    // The same for the guard that reopens the mic (else JARVIS hears itself).
    conversationBus.noteSpeechQueued();

    const ttsClient = this.readyClients.get("tts");

    if (!ttsClient || ttsClient.readyState !== WebSocket.OPEN) {
      // Phase 4: Bounded pending queue — max 3 items.
      // If queue is full, drop the middle item (keep first intention + latest).
      if (this.pendingTTS.length >= MAX_PENDING_TTS) {
        const dropped = this.pendingTTS.splice(1, 1)[0]; // remove middle
        console.warn(`[NodeBridge] pendingTTS overflow — dropped: "${dropped?.slice(0, 40)}"`);
      }
      console.warn("[NodeBridge] No READY clients yet — queueing TTS.");
      this.pendingTTS.push(cleanText);
      // Nothing will end this speaking turn: end it now, so JARVIS does not
      // wait in SPEAKING with the wake word paused for the watchdog (VOICE-001).
      // The reply is kept and spoken when tts.py connects.
      this.noteSpeechOutcome("not_connected", "tts.py is not connected; the reply is queued");
      if (this._inFlight.size === 0) this.closeSpeakingTurn({ reason: "not_connected", outcome: "not_connected" });
      return;
    }

    console.log(`[NodeBridge] → [tts] speak`);
    // Health is recorded from what tts.py reports back (speaking_end), not here.
    this.deliverTts(ttsClient, cleanText);
  }

  /**
   * ✅ FIX: Send listen_start to STT. If STT isn't ready yet, queue it.
   */
  sendListenStart(timeoutMs: number = STT_READY_TIMEOUT_MS): boolean {
    const sttClient = this.readyClients.get("stt");
    if (sttClient && sttClient.readyState === WebSocket.OPEN) {
      this.pendingListenStart = false;
      this.pendingListenStartedAt = null;
      this.clearPendingListenWarning();
      console.log(`[NodeBridge] → [stt] listen_start`);
      sttClient.send(JSON.stringify({ type: "listen_start" }));
      return true;
    } else {
      console.log(`[NodeBridge] STT not ready — queued listen_start`);
      this.pendingListenStart = true;
      this.pendingListenStartedAt ??= Date.now();
      this.armPendingListenWarning(timeoutMs);
      return false;
    }
  }

  private armPendingListenWarning(timeoutMs: number): void {
    this.clearPendingListenWarning();
    this.pendingListenWarningTimer = setTimeout(() => {
      if (!this.pendingListenStart || this.isRoleReady("stt")) return;
      const pendingMs = Date.now() - (this.pendingListenStartedAt ?? Date.now());
      const payload = { reason: "listen_start_timeout", pendingMs };
      console.warn(`[NodeBridge] STT still not READY after ${pendingMs}ms. Keeping wake-word continuation fallback active.`);
      healthLedger.record(LEDGER_PIPELINES.stt, false, `not ready to listen after ${pendingMs} ms`);
      this._bridgeEvents.emit("stt_unavailable", payload);
    }, Math.max(1, timeoutMs));
    this.pendingListenWarningTimer.unref?.();
  }

  private clearPendingListenWarning(): void {
    if (this.pendingListenWarningTimer) {
      clearTimeout(this.pendingListenWarningTimer);
      this.pendingListenWarningTimer = null;
    }
  }

  stop(): void {
    this.clearPendingListenWarning();
    this.wss?.close(() => console.log("[NodeBridge] Server stopped."));
  }

  get connectedCount(): number {
    return this.clients.size;
  }
}

// ─── Singleton Export ─────────────────────────────────────────────────────────

const globalAny: any = globalThis;
if (!globalAny.__nodeBridge__) {
  globalAny.__nodeBridge__ = new NodeBridge();
}
export const nodeBridge = globalAny.__nodeBridge__ as NodeBridge;
