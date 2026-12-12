#!/usr/bin/env python3
"""Compares SpOken's two speech models, Fast and Accurate, on public clips.

Needs:  pip install "onnx-asr[cpu]" pyarrow soundfile whisper-normalizer rapidfuzz
Data:   a LibriSpeech parquet file (audio + text columns), for example
        test.clean or test.other from the openslr/librispeech_asr dataset.
Models: the folder holding the Parakeet TDT 0.6b v3 ONNX files, the same
        files the app downloads (int8 = Fast, full size = Accurate).

    python3 eval/recognition/bench.py --models MODEL_DIR --data clean.parquet --clips 200

Prints word error rate (lower is better) and how many seconds of work each
minute of speech takes on this machine. Read aloud books are a stand-in for
dictation, not the same thing: use it to compare the two models, not to
predict accuracy on your own voice.
"""
from __future__ import annotations

import argparse
import io
import sys
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
from score import make_normalizer, word_errors  # noqa: E402


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--models", type=Path, required=True)
    parser.add_argument("--data", type=Path, required=True, nargs="+")
    parser.add_argument("--clips", type=int, default=200, help="clips per data file, spread evenly through it")
    parser.add_argument("--only", choices=["fast", "accurate"])
    args = parser.parse_args()

    import onnx_asr
    import pyarrow.parquet as pq
    import soundfile as sf

    normalize, _ = make_normalizer("auto")
    tiers = [("fast", "int8"), ("accurate", None)]
    for label, quantization in tiers:
        if args.only and args.only != label:
            continue
        model = onnx_asr.load_model("nemo-parakeet-tdt-0.6b-v3", str(args.models), quantization=quantization)
        for data in args.data:
            table = pq.read_table(data, columns=["audio", "text"]).to_pylist()
            step = max(1, len(table) // args.clips)
            rows = table[::step][: args.clips]
            errors = words = 0
            audio_seconds = work_seconds = 0.0
            for row in rows:
                wave, rate = sf.read(io.BytesIO(row["audio"]["bytes"]), dtype="float32")
                start = time.time()
                heard = model.recognize(wave, sample_rate=rate)
                work_seconds += time.time() - start
                audio_seconds += len(wave) / rate
                result = word_errors(normalize(row["text"]), normalize(heard))
                errors += result.substitutions + result.deletions + result.insertions
                words += result.ref_words
            print(
                f"{label:9} {data.stem:8} clips {len(rows):4}  word errors {100 * errors / max(words, 1):5.2f}%  "
                f"{60 * work_seconds / audio_seconds:5.1f} s of work per minute of speech",
                flush=True,
            )
    return 0


if __name__ == "__main__":
    sys.exit(main())
