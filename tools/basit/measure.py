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
import os

import fasttext

from destructive import DESTRUCTIVE  # noqa: E402  (one set, beside this file)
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


# The classes with the fewest rows: a mistake here is a class the model barely saw, and it is
# read on its own rather than inside the whole corpus.
SMALL_CLASSES = {"shelf_add", "shelf_remove", "shelf_view", "shelf_clear", "tabs",
                 "create_shortcut"}
KINDS = ("small_class", "typo", "franco", "other")


def kind_of(text, got):
    """Which kind of wrong a row is: a small class, a typo, franco, or none of those."""
    if got in SMALL_CLASSES:
        return "small_class"
    if _franco(text):
        return "franco"
    if _typo(text):
        return "typo"
    return "other"


def _franco(text):
    """Franco-Arabic: Latin letters carrying the digits that stand for Arabic sounds."""
    has_digit_letter = any(ch in "234579" for ch in text) and any(ch.isalpha() for ch in text)
    latin = sum(1 for ch in text if "a" <= ch.lower() <= "z")
    arabic = sum(1 for ch in text if "\u0600" <= ch <= "\u06ff")
    return has_digit_letter and latin >= 2 and latin >= arabic


def _typo(text):
    """A word the model never saw, one letter away from a word it did.

    A sentence is not a typo because one of its words sits close to a word in the golden sets —
    that marked «رتب الحاجات» as a typo, and it is a perfectly good sentence. A typo is a word
    that is absent from the corpus it was trained on and next to one that is there.
    """
    for word in text.split():
        if len(word) < 3 or word in _KNOWN_WORDS:
            continue
        for known in _KNOWN_WORDS:
            if abs(len(word) - len(known)) <= 1 and _close(word, known):
                return True
    return False


def _close(a, b):
    """Levenshtein distance 1, without building the table."""
    if a == b:
        return False
    if len(a) == len(b):
        return sum(1 for x, y in zip(a, b) if x != y) == 1
    short, long = (a, b) if len(a) < len(b) else (b, a)
    for i in range(len(long)):
        if long[:i] + long[i + 1:] == short:
            return True
    return False


_KNOWN_WORDS = set()


def load_known_words(corpus):
    """Every word the model learned: a word outside this set is a word it has never seen."""
    paths = [corpus] if corpus and os.path.exists(corpus) else []
    paths += ["tools/basit/golden_eval.jsonl", "tools/basit/golden_ask.jsonl"]
    for path in paths:
        try:
            for row in load(path):
                for word in row[0].split():
                    if len(word) > 2:
                        _KNOWN_WORDS.add(word)
        except FileNotFoundError:
            continue
    return len(_KNOWN_WORDS)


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
    parser.add_argument(
        "--dump-predictions",
        help="write every row of every set with its top two labels and both probabilities",
    )
    parser.add_argument(
        "--corpus",
        default="tools/basit/corpus/train_v3_34labels.jsonl",
        help="the rows the model learned from: a word missing from them is a word it never saw",
    )
    parser.add_argument(
        "--dump-wrong-dir",
        help="also write the wrong rows apart: small classes, typos, franco, and the rest",
    )
    args = parser.parse_args()

    known = load_known_words(args.corpus)
    print(f"words the model learned: {known}")
    golden, ask, held = load(args.golden), load(args.ask), load(args.held)
    # A set that reads as nothing makes every number beside it a zero that means nothing. Said
    # once, out loud, with the path, instead of a table of perfect scores.
    for name, rows, path in (("golden", golden, args.golden), ("ask", ask, args.ask),
                             ("held", held, args.held)):
        print(f"{name}: {len(rows)} rows from {path}")
        if not rows:
            raise SystemExit(f"{path} read as no rows: every count that depends on it would be 0")
    # The must-ask rows of the golden set: the 43 that every earlier table called "the 43".
    must43 = [(t, y) for t, y in golden if y == "__ask__"]
    # A sentence that asks for something irreversible is asked about like an `__ask__` one, but it
    # is counted apart: a wrong action there does not come back, and in an average it would vanish.
    IRREVERSIBLE = "must_ask_irreversible"
    must_held = [(t, y) for t, y in held if y in ("__ask__", IRREVERSIBLE)]
    held_other = [(t, y) for t, y in held if y == IRREVERSIBLE]
    held_ask = [(t, y) for t, y in held if y == "__ask__"]
    unknown = sorted({y for _, y in held if y not in ("__ask__", IRREVERSIBLE)})
    if unknown:
        raise SystemExit(f"{args.held}: labels this measurement does not know: {unknown}")
    clear = [(t, y) for t, y in golden if y != "__ask__"]

    # The old model is not always here: the one this pack was written against was lost, and a
    # measurement of the new model alone is still worth having. Without it there is no comparison
    # and no McNemar — the report says so instead of inventing a baseline.
    old = fasttext.load_model(args.old) if args.old else None
    new = fasttext.load_model(args.new)
    # The rows behind the numbers: a count says how many ask sentences were acted on, and only the
    # rows say whether that is the model's threshold or a sentence that is not a question at all.
    # The gate does not see a label, it sees a label and how sure the model is: a second label
    # within a hair of the first is a sentence that should be asked about, and a table of winners
    # cannot say that. Every row, with the two it considered and what each scored.
    if args.dump_predictions:
        with open(args.dump_predictions, "w", encoding="utf-8") as out:
            for name, rows in (("golden43", must43), ("golden", clear), ("ask71", ask),
                               ("held", held_ask), ("held_irreversible", held_other)):
                for text, want in rows:
                    labels, probs = new.predict(text, k=2)
                    got = [label.replace("__label__", "") for label in labels]
                    out.write(json.dumps({
                        "set": name,
                        "text": text,
                        "want": want,
                        "top1_label": got[0] if got else "",
                        "top1_prob": round(float(probs[0]), 6) if len(probs) > 0 else 0.0,
                        "top2_label": got[1] if len(got) > 1 else "",
                        "top2_prob": round(float(probs[1]), 6) if len(probs) > 1 else 0.0,
                    }, ensure_ascii=False) + "\n")
        print(f"predictions written: {args.dump_predictions}")

    if args.dump_wrong:
        wrong = []
        for name, rows in (("golden43", must43), ("ask71", ask), ("held", must_held)):
            for text, want in rows:
                got = top(new, text)
                if acted(new, text):
                    wrong.append({"set": name, "text": text, "want": want, "got": got,
                                  "kind": kind_of(text, got)})
        with open(args.dump_wrong, "w", encoding="utf-8") as out:
            for row in wrong:
                out.write(json.dumps(row, ensure_ascii=False) + "\n")
        # The 1168 rows are not one body of evidence: a class with eight rows and a sentence with
        # a typo fail for different reasons, and a single count hides both. Written apart, so the
        # small classes are read on their own instead of inside a number that is mostly `move`.
        if args.dump_wrong_dir:
            os.makedirs(args.dump_wrong_dir, exist_ok=True)
            for kind in KINDS:
                rows = [row for row in wrong if row["kind"] == kind]
                path = os.path.join(args.dump_wrong_dir, f"{kind}.jsonl")
                with open(path, "w", encoding="utf-8") as out:
                    for row in rows:
                        out.write(json.dumps(row, ensure_ascii=False) + "\n")
            print(f"wrong rows apart: " + ", ".join(
                f"{kind} {sum(1 for row in wrong if row['kind'] == kind)}" for kind in KINDS
            ))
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
            "irreversible_cases": len(held_other),
            "irreversible_acted": sum(acted(model, t) for t, _ in held_other),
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
