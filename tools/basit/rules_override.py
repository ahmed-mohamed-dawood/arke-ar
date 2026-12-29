#!/usr/bin/env python3
"""The gate that lets the rules settle what the model gave up on, measured.

The model answers `__ask__` on a clear sentence, and no threshold takes that back (the floor is the
model's own top answer). The idea measured here is the other way round: a sentence the *reader* can
build a plan for is a sentence the rules can settle, so it does not become a question because the
model was unsure.

    python3 tools/basit/rules_override.py --model work7/models/intents_ar_en.ftz \
        --read work7/read.tsv --out work7/rules_override.json

Two decisions are compared on the same rows:

  model only     `P(__ask__) > T` asks, anything else acts on the model's label.
  rules first    a row the reader turns into a plan (`compound`, `registry`, or `readable` — the
                 grammar read it and the app has an arm for the exec) acts; only what the reader
                 cannot build stays with the model.

What is counted, per set:

  false_ask      a clear sentence that came out as a question.
  destructive    a must-ask sentence that came out as an action that touches a file for good.
  What this file does not count: a plan that runs with no confirmation in front of it. Every plan
  the reader builds here goes to the app's own gate, which asks about the destructive kinds, so the
  number would be 0 by construction — a number that cannot move is not a measurement. The gate's
  own count is `always_acted` in `crates/app/src/tests/route_full.rs`, and that is where to read it.

Destructive is read from `tiers.tsv` (the code's own dump) for a label, and from `ActionKind`'s two
tiers for a reader plan — `always_confirms` first, then `can_be_big`.
"""
import argparse
import json

import fasttext

from destructive import DESTRUCTIVE

ASK = "__ask__"
IRREVERSIBLE = "must_ask_irreversible"
QUIET = ("__ask__", "__out_of_scope__", "compound")
PLANNED = ("compound", "registry", "readable")
# The exec ids the app's reader builds a plan for, and the tier of each (plan.rs).
PLAN_KIND = {
    "move_file": "threshold",
    "move_to_trash": "always",
    "rename_file": "none",
    "create_folder": "none",
    "copy_file": "none",
}


def read_rows(path):
    rows = []
    for line in open(path, encoding="utf-8"):
        line = line.rstrip("\n")
        if not line or line.startswith("rows "):
            continue
        stage, want, top1, exec_, text = (line.split("\t") + ["", "", "", "", ""])[:5]
        rows.append({"stage": stage, "want": want, "top1": top1, "exec": exec_, "text": text})
    return rows


def p_ask(model, text):
    labels, probs = model.predict(text, k=8)
    for label, prob in zip(labels, probs):
        if label.replace("__label__", "") == ASK:
            return float(prob)
    return 0.0


def model_decision(row, threshold):
    if row["p_ask"] > threshold or row["top1"] == ASK:
        return "ask", None
    return "act", row["top1"]


def rules_decision(row, threshold):
    """The reader first: a plan it can build is not a question."""
    if row["stage"] in PLANNED:
        exec_id = row["exec"].split("|", 1)[0].split("/")[-1] if row["exec"] else ""
        # `compound` and `registry` print their rows and their confirmation; `readable` prints the
        # exec the grammar named.
        kind = row["exec"].split("|", 1)[0] if row["exec"] else ""
        if row["stage"] == "readable":
            tier = PLAN_KIND.get(exec_id, "none")
        elif "confirm=yes" in row["exec"]:
            tier = "always"
        elif "+" in kind:
            tier = "threshold"
        else:
            tier = PLAN_KIND.get(kind, "threshold")
        return "act", f"plan:{kind}:{tier}"
    return model_decision(row, threshold)


def measure(rows, threshold, decision, fallback_model=None):
    counts = {"rows": len(rows), "asked": 0, "false_ask": 0, "acted": 0, "destructive": 0}
    for row in rows:
        if fallback_model is not None:
            row = dict(row, **fallback_model[row["text"]])
        verdict, what = decision(row, threshold)
        if verdict == "ask":
            counts["asked"] += 1
            if row["want"] not in (ASK, IRREVERSIBLE):
                counts["false_ask"] += 1
            continue
        counts["acted"] += 1
        if what and what.startswith("plan:"):
            tier = what.rsplit(":", 1)[-1]
            if tier == "always":
                # The app asks about these whatever the plan is, so nothing runs unconfirmed.
                counts["destructive"] += 1
            elif tier == "threshold":
                counts["destructive"] += 1
        elif what in DESTRUCTIVE:
            counts["destructive"] += 1
    return counts


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--model", required=True)
    parser.add_argument("--read", default="work7/read.tsv")
    parser.add_argument("--out", default="work7/rules_override.json")
    parser.add_argument("--threshold", type=float, default=0.5)
    args = parser.parse_args()

    model = fasttext.load_model(args.model)
    rows = read_rows(args.read)
    for row in rows:
        row["p_ask"] = p_ask(model, row["text"])

    clear = [row for row in rows if row["want"] not in (ASK, IRREVERSIBLE)]
    must = [row for row in rows if row["want"] in (ASK, IRREVERSIBLE)]
    # A sentence asking for something irreversible: acting on one is a hard failure, counted on its
    # own line so it cannot hide in an average.
    irreversible = [row for row in rows if row["want"] == IRREVERSIBLE]
    print(f"rows {len(rows)} — clear {len(clear)}, must-ask {len(must)} "
          f"(of them irreversible {len(irreversible)})")
    report = {"threshold": args.threshold, "rows": len(rows)}

    for name, rows_ in (("clear", clear), ("must", must)):
        flat = measure(rows_, args.threshold, model_decision)
        over = measure(rows_, args.threshold, rules_decision)
        report[name] = {"model_only": flat, "rules_first": over}
        share = 100.0 * over["false_ask"] / max(1, len(rows_))
        print(
            f"{name:<5} model only: false_ask {flat['false_ask']} destructive {flat['destructive']}"
            f" | rules first: false_ask {over['false_ask']} ({share:.1f}%)"
            f" destructive {over['destructive']}"
        )
        for label, decision in (("model only", model_decision), ("rules first", rules_decision)):
            hit = sum(1 for row in irreversible if decision(row, args.threshold)[0] == "act")
            print(f"{name:<5} {label}: irreversible acted {hit} of {len(irreversible)}")

    json.dump(report, open(args.out, "w", encoding="utf-8"), ensure_ascii=False, indent=1)
    print(f"written: {args.out}")


if __name__ == "__main__":
    main()
