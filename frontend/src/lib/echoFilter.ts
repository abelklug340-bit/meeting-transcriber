/**
 * Removes microphone lines that are only the other side's voice coming out of
 * the laptop speakers.
 *
 * SpOken transcribes two channels: the call audio ("system") and the
 * microphone ("mic"). Without headphones the microphone hears the speakers,
 * so the other side's words are transcribed a second time. A microphone line
 * is treated as an echo when it overlaps call-audio lines in time and most of
 * its words appear in them. Different words at the same moment are genuine
 * cross-talk and are kept.
 *
 * The same rule lives in the companion (`is_echo` in companion/meetingdesk/store.py).
 */

export interface EchoLine {
  text: string;
  speaker?: string | null;
  audio_start_time?: number | null;
  audio_end_time?: number | null;
}

/** Seconds of leeway when deciding whether two lines happened together. */
const SLACK_SECONDS = 2;
/** Share of a microphone line's words that must also be in the call audio. */
const MATCH_THRESHOLD = 0.65;
/** Lines this short are only dropped on an exact match. */
const SHORT_LINE_WORDS = 2;

function words(text: string): string[] {
  return text.toLowerCase().match(/[\p{L}\p{N}']+/gu) ?? [];
}

function span(line: EchoLine): [number, number] | null {
  const start = line.audio_start_time;
  if (start === undefined || start === null) return null;
  const end = line.audio_end_time;
  // Older rows have no end time: assume roughly 0.4 s a word.
  const fallback = start + Math.max(2, words(line.text).length * 0.4);
  return [start, end === undefined || end === null || end < start ? fallback : end];
}

export function isEcho(mic: EchoLine, callLines: EchoLine[]): boolean {
  const micSpan = span(mic);
  const micWords = words(mic.text);
  if (!micSpan || micWords.length === 0) return false;

  const nearby = callLines.filter((line) => {
    const other = span(line);
    return other !== null && other[1] >= micSpan[0] - SLACK_SECONDS && other[0] <= micSpan[1] + SLACK_SECONDS;
  });
  if (nearby.length === 0) return false;

  if (micWords.length <= SHORT_LINE_WORDS) {
    // "Yeah." from you while they talk is real; only an identical line is an echo.
    const joined = micWords.join(' ');
    return nearby.some((line) => words(line.text).join(' ') === joined);
  }

  const available = new Map<string, number>();
  for (const line of nearby) {
    for (const word of words(line.text)) {
      available.set(word, (available.get(word) ?? 0) + 1);
    }
  }
  let matched = 0;
  for (const word of micWords) {
    const left = available.get(word) ?? 0;
    if (left > 0) {
      available.set(word, left - 1);
      matched += 1;
    }
  }
  return matched / micWords.length >= MATCH_THRESHOLD;
}

/** The microphone lines that are echoes of the call audio. */
export function findEchoes<T extends EchoLine>(lines: T[]): T[] {
  const callLines = lines.filter((line) => line.speaker === 'system');
  if (callLines.length === 0) return [];
  return lines.filter((line) => line.speaker === 'mic' && isEcho(line, callLines));
}

/** The lines with echoes removed. Returns the same array when nothing was removed. */
export function removeEchoes<T extends EchoLine>(lines: T[]): T[] {
  const echoes = findEchoes(lines);
  if (echoes.length === 0) return lines;
  const drop = new Set<T>(echoes);
  return lines.filter((line) => !drop.has(line));
}
