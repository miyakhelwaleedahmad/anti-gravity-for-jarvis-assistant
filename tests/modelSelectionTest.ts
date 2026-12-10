/**
 * tests/modelSelectionTest.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * Model selection, Phase 1 (owner-approved 2026-12-10): the owner chooses each
 * specialist's model; no Auto Router and no model call decides it.
 *
 *   1. the specialists and their approved lists: conversation (Gemini),
 *      research (GPT), coding (Claude); the lists can be replaced in .env
 *      (JARVIS_MODEL_CHOICES_<SPECIALIST>), and an entry of another family is
 *      dropped, never accepted
 *   2. choosing and resetting: a permanent choice is used by routeFor() (the
 *      one place every model call is routed), on top of the .env default, and
 *      reset returns to that default exactly
 *   3. refusals: an unknown name, another family's model, a specialist whose
 *      provider is not ready yet (GPT and Claude need the OpenRouter clients of
 *      Phase 2), and the fixed models (Jev, Qwen) leave everything unchanged
 *   4. saving: a choice survives a restart; a damaged file means the defaults,
 *      is reported, and is left as it is until the next choice moves it aside
 *   5. the registry tool model_settings: its own metadata (no derived
 *      defaults), status/list at risk 0 and set/reset at risk 1; a change is
 *      refused unless it comes from the owner's own command (a model offered
 *      every tool cannot change a model); never given to an agent
 *   6. the CMD commands (core/modelCommands.ts): model status | list | set |
 *      reset | help; other sentences that start with "model" are left to the
 *      orchestrator; jarvis.ts sends typed text through them before the
 *      orchestrator
 *   7. nothing else moves: other kinds of work and Qwen's backup setting are
 *      untouched
 *
 * Stand-in environment and a temporary data folder; no model, network or
 * process.
 */

import * as fs from 'fs';
import * as os from 'os';
import * as path from 'path';
import { fileURLToPath } from 'url';

const root = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'jarvis-model-selection-')));
for (const dir of ['memory', 'data']) fs.mkdirSync(path.join(root, dir), { recursive: true });
process.env['JARVIS_WORKSPACE_ROOT'] = root;
process.env['JARVIS_DATA_ROOT'] = root;
// Gemini as the main provider, as on the owner's PC (sections 5 and 6 use JARVIS's own store).
process.env['JARVIS_LLM_PROVIDER'] = 'gemini';
const repo = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');

let passed = 0;
let failed = 0;
function ok(label: string, condition: boolean, detail = ''): void {
  if (condition) { console.log(`  PASS: ${label}${detail ? ` (${detail})` : ''}`); passed++; }
  else { console.error(`  FAIL: ${label}${detail ? ` (${detail})` : ''}`); failed++; }
}

type Env = Record<string, string | undefined>;
let sel: typeof import('../core/modelSelection.js') | undefined;
let cmds: typeof import('../core/modelCommands.js') | undefined;
const { routeFor } = await import('../bridge/modelCategories.js');
try { sel = await import('../core/modelSelection.js'); } catch (err) { ok('(setup) core/modelSelection.ts exists', false, (err as Error).message.slice(0, 100)); }
try { cmds = await import('../core/modelCommands.js'); } catch (err) { ok('(setup) core/modelCommands.ts exists', false, (err as Error).message.slice(0, 100)); }

const dirFor = (name: string) => { const d = path.join(root, 'stores', name); fs.mkdirSync(d, { recursive: true }); return d; };
const make = (name: string, env: Env, primaryProvider = 'gemini') =>
  new sel!.ModelSelectionStore({ file: path.join(dirFor(name), 'model-selection.json'), env, primaryProvider });

