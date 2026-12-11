import { describe, expect, test } from 'bun:test';
import { findCorrections, vocabularyLine } from '../../src/lib/corrections';

describe('findCorrections', () => {
  test('finds a replaced word and a replaced phrase', () => {
    const before = 'I wrote them a wife insurance policy and did some choice.';
    const after = 'I wrote them a life insurance policy and did some chores.';
    expect(findCorrections(before, after)).toEqual([
      { heard: 'wife', fixed: 'life' },
      { heard: 'choice', fixed: 'chores' },
    ]);
  });

  test('keeps the spelling the user typed and handles a different word count', () => {
    expect(findCorrections('They talked about alex or mosey today', 'They talked about Alex Hormozi today')).toEqual([
      { heard: 'or mosey', fixed: 'Hormozi' },
    ]);
  });

  test('ignores added words, removed words, punctuation and capitals', () => {
    expect(findCorrections('so we had lunch', 'We had lunch, and dinner.')).toEqual([]);
  });

  test('ignores a rewrite too long to be one mishearing', () => {
    expect(findCorrections('one two three four five', 'six seven eight nine ten')).toEqual([]);
  });

  test('offers each heard phrase once', () => {
    const found = findCorrections('the choice and the choice', 'the chores and the chores');
    expect(found).toEqual([{ heard: 'choice', fixed: 'chores' }]);
    expect(vocabularyLine(found[0])).toBe('choice => chores');
  });
});
