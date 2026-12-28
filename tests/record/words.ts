/** What JARVIS makes of a sentence, before any model is asked (tests/record/recorder.ts). */

import * as fs from 'fs';
import * as path from 'path';
import { answer, FOLDER, plain, type Case, type Recording } from './recorder.js';

/** Only what is not the usual answer: "nothing special" for most sentences. */
const quiet = (o: Record<string, unknown>) => Object.fromEntries(Object.entries(o).filter(([, v]) => v !== null && v !== undefined && v !== false));

export const words = (work: string): Recording => ({
  name: 'words',
  about: 'Every sentence the tests know: how it is cleaned, which fixed command it is, which tools are offered, and every other rule about words',
  async cases() {
    const { normalizeVoiceInput } = await import('../../core/voiceInput.js');
    const { matchDeterministicCommand, voiceWhileBusy } = await import('../../core/deterministicRoutes.js');
    const { selectPlanningToolNames, shouldUseHeavyContext, oneAppAction } = await import('../../core/planningToolSelection.js');
    const { asksForPhoto, lookQuestion } = await import('../../core/cameraWords.js');
    const { faceQuestion, ownerFace } = await import('../../core/faceWords.js');
    const { offlinePlan } = await import('../../core/offlinePlan.js');
    const { delegationFit, goalIntent, parseGoalRequest } = await import('../../core/delegationRouting.js');
    const { creativeLength } = await import('../../core/creativeRequest.js');
    const { isClarifyingQuestion } = await import('../../core/clarification.js');
    const { hasNoWords } = await import('../../core/cliInput.js');
    const { followUpRejection } = await import('../../core/followUpFilter.js');
    const { isEnableFullControlPhrase } = await import('../../core/fullControlPhrase.js');
    const { shouldUseContinuationContext } = await import('../../core/voiceContinuation.js');
    const { isTerminalCommand, requestedAction, claimsCompletion } = await import('../../core/actionHonesty.js');
    const { browserNamedIn } = await import('../../core/browserChoice.js');
    const { parseSelfHealCommand } = await import('../../core/selfHealCommands.js');
    const { parseModelCommand } = await import('../../core/modelCommands.js');
    const { detectMemory } = await import('../../memory/memoryIntelligence.js');
    const { classifyVoiceAnswer } = await import('../../security/approvalRequest.js');
    const phrases = JSON.parse(fs.readFileSync(path.join(FOLDER, 'phrases.json'), 'utf8')) as string[];
    const cases: Case[] = [];
    for (const p of phrases) {
      const clean = normalizeVoiceInput(p);
      const route = matchDeterministicCommand(p);
      ownerFace.known = () => true;
      const faceKnown = faceQuestion(p);
      ownerFace.known = () => false;
      const face = faceQuestion(p);
      const offline = await answer(() => offlinePlan(p)) as Record<string, unknown> | null;
      const fit = delegationFit(clean);
      const memory = detectMemory(p);
      const voiceAnswer = classifyVoiceAnswer(p);
      cases.push({
        in: p,
        out: plain(quiet({
          clean: clean === p ? undefined : clean,
          route, busy: route && voiceWhileBusy(route) !== 'queue' ? voiceWhileBusy(route) : undefined,
          tools: selectPlanningToolNames(p).join(' '), heavy: shouldUseHeavyContext(p),
          app: oneAppAction(p), photo: asksForPhoto(p), look: lookQuestion(p), face, faceKnown: faceKnown === face ? undefined : faceKnown,
          // What is said without a model depends on the moment; which tool does not.
          offline: offline && 'say' in offline ? 'says it' : offline,
          delegate: fit.delegate ? fit : undefined, goal: goalIntent(clean), goalRequest: parseGoalRequest(p),
          creative: creativeLength(p), asksBack: isClarifyingQuestion(p), noWords: hasNoWords(p), notFollowUp: followUpRejection(p),
          fullControl: isEnableFullControlPhrase(clean.replace(/[^a-z0-9\s]/g, '')), unfinished: shouldUseContinuationContext(p),
          terminal: isTerminalCommand(p), action: requestedAction(p), claimsDone: claimsCompletion(p), browser: browserNamedIn(p),
          selfHeal: parseSelfHealCommand(p), model: parseModelCommand(p), memory: memory.op === 'none' ? undefined : memory,
          approval: voiceAnswer === 'other' ? undefined : voiceAnswer,
        }), work),
      });
    }
    return cases;
  },
});