if (sel) {
  console.log('\n=== 1. Specialists and their approved models ===\n');
  {
    const ids: string[] = sel.SPECIALISTS.map((s) => s.id);
    ok('1. conversation, research and coding are the specialists', ['conversation', 'research', 'coding'].every((id) => ids.includes(id)), ids.join(', '));
    const fam = Object.fromEntries(sel.SPECIALISTS.map((s) => [s.id, s.family]));
    ok('1. conversation is Gemini, research is GPT, coding is Claude', fam['conversation'] === 'gemini' && fam['research'] === 'openai' && fam['coding'] === 'anthropic', JSON.stringify(fam));
    const store = make('lists', {});
    store.load();
    const ids2 = (id: string) => store.choices(id).map((c) => c.id).join(',');
    ok('1. conversation choices: gemini-3.5-flash, gemini-3.5-flash-lite', ids2('conversation') === 'gemini-3.5-flash,gemini-3.5-flash-lite', ids2('conversation'));
    ok('1. research choices: GPT-6 Luna, GPT-6.1 Terra, GPT-6.2 Sol', ids2('research') === 'openai/gpt-6-luna,openai/gpt-6.1-terra,openai/gpt-6.2-sol', ids2('research'));
    ok('1. coding choices: Claude Haiku, Sonnet, Opus 5.5', ids2('coding') === 'anthropic/claude-haiku-5.5,anthropic/claude-sonnet-5.5,anthropic/claude-opus-5.5', ids2('coding'));
    ok('1. no -pro, :batch, Astra or Fable model is on a list', ![...store.choices('research'), ...store.choices('coding')].some((c) => /-pro$|:batch|astra|fable/.test(c.id)));

    const custom = make('custom', { JARVIS_MODEL_CHOICES_RESEARCH: 'luna=openai/gpt-6-luna, gemini=gemini-3.5-flash, claude=anthropic/claude-haiku-5.5, batch=openai/gpt-6-luna:batch, astra=openai/gpt-6.2-astra' });
    custom.load();
    const got = custom.choices('research').map((c) => `${c.name}=${c.id}`).join(',');
    ok('1. a list in .env replaces the built-in one; another family or a :variant is dropped', got === 'luna=openai/gpt-6-luna,astra=openai/gpt-6.2-astra', got);
    ok('1. what was dropped is reported', custom.warnings().some((w) => /gemini-3\.5-flash/.test(w)) && custom.warnings().some((w) => /claude-haiku/.test(w)), custom.warnings().join(' | ').slice(0, 160));
  }

  console.log('\n=== 2. Choosing and resetting (conversation) ===\n');
  {
    const env: Env = {};
    const store = make('set', env);
    store.load();
    const before = routeFor('conversation', env);
    ok('2. with no choice, conversation is routed as today', before.source === 'default', `${before.provider} ${before.model}`);
    const r = store.set('conversation', 'flash', 'cli');
    ok('2. "flash" is chosen', r.ok && r.changed, r.text);
    const after = routeFor('conversation', env);
    ok('2. routeFor() now sends conversation to gemini-3.5-flash on the main provider', after.model === 'gemini-3.5-flash' && after.provider === 'default' && after.source === 'config', `${after.provider} ${after.model} ${after.source}`);
    ok('2. names are matched loosely: "Flash Lite", "flash-lite" and the id', ['Flash Lite', 'flash-lite', 'gemini-3.5-flash-lite'].every((n) => { const x = store.set('conversation', n, 'cli'); return x.ok && routeFor('conversation', env).model === 'gemini-3.5-flash-lite'; }));
    const same = store.set('conversation', 'flash lite', 'cli');
    ok('2. choosing the model already chosen changes nothing', same.ok && !same.changed, same.text);
    const back = store.reset('conversation', 'cli');
    ok('2. reset returns to the default', back.ok && back.changed && routeFor('conversation', env).source === 'default' && env['JARVIS_MODEL_CONVERSATION'] === undefined, back.text);
    const again = store.reset('conversation', 'cli');
    ok('2. reset with no choice says so and changes nothing', again.ok && !again.changed, again.text);

    const envDefault: Env = { JARVIS_MODEL_CONVERSATION: 'gemini-3.5-flash-lite' };
    const s2 = make('envdefault', envDefault);
    s2.load();
    s2.set('conversation', 'flash', 'cli');
    ok('2. a choice wins over the .env default', routeFor('conversation', envDefault).model === 'gemini-3.5-flash');
    s2.reset('conversation', 'cli');
    ok('2. reset restores the .env default exactly', envDefault['JARVIS_MODEL_CONVERSATION'] === 'gemini-3.5-flash-lite' && routeFor('conversation', envDefault).model === 'gemini-3.5-flash-lite', String(envDefault['JARVIS_MODEL_CONVERSATION']));
    const st = s2.status().find((e) => e.id === 'conversation');
    ok('2. status names the default, the choice and the model in use', !!st && /gemini-3\.5-flash-lite/.test(st.defaultModel) && st.current === 'gemini-3.5-flash-lite' && !st.selected, JSON.stringify(st).slice(0, 160));

    // An agent with no model setting sends the agent model, not the planning model: status says what really runs.
    const agentEnv: Env = { JARVIS_AGENT_MODEL: 'agent-model-x' };
    const s3 = make('agentmodel', agentEnv);
    s3.load();
    const research = s3.status().find((e) => e.id === 'research');
    ok('2. research with no setting shows the agent model it really sends', research?.current === 'agent-model-x', research?.current);
    const coding = s3.status().find((e) => e.id === 'coding');
    ok('2. coding shows code repair\'s and the coding agent\'s models when they differ', !!coding && /for code repair/.test(coding.current) && /agent-model-x for coding agent/.test(coding.current), coding?.current);
  }

  console.log('\n=== 3. Refusals leave everything unchanged ===\n');
  {
    const env: Env = { JARVIS_FALLBACK_MODEL: 'qwen/qwen3.8-27b' };
    const store = make('refuse', env);
    store.load();
    store.set('conversation', 'flash', 'cli');
    const unknown = store.set('conversation', 'gemini-9-ultra', 'cli');
    ok('3. an unknown model is refused and the earlier choice kept', !unknown.ok && routeFor('conversation', env).model === 'gemini-3.5-flash', unknown.text);
    const fam = store.set('conversation', 'openai/gpt-6-luna', 'cli');
    ok('3. another family\'s model is refused, naming the family', !fam.ok && /gemini/i.test(fam.text) && routeFor('conversation', env).model === 'gemini-3.5-flash', fam.text);
    const researchBefore = JSON.stringify(routeFor('planning', env, 'research_agent'));
    const research = store.set('research', 'terra', 'cli');
    ok('3. research cannot be chosen until its OpenRouter client exists (Phase 2)', !research.ok && /phase 2|openrouter/i.test(research.text) && JSON.stringify(routeFor('planning', env, 'research_agent')) === researchBefore && env['JARVIS_MODEL_AGENT_RESEARCH_AGENT'] === undefined, research.text);
    const gptForCoding = store.set('coding', 'openai/gpt-6-luna', 'cli');
    ok('3. a GPT model for coding is refused for its family, not as "not yet"', !gptForCoding.ok && /only claude models/i.test(gptForCoding.text) && env['JARVIS_MODEL_CODING'] === undefined, gptForCoding.text);
    const claudeForResearch = store.set('research', 'anthropic/claude-opus-5.5', 'cli');
    ok('3. a Claude model for research is refused for its family', !claudeForResearch.ok && /only gpt models/i.test(claudeForResearch.text), claudeForResearch.text);
    const coding = store.set('coding', 'sonnet', 'cli');
    ok('3. coding cannot be chosen until its OpenRouter client exists (Phase 2)', !coding.ok && env['JARVIS_MODEL_CODING'] === undefined && env['JARVIS_MODEL_AGENT_CODING_AGENT'] === undefined, coding.text);
    const qwen = store.set('fallback', 'luna', 'cli');
    ok('3. the Gemini backup (Qwen) is not a choice', !qwen.ok && env['JARVIS_FALLBACK_MODEL'] === 'qwen/qwen3.8-27b', qwen.text);
    const jev = store.set('decisions', 'luna', 'cli');
    ok('3. Jev is not a choice', !jev.ok, jev.text);
    const fixed = store.fixedModels().map((f) => `${f.label}: ${f.model}`).join(' | ');
    ok('3. status shows Jev and Qwen as fixed', /typesafe\/jev-1\.13/.test(fixed) && /qwen\/qwen3\.8-27b/.test(fixed), fixed);

    const groqEnv: Env = {};
    const groq = make('groq', groqEnv, 'groq');
    groq.load();
    const g = groq.set('conversation', 'flash', 'cli');
    ok('3. with a main provider other than Gemini, Gemini choices are refused', !g.ok && /main provider/i.test(g.text) && groqEnv['JARVIS_MODEL_CONVERSATION'] === undefined, g.text);
    ok('3. other kinds of work are not moved by a conversation choice', routeFor('planning', env).source === 'default' && routeFor('coding', env).source === 'default');
  }

  console.log('\n=== 4. Saving ===\n');
  {
    const env1: Env = {};
    const a = make('persist', env1);
    a.load();
    a.set('conversation', 'flash', 'cli');
    const file = path.join(root, 'stores', 'persist', 'model-selection.json');
    const saved = JSON.parse(fs.readFileSync(file, 'utf8'));
    ok('4. the choice is saved with who made it and when', saved?.selections?.conversation?.model === 'gemini-3.5-flash' && saved.selections.conversation.by === 'cli' && typeof saved.selections.conversation.at === 'string', JSON.stringify(saved).slice(0, 160));
    ok('4. no temporary file is left behind', !fs.readdirSync(path.dirname(file)).some((f) => f.endsWith('.tmp')));
    const env2: Env = {};
    const b = make('persist', env2);
    b.load();
    ok('4. after a restart the choice is used again', routeFor('conversation', env2).model === 'gemini-3.5-flash');

    const badDir = dirFor('bad');
    const badFile = path.join(badDir, 'model-selection.json');
    fs.writeFileSync(badFile, '{ not json');
    const env3: Env = {};
    const c = new sel.ModelSelectionStore({ file: badFile, env: env3, primaryProvider: 'gemini' });
    c.load();
    ok('4. a damaged file means the defaults, and says so', routeFor('conversation', env3).source === 'default' && /could not be read/i.test(c.problem() ?? ''), c.problem() ?? '(no problem reported)');
    ok('4. the damaged file is left as it is', fs.readFileSync(badFile, 'utf8') === '{ not json');
    const r = c.set('conversation', 'flash', 'cli');
    ok('4. the next choice moves the damaged file aside and saves', r.ok && fs.readdirSync(badDir).some((f) => /^model-selection\.bad-.*\.json$/.test(f)) && JSON.parse(fs.readFileSync(badFile, 'utf8')).selections.conversation.model === 'gemini-3.5-flash', fs.readdirSync(badDir).join(', '));

    const env4: Env = {};
    const d = make('unsaved', env4);
    d.load();
    fs.rmSync(path.join(root, 'stores', 'unsaved'), { recursive: true, force: true });
    fs.writeFileSync(path.join(root, 'stores', 'unsaved'), 'a file where the folder should be');
    const u = d.set('conversation', 'flash', 'cli');
    ok('4. a choice that cannot be saved is not used either', !u.ok && env4['JARVIS_MODEL_CONVERSATION'] === undefined && /could not be saved/i.test(u.text), u.text);
  }
}

