/**
 * tests/issueRelationsTest.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * Phase 4 step 3 (owner-approved 2026-12-08): related errors and their
 * possible common causes, with evidence and confidence instead of guesses.
 *
 * Issues matched only when they were identical, and the diagnosis fields of an
 * issue (core/issueStore.ts) were never filled. On 7 Dec the edge-tts
 * time-outs, a failed web search and a failed model call had one cause, an
 * internet drop, and JARVIS could not see it.
 *
 * core/issueRelations.ts (fixed rules, no model call):
 *   1. related: the same request, the same source file, failures within a few
 *      minutes of each other, the same component or pipeline; an earlier
 *      resolved issue of the same component is related, with how it was fixed
 *   2. possible common causes, each with its evidence and a confidence:
 *      a network or outside-service outage, one defect in a file, restarts
 *      that do not hold (earlier repair runs), a missing program; refusals
 *      are never a fault; a single unrelated issue has none
 *   3. secrets in messages stay out of the evidence
 *   (fix D, 2026-12-09) a deliberate refusal raised by a check is blamed on
 *   the code that asked for it (the next frame), not on the check: one caller
 *   gives "a faulty call in <caller>", several give "either those calls or
 *   the check's rules are wrong" (medium, never high); a programming error
 *   (TypeError …) is still blamed on the file where it happened
 *
 * core/issueStore.ts setAnalysis():
 *   4. saves related issues, causes, helpful notes and earlier attempts into
 *      the existing diagnosis fields: replaced, not duplicated, on a repeat;
 *      still schema version 1; causes stay possible causes, not facts
 *
 * core/obsidianMirror.ts:
 *   5. the issue's note links related errors ([[iss-…]]), lists the possible
 *      causes with confidence and evidence, links the owner's notes that may
 *      help, and lists earlier repair attempts; still one note per issue,
 *      redacted, and a note JARVIS did not write is left alone
 *
 * Stand-in store directory and vault; no process, model or network.
 */

import * as fs from 'fs';
import * as os from 'os';
import * as path from 'path';

const root = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'jarvis-issue-relations-')));
for (const dir of ['memory', 'data']) fs.mkdirSync(path.join(root, dir), { recursive: true });
process.env['JARVIS_WORKSPACE_ROOT'] = root;
process.env['JARVIS_DATA_ROOT'] = root;
delete process.env['JARVIS_OBSIDIAN_VAULT'];
delete process.env['JARVIS_REPAIR_RECURRENCE_LIMIT'];

const { IssueStore, ISSUE_SCHEMA_VERSION } = await import('../core/issueStore.js');
const { REPO_ROOT } = await import('../core/sourceLocation.js');
const { renderNote, mirrorIssue } = await import('../core/obsidianMirror.js');

let passed = 0;
let failed = 0;
function ok(label: string, condition: boolean, detail = ''): void {
  if (condition) { console.log(`  PASS: ${label}${detail ? ` (${detail})` : ''}`); passed++; }
  else { console.error(`  FAIL: ${label}${detail ? ` (${detail})` : ''}`); failed++; }
}

let rel: typeof import('../core/issueRelations.js') | undefined;
try { rel = await import('../core/issueRelations.js'); }
catch (err) { ok('(setup) core/issueRelations.ts exists', false, (err as Error).message.slice(0, 100)); }

const MIN = 60_000;
const T0 = Date.parse('2026-12-07T10:00:00Z');
let caseN = 0;
const freshStore = () => new IssueStore(path.join(root, `case-${++caseN}`));
/** A stack in this repository's file, as a thrown error has it. */
function thrown(name: string, message: string, file: string, line: number): Error {
  const e = new Error(message);
  e.name = name;
  e.stack = `${name}: ${message}\n    at work (${path.join(REPO_ROOT, file)}:${line}:7)`;
  return e;
}

/** A deliberate refusal: thrown by a check in `raiser`, called from `caller`. */
function refused(message: string, raiser: string, caller: string): Error {
  const e = new Error(message);
  e.stack = `Error: ${message}\n    at AgentStateMachine.transition (${path.join(REPO_ROOT, raiser)}:120:13)\n    at handle (${path.join(REPO_ROOT, caller)}:300:9)`;
  return e;
}

