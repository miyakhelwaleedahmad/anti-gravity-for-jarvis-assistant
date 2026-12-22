/**
 * system/windowsJob.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * Windows job objects, through koffi (containment design v3, PR 3; the owner
 * approved the package on 2026-12-22). Windows ends every process in a job when
 * the job's last handle closes. JARVIS makes the only handle: unnamed, so no
 * other program can open it, and not inheritable, so no child gets it. When
 * JARVIS ends, in whatever way, Windows closes the handle.
 *
 * This is native code inside JARVIS: a wrong signature or structure size could
 * crash it. So only these calls, for 64-bit Windows only, with the documented
 * layouts, each tried on real Windows by tests/serverContainmentTest.ts.
 * Handles are read as int64; structures are buffers with documented offsets.
 */

/** A process JARVIS holds a handle on: its id cannot be given to another one meanwhile. */
export interface HeldProcess { ended(): boolean; close(): void }

/** One job. Every call throws, naming the Windows call and its error code, when Windows refuses it. */
export interface ProcessJob {
  /** Puts a running process in the job and checks that it is in it. */
  assign(pid: number): void;
  /** The processes in the job now. */
  pids(): number[];
  /** How many processes the job counts as running. 0 can come some ms before they have ended (PR 1). */
  active(): number;
  /** A handle on a process of the job; 'gone' when it has ended or left the list, 'denied' when Windows refuses. */
  hold(pid: number): HeldProcess | 'gone' | 'denied';
  /** Ends every process in the job. */
  terminate(): void;
  /** Closes the handle: Windows ends whatever is still in the job. */
  close(): void;
}
export interface JobDriver { create(): ProcessJob }

const KILL_ON_JOB_CLOSE = 0x2000;
const ACCESS = { terminate: 0x0001, setQuota: 0x0100, queryLimited: 0x1000, synchronize: 0x100000 };
const ERROR_ACCESS_DENIED = 5;
const WAIT_OBJECT_0 = 0;
const WAIT_TIMEOUT = 0x102;

