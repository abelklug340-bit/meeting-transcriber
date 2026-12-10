#!/usr/bin/env python3
"""Score meeting transcripts against hand-corrected references.

Layout:
    reference/<meeting>.txt                 hand-corrected transcript
    hypotheses/<system>/<meeting>.txt       one folder per system being compared

Usage:
    python3 score.py --ref reference --hyp hypotheses --glossary glossary.txt

Reports, per system: word error rate (WER), substitutions / deletions /
insertions, and how many glossary terms (names, products, carriers) survived.
"""
from __future__ import annotations

import argparse
import csv
import re
import sys
import unicodedata
from collections import Counter
from dataclasses import dataclass, field
from pathlib import Path

try:
    from rapidfuzz.distance import Levenshtein as _rf_lev
except ImportError:  # pragma: no cover - exercised only without rapidfuzz
    _rf_lev = None

try:
    from whisper_normalizer.english import EnglishTextNormalizer as _WhisperNorm
except ImportError:  # pragma: no cover
    _WhisperNorm = None

TEXT_SUFFIXES = {".txt", ".md", ".srt", ".vtt"}
FILLERS = {"um", "uh", "er", "erm", "hmm", "mm", "mhm", "uhhuh", "uh-huh", "mm-hmm"}

_TIMESTAMP = re.compile(r"\[?\(?\b\d{1,2}:\d{2}(?::\d{2})?(?:[.,]\d{1,3})?\b\)?\]?")
_SRT_ARROW = re.compile(r"-->")
_SPEAKER_LABEL = re.compile(r"^\s*(?:[A-Z][\w.'-]*|\d+)(?:\s+[\w.'-]+){0,3}\s*:\s+")
_BRACKET_NOTE = re.compile(r"\[[^\]]*\]|\([^)]*(?:laugh|inaudible|crosstalk|music|silence)[^)]*\)", re.I)


def strip_markup(raw: str, keep_speaker_labels: bool = False) -> str:
    """Remove timestamps, subtitle scaffolding and speaker labels from a transcript."""
    lines = []
    for line in raw.splitlines():
        line = line.strip()
        if not line or line.upper() == "WEBVTT" or line.isdigit() or _SRT_ARROW.search(line):
            continue
        line = _TIMESTAMP.sub(" ", line)
        line = _BRACKET_NOTE.sub(" ", line)
        if not keep_speaker_labels:
            line = _SPEAKER_LABEL.sub("", line)
        lines.append(line)
    return " ".join(lines)


def basic_normalize(text: str) -> str:
    """Lowercase, strip punctuation and fillers. Does not unify '25' with 'twenty five'."""
    text = unicodedata.normalize("NFKC", text).lower()
    text = text.replace("’", "'").replace("%", " percent ")
    text = re.sub(r"(?<=\d),(?=\d)", "", text)  # 1,200 -> 1200
    text = re.sub(r"[^\w\s'-]", " ", text)
    text = re.sub(r"(?<!\w)['-]+|['-]+(?!\w)", " ", text)
    return " ".join(w for w in text.split() if w not in FILLERS)


def make_normalizer(name: str):
    """Return (function, label). 'auto' prefers the Whisper normalizer when installed."""
    if name in ("auto", "whisper") and _WhisperNorm is not None:
        whisper = _WhisperNorm()
        return (lambda t: " ".join(whisper(t).split())), "whisper"
    if name == "whisper":
        sys.exit("whisper-normalizer is not installed. Run: pip install whisper-normalizer")
    return basic_normalize, "basic"


@dataclass
class Errors:
    ref_words: int = 0
    substitutions: int = 0
    deletions: int = 0
    insertions: int = 0

    @property
    def total(self) -> int:
        return self.substitutions + self.deletions + self.insertions

    @property
    def wer(self) -> float:
        return self.total / self.ref_words if self.ref_words else 0.0

    def add(self, other: "Errors") -> None:
        self.ref_words += other.ref_words
        self.substitutions += other.substitutions
        self.deletions += other.deletions
        self.insertions += other.insertions


