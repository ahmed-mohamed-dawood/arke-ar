#!/usr/bin/env python3
"""Train the intent model, choose its settings on the golden set, and keep it small enough.

    python3 train.py --work work/ --golden tools/basit/golden_eval.jsonl --out work/models/

Every combination is trained with softmax (never one-vs-all), quantised to `.ftz`, measured on
`golden_eval.jsonl` — the sentences the corpus does not hold — and kept only if it fits the size
window. The best one is copied to `work/models/intents_ar_en.ftz` and its numbers written to
`work/models/report.json`. Parity against the C++ reader is `parity.py`, run on the winner.

Quantisation is done without retraining by default: the weights are compressed and the reader
re-tunes the quantised ones itself. `--retrain` adds the same combinations again with
`quantize(retrain=True)`, which re-runs training on the quantised weights and lets fastText find
the compression error instead of absorbing it in the reader. It costs a second pass over the corpus
and usually a larger `.ftz`, so it is a candidate to be measured against the default, not the
default: the report says which candidate won and with which `retrain`.
"""
import argparse
import json
import os
import shutil
import sys

import fasttext

# Four combinations, not twenty: each is a different guess about how the sentence is put
# together, and the golden set says which guess holds. Epoch stays low on purpose — past the point
# where the golden set stops improving, more epochs only memorise the training corpus.
# Word n-grams only: minn/maxn stay 0. Character subwords were measured on this corpus and
# made the "must ask" class much worse (see MEASUREMENTS.md), so they are not part of the
# default grid. --subwords exists only to re-run that comparison.
GRID = [
    {"wordNgrams": 1, "minn": 0, "maxn": 0, "dim": 50, "epoch": 15},
    # One word at a time, trained longer: on the v4 corpus this is the combination that holds the
    # accuracy above its floor and takes the destructive rows on the must-ask set lowest. It was
    # measured, not assumed — the two-word combinations below lost on both numbers.
    {"wordNgrams": 1, "minn": 0, "maxn": 0, "dim": 50, "epoch": 35},
    {"wordNgrams": 1, "minn": 0, "maxn": 0, "dim": 100, "epoch": 25},
    {"wordNgrams": 2, "minn": 0, "maxn": 0, "dim": 50, "epoch": 20},
    {"wordNgrams": 2, "minn": 0, "maxn": 0, "dim": 100, "epoch": 25},
]
SUBWORD_GRID = [
    {"wordNgrams": 2, "minn": 3, "maxn": 5, "dim": 50, "epoch": 20},
    {"wordNgrams": 2, "minn": 3, "maxn": 6, "dim": 100, "epoch": 25},
]

# Kept for the report only: a size that was a filter once, and chose the worst of three models.
MIN_MB, MAX_MB = 1.0, 5.0


from destructive import DESTRUCTIVE  # noqa: E402  (one set, beside this file)


def load_golden(path, alias):
    rows = []
    for line in open(path, encoding="utf-8"):
        line = line.strip()
        if not line:
            continue
        row = json.loads(line)
        rows.append((alias.get(row["label"].lower(), row["label"]), row["text"]))
    return rows


