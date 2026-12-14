#!/usr/bin/env python3
"""Scores SpOken's dictation clean-up on the invented cases in cases.tsv.

    python3 eval/dictation/bench.py                 # the app's own rules
    python3 eval/dictation/bench.py --outputs f.txt # any system: one line per case
    python3 eval/dictation/bench.py --strict        # exit 1 if any case changes meaning

For each case it checks, in order of importance:
  meaning kept  no word added that was not said, and no word lost that the
                ideal result keeps. Anything that ships must score 100%.
  mess removed  the words are exactly the ideal's words (fillers and
                restarts gone, nothing else touched).
  exact         punctuation and capitals match the ideal too.
"""
from __future__ import annotations

import argparse
import re
import subprocess
import sys
from collections import Counter
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parent.parent


NUMBERS = {
    "one": 1, "two": 2, "three": 3, "four": 4, "five": 5, "six": 6, "seven": 7, "eight": 8, "nine": 9, "ten": 10,
    "eleven": 11, "twelve": 12, "fifteen": 15, "twenty": 20, "thirty": 30, "forty": 40, "fifty": 50,
}


# A title counts the same however it is spelled.
TITLES = {"misses": "mrs", "missus": "mrs", "missis": "mrs", "mister": "mr"}


def words(text: str) -> list[str]:
    """Words in lower case. A time counts the same in words or digits:
    "four thirty", "4 30" and "4:30" are all 4 and 30; "forty five" is 45."""
    out: list[str] = []
    for word in re.findall(r"[^\W_]+", text.replace(" | ", " ").lower()):
        word = TITLES.get(word, word)
        value = NUMBERS.get(word, int(word) if word.isdigit() else None)
        if value is None:
            out.append(word)
        elif out and out[-1].isdigit() and int(out[-1]) in (20, 30, 40, 50) and 0 < value < 10 and word in NUMBERS:
            out[-1] = str(int(out[-1]) + value)
        else:
            out.append(str(value))
    return out


def load_cases(path: Path) -> list[tuple[str, str, str]]:
    cases = []
    for line in path.read_text(encoding="utf-8").splitlines():
        if not line.strip() or line.startswith("#"):
            continue
        kind, said, ideal = line.split("\t")
        cases.append((kind, said, ideal))
    return cases


def run_rules(said: list[str]) -> list[str]:
    done = subprocess.run(
        ["cargo", "run", "-q", "-p", "spoken-input", "--example", "clean"],
        input="\n".join(said) + "\n",
        capture_output=True,
        text=True,
        encoding="utf-8",
        cwd=REPO,
    )
    if done.returncode != 0:
        sys.exit(done.stderr)
    return done.stdout.splitlines()


def judge(said: str, ideal: str, got: str) -> tuple[str, str]:
    """Returns (verdict, detail). Verdicts, worst first: added, lost, messy, punctuation, exact."""
    spoken, wanted, written = Counter(words(said)), Counter(words(ideal)), Counter(words(got))
    added = written - spoken
    if added:
        return "added", "added: " + " ".join(sorted(added))
    lost = wanted - written
    if lost:
        return "lost", "lost: " + " ".join(sorted(lost))
    def in_order(needed: list[str], available: list[str]) -> bool:
        remaining = iter(available)
        return all(any(candidate == word for candidate in remaining) for word in needed)
    # The approved ideal can fold a spoken afterthought back into an earlier
    # clause. Keeping the original sequence verbatim is always a safe result.
    if words(got) not in (words(said), words(ideal)) and (
        not in_order(words(ideal), words(got)) or not in_order(words(got), words(said))
    ):
        return "reordered", "word order changed"
    if words(got) != words(ideal):
        return "messy", "left in: " + " ".join(sorted((written - wanted).elements())) if written - wanted else "order differs"
    return ("exact", "") if got == ideal else ("punctuation", "")


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--cases", type=Path, default=HERE / "cases.tsv")
    parser.add_argument("--outputs", type=Path, help="one cleaned line per case; default runs the app's rules")
    parser.add_argument("--name", default=None, help="label for the scorecard")
    parser.add_argument("--show", action="store_true", help="print every case that is not exact")
    parser.add_argument("--strict", action="store_true", help="fail if any case adds or loses a word")
    args = parser.parse_args()

    cases = load_cases(args.cases)
    said = [case[1] for case in cases]
    got = args.outputs.read_text(encoding="utf-8").splitlines() if args.outputs else run_rules(said)
    if len(got) != len(cases):
        sys.exit(f"{len(cases)} cases but {len(got)} outputs")

    tally: Counter[str] = Counter()
    by_kind: dict[str, Counter[str]] = {}
    for (kind, spoken, ideal), written in zip(cases, got):
        verdict, detail = judge(spoken, ideal, written.strip())
        tally[verdict] += 1
        by_kind.setdefault(kind, Counter())[verdict] += 1
        if (args.show and verdict != "exact") or (args.strict and verdict in ("added", "lost", "reordered")):
            print(f"[{verdict}] {kind}  {detail}\n   said : {spoken}\n   got  : {written}\n   ideal: {ideal}")

    total = len(cases)
    kept = total - tally["added"] - tally["lost"] - tally["reordered"]
    clean = tally["punctuation"] + tally["exact"]
    name = args.name or (args.outputs.stem if args.outputs else "rules")
    print(f"\n{name}: {total} cases")
    print(f"  meaning kept   {kept:3d}  {100 * kept / total:5.1f}%   (added words: {tally['added']}, lost words: {tally['lost']})")
    print(f"  mess removed   {clean:3d}  {100 * clean / total:5.1f}%")
    print(f"  exact          {tally['exact']:3d}  {100 * tally['exact'] / total:5.1f}%")
    print("  by kind (exact / total): " + ", ".join(
        f"{kind} {counts['exact']}/{sum(counts.values())}" for kind, counts in by_kind.items()))
    if args.strict and kept != total:
        print(f"FAILED: meaning changed in {total - kept} case(s)")
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
