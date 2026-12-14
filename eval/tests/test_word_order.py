from pathlib import Path
import importlib.util


def test_strict_judgment_rejects_reversed_roles():
    path = Path(__file__).resolve().parents[1] / "dictation" / "bench.py"
    spec = importlib.util.spec_from_file_location("dictation_bench", path)
    bench = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(bench)
    assert bench.judge("Alex called Sam.", "Alex called Sam.", "Sam called Alex.")[0] == "reordered"