function load(koffi: typeof import('koffi')): JobDriver {
  const k32 = koffi.load('kernel32.dll');
  const fn = (name: string, result: string, args: string[]) => k32.func('__stdcall', name, result, args) as unknown as (...a: unknown[]) => number;
  const CreateJobObjectW = fn('CreateJobObjectW', 'int64_t', ['void *', 'str16']);
  const SetInformationJobObject = fn('SetInformationJobObject', 'int', ['int64_t', 'int', 'void *', 'uint32_t']);
  const QueryInformationJobObject = fn('QueryInformationJobObject', 'int', ['int64_t', 'int', 'void *', 'uint32_t', 'void *']);
  const AssignProcessToJobObject = fn('AssignProcessToJobObject', 'int', ['int64_t', 'int64_t']);
  const IsProcessInJob = fn('IsProcessInJob', 'int', ['int64_t', 'int64_t', 'void *']);
  const TerminateJobObject = fn('TerminateJobObject', 'int', ['int64_t', 'uint32_t']);
  const OpenProcess = fn('OpenProcess', 'int64_t', ['uint32_t', 'int', 'uint32_t']);
  const WaitForSingleObject = fn('WaitForSingleObject', 'uint32_t', ['int64_t', 'uint32_t']);
  const CloseHandle = fn('CloseHandle', 'int', ['int64_t']);
  const GetLastError = fn('GetLastError', 'uint32_t', []);

  const must = (result: number, call: string): number => {
    if (!result) throw new Error(`${call} failed (error ${GetLastError()})`);
    return result;
  };
  const inJob = (process_: number, job: number): boolean => {
    const out = Buffer.alloc(4);
    must(IsProcessInJob(process_, job, out), 'IsProcessInJob');
    return out.readInt32LE(0) !== 0;
  };

  return {
    create() {
      const job = must(CreateJobObjectW(null, null), 'CreateJobObjectW'); // no name; NULL security: not inheritable
      const limits = Buffer.alloc(144); // JOBOBJECT_EXTENDED_LIMIT_INFORMATION (x64)
      limits.writeUInt32LE(KILL_ON_JOB_CLOSE, 16); // BasicLimitInformation.LimitFlags: no breakaway flag, so none can leave
      try {
        must(SetInformationJobObject(job, 9, limits, limits.length), 'SetInformationJobObject');
      } catch (err) {
        CloseHandle(job);
        throw err;
      }
      let open = true;
      // A closed handle's number may be given to another object: never used again.
      const handle = (): number => { if (!open) throw new Error('the job is closed'); return job; };
      return {
        assign(pid) {
          const h = must(OpenProcess(ACCESS.setQuota | ACCESS.terminate | ACCESS.queryLimited, 0, pid), 'OpenProcess');
          try {
            must(AssignProcessToJobObject(handle(), h), 'AssignProcessToJobObject');
            if (!inJob(h, handle())) throw new Error('IsProcessInJob says it is not in the job');
          } finally {
            CloseHandle(h);
          }
        },
        pids() {
          for (let room = 64; ; room *= 4) {
            const list = Buffer.alloc(8 + 8 * room); // JOBOBJECT_BASIC_PROCESS_ID_LIST
            const read = QueryInformationJobObject(handle(), 3, list, list.length, null);
            const code = read ? 0 : GetLastError();
            const listed = list.readUInt32LE(4);
            if (listed < list.readUInt32LE(0) && room < 65_536) continue; // more processes than room
            if (!read) throw new Error(`QueryInformationJobObject (process ids) failed (error ${code})`);
            return Array.from({ length: listed }, (_, i) => Number(list.readBigUInt64LE(8 + 8 * i)));
          }
        },
        active() {
          const counts = Buffer.alloc(48); // JOBOBJECT_BASIC_ACCOUNTING_INFORMATION
          must(QueryInformationJobObject(handle(), 1, counts, counts.length, null), 'QueryInformationJobObject (counts)');
          return counts.readUInt32LE(40);
        },
        hold(pid) {
          const h = OpenProcess(ACCESS.synchronize | ACCESS.queryLimited, 0, pid);
          if (!h) return GetLastError() === ERROR_ACCESS_DENIED ? 'denied' : 'gone';
          let ours = false;
          try { ours = inJob(h, handle()); } finally { if (!ours) CloseHandle(h); }
          if (!ours) return 'gone'; // it ended since the list was read, and its id names another process
          let held = true;
          return {
            ended() {
              const r = WaitForSingleObject(h, 0);
              if (r === WAIT_OBJECT_0) return true;
              if (r === WAIT_TIMEOUT) return false;
              throw new Error(`WaitForSingleObject failed (error ${GetLastError()})`);
            },
            close() { if (held) CloseHandle(h); held = false; },
          };
        },
        terminate() { must(TerminateJobObject(handle(), 1), 'TerminateJobObject'); },
        close() { if (open) CloseHandle(job); open = false; },
      };
    },
  };
}

let loaded: Promise<JobDriver | { unavailable: string }> | undefined;

/** Windows jobs, loaded at the first use; or why they cannot be used here. Never throws. */
export function windowsJobs(): Promise<JobDriver | { unavailable: string }> {
  loaded ??= (async () => {
    if (process.platform !== 'win32') return { unavailable: `JARVIS contains servers only on Windows, not on ${process.platform}` };
    if (process.arch !== 'x64') return { unavailable: `JARVIS contains servers only on 64-bit (x64) Windows, not ${process.arch}` };
    try {
      return load((await import('koffi')).default as unknown as typeof import('koffi'));
    } catch (err) {
      const why = err instanceof Error ? err.message.split('\n')[0]!.slice(0, 160) : String(err);
      return { unavailable: `the koffi package could not be loaded (${why}); "pnpm install" may put it right` };
    }
  })();
  return loaded;
}
