/**
 * The Win32 calls the containment design needs, through koffi (diagnostics only).
 * Handles are read as int64_t (Windows x64), structures as raw buffers with documented offsets.
 */
import koffi from 'koffi';

if (process.platform !== 'win32' || process.arch !== 'x64') throw new Error('win32.mjs is for Windows x64 only');

const k32 = koffi.load('kernel32.dll');
const ntdll = koffi.load('ntdll.dll');
const std = (lib, name, ret, args) => lib.func('__stdcall', name, ret, args);

const CreateJobObjectW = std(k32, 'CreateJobObjectW', 'int64_t', ['void *', 'str16']);
const SetInformationJobObject = std(k32, 'SetInformationJobObject', 'int', ['int64_t', 'int', 'void *', 'uint32_t']);
const QueryInformationJobObject = std(k32, 'QueryInformationJobObject', 'int', ['int64_t', 'int', 'void *', 'uint32_t', 'void *']);
const AssignProcessToJobObject = std(k32, 'AssignProcessToJobObject', 'int', ['int64_t', 'int64_t']);
const IsProcessInJob = std(k32, 'IsProcessInJob', 'int', ['int64_t', 'int64_t', 'void *']);
const TerminateJobObject = std(k32, 'TerminateJobObject', 'int', ['int64_t', 'uint32_t']);
const OpenProcess = std(k32, 'OpenProcess', 'int64_t', ['uint32_t', 'int', 'uint32_t']);
const CloseHandle = std(k32, 'CloseHandle', 'int', ['int64_t']);
const GetHandleInformation = std(k32, 'GetHandleInformation', 'int', ['int64_t', 'void *']);
const SetHandleInformation = std(k32, 'SetHandleInformation', 'int', ['int64_t', 'uint32_t', 'uint32_t']);
const WaitForSingleObject = std(k32, 'WaitForSingleObject', 'uint32_t', ['int64_t', 'uint32_t']);
const QueryFullProcessImageNameW = std(k32, 'QueryFullProcessImageNameW', 'int', ['int64_t', 'uint32_t', 'void *', 'void *']);
const CreateProcessW = std(k32, 'CreateProcessW', 'int', ['str16', 'void *', 'void *', 'void *', 'int', 'uint32_t', 'void *', 'str16', 'void *', 'void *']);
const GetCurrentProcess = std(k32, 'GetCurrentProcess', 'int64_t', []);
const GetCurrentProcessId = std(k32, 'GetCurrentProcessId', 'uint32_t', []);
const GetLastError = std(k32, 'GetLastError', 'uint32_t', []);
const NtQueryObject = std(ntdll, 'NtQueryObject', 'int32_t', ['int64_t', 'int', 'void *', 'uint32_t', 'void *']);

const KILL_ON_JOB_CLOSE = 0x2000;
const LIMIT_FLAGS = { 0x0400: 'DIE_ON_UNHANDLED_EXCEPTION', 0x0800: 'BREAKAWAY_OK', 0x1000: 'SILENT_BREAKAWAY_OK', 0x2000: 'KILL_ON_JOB_CLOSE' };
export const ACCESS = { terminate: 0x0001, setQuota: 0x0100, queryLimited: 0x1000, synchronize: 0x100000 };

export class Win32Error extends Error {
  constructor(call, code) { super(`${call} failed (error ${code})`); this.call = call; this.code = code; }
}
const must = (ok, call) => { if (!ok) throw new Win32Error(call, GetLastError()); return ok; };

/** The design's job: unnamed, default security (not inheritable), kill on close, no breakaway, no UI limits. */
export function createJob() {
  const job = must(CreateJobObjectW(null, null), 'CreateJobObjectW');
  const info = Buffer.alloc(144); // JOBOBJECT_EXTENDED_LIMIT_INFORMATION (x64)
  info.writeUInt32LE(KILL_ON_JOB_CLOSE, 16); // BasicLimitInformation.LimitFlags
  must(SetInformationJobObject(job, 9, info, info.length), 'SetInformationJobObject');
  return job;
}

export const closeHandle = (h) => must(CloseHandle(h), 'CloseHandle');
export const assign = (job, process_) => must(AssignProcessToJobObject(job, process_), 'AssignProcessToJobObject');
export const terminateJob = (job) => must(TerminateJobObject(job, 1), 'TerminateJobObject');
export const makeInheritable = (h) => must(SetHandleInformation(h, 1, 1), 'SetHandleInformation');
export const openProcess = (pid, access) => must(OpenProcess(access, 0, pid), `OpenProcess(${pid})`);
export const currentPid = () => GetCurrentProcessId();