console.log('\n=== 5. The registry tool and the owner check ===\n');
{
  const { toolRegistryV2 } = await import('../core/toolRegistryV2.js');
  const { registerAllTools } = await import('../core/tools/index.js');
  registerAllTools();
  const meta = toolRegistryV2.getMeta('model_settings');
  ok('5. model_settings is registered', toolRegistryV2.names().includes('model_settings'));
  ok('5. with its own metadata, not derived defaults', !!meta && !(typeof toolRegistryV2.derivedMetaTools === 'function' && toolRegistryV2.derivedMetaTools().includes('model_settings')));
  ok('5. status and list are risk 0, set and reset risk 1', toolRegistryV2.riskOf('model_settings', { action: 'status' }) === 0 && toolRegistryV2.riskOf('model_settings', { action: 'list' }) === 0 && toolRegistryV2.riskOf('model_settings', { action: 'set' }) === 1 && toolRegistryV2.riskOf('model_settings', { action: 'reset' }) === 1);
  const { AGENT_DENIED_TOOLS } = await import('../core/agents/permissions.js');
  ok('5. never given to an agent', AGENT_DENIED_TOOLS.includes('model_settings'));

  if (sel) {
    const before = process.env['JARVIS_MODEL_CONVERSATION'];
    const status = await toolRegistryV2.execute('model_settings', { action: 'status' });
    ok('5. anyone may read the status', status.success && /conversation/.test(status.output), status.output.slice(0, 120));
    const byModel = await toolRegistryV2.execute('model_settings', { action: 'set', specialist: 'conversation', model: 'flash' });
    ok('5. a change that is not the owner\'s own command is refused', !byModel.success && process.env['JARVIS_MODEL_CONVERSATION'] === before, (byModel.error ?? byModel.output).slice(0, 140));
    const byOwner = await sel.asOwner('cli', () => toolRegistryV2.execute('model_settings', { action: 'set', specialist: 'conversation', model: 'flash' }));
    ok('5. the owner\'s command changes it, through the registry', byOwner.success && process.env['JARVIS_MODEL_CONVERSATION'] === 'gemini-3.5-flash', (byOwner.error ?? byOwner.output).slice(0, 140));
    ok('5. the change is checked after it is made: saved and routed', byOwner.verification?.status === 'verified' && /saved and routed to gemini-3\.5-flash/.test(byOwner.verification.evidence), JSON.stringify(byOwner.verification));
    const reset = await sel.asOwner('cli', () => toolRegistryV2.execute('model_settings', { action: 'reset', specialist: 'conversation' }));
    ok('5. and resets it, checked: back on the default', reset.success && process.env['JARVIS_MODEL_CONVERSATION'] === before && reset.verification?.status === 'verified', JSON.stringify(reset.verification));
    ok('5. outside the owner\'s command, no owner is known', sel.ownerSource() === undefined);
  }
}

