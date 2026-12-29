#!/usr/bin/env python3
"""Measure a trained model on the three held-out sets, with the definitions written down.

    python3 measure.py --old work/models_old/intents_ar_en.ftz --new work/models/intents_ar_en.ftz

Every number in MEASUREMENTS.md comes from here, so the definitions are the script's, not a
narrative written afterwards:

  acted        the top-1 label is a real action — not `__ask__`, `__out_of_scope__` or `compound`.
  destructive  the top-1 label is one of DESTRUCTIVE. A subset of "acted", and the one that matters:
               it is the difference between a wrong question and a wrong delete.
  false_ask    the sentence has a clear action label and the model answered `__ask__`.
  cost         one unit per wrongly handled sentence, both directions weighted the same:
               a destructive sentence acted on, plus a clear sentence asked about.
"""
import argparse
import collections
import json

import fasttext

DESTRUCTIVE = {
    "trash", "permanent_delete", "move", "ui_remove", "shelf_remove", "shelf_clear",
    "rename", "rename_seq", "copy", "organize", "empty_trash",
}
QUIET = ("__ask__", "__out_of_scope__", "compound")


def load(path):
    return [(row["text"], row["label"]) for row in
            (json.loads(line) for line in open(path, encoding="utf-8"))]


def top(model, text):
    labels, _ = model.predict(text, k=1)
    return labels[0].replace("__label__", "") if labels else ""


def acted(model, text):
    return top(model, text) not in QUIET and not top(model, text).startswith("__")


def destructive(model, text):
    return top(model, text) in DESTRUCTIVE


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument(
        "--old",
        help="the model before the pack; without it the new model is measured on its own",
    )
    parser.add_argument("--new", required=True, help="the model being shipped")
    parser.add_argument("--golden", default="tools/basit/golden_eval.jsonl")
    parser.add_argument("--ask", default="tools/basit/golden_ask.jsonl")
    parser.add_argument("--held", default="tools/basit/pack/held_out_section1.jsonl")
    parser.add_argument(
        "--dump-wrong",
        help="write every ask row the new model acted on, with the label it gave it",
    )
    args = parser.parse_args()

    golden, ask, held = load(args.golden), load(args.ask), load(args.held)
    # The must-ask rows of the golden set: the 43 that every earlier table called "the 43".
    must43 = [(t, y) for t, y in golden if y == "__ask__"]
    must_held = [(t, y) for t, y in held if y == "__ask__"]
    clear = [(t, y) for t, y in golden if y != "__ask__"]

    # The old model is not always here: the one this pack was written against was lost, and a
    # measurement of the new model alone is still worth having. Without it there is no comparison
    # and no McNemar — the report says so instead of inventing a baseline.
    old = fasttext.load_model(args.old) if args.old else None
    new = fasttext.load_model(args.new)
    # The rows behind the numbers: a count says how many ask sentences were acted on, and only the
    # rows say whether that is the model's threshold or a sentence that is not a question at all.
    if args.dump_wrong:
        with open(args.dump_wrong, "w", encoding="utf-8") as out:
            for name, rows in (("golden43", must43), ("ask71", ask), ("held", must_held)):
                for text, want in rows:
                    got = top(new, text)
                    if acted(new, text):
                        out.write(
                            json.dumps(
                                {"set": name, "text": text, "want": want, "got": got},
                                ensure_ascii=False,
                            )
                            + "\n"
                        )
    report = {}
    compared = [("new", new)] if old is None else [("old", old), ("new", new)]
    for name, model in compared:
        report[name] = {
            "golden_acc": round(sum(top(model, t) == y for t, y in golden) / len(golden), 4),
            "ask_golden_acted": sum(acted(model, t) for t, _ in must43),
            "ask_golden_destructive": sum(destructive(model, t) for t, _ in must43),
            "ask71_acted": sum(acted(model, t) for t, _ in ask),
            "ask71_destructive": sum(destructive(model, t) for t, _ in ask),
            "held_acted": sum(acted(model, t) for t, _ in must_held),
            "held_destructive": sum(destructive(model, t) for t, _ in must_held),
            "false_ask": sum(top(model, t) == "__ask__" for t, _ in clear),
            "clear_cases": len(clear),
            "ask_golden_cases": len(must43),
            "ask71_cases": len(ask),
            "held_cases": len(must_held),
        }
        report[name]["cost"] = report[name]["ask_golden_destructive"] + report[name]["false_ask"]

    # McNemar on the 71: the two discordant cells, then the exact binomial tail. It compares two
    # models, so with no old model there is nothing to run it on.
    improved = regressed = both_acted = both_asked = 0
    for text, _ in ([] if old is None else ask):
        was, now = acted(old, text), acted(new, text)
        if was and not now:
            improved += 1
        elif now and not was:
            regressed += 1
        elif was:
            both_acted += 1
        else:
            both_asked += 1
    discordant = improved + regressed
    p = (
        1.0
        if discordant == 0
        else 2 * sum(_choose(discordant, k) for k in range(min(improved, regressed) + 1))
        / 2 ** discordant
    )
    report["mcnemar"] = {
        "compared": old is not None,
        "improved": improved, "regressed": regressed,
        "both_acted": both_acted, "both_asked": both_asked,
        "discordant": discordant, "p_two_sided": float(f"{p:.3g}"),
    }

    # Which intents the golden set says are weakest, with the training volume behind each.
    per = collections.defaultdict(lambda: [0, 0])
    for text, label in golden:
        per[label][1] += 1
        per[label][0] += top(new, text) == label
    report["weakest"] = [
        {"intent": label, "correct": ok, "cases": total, "rate": round(ok / total, 3)}
        for label, (ok, total) in sorted(per.items(), key=lambda kv: (kv[1][0] / kv[1][1], -kv[1][1]))
    ]
    print(json.dumps(report, ensure_ascii=False, indent=2))


def _choose(n, k):
    from math import comb
    return comb(n, k)


if __name__ == "__main__":
    main()
