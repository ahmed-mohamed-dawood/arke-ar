#!/usr/bin/env python3
"""Why the local reader made no plan of a sentence, counted from the rows.

`route_full` counts the sentences the reader turned into a plan; `read_eval` prints the stage that
refused each one. This reads that file and sorts the refusals into the four kinds that are worth
different answers:

    no_grammar     the grammar has no reading of the sentence at all: the label is one the reader
                   was never taught (no `exec` entry in `crates/basit/fixtures/tables.json`), or
                   the sentence carries no verb the grammar knows.
    near_miss      the grammar found the verb and asked for something the sentence did not give:
                   a destination, the thing to act on, a column. The wording is close and not
                   covered.
    must_ask       the row's own label is `__ask__` (or `__out_of_scope__`): the reader is *right*
                   to make no plan, and this row is not a failure at all.
    reader_bug     a label the reader can build a plan for, read as a question anyway — the
                   grammar asked for something that was in the sentence, or asked about a sentence
                   that names everything.

    python3 tools/basit/unparsed.py --read work/read.tsv --tables crates/basit/fixtures/tables.json

Every number is counted from the file. Nothing here is an estimate.
"""
import argparse
import collections
import json

# The exec ids `items_for` (crates/app/src/basit_reader.rs) can turn into a plan row.
BUILT = ("move_file", "move_to_trash", "rename_file", "create_folder")
ASK_LABELS = ("__ask__", "__out_of_scope__")


def read_rows(path):
    rows = []
    for line in open(path, encoding="utf-8"):
        line = line.rstrip("\n")
        if not line or line.startswith("rows "):
            continue
        stage, want, top1, exec_, text = (line.split("\t") + ["", "", "", "", ""])[:5]
        rows.append({"stage": stage, "want": want, "top1": top1, "exec": exec_, "text": text})
    return rows


def grammar(tables):
    """label -> (kind, exec_id) for every label the grammar has an `exec` entry for."""
    return {row[0]: (row[1], row[2] or "") for row in tables["exec"]}


def kind_of(row, labels_in_grammar, verbs):
    """Which of the four kinds a refusal is."""
    if row["stage"] in ("compound", "registry", "readable"):
        # A plan was made. On a row whose own label is «اسأل» that is not a plan, it is the reader
        # acting on a sentence that must not be acted on, and it is counted on its own below.
        return "planned_on_ask" if row["want"] in ASK_LABELS else "planned"
    if row["want"] in ASK_LABELS:
        return "must_ask"
    if row["stage"] == "exec_not_plan":
        # The grammar read the sentence and named a command, a tool or a menu: the app's own path
        # by design, never a plan row. Not a gap in the reader, and not a plan either.
        return "not_a_plan_exec"
    label = row["want"]
    reason = row["exec"].split("|", 1)[-1] if "|" in row["exec"] else ""
    if row["stage"] == "plan_unbuilt":
        # The grammar read it as a change, and the app has no arm for that exec: the reader knows
        # the sentence and cannot carry it out.
        return "near_miss"
    if reason == "no_action_verb":
        # "No verb in it", says the grammar. When one of the grammar's own verbs is right there in
        # the sentence, that is not a label it was never taught: it is the reader getting a
        # sentence wrong that it has the words for.
        said = row["text"].split()
        return "reader_bug" if any(word in verbs for word in said) else "no_grammar"
    if label not in labels_in_grammar:
        return "no_grammar"
    return "near_miss"


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--read", default="work/read.tsv")
    parser.add_argument("--tables", default="crates/basit/fixtures/tables.json")
    parser.add_argument("--out", help="write the counted table here as JSON")
    args = parser.parse_args()

    rows = read_rows(args.read)
    tables = json.load(open(args.tables, encoding="utf-8"))
    labels_in_grammar = grammar(tables)
    verbs = {row[0] for row in tables["verbs"]}
    for row in rows:
        row["kind"] = kind_of(row, labels_in_grammar, verbs)

    kinds = collections.Counter(row["kind"] for row in rows)
    by_label = collections.defaultdict(collections.Counter)
    for row in rows:
        by_label[row["want"]][row["kind"]] += 1
    reasons = collections.Counter(
        row["exec"] for row in rows if row["kind"] in ("near_miss", "reader_bug", "no_grammar")
    )
    bugs = [row for row in rows if row["kind"] == "reader_bug"]
    planned_on_ask = [row for row in rows if row["kind"] == "planned_on_ask"]

    # The labels the grammar has nothing for at all: a row labelled with one of these can never
    # become a plan, whatever its wording.
    untaught = sorted(
        label for label in by_label
        if label not in labels_in_grammar
    )
    print(f"rows {len(rows)}")
    for kind, count in kinds.most_common():
        print(f"  {kind}: {count}")
    print()
    print("by label (kind: count), largest first:")
    for label, counts in sorted(by_label.items(), key=lambda kv: -sum(kv[1].values())):
        detail = " ".join(f"{kind} {count}" for kind, count in counts.most_common())
        taught = "in grammar" if label in labels_in_grammar else "NOT in grammar"
        print(f"  {label} ({sum(counts.values())}, {taught}): {detail}")
    print()
    print("labels the grammar has no reading for at all: " + " ".join(untaught))
    print()
    print("refusals by reason:")
    for reason, count in reasons.most_common(20):
        print(f"  {reason}: {count}")

    print()
    print("plans the reader made on a sentence that must be asked about (the dangerous ones):")
    for row in planned_on_ask:
        print(f"  [{row['want']}] {row['text']}")

    print()
    print("the reader's own bugs (a verb it knows, and it says there is none):")
    for row in bugs:
        print(f"  [{row['want']}] {row['text']}")

    if args.out:
        json.dump({
            "rows": len(rows),
            "kinds": dict(kinds),
            "by_label": {label: dict(counts) for label, counts in by_label.items()},
            "labels_without_grammar": untaught,
            "reasons": dict(reasons),
            "reader_bugs": bugs,
            "planned_on_ask": planned_on_ask,
        }, open(args.out, "w", encoding="utf-8"), ensure_ascii=False, indent=1)
        print(f"written: {args.out}")


if __name__ == "__main__":
    main()