def _editops_python(ref: list[str], hyp: list[str]) -> tuple[int, int, int]:
    """Pure-Python fallback. Slow on hour-long meetings; install rapidfuzz."""
    n, m = len(ref), len(hyp)
    dist = [[0] * (m + 1) for _ in range(n + 1)]
    for i in range(n + 1):
        dist[i][0] = i
    for j in range(m + 1):
        dist[0][j] = j
    for i in range(1, n + 1):
        row, prev, r = dist[i], dist[i - 1], ref[i - 1]
        for j in range(1, m + 1):
            row[j] = min(prev[j] + 1, row[j - 1] + 1, prev[j - 1] + (r != hyp[j - 1]))
    subs = dels = ins = 0
    i, j = n, m
    while i > 0 or j > 0:
        if i > 0 and j > 0 and dist[i][j] == dist[i - 1][j - 1] + (ref[i - 1] != hyp[j - 1]):
            subs += ref[i - 1] != hyp[j - 1]
            i, j = i - 1, j - 1
        elif i > 0 and dist[i][j] == dist[i - 1][j] + 1:
            dels += 1
            i -= 1
        else:
            ins += 1
            j -= 1
    return subs, dels, ins


def word_errors(ref_text: str, hyp_text: str) -> Errors:
    """Count word-level substitutions, deletions and insertions (already-normalized text)."""
    ref, hyp = ref_text.split(), hyp_text.split()
    if _rf_lev is not None:
        counts = Counter(op.tag for op in _rf_lev.editops(ref, hyp))
        subs, dels, ins = counts["replace"], counts["delete"], counts["insert"]
    else:
        subs, dels, ins = _editops_python(ref, hyp)
    return Errors(len(ref), subs, dels, ins)


@dataclass
class GlossaryResult:
    expected: int = 0
    found: int = 0
    missed: Counter = field(default_factory=Counter)

    @property
    def recall(self) -> float:
        return self.found / self.expected if self.expected else 1.0


def count_term(term: str, text: str) -> int:
    return len(re.findall(rf"(?<!\w){re.escape(term)}(?!\w)", text))


def glossary_recall(terms: list[str], ref_text: str, hyp_text: str, into: GlossaryResult) -> None:
    """A term counts as found once per time it appears in the reference, at most."""
    for term in terms:
        expected = count_term(term, ref_text)
        if not expected:
            continue
        found = min(expected, count_term(term, hyp_text))
        into.expected += expected
        into.found += found
        if found < expected:
            into.missed[term] += expected - found


def load_glossary(path: Path | None, normalize) -> list[str]:
    if path is None:
        return []
    terms = []
    for line in path.read_text(encoding="utf-8").splitlines():
        line = line.strip()
        if line and not line.startswith("#"):
            term = normalize(line)
            if term:
                terms.append(term)
    return sorted(set(terms))


def find_transcripts(folder: Path) -> dict[str, Path]:
    return {
        p.stem: p
        for p in sorted(folder.iterdir())
        if p.is_file() and p.suffix.lower() in TEXT_SUFFIXES and not p.name.startswith(".")
    }


