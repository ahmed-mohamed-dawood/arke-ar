#!/usr/bin/env python3
"""Merge the additions into the corpus, and refuse anything the evaluation sets already hold.

The evaluation sets are the whole reason a number from this project means anything: a sentence
added to training that is already in `golden_eval.jsonl`, `golden_ask.jsonl`, `v2/eval_human_v2.jsonl`
or the pack's held-out rows is a number learned by heart. This reads every set, folds the text the
way the assistant folds it (the crate's own `rules` binary, the same one `prep_intents.py` uses),
and refuses an addition that matches — it never edits an evaluation file.

    python3 tools/basit/merge_corpus.py \
        --base tools/basit/corpus/train_v3_34labels.jsonl \
        --add tools/basit/corpus/v4_colloquial.jsonl \
        --out tools/basit/corpus/train_v4_34labels.jsonl

The report is per label: how many rows before, how many after, and every label whose count went
down (which this tool does not allow: it exits non-zero if one did).
"""
import argparse
import collections
import json
import os
import subprocess
import sys

EVAL_SETS = (
    "tools/basit/golden_eval.jsonl",
    "tools/basit/golden_ask.jsonl",
    "tools/basit/v2/eval_human_v2.jsonl",
    "tools/basit/pack/held_out_section1.jsonl",
    "tools/basit/pack/pack.jsonl",
)
# Isolated on purpose: an experiment with them is its own run and its own report, never the base.
ISOLATED = (
    "tools/basit/corpus/ab_guardrail_negation.jsonl",
    "tools/basit/corpus/ab_trash_slang_optional.jsonl",
)
SENTENCE_KEYS = ("text", "sentence", "input", "query", "utterance")
LABEL_KEYS = ("underlying_action", "label", "intent", "labels", "intents", "target", "action")


def rows_of(path):
    out = []
    for line in open(path, encoding="utf-8"):
        line = line.strip()
        if not line:
            continue
        row = json.loads(line)
        text = next((row[k] for k in SENTENCE_KEYS if isinstance(row.get(k), str)), "")
        labels = next((row[k] for k in LABEL_KEYS if row.get(k) is not None), None)
        if isinstance(labels, str):
            labels = [labels]
        out.append((text, [str(label) for label in (labels or [])], row))
    return out


def fold(texts, rules_bin):
    payload = "\n".join(text.replace("\n", " ") for text in texts) + "\n"
    result = subprocess.run([rules_bin], input=payload, capture_output=True, text=True, check=True)
    return result.stdout.split("\n")[: len(texts)]


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--base", default="tools/basit/corpus/train_v3_34labels.jsonl")
    parser.add_argument("--add", nargs="+", required=True)
    parser.add_argument("--out", default="tools/basit/corpus/train_v4_34labels.jsonl")
    parser.add_argument("--labels", default="tools/basit/labels_corpus.json")
    parser.add_argument("--rules-bin", default="target/debug/rules")
    parser.add_argument("--report", default="work/corpus_merge.json")
    args = parser.parse_args()

    canonical = json.load(open(args.labels, encoding="utf-8"))
    alias = {}
    for name, others in canonical.items():
        alias[name.lower()] = name
        for other in others:
            alias[other.lower()] = name

    base = rows_of(args.base)
    added = []
    for path in args.add:
        added.extend((path, row) for row in rows_of(path))

    # Every evaluation sentence, folded, and where it came from: the additions are checked against
    # them and never against a hand-written list.
    eval_folded = {}
    for path in EVAL_SETS:
        if not os.path.exists(path):
            print(f"warning: {path} is not here", file=sys.stderr)
            continue
        texts = [text for text, _, _ in rows_of(path)]
        for text, folded in zip(texts, fold(texts, args.rules_bin)):
            eval_folded.setdefault(folded, path)
    isolated_folded = {}
    for path in ISOLATED:
        if os.path.exists(path):
            texts = [text for text, _, _ in rows_of(path)]
            for text, folded in zip(texts, fold(texts, args.rules_bin)):
                isolated_folded.setdefault(folded, path)

    base_texts = [text for text, _, _ in base]
    base_folded = set(fold(base_texts, args.rules_bin))
    add_texts = [text for _, (text, _, _) in added]
    add_folded = fold(add_texts, args.rules_bin)

    problems = []
    kept = []
    seen = set(base_folded)
    for (path, (text, labels, row)), folded in zip(added, add_folded):
        if not folded.strip():
            problems.append((path, text, "folds to nothing"))
            continue
        if not labels or any(label.lower() not in alias for label in labels):
            problems.append((path, text, f"label not in {args.labels}: {labels}"))
            continue
        if folded in eval_folded:
            problems.append((path, text, f"already in the evaluation set {eval_folded[folded]}"))
            continue
        if folded in isolated_folded:
            problems.append((path, text, f"isolated set {isolated_folded[folded]} — not base training"))
            continue
        if folded in seen:
            problems.append((path, text, "already in the base corpus, or said twice in the additions"))
            continue
        seen.add(folded)
        kept.append((path, text, labels, row))

    if problems:
        print(f"{len(problems)} additions refused:", file=sys.stderr)
        for path, text, why in problems:
            print(f"  {os.path.basename(path)}: {text} — {why}", file=sys.stderr)

    before = collections.Counter()
    for text, labels, row in base:
        name = next((alias[label.lower()] for label in labels if label.lower() in alias), None)
        before[name] += 1
    after = collections.Counter(before)
    for path, text, labels, row in kept:
        name = next(alias[label.lower()] for label in labels if label.lower() in alias)
        after[name] += 1

    out = open(args.out, "w", encoding="utf-8")
    for text, labels, row in base:
        out.write(json.dumps(row, ensure_ascii=False) + "\n")
    for path, text, labels, row in kept:
        out.write(json.dumps(row, ensure_ascii=False) + "\n")
    out.close()

    report = {
        "base": len(base),
        "additions_read": len(added),
        "additions_kept": len(kept),
        "refused": [{"file": os.path.basename(path), "text": text, "why": why}
                    for path, text, why in problems],
        "out": args.out,
        "rows": len(base) + len(kept),
        "per_label": {
            label: {"before": before[label], "after": after[label]}
            for label in sorted(set(before) | set(after))
        },
        "labels_lost": sorted(label for label in after if after[label] < before[label]),
    }
    os.makedirs(os.path.dirname(args.report), exist_ok=True)
    json.dump(report, open(args.report, "w", encoding="utf-8"), ensure_ascii=False, indent=1)

    print(f"base {len(base)} + kept {len(kept)} = {report['rows']} rows -> {args.out}")
    for label, counts in report["per_label"].items():
        print(f"  {label}: {counts['before']} -> {counts['after']}")
    if report["labels_lost"]:
        print(f"labels that lost rows: {report['labels_lost']}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