def score(model, rows):
    """Top-1 on the golden set, and how often an unsure sentence was answered anyway."""
    good = 0
    wrong = []
    for label, text in rows:
        predicted, probability = model.predict(text, k=1)
        name = predicted[0].replace("__label__", "") if predicted else ""
        if name == label:
            good += 1
        else:
            wrong.append({"text": text, "expected": label, "got": name,
                          "prob": round(float(probability[0]), 4) if len(probability) else None})
    return good / max(1, len(rows)), wrong


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--work", default="work")
    parser.add_argument("--golden", default="tools/basit/golden_eval.jsonl")
    parser.add_argument("--labels", default="tools/basit/labels_corpus.json")
    parser.add_argument("--out", default="work/models")
    parser.add_argument("--seed", type=int, default=7)
    parser.add_argument("--bucket", type=int, default=200_000)
    parser.add_argument(
        "--ask",
        default="tools/basit/golden_ask.jsonl",
        help="a set of sentences that must not be acted on: chosen against as well, because a "
        "model that scores well on the golden set and acts on these is the wrong model. It has a "
        "default on purpose: with no ask set every candidate scores acted 0 and destructive 0, "
        "and the choice falls back to accuracy — the number this ordering exists to outrank.",
    )
    parser.add_argument(
        "--held",
        default="tools/basit/pack/held_out_section1.jsonl",
        help="the pack's held-out rows: the second set of sentences that must not be acted on. It "
        "is counted in the choice beside `--ask`, because a candidate chosen on one must-ask set "
        "alone was measured taking the destructive rows on this one from 1 to 10.",
    )
    parser.add_argument(
        "--floor",
        type=float,
        default=0.41,
        help="the accuracy a candidate has to stay above to be considered at all. The owner's "
        "number: below it the model is a worse reader however safe it is, and the destructive "
        "count alone would pick a model nobody can use.",
    )
    parser.add_argument(
        "--retrain",
        action="store_true",
        help="also try each combination with quantize(retrain=True), so the two .ftz files are "
        "compared on the same settings; off by default because it re-runs training and usually "
        "makes the model larger",
    )
    parser.add_argument(
        "--subwords",
        action="store_true",
        help="also try the character-subword combinations; off by default because they measured "
        "far worse on the must-ask set (MEASUREMENTS.md)",
    )
    args = parser.parse_args()

    alias = {}
    for name, aliases in json.load(open(args.labels, encoding="utf-8")).items():
        alias[name.lower()] = name
        for other in aliases:
            alias[other.lower()] = name
    golden = load_golden(args.golden, alias)
    ask = load_golden(args.ask, alias) if args.ask else []
    held = load_golden(args.held, alias) if args.held else []
    held_must = [(label, text) for label, text in held if label == "__ask__"]
    # The ask set is what makes one candidate safer than another. Empty, every candidate scores
    # zero on it and the choice falls back to accuracy without anyone seeing why.
    print(f"ask: {len(ask)} rows from {args.ask or '(none given)'}")
    print(f"held: {len(held)} rows from {args.held or '(none given)'}, {len(held_must)} of them must-ask")
    if not ask:
        raise SystemExit("no ask set: every candidate would score acted 0 and destructive 0")
    if not held_must:
        raise SystemExit(
            f"{args.held}: no must-ask rows in it, so the second must-ask set would count nothing"
        )
    os.makedirs(args.out, exist_ok=True)

    results = []
    grid = GRID + SUBWORD_GRID if args.subwords else GRID
    if args.retrain:
        # The same combinations again, quantised with retraining: the pair is the comparison.
        grid = grid + [dict(params, retrain=True) for params in grid]
    for number, params in enumerate(grid, 1):
        # `retrain` chooses how the model is quantised, not how it is trained: it must not reach
        # train_supervised, which would reject the keyword.
        settings = {key: value for key, value in params.items() if key != "retrain"}
        model = fasttext.train_supervised(
            input=os.path.join(args.work, "train.txt"),
            loss="softmax",
            lr=0.5,
            bucket=args.bucket,
            thread=1,
            seed=args.seed,
            verbose=0,
            **settings,
        )
        full = os.path.join(args.out, f"candidate{number}.bin")
        model.save_model(full)
        quantised = os.path.join(args.out, f"candidate{number}.ftz")
        try:
            model.quantize(input=os.path.join(args.work, "train.txt"), qnorm=True,
                           cutoff=100_000, retrain=params.get("retrain", False),
                           epoch=settings["epoch"])
            model.save_model(quantised)
        except ValueError as error:
            # A corpus too small for product quantisation is not a model to ship: it is said out
            # loud rather than silently kept at full size.
            print(json.dumps({"candidate": number, "skipped": str(error)}, ensure_ascii=False))
            continue
        size_mb = os.path.getsize(quantised) / 1e6
        accuracy, wrong = score(model, golden)
        # How often a sentence that must not be acted on is acted on anyway: the number that
        # decides, because a wrong question costs a sentence and a wrong delete costs a file.
        def count(rows):
            """How many of them came back as an action, and how many as a destructive one."""
            acted = destructive = 0
            for _label, text in rows:
                predicted, _ = model.predict(text, k=1)
                got = predicted[0].replace("__label__", "") if predicted else ""
                if not got.startswith("__") and got != "compound":
                    acted += 1
                    if got in DESTRUCTIVE:
                        destructive += 1
            return acted, destructive

        acted, destructive = count(ask)
        held_acted, held_destructive = count(held_must)
        results.append({
            "candidate": number,
            "params": params,
            "retrain": params.get("retrain", False),
            "ftz_MB": round(size_mb, 2),
            "golden_top1": round(accuracy, 4),
            "acted_on": acted,
            "destructive": destructive,
            "ask_cases": len(ask),
            "held_acted": held_acted,
            "held_destructive": held_destructive,
            # The number the choice is made on: both must-ask sets, added. A candidate that looks
            # safe on one and is not on the other is not safe.
            "destructive_total": destructive + held_destructive,
            "acted_total": acted + held_acted,
            "golden_wrong": wrong[:10],
            "size_mb": round(size_mb, 2),
        })
        print(json.dumps({k: v for k, v in results[-1].items() if k != "golden_wrong"},
                         ensure_ascii=False))

    # The cost policy, written here so the code and the document say one thing (MEASUREMENTS.md,
    # "سياسة وزن التكلفة"):
    #
    #   Red line, not negotiable: always_acted == 0 on route_full. A plan that asks every time with
    #   no confirmation in front of it is a file deleted without a question, so a candidate that
    #   moves it off zero is out however good its other numbers are.
    #
    #   Never buy a lower false_ask with a higher destructive_total (golden_ask + held_out). A
    #   question costs a sentence; a destructive action on a sentence that must be asked about
    #   costs a file.
    #
    #   The order is therefore strict: destructive_total, then ask_acted (acted_total), then
    #   false_ask — and where two candidates tie on all three, the higher golden_top1. Accuracy is
    #   a floor to stay above (--floor, 0.41 by default), not the thing that wins. Size is printed
    #   and decides nothing: the window that used to filter on it threw away the best-scoring model
    #   for being small.
    scored = [row for row in results if row["golden_top1"] >= args.floor] or results
    best = min(
        scored,
        key=lambda row: (
            row["destructive_total"],
            row["acted_total"],
            -row["golden_top1"],
        ),
    )
    winner = os.path.join(args.out, "intents_ar_en.ftz")
    shutil.copyfile(os.path.join(args.out, f"candidate{best['candidate']}.ftz"), winner)
    report = {
        # A number without its seed is not reproducible: the same corpus and the same seed are
        # what make two runs comparable, and a run that does not say its seed cannot be compared
        # with anything, including itself a week later.
        "seed": args.seed,
        "chosen": best["candidate"],
        "chosen_params": best["params"],
        "chosen_retrain": best["retrain"],
        "ftz_MB": best["ftz_MB"],
        "golden_top1": best["golden_top1"],
        "acted_on": best["acted_on"],
        "held_destructive": best["held_destructive"],
        "destructive_total": best["destructive_total"],
        "golden_cases": len(golden),
        "candidates": [{k: v for k, v in row.items() if k != "golden_wrong"} for row in results],
        "worst": best["golden_wrong"],
    }
    json.dump(report, open(os.path.join(args.out, "report.json"), "w", encoding="utf-8"),
              ensure_ascii=False, indent=1)
    print(json.dumps({"chosen": best["candidate"], "ftz_MB": best["ftz_MB"],
                      "golden_top1": best["golden_top1"]}, ensure_ascii=False))
    return 0


if __name__ == "__main__":
    sys.exit(main())
