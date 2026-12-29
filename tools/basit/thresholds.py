#!/usr/bin/env python3
"""The ask threshold as a curve, not a number.

A model's top-1 label is one number; the gate can also read how sure it is. Two knobs:

  --confidence T   the top label below T is treated as «اسأل», whatever it says
  --margin M       a top label less than M above the second is treated as «اسأل»

Both are swept, and every point of the sweep is measured on the same four sets, so the trade is
read rather than guessed: a higher threshold asks more questions (a cost in `false_ask`) and acts
on fewer sentences that must be asked about (a cost in `destructive`). The two directions are not
the same size, which is the whole reason the curve exists.

    python3 tools/basit/thresholds.py --predictions work/predictions.jsonl --out work/thresholds.json

What is destructive is not named here: it is read from `tiers.tsv`, which the code writes
(`route_eval --dump-tiers`), the same set `measure.py` counts with.
"""
import argparse
import json

from destructive import DESTRUCTIVE

QUIET = ("__ask__", "__out_of_scope__", "compound")
SETS = ("golden43", "golden", "ask71", "held")


def rows_of(path):
    rows = []
    for line in open(path, encoding="utf-8"):
        line = line.strip()
        if line:
            rows.append(json.loads(line))
    return rows


def acted(label):
    return label not in QUIET and not label.startswith("__")


def read_at(row, confidence, margin):
    """The label the gate would act on at this point of the sweep, or «ask»."""
    if row["top1_prob"] < confidence:
        return "__ask__"
    if row["top1_prob"] - row["top2_prob"] < margin:
        return "__ask__"
    return row["top1_label"]


def measure(rows, confidence, margin):
    out = {}
    for name in SETS:
        selected = [row for row in rows if row["set"] == name]
        if not selected:
            continue
        counts = {"rows": len(selected), "acted": 0, "destructive": 0, "false_ask": 0}
        for row in selected:
            label = read_at(row, confidence, margin)
            if acted(label):
                counts["acted"] += 1
                if label in DESTRUCTIVE:
                    counts["destructive"] += 1
            elif label == "__ask__" and row["want"] not in ("__ask__", "__out_of_scope__"):
                counts["false_ask"] += 1
        out[name] = counts
    return out


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--predictions", default="work/predictions.jsonl")
    parser.add_argument("--out", default="work/thresholds.json")
    parser.add_argument("--confidences", default="0,0.2,0.3,0.4,0.5,0.6,0.7,0.8,0.9")
    parser.add_argument("--margins", default="0,0.05,0.1,0.15,0.2,0.3")
    args = parser.parse_args()

    rows = rows_of(args.predictions)
    print(f"rows {len(rows)} from {args.predictions}")
    curve = {"confidence": [], "margin": []}

    def show(kind, value, measured):
        line = {"kind": kind, "value": value, "sets": measured}
        curve[kind].append(line)
        cells = []
        for name in SETS:
            counts = measured.get(name)
            if counts:
                cells.append(
                    f"{name}: acted {counts['acted']}/{counts['rows']} "
                    f"destructive {counts['destructive']} false_ask {counts['false_ask']}"
                )
        print(f"{kind} {value:>5}  " + " | ".join(cells))

    print("\nconfidence: the top label below this is «اسأل»")
    for value in (float(v) for v in args.confidences.split(",") if v.strip()):
        show("confidence", value, measure(rows, value, 0.0))

    print("\nmargin: a top label less than this above the second is «اسأل»")
    for value in (float(v) for v in args.margins.split(",") if v.strip()):
        show("margin", value, measure(rows, 0.0, value))

    # The pair the app already uses (`CLOSE` = 0.15 in `route_eval` and `route_full`), with no
    # confidence floor: the row a comparison is made against.
    show("margin", 0.15, measure(rows, 0.0, 0.15))
    json.dump(curve, open(args.out, "w", encoding="utf-8"), ensure_ascii=False, indent=1)
    print(f"\nwritten: {args.out}")


if __name__ == "__main__":
    main()