/** True when the process is in `job`; with no job, true when it is in any job. */
export function inJob(process_, job = 0) {
  const out = Buffer.alloc(4);
  must(IsProcessInJob(process_, job, out), 'IsProcessInJob');
  return out.readInt32LE(0) !== 0;
}
export const selfInAnyJob = () => inJob(GetCurrentProcess());

export function pidInJob(pid, job) {
  const h = openProcess(pid, ACCESS.queryLimited);
  try { return inJob(h, job); } finally { closeHandle(h); }
}

/** The job's own counters: { total, active, terminated }. */
export function accounting(job) {
  const b = Buffer.alloc(48); // JOBOBJECT_BASIC_ACCOUNTING_INFORMATION
  must(QueryInformationJobObject(job, 1, b, b.length, null), 'QueryInformationJobObject(accounting)');
  return { total: b.readUInt32LE(36), active: b.readUInt32LE(40), terminated: b.readUInt32LE(44) };
}

/** The ids of the job's processes. */
export function jobPids(job) {
  const b = Buffer.alloc(8 + 8 * 512); // JOBOBJECT_BASIC_PROCESS_ID_LIST
  must(QueryInformationJobObject(job, 3, b, b.length, null), 'QueryInformationJobObject(process ids)');
  return Array.from({ length: b.readUInt32LE(4) }, (_, i) => Number(b.readBigUInt64LE(8 + 8 * i)));
}

/** The immediate job this process runs in: its limit flags and UI restrictions (job handle NULL). */
export function ownJobLimits() {
  const info = Buffer.alloc(144);
  must(QueryInformationJobObject(0, 9, info, info.length, null), 'QueryInformationJobObject(own limits)');
  const flags = info.readUInt32LE(16);
  const ui = Buffer.alloc(4);
  must(QueryInformationJobObject(0, 4, ui, 4, null), 'QueryInformationJobObject(own UI limits)');
  return {
    flags: `0x${flags.toString(16)}`,
    names: Object.entries(LIMIT_FLAGS).filter(([bit]) => flags & Number(bit)).map(([, n]) => n),
    ui: `0x${ui.readUInt32LE(0).toString(16)}`,
  };
}

export function isInheritable(h) {
  const b = Buffer.alloc(4);
  must(GetHandleInformation(h, b), 'GetHandleInformation');
  return (b.readUInt32LE(0) & 1) !== 0;
}

/** The kernel object's name ('' when it has none). */
export function objectName(h) {
  const b = Buffer.alloc(1024);
  const status = NtQueryObject(h, 1, b, b.length, null); // ObjectNameInformation: UNICODE_STRING, then the characters
  if (status !== 0) throw new Win32Error('NtQueryObject', status);
  const bytes = b.readUInt16LE(0);
  return bytes ? b.subarray(16, 16 + bytes).toString('utf16le') : '';
}

/** A named job, only to show objectName() can see a name. */
export const createNamedJob = (name) => must(CreateJobObjectW(null, name), 'CreateJobObjectW(named)');

/** 'running' | 'ended', asked through a held handle, so a reused id can never answer. */
export function handleState(h) {
  const r = WaitForSingleObject(h, 0);
  if (r === 0) return 'ended';
  if (r === 0x102) return 'running';
  throw new Win32Error('WaitForSingleObject', GetLastError());
}

export function imageName(pid) {
  let h;
  try { h = openProcess(pid, ACCESS.queryLimited); } catch { return '(not readable)'; }
  try {
    const b = Buffer.alloc(1024); const n = Buffer.alloc(4); n.writeUInt32LE(512, 0);
    if (!QueryFullProcessImageNameW(h, 0, b, n)) return '(not readable)';
    return b.subarray(0, 2 * n.readUInt32LE(0)).toString('utf16le').split('\\').pop();
  } finally { closeHandle(h); }
}

/** CreateProcessW with CREATE_BREAKAWAY_FROM_JOB: { created, pid } or { created: false, error }. */
export function createWithBreakaway(commandLine) {
  const startup = Buffer.alloc(104); startup.writeUInt32LE(104, 0); // STARTUPINFOW (x64)
  const out = Buffer.alloc(24); // PROCESS_INFORMATION
  const cmd = Buffer.from(`${commandLine}\0`, 'utf16le'); // must be writable
  const CREATE_BREAKAWAY_FROM_JOB = 0x01000000; const CREATE_NO_WINDOW = 0x08000000;
  if (!CreateProcessW(null, cmd, null, null, 0, CREATE_BREAKAWAY_FROM_JOB | CREATE_NO_WINDOW, null, null, startup, out)) {
    return { created: false, error: GetLastError() };
  }
  closeHandle(Number(out.readBigInt64LE(0))); closeHandle(Number(out.readBigInt64LE(8)));
  return { created: true, pid: out.readUInt32LE(16) };
}