if (rel) {
  const { relatedIssues, commonCauses } = rel;

  console.log('\n=== 1. Related errors ===\n');

  // The owner's 7 Dec case: one internet drop, three failures within two minutes.
  const net = freshStore();
  const llm = net.recordOccurrence({ component: 'brain_to_llm', pipeline: 'brain_to_llm', message: 'Groq request failed: getaddrinfo ENOTFOUND api.groq.com', at: T0 }).issue;
  const web = net.recordOccurrence({ component: 'tool:web_search', tool: 'web_search', pipeline: 'tool_execution', message: 'fetch failed: ECONNRESET', at: T0 + 1 * MIN }).issue;
  const tts = net.recordOccurrence({ component: 'brain_to_tts', pipeline: 'brain_to_tts', message: 'synthesis_failed: edge-tts timed out', at: T0 + 2 * MIN }).issue;
  const later = net.recordOccurrence({ component: 'tool:files', tool: 'files', message: 'file not found: notes.txt', at: T0 + 180 * MIN }).issue;
  const r1 = relatedIssues(llm, net.all());
  ok('1. failures within two minutes are related, with the time as the reason',
    r1.some((r) => r.issueId === web.issueId && r.reasons.some((x) => /within \d+ minutes?/.test(x)))
      && r1.some((r) => r.issueId === tts.issueId), JSON.stringify(r1));
  ok('1. a failure three hours later is not', !r1.some((r) => r.issueId === later.issueId), JSON.stringify(r1));

  // The same request, days apart.
  const req = freshStore();
  const a = req.recordOccurrence({ component: 'tool:open_app', tool: 'open_app', message: 'app did not open', correlationId: 'req-777', at: T0 }).issue;
  const b = req.recordOccurrence({ component: 'orchestrator', message: 'plan step failed', correlationId: 'req-777', at: T0 + 2 * 86_400_000 }).issue;
  const r2 = relatedIssues(a, req.all());
  ok('1. failures in the same request are related, with the request as the reason', r2.some((r) => r.issueId === b.issueId && r.reasons.some((x) => /same request/.test(x) && /req-777/.test(x))), JSON.stringify(r2));

  // The same source file, a day apart, different messages.
  const file = freshStore();
  const d1 = file.recordOccurrence({ component: 'tool:goal', message: "Cannot read properties of undefined (reading 'steps')", error: thrown('TypeError', "Cannot read properties of undefined (reading 'steps')", 'core/goalPlanner.ts', 40), at: T0 }).issue;
  const d2 = file.recordOccurrence({ component: 'orchestrator', message: 'plan.map is not a function', error: thrown('TypeError', 'plan.map is not a function', 'core/goalPlanner.ts', 90), at: T0 + 86_400_000 }).issue;
  ok('(setup) both stacks point at core/goalPlanner.ts', d1.sourceLocation.file === 'core/goalPlanner.ts' && d2.sourceLocation.file === 'core/goalPlanner.ts', `${d1.sourceLocation.file} ${d2.sourceLocation.file}`);
  const r3 = relatedIssues(d1, file.all());
  ok('1. failures in the same source file are related, with the file as the reason', r3.some((r) => r.issueId === d2.issueId && r.reasons.some((x) => /same source file/.test(x) && /core\/goalPlanner\.ts/.test(x))), JSON.stringify(r3));

  // An earlier resolved issue of the same component: related, with how it was fixed.
  const old = freshStore();
  const was = old.recordOccurrence({ component: 'service:stt', pipeline: 'stt_to_brain', message: 'speech recognition stream stalled', at: T0 - 5 * 86_400_000 }).issue;
  old.resolve(was.issueId, { passed: true, evidence: 'stt_to_brain worked again: a transcript was produced' }, T0 - 5 * 86_400_000 + MIN);
  const now = old.recordOccurrence({ component: 'service:stt', pipeline: 'stt_to_brain', message: 'Process exited with code 1 (stt.py)', at: T0 }).issue;
  const r4 = relatedIssues(now, old.all());
  const prior = r4.find((r) => r.issueId === was.issueId);
  ok('1. an earlier resolved issue of the same component is related, marked resolved, with how it was fixed',
    !!prior && prior.resolved === true && prior.reasons.some((x) => /resolved/.test(x) && /a transcript was produced/.test(x)), JSON.stringify(r4));

  console.log('\n=== 2. Possible common causes, with evidence and confidence ===\n');

  const c1 = commonCauses(net.active());
  const outage = c1.find((c) => /network|internet|outside service/i.test(c.cause));
  ok('2. the 7 Dec case: a network or outside-service outage, covering all three failures',
    !!outage && [llm, web, tts].every((i) => outage.issueIds.includes(i.issueId)) && !outage.issueIds.includes(later.issueId), JSON.stringify(c1));
  ok('2. …confidence high (three parts, a connection error among them), with evidence naming each part',
    outage?.confidence === 'high' && ['brain_to_llm', 'tool:web_search', 'brain_to_tts'].every((p) => outage.evidence.some((e) => e.includes(p))), JSON.stringify(outage));

  const two = freshStore();
  two.recordOccurrence({ component: 'brain_to_llm', pipeline: 'brain_to_llm', message: 'getaddrinfo ENOTFOUND api.groq.com', at: T0 });
  two.recordOccurrence({ component: 'tool:web_search', tool: 'web_search', message: 'fetch failed: ECONNRESET', at: T0 + MIN });
  const c2 = commonCauses(two.active());
  ok('2. two parts failing together: the outage is only medium', c2.some((c) => /network|internet|outside service/i.test(c.cause) && c.confidence === 'medium'), JSON.stringify(c2));

  const apart = freshStore();
  apart.recordOccurrence({ component: 'brain_to_llm', pipeline: 'brain_to_llm', message: 'getaddrinfo ENOTFOUND api.groq.com', at: T0 });
  apart.recordOccurrence({ component: 'tool:web_search', tool: 'web_search', message: 'fetch failed: ECONNRESET', at: T0 + 300 * MIN });
  ok('2. the same two failures five hours apart: no common outage', !commonCauses(apart.active()).some((c) => /network|internet|outside service/i.test(c.cause)), JSON.stringify(commonCauses(apart.active())));

  const together = freshStore();
  together.recordOccurrence({ component: 'service:stt', pipeline: 'stt_to_brain', message: 'speech recognition stream stalled', at: T0 });
  together.recordOccurrence({ component: 'tool:files', tool: 'files', message: 'file not found: notes.txt', at: T0 + MIN });
  ok('2. two failures at the same time with nothing else in common: no cause claimed', commonCauses(together.active()).length === 0, JSON.stringify(commonCauses(together.active())));

  const c3 = commonCauses(file.active());
  const defect = c3.find((c) => /core\/goalPlanner\.ts/.test(c.cause));
  ok('2. two errors in the same file: one defect there is possible (medium), with both as evidence',
    !!defect && defect.confidence === 'medium' && defect.issueIds.includes(d1.issueId) && defect.issueIds.includes(d2.issueId) && defect.evidence.length >= 2, JSON.stringify(c3));
  file.recordOccurrence({ component: 'tool:goal_status', message: 'steps is not iterable', error: thrown('TypeError', 'steps is not iterable', 'core/goalPlanner.ts', 120), at: T0 + 2 * 86_400_000 });
  ok('2. three errors in the same file: high', commonCauses(file.active()).some((c) => /core\/goalPlanner\.ts/.test(c.cause) && c.confidence === 'high'));

  // Fix D (owner-approved 2026-12-09): a deliberate refusal points at the code that asked, not at the check that refused.
  // On the owner's PC three "ILLEGAL TRANSITION REJECTED" errors were blamed on core/agentStateMachine.ts (high), where
  // the refusal is raised.
  const ref = freshStore();
  const msg = (from: string, to: string) => `Error: [AgentStateMachine] ILLEGAL TRANSITION REJECTED: ${from} -> ${to}. Allowed: [IDLE]`;
  ref.recordOccurrence({ component: 'orchestrator', message: msg('LISTENING', 'PLANNING'), error: refused(msg('LISTENING', 'PLANNING'), 'core/agentStateMachine.ts', 'core/orchestrator.ts'), at: T0 });
  ref.recordOccurrence({ component: 'orchestrator', message: msg('REFLECTING', 'PLANNING'), error: refused(msg('REFLECTING', 'PLANNING'), 'core/agentStateMachine.ts', 'core/orchestrator.ts'), at: T0 + 86_400_000 });
  const cr = commonCauses(ref.active());
  const call = cr.find((c) => /core\/orchestrator\.ts/.test(c.cause));
  ok('2. refusals raised by a check, all asked for by one file: a faulty call there (medium), not a defect in the check',
    !!call && call.confidence === 'medium' && /core\/agentStateMachine\.ts/.test(call.cause) && !cr.some((c) => /^a defect in core\/agentStateMachine\.ts/.test(c.cause)), JSON.stringify(cr));
  ref.recordOccurrence({ component: 'service:websocket:message-handler', message: msg('REFLECTING', 'INTERRUPTED'), error: refused(msg('REFLECTING', 'INTERRUPTED'), 'core/agentStateMachine.ts', 'jarvis.ts'), at: T0 + 2 * 86_400_000 });
  const cr3 = commonCauses(ref.active());
  const either = cr3.find((c) => /core\/agentStateMachine\.ts/.test(c.cause));
  ok('2. the same refusals asked for by two files: either those calls or the check\'s rules are wrong, medium (two explanations, never high)',
    !!either && either.confidence === 'medium' && /core\/orchestrator\.ts/.test(either.cause) && /jarvis\.ts/.test(either.cause) && /either/.test(either.cause) && either.issueIds.length === 3, JSON.stringify(cr3));

  // A programming error with a caller is still blamed on the file where it happened.
  const prog = freshStore();
  const typeErr = (m: string, line: number) => { const e = new TypeError(m); e.stack = `TypeError: ${m}\n    at plan (${path.join(REPO_ROOT, 'core/goalPlanner.ts')}:${line}:7)\n    at run (${path.join(REPO_ROOT, 'core/orchestrator.ts')}:50:3)`; return e; };
  prog.recordOccurrence({ component: 'tool:goal', message: 'steps is not iterable', error: typeErr('steps is not iterable', 40), at: T0 });
  prog.recordOccurrence({ component: 'orchestrator', message: 'plan.map is not a function', error: typeErr('plan.map is not a function', 90), at: T0 + 86_400_000 });
  const cp = commonCauses(prog.active());
  ok('2. programming errors (TypeError) called from elsewhere: still a defect where they happened, not a faulty call',
    cp.some((c) => /^a defect in core\/goalPlanner\.ts/.test(c.cause)) && !cp.some((c) => /faulty call|refuses/.test(c.cause)), JSON.stringify(cp.map((c) => c.cause)));

  // Restarts that do not hold: earlier repair runs restarted it and it came back.
  const back = freshStore();
  let rec = back.recordOccurrence({ component: 'service:stt', pipeline: 'stt_to_brain', message: 'Process exited with code 1 (stt.py)', at: T0 }).issue;
  const runs = new Map<string, any>();
  for (let n = 0; n < 3; n++) {
    const runId = `run-2026120710000${n}-${n}`;
    back.transition(rec.issueId, 'REPAIR_PLANNED', 'restart planned', { runId });
    back.transition(rec.issueId, 'REPAIRING', 'restarting the service', { runId });
    back.resolve(rec.issueId, { passed: true, evidence: 'STT reconnected and a transcript was produced' }, T0 + (n * 2 + 1) * MIN);
    runs.set(runId, { runId, status: 'SUCCEEDED', startedAt: new Date(T0 + (n * 2 + 1) * MIN).toISOString(), summary: '1 of 1 verified working after the repair.', attempts: [{ n: 1, label: 'STT', action: 'restart STT', result: 'passed', evidence: 'reconnected', startedAt: '' }], items: [] });
    rec = back.recordOccurrence({ component: 'service:stt', pipeline: 'stt_to_brain', message: 'Process exited with code 2 (stt.py)', at: T0 + (n * 2 + 2) * MIN }).issue;
  }
  const c4 = commonCauses(back.active(), { runs: (id) => runs.get(id) });
  const notHolding = c4.find((c) => /restart/i.test(c.cause));
  ok('2. a failure that came back 3 times after restarts: restarts are not holding (medium), the runs as evidence',
    !!notHolding && notHolding.confidence === 'medium' && notHolding.evidence.some((e) => /came back 3 times/.test(e)) && notHolding.evidence.some((e) => /run-20261207100000-0/.test(e)), JSON.stringify(c4));
  ok('2. …without a run that restarted it, only low', commonCauses(back.active()).find((c) => /restart/i.test(c.cause))?.confidence === 'low', JSON.stringify(commonCauses(back.active())));

  const env = freshStore();
  env.recordOccurrence({ component: 'service:tts', pipeline: 'brain_to_tts', message: "ModuleNotFoundError: No module named 'edge_tts'", at: T0 });
  env.recordOccurrence({ component: 'service:wakeword', pipeline: 'wake_to_stt', message: "ModuleNotFoundError: No module named 'openwakeword'", at: T0 + 86_400_000 });
  ok('2. two missing modules: something is missing on this PC (medium)', commonCauses(env.active()).some((c) => /missing/i.test(c.cause) && c.confidence === 'medium'), JSON.stringify(commonCauses(env.active())));

  const no = freshStore();
  // Two refusals from the same file at the same time: they would look like "one defect in a file".
  no.recordOccurrence({ component: 'tool:control_app', message: 'Permission denied by the owner', error: thrown('Error', 'Permission denied by the owner', 'core/tools/controlApp.ts', 10), at: T0 });
  no.recordOccurrence({ component: 'tool:run_command', message: 'not approved: the owner did not approve', error: thrown('Error', 'not approved: the owner did not approve', 'core/tools/controlApp.ts', 30), at: T0 + MIN });
  ok('2. refusals together are the safety system working: no fault claimed', commonCauses(no.active()).length === 0, JSON.stringify(commonCauses(no.active())));

  const single = freshStore();
  single.recordOccurrence({ component: 'tool:files', tool: 'files', message: 'file not found: notes.txt', at: T0 });
  ok('2. a single issue: no common cause, no related issue', commonCauses(single.active()).length === 0 && relatedIssues(single.active()[0]!, single.all()).length === 0);

  const every = [...c1, ...c2, ...c3, ...c4, ...commonCauses(env.active())];
  ok('2. every cause has evidence and a confidence of low, medium or high', every.length > 0 && every.every((c) => c.evidence.length > 0 && ['low', 'medium', 'high'].includes(c.confidence)));

  console.log('\n=== 3. Secrets stay out ===\n');
  const sec = freshStore();
  sec.recordOccurrence({ component: 'brain_to_llm', pipeline: 'brain_to_llm', message: 'Groq 401 for key sk-or-v1-0123456789abcdef0123456789abcdef: getaddrinfo ENOTFOUND', at: T0 });
  sec.recordOccurrence({ component: 'tool:web_search', tool: 'web_search', message: 'fetch failed: ECONNRESET (Bearer abcdefghijklmnopqrstuvwxyz012345)', at: T0 + MIN });
  const secret = JSON.stringify([commonCauses(sec.active()), relatedIssues(sec.active()[0]!, sec.all())]);
  ok('3. no key or token in the causes or reasons', !/sk-or-v1-0123|abcdefghijklmnopqrstuvwxyz012345/.test(secret), secret.slice(0, 200));

  console.log('\n=== 4. Saved into the existing diagnosis fields ===\n');
  const store = freshStore();
  const i1 = store.recordOccurrence({ component: 'brain_to_llm', pipeline: 'brain_to_llm', message: 'getaddrinfo ENOTFOUND api.groq.com', at: T0 }).issue;
  const i2 = store.recordOccurrence({ component: 'tool:web_search', tool: 'web_search', message: 'fetch failed: ECONNRESET', at: T0 + MIN }).issue;
  const causes = commonCauses(store.active());
  const analysis = {
    related: relatedIssues(i1, store.all()),
    causes,
    notes: [{ path: 'Troubleshooting/Internet drops.md', title: 'Internet drops' }],
    attempts: [{ runId: 'run-20261207100500-0', at: new Date(T0 + 5 * MIN).toISOString(), result: 'BLOCKED', detail: '0 of 1 verified working after the repair, 1 blocked.' }],
  };
  const setAnalysis = (store as any).setAnalysis as undefined | ((id: string, a: unknown) => any);
  ok('(setup) IssueStore.setAnalysis exists', typeof setAnalysis === 'function');
  if (typeof setAnalysis === 'function') {
    store.setAnalysis(i1.issueId, analysis);
    store.setAnalysis(i1.issueId, analysis);
    const got = store.get(i1.issueId)!;
    const dx = got.diagnosis as any;
    ok('4. related issues, causes, notes and attempts are saved in the diagnosis', dx.related?.some((r: any) => r.issueId === i2.issueId) && dx.causes?.length === causes.length && dx.notes?.[0]?.title === 'Internet drops' && dx.attempts?.[0]?.runId === 'run-20261207100500-0' && typeof dx.analyzedAt === 'string', JSON.stringify(dx).slice(0, 300));
    ok('4. a repeat replaces them: nothing duplicated', dx.related.length === analysis.related.length && dx.notes.length === 1 && dx.attempts.length === 1);
    ok('4. the diagnosis confidence is the strongest cause\'s, and causes are not facts', got.diagnosis.confidence === 'medium' && got.diagnosis.facts.length === 0, `${got.diagnosis.confidence} facts=${got.diagnosis.facts.length}`);
    // Graphify review of PR #55, P2: a later investigation that finds no cause must not keep the old confidence.
    store.setAnalysis(i1.issueId, { ...analysis, causes: [] });
    ok('4. a later investigation with no cause: confidence back to none, no old cause kept', store.get(i1.issueId)!.diagnosis.confidence === 'none' && (store.get(i1.issueId)!.diagnosis as any).causes.length === 0, store.get(i1.issueId)!.diagnosis.confidence);
    store.setAnalysis(i1.issueId, analysis);
    store.flush();
    const file2 = JSON.parse(fs.readFileSync(path.join(store.dir(), 'issues.json'), 'utf8'));
    const again = new IssueStore(store.dir()).get(i1.issueId)!;
    ok('4. kept in issues.json (still schema version 1) and read back', file2.schemaVersion === ISSUE_SCHEMA_VERSION && ISSUE_SCHEMA_VERSION === 1 && (again.diagnosis as any).causes?.length === causes.length);
    let threw = '';
    try { store.setAnalysis('iss-000000000000', analysis); } catch (err) { threw = (err as Error).message; }
    ok('4. an unknown issue is refused', /no issue/.test(threw), threw);

    console.log('\n=== 5. The Obsidian note ===\n');
    const note = renderNote(store.get(i1.issueId)!);
    ok('5. related errors are linked', /## Related errors/.test(note) && note.includes(`[[${i2.issueId}]]`), note.slice(note.indexOf('## Related'), note.indexOf('## Related') + 200));
    ok('5. possible causes, with confidence and evidence', /## Possible common causes/.test(note) && /medium/.test(note) && /Evidence:/.test(note));
    ok('5. the owner\'s notes that may help are linked', /## Notes that may help/.test(note) && note.includes('[[Troubleshooting/Internet drops|Internet drops]]'));
    ok('5. earlier repair attempts are listed', /## Previous repair attempts/.test(note) && note.includes('run-20261207100500-0') && /BLOCKED/.test(note));

    // A stand-in vault: one note per issue, redacted, an owner's note at the path left alone.
    const vault = path.join(root, 'vault');
    fs.mkdirSync(path.join(vault, '.obsidian'), { recursive: true });
    const sk = store.recordOccurrence({ component: 'brain_to_llm', pipeline: 'brain_to_llm', message: 'getaddrinfo ENOTFOUND api.groq.com', at: T0 + 2 * MIN }).issue;
    store.setAnalysis(sk.issueId, { ...analysis, causes: [{ ...causes[0]!, evidence: ['token sk-or-v1-0123456789abcdef0123456789abcdef seen'] }] });
    mirrorIssue(store.get(sk.issueId)!, vault);
    const m = mirrorIssue(store.get(sk.issueId)!, vault);
    const notes = fs.readdirSync(path.join(vault, 'JARVIS', '01 Active Errors'));
    const text = fs.readFileSync(path.join(vault, 'JARVIS', '01 Active Errors', `${sk.issueId}.md`), 'utf8');
    ok('5. one note per issue after repeated syncs', m.syncStatus === 'synced' && notes.filter((n) => n.startsWith(sk.issueId)).length === 1, notes.join(','));
    ok('5. a secret in the evidence is redacted in the note', !text.includes('sk-or-v1-0123456789abcdef'));
    const ownerPath = path.join(vault, 'JARVIS', '01 Active Errors', `${i2.issueId}.md`);
    fs.writeFileSync(ownerPath, '# My own note\nhands off\n');
    const before = fs.readFileSync(ownerPath, 'utf8');
    const conflict = mirrorIssue(store.get(i2.issueId)!, vault);
    ok('5. a note JARVIS did not write is left unchanged', conflict.syncStatus === 'conflict' && fs.readFileSync(ownerPath, 'utf8') === before);
  }
}

try { fs.rmSync(root, { recursive: true, force: true }); } catch { /* Windows: still in use */ }
console.log(`\n=== Results: ${passed} passed, ${failed} failed ===`);
process.exit(failed > 0 ? 1 : 0);
