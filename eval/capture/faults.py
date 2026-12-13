#!/usr/bin/env python3
"""Which microphone faults make the speech model drop word endings?

Takes clean recordings of someone reading a passage, damages them the way a
faulty capture path could, and counts how often chosen words survive. The
recordings are cut into the same pieces the app cuts them into, so a fault can
be placed where the app is busiest: the seconds right after it starts
transcribing the first piece while the speaker is still talking.

    python eval/capture/faults.py --model MODEL_DIR --recordings WAV_DIR \
        --watch walked,picked,liked

`--deep` swaps the quick survey for the closer look: regular loss while the
app is busy (from a tenth to half of the audio), single holes of 100 to 400
ms, and a finer sweep of noise. `--texts FILE` also saves what the model
wrote each time, which shows whether a fault produces the same wrong words
a person saw, or different ones.

Recordings are never part of this repository, and neither is a `--texts`
file made from them. Needs onnx-asr, numpy and
soundfile (see eval/requirements.txt).
"""
import argparse
import glob
import json
import os
import re
import sys

import numpy as np

EARLY_MIN_S, EARLY_MAX_S, SHORT_TAIL_S, POLL_S = 10.0, 20.0, 3.0, 0.3


def pause_cut(samples, rate, min_s, max_s):
    """Port of spoken_input::sound::pause_cut."""
    frame = rate // 50
    first = int(min_s * rate) // frame
    n = len(samples) // frame
    if n <= first:
        return None
    levels = np.sqrt((samples[: n * frame].reshape(n, frame) ** 2).mean(axis=1))
    loud = np.sort(levels)[n * 9 // 10]
    quiet = max(loud * 0.15, 0.002)
    run_end = n
    while run_end > first:
        if levels[run_end - 1] >= quiet:
            run_end -= 1
            continue
        run_start = run_end - 1
        while run_start > first and levels[run_start - 1] < quiet:
            run_start -= 1
        if run_end - run_start >= 15:
            return (run_start + run_end) // 2 * frame
        run_end = run_start
    if len(samples) < max_s * rate:
        return None
    start = max(n - 200, first)
    return (start + int(np.argmin(levels[start:]))) * frame + frame // 2


def app_cuts(wave, rate):
    """Where the app cuts, and the moment its poll notices each cut."""
    start, t, cuts = 0, 0, []
    while t < len(wave):
        t = min(len(wave), t + int(POLL_S * rate))
        cut = pause_cut(wave[start:t], rate, EARLY_MIN_S, EARLY_MAX_S)
        if cut:
            cuts.append((start + cut, t))
            start += cut
    return cuts


def app_pieces(wave, rate, cut_points):
    edges = [0] + list(cut_points) + [len(wave)]
    spans = [(a, b) for a, b in zip(edges, edges[1:]) if b > a]
    if len(spans) > 1 and spans[-1][1] - spans[-1][0] < SHORT_TAIL_S * rate:
        last = spans.pop()
        spans[-1] = (spans[-1][0], last[1])
    return spans


# --- faults -----------------------------------------------------------------

def drop(wave, rate, spans):
    """Remove stretches of audio, as a capture buffer that overflowed would."""
    keep = np.ones(len(wave), dtype=bool)
    for start_s, length_s in spans:
        a = int(start_s * rate)
        keep[a : a + int(length_s * rate)] = False
    return wave[keep]


def busy_drops(rng, start_s, window_s, per_second, chunk_ms):
    count = max(1, int(round(per_second * window_s)))
    return [(start_s + float(rng.uniform(0, window_s)), chunk_ms / 1000.0) for _ in range(count)]


def comb(wave, delay):
    """Two microphones averaged, the second hearing the voice `delay` samples later."""
    late = np.concatenate([np.zeros(delay, dtype=wave.dtype), wave[:-delay]])
    return (wave + late) / 2


def quiet(wave, rng, gain_db, noise_dbfs):
    noise = rng.standard_normal(len(wave)).astype(np.float32) * 10 ** (noise_dbfs / 20)
    return wave * 10 ** (gain_db / 20) + noise


def clip(wave, gain_db):
    return np.clip(wave * 10 ** (gain_db / 20), -1.0, 1.0)


def lowpass(wave, rate, hertz):
    spectrum = np.fft.rfft(wave)
    spectrum[int(hertz * len(wave) / rate) :] = 0
    return np.fft.irfft(spectrum, len(wave)).astype(np.float32)


# --- scoring ----------------------------------------------------------------

def words(text):
    return re.findall(r"[a-z0-9']+", text.lower())


def changed(reference, heard):
    """How many of the reference's words are missing or different."""
    import difflib

    a, b = words(reference), words(heard)
    same = sum(block.size for block in difflib.SequenceMatcher(None, a, b, autojunk=False).get_matching_blocks())
    return len(a) - same


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    parser.add_argument("--model", required=True, help="folder with the Parakeet ONNX files")
    parser.add_argument("--recordings", required=True, help="folder of WAV files (kept private)")
    parser.add_argument("--watch", required=True, help="comma-separated words whose survival is counted")
    parser.add_argument("--quality", default="both", choices=["fast", "accurate", "both"])
    parser.add_argument("--seeds", type=int, default=6)
    parser.add_argument("--only", default="", help="only recordings whose name contains this")
    parser.add_argument("--out", default="")
    parser.add_argument("--deep", action="store_true", help="heavier and regular loss, single holes, a finer noise sweep")
    parser.add_argument("--texts", default="", help="also save what the model wrote for every run (keep it private)")
    args = parser.parse_args()

    import onnx_asr
    import soundfile as sf

    watch = [w.strip().lower() for w in args.watch.split(",") if w.strip()]
    paths = [p for p in sorted(glob.glob(os.path.join(args.recordings, "*.wav"))) if args.only in os.path.basename(p)]
    if not paths:
        sys.exit("No recordings found")

    qualities = {"fast": [("fast", "int8")], "accurate": [("accurate", None)], "both": [("fast", "int8"), ("accurate", None)]}[args.quality]
    report = {}
    for label, quantization in qualities:
        model = onnx_asr.load_model("nemo-parakeet-tdt-0.6b-v3", args.model, quantization=quantization)

        def hear(wave, rate, spans):
            return " ".join(model.recognize(wave[a:b], sample_rate=rate) for a, b in spans)

        tally = {}  # fault -> word -> [kept, trials]; and "_changed" -> [words changed, trials]
        written = {}  # fault -> everything the model wrote under it

        def record(fault, clean_text, heard, present):
            written.setdefault(fault, []).append(heard)
            row = tally.setdefault(fault, {})
            got = set(words(heard))
            for word in present:
                kept = row.setdefault(word, [0, 0])
                kept[0] += word in got
                kept[1] += 1
            total = row.setdefault("_changed", [0, 0])
            total[0] += changed(clean_text, heard)
            total[1] += 1

        for path in paths:
            wave, rate = sf.read(path, dtype="float32")
            if wave.ndim > 1:
                wave = wave.mean(axis=1)
            name = os.path.basename(path)[:-4]
            cuts = app_cuts(wave, rate)
            spans = app_pieces(wave, rate, [c for c, _ in cuts])
            clean = hear(wave, rate, spans)
            present = [w for w in watch if w in set(words(clean))]
            print(f"[{label}] {name}: {len(wave)/rate:.1f} s, cut at {[round(c/rate, 1) for c, _ in cuts]}, watching {present}", flush=True)
            if not present:
                continue
            record("clean", clean, clean, present)

            def after_fault(damaged, removed_before_cut=0):
                # Cut points come from the clean audio; nothing is removed before them.
                return hear(damaged, rate, app_pieces(damaged, rate, [c for c, _ in cuts]))

            if args.deep:
                seeds = min(args.seeds, 3)
                if cuts:
                    noticed = cuts[0][1] / rate
                    # Loss at a steady rhythm, as a starved audio thread would lose it.
                    for window in (1.0, 3.0):
                        for every_ms, lose_ms in ((100, 10), (50, 10), (40, 10), (30, 10), (20, 10), (100, 50), (200, 100), (500, 250)):
                            holes = [(noticed + k * every_ms / 1000.0, lose_ms / 1000.0) for k in range(int(window * 1000 / every_ms))]
                            fault = f"busy {window:.0f} s: lose {lose_ms} ms of every {every_ms} ms ({100 * lose_ms // every_ms}%)"
                            record(fault, clean, after_fault(drop(wave, rate, holes)), present)
                    for hole_ms in (100, 200, 400):
                        for offset in (0.2, 0.5, 2.0, 2.4):
                            damaged = drop(wave, rate, [(noticed + offset, hole_ms / 1000.0)])
                            record(f"one hole of {hole_ms} ms", clean, after_fault(damaged), present)
                for gain_db in (-20, -22, -24, -26, -28):
                    for seed in range(seeds):
                        damaged = quiet(wave, np.random.default_rng(seed), gain_db, -60)
                        record(f"quiet: {gain_db} dB over a -60 dB hiss", clean, after_fault(damaged), present)
                for noise_dbfs in (-50, -45, -40, -35):
                    for seed in range(seeds):
                        damaged = quiet(wave, np.random.default_rng(seed), 0, noise_dbfs)
                        record(f"hiss at {noise_dbfs} dBFS under the voice as recorded", clean, after_fault(damaged), present)
                continue

            # Audio lost while the app is busy with the first piece. With no
            # cut (a short dictation) there is no busy stretch to test.
            if cuts:
                noticed = cuts[0][1] / rate
                for window in (0.5, 1.0, 2.0, 3.0):
                    for per_second, chunk_ms in ((2, 10), (5, 10), (2, 30), (5, 30), (10, 10)):
                        fault = f"lost while busy: {window:.1f} s window, {per_second}/s x {chunk_ms} ms"
                        for seed in range(args.seeds):
                            rng = np.random.default_rng(seed * 1000 + int(window * 10) + per_second + chunk_ms)
                            damaged = drop(wave, rate, busy_drops(rng, noticed, window, per_second, chunk_ms))
                            record(fault, clean, after_fault(damaged), present)
            # The same amount of loss spread over the whole recording.
            for per_second, chunk_ms in ((1, 10), (3, 10), (1, 30)):
                fault = f"lost anywhere: {per_second}/s x {chunk_ms} ms"
                for seed in range(args.seeds):
                    rng = np.random.default_rng(7000 + seed * 100 + per_second + chunk_ms)
                    damaged = drop(wave, rate, busy_drops(rng, 0.0, len(wave) / rate - 0.1, per_second, chunk_ms))
                    record(fault, clean, after_fault(damaged), present)
            for delay in (2, 4, 7, 10, 14):
                record(f"two microphones averaged, {delay / rate * 1e6:.0f} us apart", clean, after_fault(comb(wave, delay)), present)
            for gain_db, noise_dbfs in ((-20, -60), (-30, -60), (-40, -60)):
                rng = np.random.default_rng(5)
                record(f"quiet: {gain_db} dB over a {noise_dbfs} dB hiss", clean, after_fault(quiet(wave, rng, gain_db, noise_dbfs)), present)
            for gain_db in (12, 24):
                record(f"clipping: {gain_db} dB too loud", clean, after_fault(clip(wave, gain_db)), present)
            for hertz in (3400, 7000):
                record(f"narrow band: nothing above {hertz} Hz", clean, after_fault(lowpass(wave, rate, hertz)), present)

        report[label] = tally
        if args.texts:
            root, extension = os.path.splitext(args.texts)
            with open(f"{root}-{label}{extension or '.json'}", "w", encoding="utf-8") as handle:
                json.dump(written, handle, indent=1)
        print(f"\n== {label} ==")
        columns = [w for w in watch if any(w in row for row in tally.values())]
        print(f"{'fault':58s} " + " ".join(f"{w:>12s}" for w in columns) + "  words changed")
        for fault, row in tally.items():
            cells = " ".join(f"{(str(row[w][0]) + '/' + str(row[w][1])) if w in row else '-':>12s}" for w in columns)
            print(f"{fault:58s} {cells}  {row['_changed'][0] / max(1, row['_changed'][1]):.1f}")
        print(flush=True)
    if args.out:
        with open(args.out, "w", encoding="utf-8") as handle:
            json.dump(report, handle, indent=1)


if __name__ == "__main__":
    main()
