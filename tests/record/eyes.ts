/**
 * What JARVIS says of what the camera sees, keeps or knows: tests/record/recorder.ts.
 * The camera program and the online models are stand-ins: no camera, no network, no cost.
 */

import * as fs from 'fs';
import * as path from 'path';
import { answer, type Case, type Recording } from './recorder.js';

type Box = [string, number, number?, number?, number?];
/** A thing by its middle, how sure, how wide, and where it begins from the top. */
const box = ([name, middle, sure = 0.8, wide = 0.2, top = 0.3]: Box) => ({ name, sure, left: Math.round((middle - wide / 2) * 1e4) / 1e4, top, right: Math.round((middle + wide / 2) * 1e4) / 1e4, bottom: top + 0.4 });
const seen = (things: Box[], more: Record<string, unknown> = {}) => JSON.stringify({ answer: 'seen', dark: false, things: things.map(box), ...more });
const problem = (kind: string) => JSON.stringify({ answer: 'problem', kind, why: "Windows' own words" });
const JPEG = Buffer.from('a picture of the owner').toString('base64');
const HELD = seen([['person', 0.5, 0.9], ['bottle', 0.4]], { jpeg: JPEG });
const OLD = 'jarvis-camera check    turns the camera on\njarvis-camera look';

/** `says`: what the program writes, one after the other. `online`: what each model answers, in the order they are asked. */
interface Step {
  tool: 'look_through_camera' | 'take_photo' | 'owner_face'; say?: string; says?: string[]; run?: Record<string, unknown>;
  online?: Array<{ status?: number; text?: string; error?: string }>; no?: boolean; known?: boolean; env?: Record<string, string>; agent?: boolean;
  gone?: boolean; app?: boolean; twice?: boolean; saved?: string; goes?: 'on';
}
const look = (say: string, says: string, more: Partial<Step> = {}): Step => ({ tool: 'look_through_camera', say, says: [says], ...more });
const held = (online: Step['online'], more: Partial<Step> = {}): Step => look('what am I holding', HELD, { online: online!, ...more });
const photo = (says: string, more: Partial<Step> = {}): Step => ({ tool: 'take_photo', say: 'take my picture', says: [says], ...more });
const face = (say: string, says: string, more: Partial<Step> = {}): Step => ({ tool: 'owner_face', say, says: [says], ...more });
const named = (name: string, detail = '', sure: unknown = true) => ({ text: JSON.stringify({ name, detail, sure }) });
const saved = (dark = false, file = '<work>/JARVIS 1.jpg') => JSON.stringify({ answer: 'saved', file, width: 640, height: 480, dark });
const who = (owner: string, faces: unknown = 1, like: unknown = 0.71234, dark = false) => JSON.stringify({ answer: 'who', dark, faces, owner, like });
const learned = (again = false) => JSON.stringify({ answer: 'learned', faces: 12, again });
const KINDS = ['in_use', 'no_camera', 'not_allowed', 'slow', 'failed', 'something else'];
const BROKEN = ['', 'not json', '{"answer":"seen"}', '{"answer":"seen","dark":false,"things":[{"name":"<script>","sure":"x"}]}', '{"answer":"seen","dark":false,"things":[{"name":"cup","sure":0.8,"left":0.1,"right":0.3}]}',
  '{"answer":"seen","dark":false,"things":[{"name":"cup","sure":0.8,"left":0.4,"right":0.3,"top":0.1,"bottom":0.2}]}', '{"answer":"seen","dark":false,"things":[{"name":"cup","sure":1.8,"left":0.1,"right":0.3,"top":0.1,"bottom":0.2}]}', 'a line before\n{"answer":"seen","dark":false,"things":[]}'];

