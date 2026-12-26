/**
 * self_healing/alertManager.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * Phase 8 — Alerting System
 *
 * Provides structured, rate-limited alerting for runtime failures and recovery
 * events. Avoids alert storms by:
 *
 *   - Rate-limiting: same alert key silenced for COOLDOWN_MS after first fire
 *   - Severity gating: console.log for INFO, console.warn for WARNING,
 *     console.error for CRITICAL; only CRITICAL+WARNING fire voice alerts
 *   - Alert history: last 200 alerts kept in memory for digest/reporting
 *   - Voice delivery: integrates with nodeBridge.speakToClients() for
 *     human-audible critical alerts (debounced to 1 per 30s). They wait until
 *     JARVIS is quiet and the moment is good (core/scene.ts: the owner is
 *     there and nothing fills the screen), one after the other, and the same
 *     one is spoken at most once an hour
 *
 * Alert keys follow the pattern: `${severity}::${pipeline}::${message}`, with
 * every number as "#": "lag 1234ms" and "lag 1250ms" are the same alert.
 */

import { EventEmitter } from 'events';
import * as fs from 'fs';
import * as path from 'path';
import { dataRoot } from '../core/workspaceRoot.js';
import { canonicalPipeline, pipelineLabel } from './pipelineRegistry.js';
import { conversationBus } from '../core/conversationBus.js';
import { goodMoment } from '../core/scene.js';
import { fileURLToPath } from 'url';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const ALERT_LOG_PATH = path.join(dataRoot(path.resolve(__dirname, '..')), 'data', 'logs', 'alerts.jsonl');

// ─── Constants ────────────────────────────────────────────────────────────────

const COOLDOWN_MS        = 5 * 60 * 1000;  // 5 min cooldown per unique alert key
const VOICE_COOLDOWN_MS  = 30_000;          // 30s between any two voice alerts
const VOICE_REPEAT_MS    = 60 * 60 * 1000;  // the same one is not spoken again for an hour
const VOICE_WAIT_MS      = 5 * 60 * 1000;   // one that could not be spoken for this long is only shown

/**
 * The lowest severity that is spoken (JARVIS_VOICE_ALERT_LEVEL: critical,
 * the default; warning; off). Warnings were spoken too: "Sir, I've detected
 * a warning in my resource::gc pause system" in the middle of a reply (BUG-18).
 * Every alert is still logged and on the dashboard.
 */
export function spokenAlertLevel(env: NodeJS.ProcessEnv = process.env): 'critical' | 'warning' | 'off' {
  const v = (env['JARVIS_VOICE_ALERT_LEVEL'] ?? '').trim().toLowerCase();
  return v === 'warning' || v === 'off' ? v : 'critical';
}

function spoken(severity: AlertSeverity, level = spokenAlertLevel()): boolean {
  if (level === 'off' || severity === 'info') return false;
  return level === 'warning' || severity === 'critical';
}
const MOMENT_WAIT_MS     = 60 * 60 * 1000;  // …or an hour, while the owner is away or watches something
const MOMENT_LOOK_MS     = 5_000;
const MAX_WAITING        = 3;               // the newest; the rest is on the dashboard
const MAX_ALERT_HISTORY  = 200;

// ─── Types ────────────────────────────────────────────────────────────────────

export type AlertSeverity = 'info' | 'warning' | 'critical';

export interface Alert {
  id: string;
  timestamp: number;
  severity: AlertSeverity;
  pipeline: string;
  message: string;
  source: string;           // module that triggered the alert
  suppressed: boolean;      // true if rate-limited (logged but not voiced)
  voiceDelivered: boolean;
}

// ─── AlertManager ─────────────────────────────────────────────────────────────

export class AlertManager extends EventEmitter {
  private static instance: AlertManager;

  /** Rate-limit map: alertKey → expiry timestamp */
  private cooldowns = new Map<string, number>();
  /** Alert history ring buffer */
  private history: Alert[] = [];
  /** Last time voice alert was delivered */
  private lastVoiceAlertAt = 0;
  /** When each text was last given to the voice, by its key */
  private spokenAt = new Map<string, number>();
  /** What waits until JARVIS is quiet, oldest first */
  private waiting: { text: string; at: number; until: number }[] = [];
  /** Looks for a good moment while something waits for one */
  private looking: NodeJS.Timeout | undefined;

  // Lazy import of nodeBridge to avoid circular dependencies
  private _bridge: { speakToClients(msg: string): void } | null = null;

  private constructor() { super(); }

  static getInstance(): AlertManager {
    if (!AlertManager.instance) {
      AlertManager.instance = new AlertManager();
    }
    return AlertManager.instance;
  }

  // ── Public API ────────────────────────────────────────────────────────────

  /**
   * Raise an alert. If a matching alert was already raised within COOLDOWN_MS,
   * the alert is suppressed (logged to history but not voiced or emitted).
   */
  raise(
    severity: AlertSeverity,
    pipeline: string,
    message: string,
    source = 'unknown',
    /** false: the caller says it in its own words (announce) */
    voice = true,
  ): Alert {
    pipeline = canonicalPipeline(pipeline); // old names (brain_to_groq, groq_to_memory) still accepted
    const key      = this._key(severity, pipeline, message);
    const now      = Date.now();
    const cooldown = this.cooldowns.get(key) ?? 0;
    const suppressed = now < cooldown;

    const alert: Alert = {
      id: `alert_${now}_${Math.random().toString(36).slice(2, 7)}`,
      timestamp: now,
      severity,
      pipeline,
      message,
      source,
      suppressed,
      voiceDelivered: false,
    };

    // Always append to history
    this._appendHistory(alert);

    if (suppressed) {
      // Suppressed — count but don't re-fire
      return alert;
    }

    // Set cooldown for this key
    this.cooldowns.set(key, now + COOLDOWN_MS);

    // Console output by severity
    const prefix = `[AlertManager] [${severity.toUpperCase()}] [${pipeline}]`;
    if (severity === 'critical') {
      console.error(`${prefix} ${message}`);
    } else if (severity === 'warning') {
      console.warn(`${prefix} ${message}`);
    } else {
      console.log(`${prefix} ${message}`);
    }

    // Emit event for subscribers (e.g. watchdog, dashboard)
    this.emit('alert', alert);

    // Async disk log
    this._appendLog(alert);

    // Voice delivery for critical alerts by default (rate-limited to 1 per 30s)
    if (voice && spoken(severity) && (now - this.lastVoiceAlertAt) > VOICE_COOLDOWN_MS) {
      this._deliverVoice(alert, message);
    }

    return alert;
  }

