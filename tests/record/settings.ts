/**
 * tests/record/settings.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * How a setting is read today: the lines of an .env file (dotenv), numbers and
 * switches in all the ways they can be written.
 */

import { parse } from 'dotenv';
import type { Case, Recording } from './recorder.js';

const FILES = [
  'A=1', ' A = 1 ', 'export A=1', 'A: 1', 'A:1', 'A=', 'A', '#A=1', 'A=1 # note', 'A=1#note', 'A="1 # not a note" # note', "A='it''s'", "A='a\\nb'", 'A="a\\nb\\r"',
  'A="two\nlines"\nB=2', 'A=1\r\nB=2\r\n', 'A=1\rB=2', 'A=1\nA=2', 'A.B-C=1', 'A=`x "y" \'z\'`', 'A="open', "A='open\nB=1", 'A=a=b=c', 'A=C:\\Users\\you\\x', 'A="C:\\new\\run"',
  '\ufeffA=1', 'A=\u00a01\u00a0', 'A= "x" y', 'A=""', "A=''", '\n\n A=1\n\n\n=2\nB=3', 'A="say \\"hi\\""', 'A={"a":{"b":1}}', 'ä=1\nB=é', 'A==1', 'A B=1',
];
const VALUES = [
  '', ' ', '0', '1', '-1', '+5', '007', '3.7', '3.', '.5', '.', '1e3', '1E-2', '1e', '1,000', '1_000', '0x1F', '0X1f', '0b101', '0o17', '0xg', '-0x1', 'Infinity', '-Infinity', 'infinity', 'inf', 'NaN', 'nan',
  ' 42 ', '\u00a042\ufeff', '4 2', '42px', '99999999999999999999', '1e400', '240', '241', 'on', 'ON', ' On ', 'off', 'Off', 'false', 'FALSE', 'true', 'True', 'yes', 'no', 'y', 'offline', 'none',
];

export function settings(): Recording {
  return {
    name: 'settings',
    about: 'how the lines of an .env file, numbers and switches are read',
    async cases(): Promise<Case[]> {
      const { followUpSeconds, queuedCommandMaxAgeMs, visionEnabled } = await import('../../core/voiceSettings.js');
      const { switchedOn } = await import('../../system/ownProgram.js');
      const { jevConfig } = await import('../../config/jevConfig.js');
      const { ttsConfig } = await import('../../config/ttsConfig.js');
      const said = (n: number) => (Number.isFinite(n) ? n : String(n));
      return [
        ...FILES.map((file) => ({ in: { file }, out: parse(file) })),
        ...VALUES.map((value) => {
          const env = {
            JARVIS_FOLLOWUP_SECONDS: value, JARVIS_QUEUED_COMMAND_MAX_AGE_MS: value, JARVIS_VISION: value, JARVIS_MIND: value,
            JARVIS_JEV_ENABLED: value, JARVIS_JEV_TIMEOUT_MS: value, JARVIS_TTS_GEMINI: value,
          };
          return {
            in: { value },
            out: {
              number: said(Number(value)), whole: said(parseInt(value, 10)),
              followUp: followUpSeconds(env), queued: queuedCommandMaxAgeMs(env), vision: visionEnabled(env), mind: switchedOn('JARVIS_MIND', env),
              jev: jevConfig(env).enabled, jevTimeout: jevConfig(env).timeoutMs, tts: ttsConfig(env).offReason !== 'JARVIS_TTS_GEMINI is not "on"',
            },
          };
        }),
      ];
    },
  };
}
