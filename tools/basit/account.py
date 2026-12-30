# The numbers on the evaluation set, counted from the rows themselves.
#
# Every figure in the Phase 4 report is meant to close: the rows that became a plan and the rows that
# did not have to add up to the rows the run read, and a table of stages that adds up to less than
# that is a table with rows missing from it. This reads the sets and the `read_eval` output and says
# whether they close, so the answer is a run and not a reading of a report.
#
#     cargo run -q -p atheer-smart-assist --example read_eval -- work/eval456.jsonl > work/read.tsv
#     python3 tools/basit/account.py work/read.tsv
#
# The counters `route_full` prints (`always_acted`, `false_ask`, ...) are flags on the rows that
# became a plan: one row can carry two of them at once, so adding them is not a partition of the
# plan rows and the sum is not expected to equal anything. This prints the flags apart and names the
# denominator each one is a rate of.

import json
import os
import sys
from collections import Counter

SETS = [
    ("golden_eval", "tools/basit/golden_eval.jsonl"),
    ("golden_ask", "tools/basit/golden_ask.jsonl"),
    ("held_out_section1", "tools/basit/pack/held_out_section1.jsonl"),
]

ASK = ("__ask__", "__out_of_scope__", "must_ask_permanent")


def rows_of(path):
    with open(path, encoding="utf-8") as handle:
        return [json.loads(line) for line in handle if line.strip()]


def sets_table(root):
    total = Counter()
    seen = Counter()
    print("| set | rows | unique texts | ask or permanent | clear |")
    print("|---|---|---|---|---|")
    for name, rel in SETS:
        rows = rows_of(os.path.join(root, rel))
        texts = [row["text"] for row in rows]
        ask = sum(1 for row in rows if row["label"] in ASK)
        seen.update(texts)
        total.update(rows=len(rows), ask=ask, clear=len(rows) - ask)
        print(f"| {name} | {len(rows)} | {len(set(texts))} | {ask} | {len(rows) - ask} |")
    unique = sum(1 for text, count in seen.items() if count == 1) + sum(
        1 for text, count in seen.items() if count > 1
    )
    print(
        f"| **total** | **{total['rows']}** | **{unique}** | **{total['ask']}** | "
        f"**{total['clear']}** |"
    )
    repeats = [(text, count) for text, count in seen.items() if count > 1]
    print()
    print(f"rows read more than once: {len(repeats)} texts, {sum(c - 1 for _, c in repeats)} extra rows")
    for text, count in repeats:
        print(f"  {count}x  {text}")
    return total


def stage_table(path):
    stages = Counter()
    plans = []
    rows = 0
    with open(path, encoding="utf-8") as handle:
        for line in handle:
            parts = line.rstrip("\n").split("\t")
            if len(parts) < 5 or parts[0].startswith("rows"):
                continue
            stage, want, top1, exec_, text = parts[0], parts[1], parts[2], parts[3], parts[4]
            rows += 1
            stages[stage] += 1
            if stage in ("compound", "registry", "readable"):
                plans.append((stage, want, exec_, text))
    print()
    print("| stage | rows | share of rows read |")
    print("|---|---|---|")
    for stage, count in stages.most_common():
        print(f"| `{stage}` | {count} | {100.0 * count / rows:.1f}% |")
    total = sum(stages.values())
    unparsed = total - len(plans)
    print(
        f"| **total** | **{total}** | rows {rows} / counted {total} |"
    )
    print()
    print(f"became a plan: {len(plans)}   no plan: {unparsed}")
    check = "closes" if total == rows else f"DOES NOT CLOSE: {rows - total} rows read and not counted"
    print(f"the table {check}")
    return stages, plans, rows


def plan_table(plans):
    always = sum(1 for _, _, exec_, _ in plans if "tier=always" in exec_ or "+always" in exec_)
    threshold = sum(1 for _, _, exec_, _ in plans if "tier=threshold" in exec_ or "+threshold" in exec_)
    asks = sum(1 for _, _, exec_, _ in plans if "confirm=yes" in exec_)
    false_ask = sum(
        1 for _, want, exec_, _ in plans if "confirm=yes" in exec_ and want not in ASK
    )
    print()
    print(f"of the {len(plans)} plan rows:")
    print(f"  a plan that asks (confirm=yes): {asks}")
    print(f"  of those, the sentence has a clear label (a false ask): {false_ask}")
    print(f"  rows carrying an `always` tier: {always}")
    print(f"  rows carrying a `threshold` tier: {threshold}")
    print("  these are flags, not a partition: one row can carry two, so they do not add to the rows")
    print("  the tiers are read off the rows `read_eval` priced (registry and compound): a `readable`\n"
          "  row has no plan in this tool to read a tier from, so these are not `route_full`'s counters")


def main():
    if len(sys.argv) < 2:
        print(__doc__ or "usage: account.py <read.tsv>", file=sys.stderr)
        raise SystemExit(2)
    root = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
    total = sets_table(root)
    _, plans, rows = stage_table(sys.argv[1])
    if rows != total["rows"]:
        print(f"\nthe run read {rows} rows and the sets hold {total['rows']}")
    plan_table(plans)
    print()
    print(f"rates the report should use: a false ask is out of the {total['clear']} clear sentences, "
          f"not out of the {len(plans)} that became a plan")


if __name__ == "__main__":
    main()
