// Works out which words the user changed when fixing a dictation, so SpOken
// can offer to remember them as "heard => correct" lines in Your words.

export interface Correction {
  heard: string;
  fixed: string;
}

const MAX_WORDS = 3;
const MAX_CORRECTIONS = 5;

const strip = (word: string) => word.replace(/^[^\p{L}\p{N}]+|[^\p{L}\p{N}]+$/gu, '');

function words(text: string): string[] {
  return text.split(/\s+/).map(strip).filter(Boolean);
}

/** Word runs that were replaced by other words. Pure additions and deletions are ignored. */
export function findCorrections(before: string, after: string): Correction[] {
  const a = words(before);
  const b = words(after);
  const same = (i: number, j: number) => a[i].toLowerCase() === b[j].toLowerCase();

  // Longest common subsequence of words, case ignored.
  const lcs: number[][] = Array.from({ length: a.length + 1 }, () => new Array(b.length + 1).fill(0));
  for (let i = a.length - 1; i >= 0; i--) {
    for (let j = b.length - 1; j >= 0; j--) {
      lcs[i][j] = same(i, j) ? lcs[i + 1][j + 1] + 1 : Math.max(lcs[i + 1][j], lcs[i][j + 1]);
    }
  }

  const found: Correction[] = [];
  const seen = new Set<string>();
  let i = 0;
  let j = 0;
  while (i < a.length || j < b.length) {
    if (i < a.length && j < b.length && same(i, j)) {
      i++;
      j++;
      continue;
    }
    const fromI = i;
    const fromJ = j;
    while ((i < a.length || j < b.length) && !(i < a.length && j < b.length && same(i, j))) {
      if (j >= b.length || (i < a.length && lcs[i + 1][j] >= lcs[i][j + 1])) i++;
      else j++;
    }
    const heard = a.slice(fromI, i);
    const fixed = b.slice(fromJ, j);
    if (heard.length === 0 || fixed.length === 0 || heard.length > MAX_WORDS || fixed.length > MAX_WORDS) continue;
    const key = heard.join(' ').toLowerCase();
    if (seen.has(key)) continue;
    seen.add(key);
    found.push({ heard: heard.join(' ').toLowerCase(), fixed: fixed.join(' ') });
  }
  return found.slice(0, MAX_CORRECTIONS);
}

/** The line to add to Your words for a correction. */
export const vocabularyLine = (correction: Correction) => `${correction.heard} => ${correction.fixed}`;
