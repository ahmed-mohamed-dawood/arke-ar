#!/usr/bin/env python3
"""The ask decision, one threshold per family instead of one for everything.

A single `T_ask` is a compromise between families that ask differently: the model over-asks on
`trash` and `move` long before it over-asks on `count`, so one number either asks too much
everywhere or too little where it matters. This tunes a threshold per family — the family is the
label the model's own top answer names, because that is what the gate sees at run time — and
measures the result on the sets nobody tuned on.

    python3 tools/basit/family_thresholds.py \
        --model work7/models/intents_ar_en.ftz \
        --tune work7/valid.txt \
        --out work7/family_thresholds.json

The tuning set is the corpus's own validation split, never an evaluation set: a threshold fitted on
`golden_eval` or on the pack would be a number learned by heart. Each family's threshold is the one
that costs least on the tuning rows, with a destructive row costing ten false asks — the same
weight `MEASUREMENTS.md` reports, and the owner's to change.

Destructive is read from `tiers.tsv`, the code's own dump.
"""
import argparse
import collections
import json

import fasttext

from destructive import DESTRUCTIVE

ASK = "__ask__"
FALLBACK = 0.5
# A family with fewer rows than this is not given a threshold of its own: a threshold fitted on
# three rows is a coincidence with a decimal point.
MIN_ROWS = 8
GRID = [round(0.05 * step, 2) for step in range(0, 20)]


def read_valid(path):
    """`__label__<label> <text>` lines, as `prep_intents.py` writes them."""
    rows = []
    for line in open(path, encoding="utf-8"):
        line = line.rstrip("\n")
        if not line:
            continue
        label, _, text = line.partition(" ")
        rows.append({"want": label.replace("__label__", ""), "text": text})
    return rows


def read_jsonl(path):
    """A set as `{"want", "text"}`, whatever its own file calls the label."""
    rows = []
    for line in open(path, encoding="utf-8"):
        if not line.strip():
            continue
        row = json.loads(line)
        rows.append({"want": row.get("label", row.get("want", "")), "text": row["text"]})
    return rows


def prepare(model, rows):
    out = []
    for row in rows:
        labels, probs = model.predict(row["text"], k=8)
        top = labels[0].replace("__label__", "") if labels else ""
        p_ask = next(
            (float(prob) for label, prob in zip(labels, probs)
             if label.replace("__label__", "") == ASK),
            0.0,
        )
        out.append({"want": row["want"], "text": row["text"], "top1": top, "p_ask": p_ask})
    return out


def cost(rows, threshold):
    """What this threshold costs on these rows: a destructive row ten, a false ask one."""
    destructive = false_ask = 0
    for row in rows:
        asked = row["p_ask"] > threshold or row["top1"] == ASK
        if asked:
            if row["want"] != ASK:
                false_ask += 1
        elif row["top1"] in DESTRUCTIVE:
            destructive += 1
    return 10 * destructive + false_ask, destructive, false_ask


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--model", required=True)
    parser.add_argument("--tune", default="work7/valid.txt")
    parser.add_argument("--out", default="work7/family_thresholds.json")
    parser.add_argument(
        "--eval",
        nargs="+",
        default=["tools/basit/golden_eval.jsonl", "tools/basit/golden_ask.jsonl",
                 "tools/basit/pack/held_out_section1.jsonl"],
    )
    args = parser.parse_args()

    model = fasttext.load_model(args.model)
    tuned = prepare(model, read_valid(args.tune))
    by_family = collections.defaultdict(list)
    for row in tuned:
        by_family[row["top1"]].append(row)

    thresholds = {}
    print(f"tuning rows {len(tuned)} from {args.tune}")
    print("family            rows  threshold  destructive  false_ask")
    for family, rows in sorted(by_family.items(), key=lambda kv: -len(kv[1])):
        best = min(
            ((cost(rows, threshold), threshold) for threshold in GRID),
            key=lambda pair: (pair[0][0], -pair[1]),
        )
        (total, destructive, false_ask), threshold = best
        # A family with too few rows to decide one is left on the fallback, and says so.
        if len(rows) < MIN_ROWS:
            threshold = FALLBACK
            (total, destructive, false_ask), _ = cost(rows, threshold), None
        thresholds[family] = threshold
        print(f"{family:<17} {len(rows):>4}  {threshold:>9.2f}  {destructive:>11}  {false_ask:>9}")

    print("\nmeasured with these thresholds (a family with no threshold uses the fallback):")

    def measure(rows, per_family):
        counts = {"rows": len(rows), "asked": 0, "false_ask": 0, "acted": 0, "destructive": 0}
        for row in rows:
            threshold = per_family.get(row["top1"], FALLBACK) if per_family else FALLBACK
            asked = row["p_ask"] > threshold or row["top1"] == ASK
            if asked:
                counts["asked"] += 1
                if row["want"] != ASK:
                    counts["false_ask"] += 1
                continue
            counts["acted"] += 1
            if row["top1"] in DESTRUCTIVE:
                counts["destructive"] += 1
        return counts

    report = {"thresholds": thresholds, "fallback": FALLBACK, "sets": {}}
    for path in args.eval:
        prepared = prepare(model, read_jsonl(path))
        clear = [row for row in prepared if row["want"] != ASK]
        must = [row for row in prepared if row["want"] == ASK]
        flat = measure(prepared, None)
        family = measure(prepared, thresholds)
        share = 100.0 * family["false_ask"] / max(1, len(clear))
        report["sets"][path] = {
            "rows": len(prepared),
            "clear": len(clear),
            "must_ask": len(must),
            "flat": flat,
            "per_family": family,
            "false_ask_percent": round(share, 1),
        }
        print(
            f"  {path}: flat false_ask {flat['false_ask']}/{len(clear)} destructive {flat['destructive']}"
            f" | per-family false_ask {family['false_ask']}/{len(clear)} ({share:.1f}%)"
            f" destructive {family['destructive']}"
        )

    json.dump(report, open(args.out, "w", encoding="utf-8"), ensure_ascii=False, indent=1)
    print(f"\nwritten: {args.out}")


if __name__ == "__main__":
    main()
