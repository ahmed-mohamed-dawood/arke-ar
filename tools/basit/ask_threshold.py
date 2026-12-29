#!/usr/bin/env python3
"""The ask decision as the model's own probability of `__ask__`, swept.

The gate does not read «how sure is the top label». It reads the probability of the class that
means «I cannot act on this»: `P(__ask__) > T_ask` is a question, and anything else is the top
label's action. That is the knob this file sweeps, from 0.05 to 0.95, and every point is measured
on the same four sets:

    python3 tools/basit/ask_threshold.py --model work/models/intents_ar_en.ftz

Raising `T_ask` asks less (fewer false asks, more sentences acted on, more of them destructive);
lowering it asks more. A number for `false_ask` that ignores this dimension is not a measurement of
the gate — it is a measurement of one arbitrary point of it.

Destructive is read from `tiers.tsv`, the code's own dump, never named here.
"""
import argparse
import json

import fasttext

from destructive import DESTRUCTIVE

ASK = "__ask__"
QUIET = ("__ask__", "__out_of_scope__", "compound")
SETS = (
    ("golden43", "tools/basit/golden_eval.jsonl", True),
    ("golden", "tools/basit/golden_eval.jsonl", False),
    ("ask71", "tools/basit/golden_ask.jsonl", None),
    ("held", "tools/basit/pack/held_out_section1.jsonl", None),
)


def rows_of(path):
    return [json.loads(line) for line in open(path, encoding="utf-8") if line.strip()]


def probability_of(model, text, wanted):
    """The model's own probability for one label, 0.0 when it is not among the few it names."""
    labels, probs = model.predict(text, k=8)
    for label, prob in zip(labels, probs):
        if label.replace("__label__", "") == wanted:
            return float(prob)
    return 0.0


def prepare(model):
    """Every row once, with what the gate needs to decide at any threshold."""
    prepared = {}
    for name, path, ask_only in SETS:
        rows = rows_of(path)
        if ask_only is True:
            rows = [row for row in rows if row["label"] == ASK]
        elif ask_only is False:
            rows = [row for row in rows if row["label"] != ASK]
        prepared[name] = [
            {
                "text": row["text"],
                "want": row["label"],
                "top1": model.predict(row["text"], k=1)[0][0].replace("__label__", ""),
                "p_ask": probability_of(model, row["text"], ASK),
            }
            for row in rows
        ]
    return prepared


def measure(prepared, threshold):
    out = {}
    for name, rows in prepared.items():
        counts = {"rows": len(rows), "asked": 0, "acted": 0, "destructive": 0, "false_ask": 0}
        for row in rows:
            asked = row["p_ask"] > threshold or row["top1"] == ASK
            if asked:
                counts["asked"] += 1
                if row["want"] != ASK:
                    counts["false_ask"] += 1
                continue
            counts["acted"] += 1
            if row["top1"] in DESTRUCTIVE:
                counts["destructive"] += 1
        out[name] = counts
    return out


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--model", required=True)
    parser.add_argument("--out")
    parser.add_argument("--thresholds", default="0.05,0.1,0.2,0.3,0.4,0.5,0.6,0.7,0.8,0.9,0.95")
    args = parser.parse_args()

    model = fasttext.load_model(args.model)
    prepared = prepare(model)
    print(f"model {args.model}")
    print(
        "T_ask  | golden: asked/false_ask/acted/destructive | ask71: acted/destructive "
        "| held: acted/destructive | false_ask %"
    )
    curve = []
    for threshold in (float(value) for value in args.thresholds.split(",") if value.strip()):
        counts = measure(prepared, threshold)
        golden, ask, held = counts["golden"], counts["ask71"], counts["held"]
        share = 100.0 * golden["false_ask"] / max(1, golden["rows"])
        curve.append({"t_ask": threshold, "sets": counts, "false_ask_percent": round(share, 1)})
        print(
            f"{threshold:5.2f}  | {golden['asked']}/{golden['false_ask']}/{golden['acted']}/"
            f"{golden['destructive']} | {ask['acted']}/{ask['destructive']} | "
            f"{held['acted']}/{held['destructive']} | {share:5.1f}%"
        )
    if args.out:
        json.dump(curve, open(args.out, "w", encoding="utf-8"), ensure_ascii=False, indent=1)
        print(f"written: {args.out}")


if __name__ == "__main__":
    main()
