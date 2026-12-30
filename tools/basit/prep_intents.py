#!/usr/bin/env python3
"""Clean, fold and balance a بسيط intent corpus into fastText's own format.

The folding is not re-implemented here: every sentence is piped through the crate's own
`rules` binary (`cargo run -p arke-smart-assist-core --bin rules`), so the corpus a model is
trained on is spelled exactly the way the assistant spells a sentence it is given.

    python3 prep_intents.py --input tools/basit/corpus/train_v3_34labels.jsonl \
        --labels labels_corpus.json --out work/

`40k.jsonl` is not in this repository and is retired. It was a training file that lived outside the
tree, so a model built on it cannot be rebuilt here; nothing in this repository describes such a
model as reproducible. The official baseline is the corpora that are in the tree
(`corpus/train_v3_34labels.jsonl` through `corpus/train_v8_34labels.jsonl`, capped at 1,567 rows),
and any `.ftz` produced after this point is tied to its `models.sha256`, the commit SHA and a fixed
URL (MEASUREMENTS.md).

What it does, in order:
  1. reads JSONL, taking the sentence from text/sentence/input/query and the intent from
     underlying_action/action/label/intent (a list means more than one intent; the corpus's own
     `underlying_action` wins because that is the action behind a sentence that carries one);
  2. folds each sentence with `rules` and drops the empty ones;
  3. maps labels to the app's own names through labels.json (aliases -> canonical), and drops
     rows whose label is not one of them (counted, never silently);
  4. removes exact duplicates and conflicts (one folded sentence with two different intents);
  5. balances the classes to --cap per intent, keeping the shortest sentences first;
  6. writes train.txt / valid.txt (fastText: `__label__intent text`), labels.txt and report.json.
"""
import argparse
import json
import os
import random
import re
import subprocess
import sys

SENTENCE_KEYS = ("text", "sentence", "input", "query", "utterance")
ASK = "__ask__"

LABEL_KEYS = ("underlying_action", "label", "intent", "labels", "intents", "target", "action")


def read_rows(path):
    rows = []
    with open(path, encoding="utf-8") as handle:
        for number, line in enumerate(handle, 1):
            line = line.strip()
            if not line:
                continue
            try:
                row = json.loads(line)
            except json.JSONDecodeError:
                print(f"  line {number}: not JSON, skipped", file=sys.stderr)
                continue
            sentence = next((row[k] for k in SENTENCE_KEYS if isinstance(row.get(k), str)), None)
            labels = next((row[k] for k in LABEL_KEYS if row.get(k) is not None), None)
            if isinstance(labels, str):
                labels = [labels]
            if not sentence or not labels:
                continue
            rows.append((sentence, [str(label) for label in labels]))
    return rows


INSTRUCTION_MARKERS = (
    "موصى بها", "سطر تغطي", "إضافة اختيارية", "ملحق", "القسم", "الهدف:", "الإجمالي",
)

# A drive letter is a path, not a heading: `D:` and `E:\\Videos` are how a person names a place,
# and three real commands in the corpus were thrown away as "instructions" for carrying one.
DRIVE = re.compile(r"(?<![A-Za-z0-9])([A-Za-z]):(?=[\\/]|\s|$)")


def is_instruction(sentence):
    """True for a line that talks about the pack rather than being a command in it."""
    if any(marker in sentence for marker in INSTRUCTION_MARKERS):
        return True
    # The drive letters come out first: what is left is read for the heading shapes.
    said = DRIVE.sub(lambda match: " " + match.group(1) + " ", sentence).rstrip()
    # "…:" with a number in it is a heading or a tally, never something a person says to a machine.
    return said.endswith(":") or (":" in said and any(ch.isdigit() for ch in said))