if (cmds && sel) {
  console.log('\n=== 6. CMD commands ===\n');
  {
    const p = cmds.parseModelCommand;
    const kinds = (t: string) => JSON.stringify(p(t));
    ok('6. "model status" and "models"', p('model status')?.kind === 'status' && p('models')?.kind === 'status' && p('model')?.kind === 'status', `${kinds('model status')} ${kinds('models')}`);
    const set = p('model set conversation flash lite');
    ok('6. "model set conversation flash lite"', set?.kind === 'set' && set.specialist === 'conversation' && set.model === 'flash lite', kinds('model set conversation flash lite'));
    ok('6. "model list research", "model reset coding", "model help"', p('model list research')?.kind === 'list' && p('model reset coding')?.kind === 'reset' && p('model help')?.kind === 'help');
    ok('6. "Model Set Research Terra" (any case)', p('Model Set Research Terra')?.kind === 'set');
    ok('6. other sentences starting with "model" go to the orchestrator', p('model trains near me') === undefined && p('model a 3d house for me') === undefined && p('modeling clay') === undefined);
    ok('6. "model set" without a model asks for one', p('model set conversation')?.kind === 'help');

    // Extra words after the specialist (owner's PC, 2026-12-10: two commands pasted on one line)
    // are not "no specialist": the reply says reset and list take one, and shows what was read.
    const resetExtra = p('model reset conversationmodel reset conversation');
    ok('6. "model reset" with extra words says it takes one specialist', resetExtra?.kind === 'help' && /takes one specialist/i.test(resetExtra.reason ?? '') && /conversationmodel reset conversation/.test(resetExtra.reason ?? '') && !/say which specialist/i.test(resetExtra.reason ?? ''), resetExtra?.kind === 'help' ? resetExtra.reason : JSON.stringify(resetExtra));
    const listExtra = p('model list research and coding');
    ok('6. "model list" with extra words says the same, instead of ignoring them', listExtra?.kind === 'help' && /takes one specialist/i.test(listExtra.reason ?? ''), listExtra?.kind === 'help' ? listExtra.reason : JSON.stringify(listExtra));
    const resetNone = p('model reset');
    ok('6. "model reset" alone still asks which specialist', resetNone?.kind === 'help' && /say which specialist/i.test(resetNone.reason ?? ''), resetNone?.kind === 'help' ? resetNone.reason : '');
    ok('6. "model reset coding" and "model list research" are unchanged', p('model reset coding')?.kind === 'reset' && p('model list research')?.kind === 'list');

    const before = process.env['JARVIS_MODEL_CONVERSATION'];
    const r1 = await cmds.handleModelCommand('model set conversation flash', { source: 'cli' });
    ok('6. "model set conversation flash" changes it and says so', !!r1 && /gemini-3\.5-flash/.test(r1.text) && process.env['JARVIS_MODEL_CONVERSATION'] === 'gemini-3.5-flash', r1?.text.slice(0, 140));
    const r2 = await cmds.handleModelCommand('model status', { source: 'cli' });
    ok('6. "model status" lists each specialist, its model, and the fixed ones', !!r2 && /conversation/i.test(r2.text) && /research/i.test(r2.text) && /coding/i.test(r2.text) && /jev/i.test(r2.text) && /qwen|backup/i.test(r2.text), r2?.text.slice(0, 200));
    const r3 = await cmds.handleModelCommand('model list research', { source: 'cli' });
    ok('6. "model list research" lists Luna, Terra and Sol', !!r3 && /gpt-6-luna/.test(r3.text) && /gpt-6\.1-terra/.test(r3.text) && /gpt-6\.2-sol/.test(r3.text), r3?.text.slice(0, 200));
    const r4 = await cmds.handleModelCommand('model reset conversation', { source: 'cli' });
    ok('6. "model reset conversation" returns to the default', !!r4 && process.env['JARVIS_MODEL_CONVERSATION'] === before, r4?.text.slice(0, 140));
    const r5 = await cmds.handleModelCommand('what is the weather', { source: 'cli' });
    ok('6. anything else is not a model command', r5 === undefined);

    const main = fs.readFileSync(path.join(repo, 'jarvis.ts'), 'utf8');
    const line = main.indexOf("rl.on('line'");
    const heal = main.indexOf("handleSelfHealCommand(input, { source: 'cli', viaWake: true })", line);
    const model = main.indexOf("handleModelCommand(input, { source: 'cli' })", line);
    const orch = main.indexOf("orchestrator.process(input, 'cli')", line);
    ok('6. jarvis.ts: typed text goes through the model commands after self-heal, before the orchestrator', line > 0 && heal > 0 && heal < model && model < orch, `${heal} < ${model} < ${orch}`);
  }
}

console.log('\n=== 7. Nothing else moves ===\n');
{
  const env: Env = { JARVIS_FALLBACK_MODEL: 'qwen/qwen3.8-27b', JARVIS_MODEL_REVIEW: 'review-model' };
  if (sel) {
    const s = make('nothing-else', env);
    s.load();
    s.set('conversation', 'flash', 'cli');
  }
  ok('7. Qwen\'s backup setting is unchanged', env['JARVIS_FALLBACK_MODEL'] === 'qwen/qwen3.8-27b');
  ok('7. goal checks\' review route is unchanged', routeFor('review', env).model === 'review-model');
  ok('7. planning and agents keep their routes', routeFor('planning', env).source === 'default' && routeFor('planning', env, 'coding_agent').source === 'default' && routeFor('planning', env, 'research_agent').source === 'default');
}

try { fs.rmSync(root, { recursive: true, force: true }); } catch { /* Windows: still in use */ }
console.log(`\n=== Results: ${passed} passed, ${failed} failed ===`);
process.exit(failed > 0 ? 1 : 0);
