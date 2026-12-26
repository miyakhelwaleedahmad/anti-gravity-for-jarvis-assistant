import * as fs from 'fs';
import * as path from 'path';
import { dataRoot } from '../core/workspaceRoot.js';
import * as os from 'os';
import { fileURLToPath } from 'url';
import { getWindowsState } from './windowsState.js';
import { getChromeState } from './chromeState.js';
import { getJarvisServiceState, type JarvisServicesState } from './jarvisServiceState.js';
import { worldState } from '../core/worldState.js';

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);

export interface SystemStateObserverConfig {
  activeWindowIntervalMs: number;
  openAppsIntervalMs: number;
  chromeTabsIntervalMs: number;
  jarvisServicesIntervalMs: number;
  systemStatsIntervalMs: number;
  writeIntervalMs: number;
  /** The background window poll starts this long after start(). */
  windowsFirstPollDelayMs: number;
  /**
   * During the first servicesStartupWindowMs after start(), the services are
   * checked every servicesStartupPollMs as well: at start they come up within
   * seconds, and one check at 0.5 s then none for a minute made JARVIS say
   * they were offline (owner's PC, 2026-12-10).
   */
  servicesStartupPollMs: number;
  servicesStartupWindowMs: number;
}

/** Stand-ins for tests: the service check. */
export interface SystemStateObserverDeps {
  probeServices?: () => Promise<JarvisServicesState>;
}

function envMs(name: string, fallback: number): number {
  const value = Number(process.env[name]);
  return Number.isFinite(value) && value > 0 ? value : fallback;
}

/** Like envMs, but 0 is allowed (no delay). */
function envMsOrZero(name: string, fallback: number): number {
  const raw = process.env[name];
  const value = Number(raw);
  return raw !== undefined && raw.trim() !== '' && Number.isFinite(value) && value >= 0 ? value : fallback;
}

const DEFAULT_CONFIG: SystemStateObserverConfig = {
  // OPT-BG-1: Raised intervals — persistent PS session (OPT-PS-1) makes
  // each poll cheap (5–30ms vs old 200–800ms), so we can poll less often
  // without losing responsiveness while saving ~50% background CPU.
  activeWindowIntervalMs:   envMs('JARVIS_ACTIVE_WINDOW_POLL_MS', 8000),   // was 4000
  openAppsIntervalMs:       envMs('JARVIS_OPEN_APPS_POLL_MS',     10000),  // was 5000
  chromeTabsIntervalMs:     envMs('JARVIS_CHROME_TABS_POLL_MS',   12000),  // was 7000
  jarvisServicesIntervalMs: envMs('JARVIS_SERVICES_POLL_MS',      20000),  // was 15000
  systemStatsIntervalMs:    envMs('JARVIS_SYSTEM_STATS_POLL_MS',  15000),  // was 10000
  writeIntervalMs:          envMs('JARVIS_SYSTEM_STATE_WRITE_MS', 5000),   // was 3000
  // Owner's PC, 2026-11-30: the first window query (PowerShell compiling its
  // helper) took 1.4 s with JARVIS closed but over 15 s at start, while
  // Whisper and the voice loaded, and once the session was restarted at 30 s.
  // The window list is not needed in the first seconds; requests that need it
  // read it themselves.
  windowsFirstPollDelayMs:  envMsOrZero('JARVIS_WINDOWS_FIRST_POLL_DELAY_MS', 30000),
  servicesStartupPollMs:    envMs('JARVIS_SERVICES_STARTUP_POLL_MS', 5000),
  servicesStartupWindowMs:  envMsOrZero('JARVIS_SERVICES_STARTUP_WINDOW_MS', 60000),
};


export class SystemStateObserver {
  private config: SystemStateObserverConfig;
  private stateFilePath: string;
  private state: any;
  private isRunning = false;
  private timers: any[] = [];
  private stateChanged = false;

  // Locks to prevent concurrent execution of slow probes
  private windowsProbeLock = false;
  private chromeProbeLock = false;
  private servicesProbeLock = false;