def score(ref_dir: Path, hyp_dir: Path, glossary: Path | None, normalizer: str, keep_labels: bool):
    normalize, norm_label = make_normalizer(normalizer)
    terms = load_glossary(glossary, normalize)

    def load(path: Path) -> str:
        return normalize(strip_markup(path.read_text(encoding="utf-8", errors="replace"), keep_labels))

    references = {name: load(path) for name, path in find_transcripts(ref_dir).items()}
    if not references:
        sys.exit(f"No reference transcripts found in {ref_dir}")
    systems = [d for d in sorted(hyp_dir.iterdir()) if d.is_dir() and not d.name.startswith(".")]
    if not systems:
        sys.exit(f"No system folders found in {hyp_dir}")

    rows, summary = [], []
    for system in systems:
        hyps = find_transcripts(system)
        total, gloss = Errors(), GlossaryResult()
        scored, missing = 0, []
        for meeting, ref_text in references.items():
            if meeting not in hyps:
                missing.append(meeting)
                continue
            hyp_text = load(hyps[meeting])
            errors = word_errors(ref_text, hyp_text)
            meeting_gloss = GlossaryResult()
            glossary_recall(terms, ref_text, hyp_text, meeting_gloss)
            glossary_recall(terms, ref_text, hyp_text, gloss)
            total.add(errors)
            scored += 1
            rows.append({
                "system": system.name, "meeting": meeting, "ref_words": errors.ref_words,
                "wer_pct": round(errors.wer * 100, 2), "substitutions": errors.substitutions,
                "deletions": errors.deletions, "insertions": errors.insertions,
                "glossary_expected": meeting_gloss.expected, "glossary_found": meeting_gloss.found,
            })
        summary.append({"system": system.name, "meetings": scored, "errors": total,
                        "glossary": gloss, "missing": missing})
    summary.sort(key=lambda s: (s["meetings"] == 0, s["errors"].wer))
    return summary, rows, norm_label, bool(terms)


def print_report(summary, rows, norm_label: str, has_glossary: bool) -> None:
    print(f"Text normalizer: {norm_label}"
          + ("" if norm_label == "whisper" else "  (numbers as words vs digits count as errors)"))
    print()
    header = f"{'System':<24}{'Meetings':>9}{'Words':>8}{'WER %':>8}{'Sub':>6}{'Del':>6}{'Ins':>6}"
    if has_glossary:
        header += f"{'Glossary':>12}"
    print(header)
    print("-" * len(header))
    for s in summary:
        e, g = s["errors"], s["glossary"]
        if not s["meetings"]:
            print(f"{s['system']:<24}{0:>9}   no matching transcripts")
            continue
        line = (f"{s['system']:<24}{s['meetings']:>9}{e.ref_words:>8}{e.wer * 100:>8.2f}"
                f"{e.substitutions:>6}{e.deletions:>6}{e.insertions:>6}")
        if has_glossary:
            line += f"{f'{g.found}/{g.expected}':>12}"
        print(line)
    print()
    print("Per meeting (WER %):")
    for r in rows:
        print(f"  {r['system']:<24}{r['meeting']:<32}{r['wer_pct']:>7.2f}")
    for s in summary:
        if s["glossary"].missed:
            worst = ", ".join(f"{t} x{n}" for t, n in s["glossary"].missed.most_common(10))
            print(f"\nGlossary terms {s['system']} got wrong: {worst}")
        if s["missing"]:
            print(f"\nWarning: {s['system']} has no transcript for: {', '.join(s['missing'])}"
                  " (its totals cover fewer meetings, so compare with care)")


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--ref", type=Path, default=Path("reference"))
    parser.add_argument("--hyp", type=Path, default=Path("hypotheses"))
    parser.add_argument("--glossary", type=Path, help="one term per line: names, products, carriers")
    parser.add_argument("--normalizer", choices=["auto", "whisper", "basic"], default="auto")
    parser.add_argument("--keep-speaker-labels", action="store_true",
                        help="score 'Name:' prefixes as words instead of stripping them")
    parser.add_argument("--csv", type=Path, help="write the per-meeting rows to this CSV file")
    args = parser.parse_args(argv)

    for folder in (args.ref, args.hyp):
        if not folder.is_dir():
            sys.exit(f"Folder not found: {folder}")
    if _rf_lev is None:
        print("Note: rapidfuzz not installed; long meetings will score slowly.\n", file=sys.stderr)

    summary, rows, norm_label, has_glossary = score(
        args.ref, args.hyp, args.glossary, args.normalizer, args.keep_speaker_labels)
    print_report(summary, rows, norm_label, has_glossary)
    if args.csv and rows:
        with args.csv.open("w", newline="", encoding="utf-8") as fh:
            writer = csv.DictWriter(fh, fieldnames=list(rows[0]))
            writer.writeheader()
            writer.writerows(rows)
        print(f"\nWrote {args.csv}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
