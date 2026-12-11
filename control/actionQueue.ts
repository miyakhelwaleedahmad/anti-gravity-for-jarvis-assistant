/**
 * control/actionQueue.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * Serializes all control actions to prevent overlaps, manages timeouts,
 * handles transient retries, and supports emergency pause/stop.
 */

/**
 * Failures a second attempt cannot fix. A cancelled approval in particular:
 * retrying it asked the user the same question again.
 */
// A command stopped for taking too long may have done part of its work: never run it again (REL-01, REL-06).
// The browser refusals and kill outcomes (control/appMatch.ts, processController) are final too: a retry asked again.
// So are JARVIS's Chrome outcomes (control/jarvisChrome.ts): a retry asked again, or waited for Chrome again.
// And "which tab?" (perception/tabResolver.ts, phase A4): the answer comes from the owner, not a retry.
// And phase A5c's failures: an unread window list costs a long read and a retry loses its reason;
// a tab or app that is not there is not there a moment later either (review C4).
// And a tab change Chrome did not answer in time (perception/cdpClient.ts, phase B2): Chrome may have made it, so a
// second try could open a second tab.
const FINAL_FAILURE = /could not be read|is not open, so nothing was closed|No running window found|safety policy|blocked|ABORTED|TIMEOUT|was stopped|User did not confirm|cancelled by user|denied|not approved|Permission Level \d required|through app, window or process control|is a page open in|still running after Stop-Process|Could not terminate|could not confirm it ended|could not start it again|was not closed: |JARVIS's Chrome is (?:not|still) open|Chrome was not found|its debugging port|JARVIS_CHROME_AUTOSTART is off|JARVIS_CDP_PORT is set|^Which tab, sir\?|^Which .{1,30} window, sir\?|^Your everyday Chrome is the browser for this|^No tab is on screen|JARVIS's own Chrome is not running, so no tab was changed|does not know whether the tab .{1,30}; it was not tried again/i;

export class ActionQueue {
  private queue: Promise<any> = Promise.resolve();
  private isPaused: boolean = false;
  private currentAbortController: AbortController | null = null;

  public async enqueue<T>(
    actionName: string,
    actionFn: (signal: AbortSignal) => Promise<T>,
    timeoutMs: number = 10000
  ): Promise<T> {
    if (this.isPaused) {
      throw new Error(`Execution queue is PAUSED. Action "${actionName}" deferred or blocked.`);
    }

    const taskPromise = new Promise<T>((resolve, reject) => {
      this.queue = this.queue.then(async () => {
        if (this.isPaused) {
          reject(new Error(`Queue paused before execution of "${actionName}"`));
          return;
        }

        const ac = new AbortController();
        this.currentAbortController = ac;

        // Set timeout
        const timeoutId = setTimeout(() => {
          ac.abort();
        }, timeoutMs);

        try {
          // Wrap execution with transient retry (up to 1 retry on non-safety errors)
          let attempt = 0;
          let lastError: any = null;
          
          while (attempt < 2) {
            if (ac.signal.aborted) {
              throw new Error(`Timeout or Aborted during "${actionName}"`);
            }

            try {
              const res = await actionFn(ac.signal);
              clearTimeout(timeoutId);
              this.currentAbortController = null;
              resolve(res);
              return;
            } catch (err: any) {
              lastError = err;
              
              // Do NOT retry safety blocks, refusals, cancellations or aborts
              if (FINAL_FAILURE.test(String(err?.message ?? err))) {
                break;
              }
              
              attempt++;
              if (attempt < 2) {
                console.warn(`[ActionQueue] Action "${actionName}" failed (attempt ${attempt}/2). Retrying... Error: ${err.message}`);
                await new Promise(r => setTimeout(r, 500)); // small delay
              }
            }
          }

          clearTimeout(timeoutId);
          this.currentAbortController = null;
          reject(lastError || new Error(`Action "${actionName}" failed after retries`));

        } catch (err) {
          clearTimeout(timeoutId);
          this.currentAbortController = null;
          reject(err);
        }
      });
    });

    return taskPromise;
  }

  public pause(): void {
    this.isPaused = true;
    console.log('[ActionQueue] Queue paused.');
    this.cancelCurrent();
  }

  public resume(): void {
    this.isPaused = false;
    console.log('[ActionQueue] Queue resumed.');
  }

  public cancelCurrent(): void {
    if (this.currentAbortController) {
      console.log('[ActionQueue] Aborting currently running action...');
      this.currentAbortController.abort();
      this.currentAbortController = null;
    }
  }

  public getStatus(): { isPaused: boolean; isRunning: boolean } {
    return {
      isPaused: this.isPaused,
      isRunning: this.currentAbortController !== null
    };
  }
}

export const actionQueue = new ActionQueue();
