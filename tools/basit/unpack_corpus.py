#!/usr/bin/env python3
"""Unpack a بسيط corpus bundle into the JSONL `prep_intents.py` reads.

The bundle a corpus hand-off arrives as is one JSON object: the rows to train on under
`clean_rows`, and the sets that were taken out beside it (`ab_guardrail`, `ab_slang`,
`removed_v1_dup`, `removed_ev_exact`, `high_jaccard_ev`). `prep_intents.py` reads JSONL, one
sentence to a line, so the two are joined here and nowhere else.

    python3 tools/basit/unpack_corpus.py --bundle basit-corpus-v3-1168.json --out work/corpus.jsonl

Every row of `clean_rows` is written as it stands, in the order the bundle holds it, so a
sentence that comes out twice is still counted twice by `prep_intents.py` (it removes exact
duplicates and says how many). The rows kept out are written beside it, one file per set, so a
run can be asked what was excluded and why without opening the bundle.
"""
import argparse
import json
from pathlib import Path

# The bundle's own sets, in the order they are reported.
SETS = ("clean_rows", "ab_guardrail", "ab_slang", "removed_v1_dup", "removed_ev_exact",
        "high_jaccard_ev")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--bundle", required=True, help="the JSON bundle a corpus arrives as")
    parser.add_argument("--out", required=True, help="the JSONL file prep_intents.py reads")
    parser.add_argument("--sets", default="work/corpus-sets",
                        help="where the excluded sets are written, one file each")
    args = parser.parse_args()

    with open(args.bundle, encoding="utf-8") as handle:
        bundle = json.load(handle)
    if "clean_rows" not in bundle:
        raise SystemExit(f"{args.bundle} has no clean_rows: it is not a corpus bundle")

    out = Path(args.out)
    out.parent.mkdir(parents=True, exist_ok=True)
    rows = bundle["clean_rows"]
    with open(out, "w", encoding="utf-8") as handle:
        for row in rows:
            handle.write(json.dumps(row, ensure_ascii=False) + "\n")

    # What was left out, kept where it can be read: nothing is dropped silently.
    beside = Path(args.sets)
    beside.mkdir(parents=True, exist_ok=True)
    report = {}
    for name in SETS[1:]:
        kept_out = bundle.get(name, [])
        report[name] = len(kept_out)
        if kept_out:
            with open(beside / f"{name}.jsonl", "w", encoding="utf-8") as handle:
                for row in kept_out:
                    handle.write(json.dumps(row, ensure_ascii=False) + "\n")

    labels = {}
    for row in rows:
        label = row.get("label")
        labels[label] = labels.get(label, 0) + 1
    print(f"{out}: {len(rows)} rows, {len(labels)} labels")
    for name, count in report.items():
        print(f"  kept out: {name} {count}")
    if "__ask__" in labels:
        print(f"  __ask__: {labels['__ask__']} rows")
    else:
        print("  __ask__: none — a model trained on this corpus could never ask")


if __name__ == "__main__":
    main()
