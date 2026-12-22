/** Windows calls only tests/serverContainmentTest.ts needs (x64). JARVIS's own are in system/windowsJob.ts. */
import koffi from 'koffi';

const k32 = koffi.load('kernel32.dll');
const fn = (name: string, result: string, args: string[]) => k32.func('__stdcall', name, result, args) as unknown as (...a: unknown[]) => number;
const GetCurrentProcess = fn('GetCurrentProcess', 'int64_t', []);
const GetLastError = fn('GetLastError', 'uint32_t', []);

/** How many handles this process has open. */
export function handleCount(): number {
  const out = Buffer.alloc(4);
  if (!fn('GetProcessHandleCount', 'int', ['int64_t', 'void *'])(GetCurrentProcess(), out)) throw new Error(`GetProcessHandleCount: ${GetLastError()}`);
  return out.readUInt32LE(0);
}

/** Puts this process in a job with a UI limit. */
export function limitOwnUi(): { ok: boolean; error?: string } {
  const job = fn('CreateJobObjectW', 'int64_t', ['void *', 'str16'])(null, null);
  const ui = Buffer.alloc(4); ui.writeUInt32LE(0x1, 0); // JOB_OBJECT_UILIMIT_HANDLES
  if (!fn('SetInformationJobObject', 'int', ['int64_t', 'int', 'void *', 'uint32_t'])(job, 4, ui, 4)) return { ok: false, error: `SetInformationJobObject: ${GetLastError()}` };
  if (!fn('AssignProcessToJobObject', 'int', ['int64_t', 'int64_t'])(job, GetCurrentProcess())) return { ok: false, error: `AssignProcessToJobObject: ${GetLastError()}` };
  return { ok: true };
}
