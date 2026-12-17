import { describe, expect, test } from 'bun:test';
import { findEchoes, isEcho, removeEchoes, EchoLine } from '../../src/lib/echoFilter';

const line = (speaker: 'mic' | 'system', start: number, end: number, text: string): EchoLine => ({
  speaker,
  audio_start_time: start,
  audio_end_time: end,
  text,
});

describe('echo filter', () => {
  test('preserves a similar microphone line containing different words', () => {
    const lines = [
      line('system', 40, 43, 'We ship the first batch on the ninth of March.'),
      line('mic', 40, 43, 'We ship the first bash on the night of March'),
    ];
    expect(removeEchoes(lines)).toBe(lines);
  });

  test('keeps what you said when the words are different', () => {
    const lines = [
      line('system', 10, 14, 'The renewal price goes up four percent in January.'),
      line('mic', 12, 15, 'Hold on, can you send that to me in writing first?'),
    ];
    expect(removeEchoes(lines)).toBe(lines);
  });

  test('one long microphone line is matched against several call lines', () => {
    const lines = [
      line('system', 49, 52, 'Coverage starts the day after you enrol.'),
      line('system', 52, 57, 'There is no waiting period for the dental part.'),
      line('mic', 49, 57, 'Coverage starts the day after you enrol. There is no waiting period for the dental part.'),
    ];
    expect(findEchoes(lines)).toEqual([lines[2]]);
  });

  test('keeps a microphone line that adds the speaker’s own response', () => {
    const lines = [
      line('system', 20, 26, 'So the group plan covers eleven people at the same monthly rate.'),
      line('mic', 20, 26, 'So the group plan covers eleven people at the same monthly rate. Okay, yeah.'),
    ];
    expect(findEchoes(lines)).toEqual([]);
  });

  test('retains a refusal next to an affirmative from the other speaker', () => {
    const lines = [line('system', 4, 5, 'I do consent.'), line('mic', 5.4, 6.4, 'I do not consent.')];
    expect(removeEchoes(lines)).toBe(lines);
  });

  test('your short reply survives while they are talking', () => {
    const lines = [
      line('system', 30, 36, 'And that is paid out every single month after that.'),
      line('mic', 33, 34, 'Really?'),
      line('mic', 36, 37, 'Okay.'),
    ];
    expect(removeEchoes(lines)).toBe(lines);
  });

  test('a short line is dropped only when it is identical', () => {
    const lines = [
      line('system', 60, 61, 'Shop now.'),
      line('mic', 60, 61, 'Shop now'),
      line('system', 70, 71, 'Proceed.'),
      line('mic', 70, 71, 'See'),
    ];
    expect(findEchoes(lines)).toEqual([lines[1]]);
  });

  test('the same words much later are not an echo', () => {
    const lines = [
      line('system', 5, 8, 'Send me the signed form by Friday.'),
      line('mic', 90, 93, 'Send me the signed form by Friday.'),
    ];
    expect(removeEchoes(lines)).toBe(lines);
  });

  test('call lines are never removed, and a microphone-only recording is untouched', () => {
    const micOnly = [line('mic', 0, 3, 'Testing one two three four.'), line('mic', 3, 6, 'Testing one two three four.')];
    expect(removeEchoes(micOnly)).toBe(micOnly);
    const lines = [line('system', 0, 3, 'Testing one two three four.'), line('system', 0, 3, 'Testing one two three four.')];
    expect(removeEchoes(lines)).toBe(lines);
  });

  test('lines without a time or a speaker are left alone', () => {
    const lines: EchoLine[] = [
      { speaker: 'system', audio_start_time: 1, audio_end_time: 4, text: 'The invoice went out on Tuesday morning.' },
      { speaker: 'mic', text: 'The invoice went out on Tuesday morning.' },
      { text: 'The invoice went out on Tuesday morning.', audio_start_time: 1, audio_end_time: 4 },
    ];
    expect(removeEchoes(lines)).toBe(lines);
  });

  test('a missing end time is estimated from the length of the line', () => {
    const call = [{ speaker: 'system', audio_start_time: 10, text: 'We can move the review to the following Thursday.' }];
    expect(isEcho({ speaker: 'mic', audio_start_time: 11, text: 'We can move the review to the following Thursday' }, call)).toBe(true);
  });
});