  constructor(config: Partial<SystemStateObserverConfig> = {}, private readonly deps: SystemStateObserverDeps = {}) {
    this.config = { ...DEFAULT_CONFIG, ...config };
    this.stateFilePath = path.join(dataRoot(path.resolve(__dirname, '..')), 'data', 'runtime', 'system_state.json');
    this.state = {
      timestamp: new Date().toISOString(),
      activeWindow: { title: '', processName: '', pid: 0 },
      openApps: [],
      windowsUnavailable: 'the window list has not been read yet',
      chrome: { running: false, debugPort: 9222, tabs: [] },
      jarvisServices: {
        redis: 'unknown',
        vectorMemory: 'unknown',
        nodeBridge: 'unknown',
        stt: 'unknown',
        tts: 'unknown',
        wakeword: 'unknown',
        vision: 'unknown'
      },
      system: {
        platform: process.platform,
        freeMemoryMb: Math.round(os.freemem() / 1024 / 1024),
        totalMemoryMb: Math.round(os.totalmem() / 1024 / 1024)
      },
      safety: {
        protectedApps: ['Antigravity', 'Code', 'WindowsTerminal', 'powershell', 'cmd'],
        destructiveActionsRequireConfirmation: true
      }
    };
  }

  start(): void {
    if (this.isRunning) return;
    this.isRunning = true;
    console.log('[SystemStateObserver] Starting background PC state observer...');

    // Ensure the runtime directory exists synchronously at start
    const dir = path.dirname(this.stateFilePath);
    try {
      fs.mkdirSync(dir, { recursive: true });
    } catch (err: any) {
      if (err.code !== 'EEXIST') {
        console.error('[SystemStateObserver] Failed to create runtime dir:', err.message);
      }
    }

    // Schedule background loops
    const windowsPollFrom = Date.now() + this.config.windowsFirstPollDelayMs;
    this.schedule(async () => { if (Date.now() >= windowsPollFrom) await this.pollWindowsState(); }, this.config.activeWindowIntervalMs);
    this.schedule(async () => this.pollChromeState(), this.config.chromeTabsIntervalMs);
    this.schedule(async () => this.pollJarvisServices(), this.config.jarvisServicesIntervalMs);
    this.schedule(async () => this.pollSystemStats(), this.config.systemStatsIntervalMs);
    this.schedule(async () => this.writeStateToFile(), this.config.writeIntervalMs);
    console.log(
      `[SystemStateObserver] Poll intervals activeWindow=${this.config.activeWindowIntervalMs}ms chromeTabs=${this.config.chromeTabsIntervalMs}ms services=${this.config.jarvisServicesIntervalMs}ms write=${this.config.writeIntervalMs}ms`,
    );
    
    // Initial runs (asynchronous to avoid blocking startup)
    if (this.config.windowsFirstPollDelayMs > 0) {
      console.log(`[SystemStateObserver] First window poll in ${Math.round(this.config.windowsFirstPollDelayMs / 1000)}s (speech services load first).`);
    }
    const firstWindowsPoll = setTimeout(() => { if (this.isRunning) this.pollWindowsState(); }, this.config.windowsFirstPollDelayMs);
    firstWindowsPoll.unref();
    this.timers.push(firstWindowsPoll);
    setImmediate(() => {
      this.pollChromeState();
      this.pollJarvisServices();
      this.pollSystemStats();
    });
    // The services come up in the first seconds: check them often until then.
    if (this.config.servicesStartupWindowMs > 0) {
      const until = Date.now() + this.config.servicesStartupWindowMs;
      const startup = setInterval(() => {
        if (!this.isRunning || Date.now() > until) { clearInterval(startup); return; }
        this.pollJarvisServices().catch(() => { /* the next check tries again */ });
      }, this.config.servicesStartupPollMs);
      startup.unref?.();
      this.timers.push(startup);
    }
  }

  stop(): void {
    this.isRunning = false;
    for (const timer of this.timers) {
      clearInterval(timer);
    }
    this.timers = [];
    console.log('[SystemStateObserver] Stopped background PC state observer.');
  }

  getState(): any {
    // How old the window list and the service check are, so they are never read as current when they are not.
    const readAt = this.state.windowsReadAt;
    const windows = typeof readAt === 'number' ? { windowsAgeSeconds: Math.max(0, Math.round((Date.now() - readAt) / 1000)) } : {};
    const checkedAt = this.state.jarvisServices?.checkedAt;
    if (typeof checkedAt !== 'string') return { ...this.state, ...windows };
    const ageSeconds = Math.max(0, Math.round((Date.now() - Date.parse(checkedAt)) / 100) / 10);
    return { ...this.state, ...windows, jarvisServices: { ...this.state.jarvisServices, ageSeconds } };
  }

  private schedule(task: () => Promise<void>, intervalMs: number): void {
    const timer = setInterval(async () => {
      if (!this.isRunning) return;
      try {
        await task();
      } catch (err: any) {
        console.error('[SystemStateObserver] Task error:', err.message);
      }
    }, intervalMs);
    timer.unref(); // don't block process exit
    this.timers.push(timer);
  }

