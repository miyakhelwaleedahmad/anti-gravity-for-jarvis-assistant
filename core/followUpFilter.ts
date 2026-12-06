/**
 * core/followUpFilter.ts
 * ─────────────────────────────────────────────────────────────────────────────
 * For the LOCAL PC voice only, which is English-only (voice/wakeWords.py and
 * voice/stt.py; their language settings are not changed here). Do not use it
 * for the future Gemini voice, which is to understand English, Urdu and
 * Pashto (mixed) and always answer in English.
 *
 * A follow-up is speech heard without the wake word, in the window after a
 * reply (wakeWords.py labels it via: follow_up). It may be anyone in the room.
 * The local recogniser is English-only, so Urdu or Hindi speech nearby comes
 * out as romanized words ("the tranco mein", "Pahada Mein Lakadi"; owner's
 * PC, 2026-12-06), and "the tranco mein" became a web search.
 *
 * This is an extra safeguard, not the background filter: English speech from
 * a TV or another person passes it. The background filter is the window's
 * 30 s cap and the loudness check in wakeWords.py. Words that are also
 * English ("main", "tab", "hum", "mere", "zara", "yeh") are left out.
 */

const OTHER_LANGUAGE_WORDS = new Set([
  // Urdu / Hindi, as English speech recognition spells them
  'mein', 'hai', 'hain', 'nahi', 'nahin', 'kya', 'kyun', 'kyon', 'aur', 'bhi', 'toh', 'tha', 'thi',
  'raha', 'rahi', 'rahe', 'karo', 'karna', 'karta', 'karte', 'aap', 'mujhe', 'tumhe', 'mera', 'meri',
  'teri', 'hamara', 'kaise', 'kahan', 'abhi', 'acha', 'accha', 'achha', 'theek', 'thik', 'haan', 'yaar',
  'bhai', 'wala', 'wali', 'kuch', 'bahut', 'lekin', 'magar', 'phir', 'kyunki', 'sirf', 'chalo', 'dekho',
  'suno', 'bolo', 'batao', 'apna', 'apni', 'kaun', 'kitna', 'kitne', 'chahiye',
  // Pashto
  'sanga', 'zama', 'tasu', 'kho',
]);

/**
 * Why a follow-up is not taken as a command, or undefined when it may be one.
 * Only for text labelled via: follow_up; a "Jarvis ..." command is never
 * filtered here.
 */
export function followUpRejection(text: string): string | undefined {
  const words = String(text ?? '').toLowerCase().replace(/[^a-z'\s]/g, ' ').split(/\s+/).filter(Boolean);
  const heard = [...new Set(words.filter((w) => OTHER_LANGUAGE_WORDS.has(w)))];
  if (!heard.length) return undefined;
  return `it looks like other speech in the room, not a command (romanized Urdu/Hindi: "${heard.slice(0, 3).join('", "')}"); `
    + 'say "Jarvis" first if it was you';
}