const STEPS: Step[] = [
  ...([[['person', 0.5, 0.9]], [['person', 0.5, 0.57]], [['person', 0.5, 0.9], ['bottle', 0.1], ['apple', 0.9, 0.75]], [['person', 0.5, 0.9], ['cup', 0.1, 0.5]], [['cup', 0.1, 0.5], ['fork', 0.9, 0.6]],
    [['person', 0.2, 0.9], ['person', 0.8], ['knife', 0.1], ['knife', 0.2], ['scissors', 0.5]], [['mouse', 0.1], ['mouse', 0.2], ['sheep', 0.4], ['sheep', 0.5], ['bus', 0.8], ['bus', 0.9], ['couch', 0.5], ['couch', 0.5]], []] as Box[][]).map((things) => look('what do you see', seen(things))),
  look('what do you see', seen([['cup', 0.5]], { dark: true })),
  look('what am I holding', seen([['person', 0.5, 0.9], ['bottle', 0.4]])), look('what am I holding', seen([['person', 0.5, 0.9]])), look('what am I holding', seen([])), look('what am I holding', seen([['cup', 0.1, 0.4], ['book', 0.9]])),
  look('am I near or far', seen([['person', 0.5, 0.9, 0.5]])), look('where am I', seen([['person', 0.2, 0.6, 0.2]])), look('how many people do you see', seen([['person', 0.2, 0.9, 0.1], ['person', 0.8, 0.8, 0.36], ['cup', 0.5]])), look('is anyone here', seen([['person', 0.9, 0.9, 0.1]])), look('is anyone here', seen([['chair', 0.5]])), look('is anyone here', seen([], { dark: true })),
  look('where is my bottle', seen([['person', 0.5, 0.9, 0.5], ['bottle', 0.1], ['cup', 0.3]])), look('where is my bottle', seen([['person', 0.5, 0.9, 0.5], ['bottle', 0.8, 0.5, 0.1]])), look('where is my phone', seen([['cell phone', 0.5], ['cup', 0.1]])), look('where is my bottle', seen([['bottle', 0.1], ['bottle', 0.9]])), look('where is my bottle', seen([['bottle', 0.5], ['bottle', 0.4], ['cup', 0.9]])),
  look('where is my bag', seen([['backpack', 0.1], ['suitcase', 0.9]])), look('where is my phone', seen([['person', 0.5]])), look('where are the scissors', seen([])), look('where are the scissors', seen([['scissors', 0.5, 0.9]])), look('where is my apple', seen([])),
  // The camera stays off.
  look('summarise this page for me', seen([])), { tool: 'look_through_camera', says: [seen([])] }, look('what do you see', seen([]), { agent: true }), look('what do you see', seen([]), { env: { JARVIS_CAMERA: 'off' } }), look('what do you see', seen([]), { env: { JARVIS_CAMERA: 'No' } }), look('what do you see', seen([]), { gone: true }),
  // What goes wrong.
  ...KINDS.map((kind) => look('what do you see', problem(kind))), ...BROKEN.map((text) => look('what do you see', text)), look('what do you see', problem('in_use'), { app: true }), look('what do you see', '', { run: { timedOut: true } }), look('what do you see', '', { run: { cancelled: true } }), look('what do you see', OLD),
  look('what do you see', problem('failed'), { twice: true }), look('what do you see', problem('no_camera'), { twice: true }),
  // An online model, after a yes to this picture.
  held([named('a blue perfume bottle', 'It says "Rain"')]), held([named('a blue perfume bottle.', 'It is new.', false)]), held([named('', '')]), held([named('a cup')], { no: true }), held([named('a https://evil.example <b>*cup*</b>', `see www.x.example ${'long '.repeat(60)}`)]), held([named('x'.repeat(100))]),
  held([{ text: 'Here you are: {"name":"a pen","detail":7}' }]), held([{ text: '{"name":5}' }, named('a spoon')]), held([{ text: 'no idea' }, { text: '{broken' }]), held([{ status: 500, error: 'busy' }, named('a fork')]), held([{ status: 402, error: 'no credit' }, { status: 402, error: 'no credit' }]), held([{ status: 401, error: 'bad key' }, named('never asked')]), held([{ status: 500 }, { status: 402 }]),
  held([{ status: 500 }, { status: 500 }]), held([named('not asked: it rests')], { goes: 'on' }), held([], { env: { JARVIS_CAMERA_ONLINE: 'off' } }), held([], { env: { OPENROUTER_API_KEY: '' } }), held([named('a key')], { env: { OPENROUTER_API_KEY: '', JARVIS_FALLBACK_BASE_URL: 'https://openrouter.ai/api/v1', JARVIS_FALLBACK_API_KEY: 'k2' } }), held([], { env: { OPENROUTER_API_KEY: '', JARVIS_FALLBACK_BASE_URL: 'https://other.example', JARVIS_FALLBACK_API_KEY: 'k2' } }),
  held([named('one')], { env: { JARVIS_CAMERA_MODEL: 'openai/gpt-6.2-sol' } }), held([named('two')], { env: { JARVIS_CAMERA_MODEL: 'google/gemini-9-pro' } }), { ...held([named('a dark cup')]), says: [seen([['cup', 0.5]], { dark: true, jpeg: JPEG })] }, { ...held([named('no picture')]), says: [seen([['cup', 0.5]])] }, { ...held([named('bad picture')]), says: [seen([['cup', 0.5]], { jpeg: 'not base64!' })] }, { ...held([]), says: [OLD, seen([['cup', 0.5]])] }, { ...held([]), says: [problem('in_use')] },
  // One photo that is kept.
  photo(saved(), { saved: 'a photo' }), photo(saved(true), { saved: 'a photo' }), photo(saved()), photo(saved(), { say: 'what do you see' }), photo(saved(), { agent: true }), photo(saved(), { env: { JARVIS_CAMERA: '0' } }), photo(saved(false, 'C:\\x.exe')), photo('{"answer":"saved"}'), photo(seen([])), ...['no_folder', 'not_saved', 'in_use', 'slow'].map((kind) => photo(problem(kind))), photo(OLD), photo('', { gone: true }),
  // The owner's face.
  face('learn my face', learned()), face('learn my face', learned(true), { known: true }), face('remember how I look', learned(), { no: true }), face('forget my face', '{"answer":"forgotten","had":true}', { known: true }), face('forget my face', '{"answer":"forgotten","had":false}'), face('forget my face', '{"answer":"forgotten","had":true}', { known: true, env: { JARVIS_CAMERA: 'off' } }), face('learn my face', learned(), { env: { JARVIS_CAMERA: 'off' } }),
  ...[who('yes'), who('yes', 2), who('yes', 4), who('unsure'), who('no'), who('no', 3), who('no', 0), who('no', 0, 0, true), who('maybe'), who('yes', 1.5), who('yes', -1), who('yes', 1, 1.5), who('yes', 1, 'x'), learned(true)].map((says) => face('do you recognise me', says, { known: true })),
  face('who am I', who('yes'), { known: true }), face('who am I', who('yes')), face('do you recognise me', who('yes'), { agent: true }), face('what do you see', who('yes')),
  ...['not_learned', 'unreadable', 'no_face', 'two_faces', 'too_far', 'dark', 'not_one_person', 'not_saved', 'not_deleted', 'no_folder', 'in_use', 'failed'].map((kind) => face('learn my face', problem(kind))), face('learn my face', OLD),
];