  private async pollWindowsState(): Promise<void> {
    if (this.windowsProbeLock) return;
    this.windowsProbeLock = true;
    try {
      // A background snapshot: the last state is fine while PowerShell is busy.
      const windowsData = await getWindowsState({ allowStale: true });
      // Also the world state's apps part: a request then needs no new read.
      worldState.set('apps', windowsData, 'systemStateObserver', windowsData.readAt);
      this.state.windowsReadAt = windowsData.readAt;
      
      const activeWindowChanged = JSON.stringify(this.state.activeWindow) !== JSON.stringify(windowsData.activeWindow);
      const openAppsChanged = JSON.stringify(this.state.openApps) !== JSON.stringify(windowsData.openApps);
      
      // Why the lists are empty when they could not be read (A5a, TRA-07): the read tools say so.
      const unavailableChanged = this.state.windowsUnavailable !== windowsData.unavailable;
      if (activeWindowChanged || openAppsChanged || unavailableChanged) {
        this.state.activeWindow = windowsData.activeWindow;
        this.state.openApps = windowsData.openApps;
        this.state.windowsUnavailable = windowsData.unavailable;
        this.stateChanged = true;
      }
    } finally {
      this.windowsProbeLock = false;
    }
  }

  private async pollChromeState(): Promise<void> {
    if (this.chromeProbeLock) return;
    this.chromeProbeLock = true;
    try {
      const chromeData = await getChromeState();
      worldState.set('browser', chromeData, 'systemStateObserver');
      const chromeChanged = JSON.stringify(this.state.chrome) !== JSON.stringify(chromeData);
      
      if (chromeChanged) {
        this.state.chrome = chromeData;
        this.stateChanged = true;
      }
    } finally {
      this.chromeProbeLock = false;
    }
  }

  private async pollJarvisServices(): Promise<void> {
    if (this.servicesProbeLock) return;
    this.servicesProbeLock = true;
    try {
      const servicesData = await (this.deps.probeServices ?? getJarvisServiceState)();
      const { checkedAt: _previous, ...previous } = this.state.jarvisServices ?? {};
      const servicesChanged = JSON.stringify(previous) !== JSON.stringify(servicesData);
      // The time of the check is kept even when nothing changed: it says how fresh the status is.
      this.state.jarvisServices = { ...servicesData, checkedAt: new Date().toISOString() };
      if (servicesChanged) this.stateChanged = true;
    } finally {
      this.servicesProbeLock = false;
    }
  }

  private async pollSystemStats(): Promise<void> {
    const freeMemoryMb = Math.round(os.freemem() / 1024 / 1024);
    const totalMemoryMb = Math.round(os.totalmem() / 1024 / 1024);
    
    if (this.state.system.freeMemoryMb !== freeMemoryMb || this.state.system.totalMemoryMb !== totalMemoryMb) {
      this.state.system.freeMemoryMb = freeMemoryMb;
      this.state.system.totalMemoryMb = totalMemoryMb;
      this.stateChanged = true;
    }
  }

  private async writeStateToFile(): Promise<void> {
    if (!this.stateChanged) return;

    // Capture snapshot before async I/O — another poll may mutate this.state
    // while we await the write, so we serialize a copy to prevent partial data.
    const snapshot = { ...this.state, timestamp: new Date().toISOString() };
    const content = JSON.stringify(snapshot, null, 2);

    try {
      const dir = path.dirname(this.stateFilePath);
      await fs.promises.mkdir(dir, { recursive: true });
      const tempPath = this.stateFilePath + '.tmp';
      await fs.promises.writeFile(tempPath, content, 'utf-8');
      
      try {
        await fs.promises.rename(tempPath, this.stateFilePath);
      } catch (renameErr: any) {
        // Fallback for Windows file lock (EPERM / EBUSY) when reading concurrently
        if (['EPERM', 'EBUSY', 'EACCES'].includes(renameErr.code)) {
          await fs.promises.writeFile(this.stateFilePath, content, 'utf-8');
          try { await fs.promises.unlink(tempPath); } catch { /* the state was written; a leftover temp file is harmless */ }
        } else {
          throw renameErr;
        }
      }
      // Reset AFTER successful write so data is never silently dropped.
      this.stateChanged = false;
    } catch (err: any) {
      // Do not reset stateChanged on failure — retry on next interval.
      console.error(
        `[SystemStateObserver] Failed to write system_state.json (${this.stateFilePath}):`,
        err.message,
      );
    }
  }
}

export const systemStateObserver = new SystemStateObserver();
