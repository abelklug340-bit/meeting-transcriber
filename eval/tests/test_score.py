import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
import score  # noqa: E402


class StripMarkupTests(unittest.TestCase):
    def test_removes_timestamps_and_speaker_labels(self):
        raw = "[00:01:23] Dana Lee: Hello there.\n0:15 Speaker 2: Hi, Dana."
        self.assertEqual(score.strip_markup(raw).split(), ["Hello", "there.", "Hi,", "Dana."])

    def test_keeps_labels_when_asked(self):
        self.assertIn("Dana:", score.strip_markup("Dana: Hello", keep_speaker_labels=True))

    def test_srt_scaffolding_dropped(self):
        raw = "1\n00:00:01,000 --> 00:00:03,000\nHello there\n\n2\n00:00:03,500 --> 00:00:05,000\nGoodbye"
        self.assertEqual(score.strip_markup(raw), "Hello there Goodbye")

    def test_colon_mid_sentence_is_not_a_label(self):
        self.assertEqual(score.strip_markup("we agreed on this: ship Friday"),
                         "we agreed on this: ship Friday")


class NormalizeTests(unittest.TestCase):
    def test_basic(self):
        self.assertEqual(score.basic_normalize("Um, it's $1,200 — that's 5%!"),
                         "it's 1200 that's 5 percent")


class WordErrorTests(unittest.TestCase):
    def test_identical(self):
        e = score.word_errors("a b c d", "a b c d")
        self.assertEqual((e.total, e.wer), (0, 0.0))

    def test_one_of_each(self):
        e = score.word_errors("the quick brown fox jumps over", "the quack brown jumps over now")
        self.assertEqual((e.substitutions, e.deletions, e.insertions), (1, 1, 1))
        self.assertAlmostEqual(e.wer, 3 / 6)

    def test_python_fallback_agrees(self):
        ref = "we will send the policy documents on friday morning".split()
        hyp = "we send the policy document on on friday".split()
        fast = score.word_errors(" ".join(ref), " ".join(hyp))
        self.assertEqual(sum(score._editops_python(ref, hyp)), fast.total)

    def test_empty_hypothesis(self):
        e = score.word_errors("a b c", "")
        self.assertEqual((e.deletions, e.wer), (3, 1.0))


class GlossaryTests(unittest.TestCase):
    def test_counts_and_misses(self):
        result = score.GlossaryResult()
        score.glossary_recall(["mutual of omaha", "aetna"],
                              "aetna and mutual of omaha then aetna again",
                              "etna and mutual of omaha then aetna again", result)
        self.assertEqual((result.expected, result.found), (3, 2))
        self.assertEqual(result.missed["aetna"], 1)

    def test_whole_words_only(self):
        self.assertEqual(score.count_term("ann", "annual plan for ann"), 1)


class EndToEndTests(unittest.TestCase):
    def test_ranks_better_system_first_and_flags_missing(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "ref").mkdir()
            (root / "hyp" / "good").mkdir(parents=True)
            (root / "hyp" / "bad").mkdir(parents=True)
            (root / "ref" / "m1.txt").write_text("Dana: The Aetna quote is ready.")
            (root / "ref" / "m2.txt").write_text("We meet again on Tuesday.")
            (root / "hyp" / "good" / "m1.txt").write_text("[00:01] Speaker 1: the Aetna quote is ready")
            (root / "hyp" / "good" / "m2.txt").write_text("We meet again on Tuesday")
            (root / "hyp" / "bad" / "m1.txt").write_text("the Etna coat is ready")
            (root / "glossary.txt").write_text("# carriers\nAetna\n")
            summary, rows, _, has_glossary = score.score(
                root / "ref", root / "hyp", root / "glossary.txt", "basic", False)
        self.assertTrue(has_glossary)
        self.assertEqual([s["system"] for s in summary], ["good", "bad"])
        self.assertEqual(summary[0]["errors"].total, 0)
        self.assertEqual(summary[1]["errors"].substitutions, 2)
        self.assertEqual(summary[1]["glossary"].found, 0)
        self.assertEqual(summary[1]["missing"], ["m2"])
        self.assertEqual(len(rows), 3)


if __name__ == "__main__":
    unittest.main()