def fold(sentences, rules_bin):
    """rules_text of every sentence, through the crate itself."""
    payload = "\n".join(sentence.replace("\n", " ") for sentence in sentences) + "\n"
    result = subprocess.run(
        [rules_bin], input=payload, capture_output=True, text=True, check=True
    )
    folded = result.stdout.split("\n")
    if len(folded) < len(sentences):
        raise SystemExit("the rules binary returned fewer lines than it was given")
    return folded[: len(sentences)]


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--input", required=True)
    parser.add_argument("--labels", required=True, help="JSON: {canonical: [aliases...]}")
    parser.add_argument("--out", default="work")
    parser.add_argument("--cap", type=int, default=2000, help="most rows kept per intent")
    parser.add_argument("--valid", type=float, default=0.1, help="share held out for evaluation")
    parser.add_argument(
        "--ask-weight",
        type=float,
        default=1.0,
        help="how much one `__ask__` row counts against the rest, since fastText has no per-class "
        "weight and a repeated row is the only weight it reads. 1.0 keeps every row; below it the "
        "class is thinned out deterministically; above it the rows are repeated. The count that "
        "was kept is written to the report.",
    )
    parser.add_argument("--rules-bin", default="target/debug/rules")
    parser.add_argument("--seed", type=int, default=7)
    args = parser.parse_args()

    with open(args.labels, encoding="utf-8") as handle:
        canonical = json.load(handle)
    # A corpus without the ask class trains a model that can never say «اسأل»: every sentence
    # comes back as an action, acted is 100 % and false_ask is 0, and the perfect numbers mean
    # nothing. That is not a warning to print and carry on from; it is a wrong run.
    if ASK not in canonical:
        raise SystemExit(
            f"{args.labels} has no {ASK!r} class, so a model trained on it could never ask. "
            f"Use the labels that carry it (tools/basit/labels_corpus.json)."
        )
    alias = {}
    for name, aliases in canonical.items():
        alias[name.lower()] = name
        for other in aliases:
            alias[other.lower()] = name

    rows = read_rows(args.input)
    folded = fold([sentence for sentence, _ in rows], args.rules_bin)

    report = {"read": len(rows), "empty": 0, "unknown_label": {}, "conflicts": 0, "duplicates": 0,
              "not_a_sentence": 0, "dropped_by_cap": 0, "kept": 0}
    # Every row that does not reach the training file is counted under the reason it did not: the
    # total has to add up, or a row left the corpus without anyone deciding that.
    kept = {}
    dropped = []
    for number, ((sentence, labels), text) in enumerate(zip(rows, folded), 1):
        if not text:
            report["empty"] += 1
            dropped.append({"line": number, "why": "empty", "label": labels[0], "text": sentence})
            continue
        if is_instruction(sentence):
            # A pack can carry notes about itself — an appendix line, a "recommended addition".
            # It looks like a sentence to a tokeniser and would be learned as a command.
            report["not_a_sentence"] += 1
            dropped.append({"line": number, "why": "not_a_sentence", "label": labels[0],
                            "text": sentence})
            continue
        mapped = sorted({alias.get(label.lower()) for label in labels} - {None})
        for label in labels:
            if label.lower() not in alias:
                report["unknown_label"][label] = report["unknown_label"].get(label, 0) + 1
        if not mapped:
            continue
        if len(mapped) > 1:
            # One sentence, two intents: the model would learn a coin toss.
            report["conflicts"] += 1
            dropped.append({"line": number, "why": "conflict", "label": "/".join(mapped),
                            "text": sentence})
            continue
        if text in kept:
            report["duplicates"] += 1
            dropped.append({"line": number, "why": "duplicate", "label": mapped[0],
                            "text": sentence})
            continue
        kept[text] = {mapped[0]}

    # A row whose label is not in the list is a row this corpus and this list disagree about, and
    # dropping it quietly is how a model ends up trained on less than the corpus says it was. The
    # count in the report is not enough: the run stops, and the labels that did it are named.
    if report["unknown_label"]:
        named = ", ".join(f"{label} x{count}" for label, count in sorted(report["unknown_label"].items()))
        raise SystemExit(
            f"{args.input}: {sum(report['unknown_label'].values())} rows carry a label that is not "
            f"in {args.labels}: {named}. Nothing was written."
        )

    pairs = [(next(iter(labels)), text) for text, labels in kept.items()]

    by_intent = {}
    for label, text in pairs:
        by_intent.setdefault(label, []).append(text)
    balanced = []
    for label, texts in by_intent.items():
        texts.sort(key=lambda text: (len(text), text))
        balanced.extend((label, text) for text in texts[: args.cap])

    # The ask class's weight: the number of ask rows kept, out of the number there were. A row
    # repeated is a row weighted, which is the only weight fastText reads.
    if args.ask_weight != 1.0 and by_intent.get(ASK):
        ask_rows = list(by_intent[ASK])
        if args.ask_weight < 1.0:
            keep = max(1, round(len(ask_rows) * args.ask_weight))
            step = len(ask_rows) / keep
            by_intent[ASK] = [ask_rows[int(index * step)] for index in range(keep)]
        else:
            repeat = int(args.ask_weight)
            extra = round((args.ask_weight - repeat) * len(ask_rows))
            by_intent[ASK] = ask_rows * repeat + ask_rows[:extra]
        report["ask_weight"] = args.ask_weight
        report["ask_rows_weighted"] = len(by_intent[ASK])
        balanced = []
        for label, texts in by_intent.items():
            balanced.extend((label, text) for text in texts)

    random.Random(args.seed).shuffle(balanced)
    cut = int(len(balanced) * (1 - args.valid))
    os.makedirs(args.out, exist_ok=True)
    for name, chunk in (("train.txt", balanced[:cut]), ("valid.txt", balanced[cut:])):
        with open(os.path.join(args.out, name), "w", encoding="utf-8") as handle:
            for label, text in chunk:
                handle.write(f"__label__{label} {text}\n")
    with open(os.path.join(args.out, "labels.txt"), "w", encoding="utf-8") as handle:
        for label in sorted(by_intent):
            handle.write(f"{label}\n")

    report["kept"] = len(balanced)
    report["per_intent"] = {label: min(len(texts), args.cap) for label, texts in sorted(by_intent.items())}
    report["dropped_by_cap"] = sum(max(0, len(texts) - args.cap) for texts in by_intent.values())
    for label, texts in by_intent.items():
        for text in texts[args.cap:]:
            dropped.append({"line": 0, "why": "cap", "label": label, "text": text})
    # The accounting is closed here: what was read is what was kept plus what was dropped, and
    # every dropped row is in the file with its reason.
    report["dropped"] = len(dropped)
    report["dropped_by_reason"] = {
        why: sum(1 for row in dropped if row["why"] == why)
        for why in ("empty", "not_a_sentence", "conflict", "duplicate", "cap")
    }
    if report["read"] != report["kept"] + report["dropped"]:
        raise SystemExit(
            f"the accounting does not close: read {report['read']}, kept {report['kept']}, "
            f"dropped {report['dropped']}"
        )
    with open(os.path.join(args.out, "dropped.jsonl"), "w", encoding="utf-8") as handle:
        for row in dropped:
            handle.write(json.dumps(row, ensure_ascii=False) + "\n")
    with open(os.path.join(args.out, "report.json"), "w", encoding="utf-8") as handle:
        json.dump(report, handle, ensure_ascii=False, indent=2, sort_keys=True)
    print(json.dumps({k: v for k, v in report.items() if k != "per_intent"}, ensure_ascii=False))
    for label, count in report["per_intent"].items():
        print(f"  {label}: {count}")


if __name__ == "__main__":
    main()