  /** Convenience: raise an INFO alert */
  info(pipeline: string, message: string, source?: string): Alert {
    return this.raise('info', pipeline, message, source);
  }

  /** Convenience: raise a WARNING alert */
  warn(pipeline: string, message: string, source?: string): Alert {
    return this.raise('warning', pipeline, message, source);
  }

  /** Convenience: raise a CRITICAL alert */
  critical(pipeline: string, message: string, source?: string, voice = true): Alert {
    return this.raise('critical', pipeline, message, source, voice);
  }

  /**
   * Says something the owner did not ask for: when JARVIS is quiet, and not
   * the same again within an hour.
   */
  announce(text: string): boolean {
    const key = AlertManager.sameText(text);
    const now = Date.now();
    if (now - (this.spokenAt.get(key) ?? 0) < VOICE_REPEAT_MS) return false;
    this.spokenAt.set(key, now);
    this.waiting.push({ text, at: now, until: now + VOICE_WAIT_MS });
    this.waiting = this.waiting.slice(-MAX_WAITING);
    this.speakNext();
    return true;
  }

  // ── History & Reporting ───────────────────────────────────────────────────

  /** Get the N most recent alerts (newest first) */
  getRecent(n = 20): Alert[] {
    return this.history.slice(-n).reverse();
  }

  /** Get alerts for a specific pipeline */
  getForPipeline(pipeline: string, n = 10): Alert[] {
    return this.history
      .filter(a => a.pipeline === canonicalPipeline(pipeline))
      .slice(-n)
      .reverse();
  }

  /** Count active (non-suppressed) alerts by severity in the last `windowMs` */
  countBySeverity(windowMs = 60 * 60 * 1000): Record<AlertSeverity, number> {
    const since = Date.now() - windowMs;
    const recent = this.history.filter(a => a.timestamp > since && !a.suppressed);
    return {
      info:     recent.filter(a => a.severity === 'info').length,
      warning:  recent.filter(a => a.severity === 'warning').length,
      critical: recent.filter(a => a.severity === 'critical').length,
    };
  }

  /** Clear all cooldowns (for testing) */
  resetCooldowns(): void { this.cooldowns.clear(); this.spokenAt.clear(); }

  // ── Private helpers ────────────────────────────────────────────────────────

  private _key(severity: AlertSeverity, pipeline: string, message: string): string {
    // Stable key: severity + pipeline + first 60 chars of message
    return `${severity}::${pipeline}::${AlertManager.sameText(message).slice(0, 60).replace(/\s+/g, '_')}`;
  }

  /** The text without its numbers. */
  private static sameText(text: string): string {
    return text.replace(/\d+(?:[.,]\d+)*/g, '#');
  }

  /** The next text that waits, if JARVIS is quiet and the moment is good; else when they are. One at a time. */
  private speakNext = (): void => {
    const now = Date.now();
    const good = goodMoment();
    // A bad moment does not use up the time to wait for a quiet one.
    if (!good) for (const w of this.waiting) w.until = Math.min(now + VOICE_WAIT_MS, w.at + MOMENT_WAIT_MS);
    this.waiting = this.waiting.filter((w) => now <= w.until);
    if (this.waiting.length === 0) return;
    if (!good) {
      this.looking ??= setTimeout(() => { this.looking = undefined; this.speakNext(); }, MOMENT_LOOK_MS);
      this.looking.unref();
      return;
    }
    if (conversationBus.isIdle) {
      const { text } = this.waiting.shift()!;
      void this._speak(text);
    }
    if (this.waiting.length > 0) conversationBus.onceIdle(this.speakNext);
  };

  private _appendHistory(alert: Alert): void {
    this.history.push(alert);
    if (this.history.length > MAX_ALERT_HISTORY) {
      this.history.splice(0, this.history.length - MAX_ALERT_HISTORY);
    }
  }

  private _appendLog(alert: Alert): void {
    const line = JSON.stringify(alert) + '\n';
    fs.appendFile(ALERT_LOG_PATH, line, { encoding: 'utf8' }, () => { /* non-fatal */ });
  }

  private _deliverVoice(alert: Alert, message: string): void {
    const text = alert.severity === 'critical'
      ? `Sir, a critical failure has been detected in my ${pipelineLabel(alert.pipeline)} system. ${message}`
      : `Sir, I've detected a warning in my ${pipelineLabel(alert.pipeline)} system.`;
    if (!this.announce(text)) return;
    this.lastVoiceAlertAt = Date.now();
    alert.voiceDelivered = true;
  }

  private async _speak(text: string): Promise<void> {
    // Lazy-load nodeBridge to avoid circular import
    if (!this._bridge) {
      try {
        const mod = await import('../bridge/nodeBridge.js');
        this._bridge = mod.nodeBridge;
      } catch { return; }
    }
    try {
      this._bridge!.speakToClients(text);
    } catch { /* non-fatal */ }
  }
}

export const alertManager = AlertManager.getInstance();