export const eyes = (work: string): Recording => ({
  name: 'eyes',
  about: 'What the camera tools say, and when the camera stays off (the camera and the online models are stand-ins)',
  async cases() {
    const { toolRegistryV2 } = await import('../../core/toolRegistryV2.js') as any;
    const { cameraProgram } = await import('../../core/tools/cameraTool.js') as any;
    const { faceCue } = await import('../../core/tools/faceTool.js') as any;
    const { ownerFace } = await import('../../core/faceWords.js') as any;
    const { wakeOnlineEyes } = await import('../../core/onlineEyes.js');
    const { approvalGate } = await import('../../security/approvalGate.js') as any;
    const { beginTrace, endTrace } = await import('../../core/traceContext.js');
    const { runAsAgent } = await import('../../core/agents/agentScope.js') as any;
    const real = { camera: { ...cameraProgram }, cue: { ...faceCue }, file: ownerFace.file, knows: ownerFace.known, ask: approvalGate.requestApproval, fetch: globalThis.fetch };
    const NAMES = ['JARVIS_CAMERA', 'JARVIS_CAMERA_ONLINE', 'JARVIS_CAMERA_MODEL', 'JARVIS_CAMERA_BACKUP_MODEL', 'JARVIS_CAMERA_BASE_URL', 'OPENROUTER_API_KEY', 'JARVIS_JEV_API_KEY', 'JARVIS_FALLBACK_BASE_URL', 'JARVIS_FALLBACK_API_KEY'];
    const before = Object.fromEntries(NAMES.map((n) => [n, process.env[n]]));
    const known = path.join(work, 'owner-face.bin'); const picture = path.join(work, 'JARVIS 1.jpg');
    const cases: Case[] = [];
    let step: Step = STEPS[0]!; let happened: unknown[] = []; let says: string[] = []; let online: NonNullable<Step['online']> = [];
    const at = (text: string) => text.split('<work>').join(work.replace(/\\/g, '/'));
    const tidy = (value: unknown): unknown => {
      let v: any = value;
      try { v = JSON.parse(String(value)); } catch { /* not data */ }
      return JSON.parse(JSON.stringify(v ?? null).split(JSON.stringify(work).slice(1, -1)).join('<work>').split(work.replace(/\\/g, '/')).join('<work>'));
    };
    try {
      cameraProgram.find = () => (step.gone ? undefined : 'jarvis-camera.exe'); cameraProgram.appOpen = async () => !!step.app;
      cameraProgram.run = async (_: string, word: string) => {
        happened.push({ camera: word });
        const text = says.length > 1 ? says.shift()! : says[0]!;
        if (text.includes('"learned"')) fs.writeFileSync(known, 'numbers');
        if (text.includes('"forgotten"')) fs.rmSync(known, { force: true });
        return { stdout: `${at(text)}\n`, stderr: '', exitCode: 0, cancelled: false, timedOut: false, ...step.run };
      };
      faceCue.waitMs = 0; faceCue.say = async (text: string) => { happened.push({ said: text }); };
      ownerFace.file = () => known; ownerFace.known = () => fs.existsSync(known); // other recordings leave their own here
      approvalGate.requestApproval = async (q: any, ...more: unknown[]) => { happened.push({ asked: { title: q.action, target: q.target, effect: q.expectedEffect, risk: q.risk, undo: q.reversibility, seconds: more[3] } }); return !step.no; };
      globalThis.fetch = (async (url: string, init: any) => {
        const body = JSON.parse(init.body); const picturePart = body.messages[1].content[1];
        happened.push({ online: body.model, to: String(url), key: init.headers.Authorization, picture: picturePart.image_url.url === `data:image/jpeg;base64,${JPEG}`, ...(cases.some((c) => JSON.stringify(c.out).includes('"body"')) ? {} : { body: { ...body, messages: [body.messages[0], { ...body.messages[1], content: [body.messages[1].content[0], { ...picturePart, image_url: { url: '<picture>' } }] }] } }) });
        const r = online.shift() ?? { status: 500, error: 'no reply set' };
        return new Response(JSON.stringify(r.status ? { error: { message: r.error ?? 'failed' } } : { choices: [{ message: { content: r.text } }], usage: { prompt_tokens: 900, completion_tokens: 20 } }), { status: r.status ?? 200 });
      }) as typeof fetch;
      for (step of STEPS) {
        happened = []; says = [...step.says!]; online = [...(step.online ?? [])];
        for (const n of NAMES) delete process.env[n];
        Object.assign(process.env, { OPENROUTER_API_KEY: 'k1' }, step.env);
        if (step.goes !== 'on') wakeOnlineEyes();
        fs.rmSync(known, { force: true }); if (step.known) fs.writeFileSync(known, 'numbers');
        fs.rmSync(picture, { force: true }); if (step.saved) fs.writeFileSync(picture, step.saved);
        const tool = toolRegistryV2.get(step.tool);
        const run = async () => {
          const got = await answer(() => tool.execute({}));
          return { got: tidy(got), check: typeof got === 'string' ? tidy(await tool.verify({}, got)) : null };
        };
        if (step.say) beginTrace('voice', step.say);
        const out: any = step.agent ? await runAsAgent({ rootTaskId: 'r', taskId: 't', agentId: 'pc', agentPath: 'PC Agent', request: step.say, source: 'cli' }, run) : await run();
        if (step.twice) out.again = (await run()).got;
        endTrace();
        cases.push({ in: step, out: { ...out, happened } });
      }
    } finally {
      Object.assign(cameraProgram, real.camera); Object.assign(faceCue, real.cue); ownerFace.file = real.file; ownerFace.known = real.knows; approvalGate.requestApproval = real.ask; globalThis.fetch = real.fetch;
      for (const [n, v] of Object.entries(before)) { if (v === undefined) delete process.env[n]; else process.env[n] = v; }
      wakeOnlineEyes(); fs.rmSync(known, { force: true }); fs.rmSync(picture, { force: true });
    }
    return cases;
  },
});
