#!/usr/bin/env python3
"""One definition of destructive, held to the code.

`tiers.tsv` is what the Python tools read; `--dump-tiers` is what the gate says. This compares the
two and exits non-zero on any difference, so the set cannot drift away from
`ActionKind::destructive` without a run going red. It also checks that every label the corpus
writes has a tier at all: a label nobody gave a tier to would reach the tools as "not destructive"
without anyone deciding that.

    cargo run -q -p atheer-smart-assist --example route_eval -- --dump-tiers > /tmp/tiers.tsv
    python tools/basit/check_tiers.py /tmp/tiers.tsv
"""

import json
import pathlib
import sys

HERE = pathlib.Path(__file__).resolve().parent


def read_tiers(path):
    """`label -> tier`, with the header lines the dump keeps skipped."""
    tiers = {}
    for line in path.read_text(encoding="utf-8").splitlines():
        line = line.strip()
        if not line or line.startswith("#"):
            continue
        label, tier = line.split("\t", 1)
        tiers[label] = tier.strip()
    return tiers


def main(argv):
    if len(argv) != 2:
        print("usage: check_tiers.py <dump from --dump-tiers>", file=sys.stderr)
        return 2
    code = read_tiers(pathlib.Path(argv[1]))
    tree = read_tiers(HERE / "tiers.tsv")

    problems = []
    for label in sorted(set(code) | set(tree)):
        if label not in tree:
            problems.append(f"{label}: the code has a tier for it, tiers.tsv does not")
        elif label not in code:
            problems.append(f"{label}: tiers.tsv has it, the code does not")
        elif code[label] != tree[label]:
            problems.append(f"{label}: the code says {code[label]}, tiers.tsv says {tree[label]}")

    for name in ("labels_corpus.json", "labels_golden.json"):
        path = HERE / name
        if not path.exists():
            continue
        for label in json.loads(path.read_text(encoding="utf-8")):
            if label not in tree:
                problems.append(f"{label}: a label in {name}, with no tier in tiers.tsv")

    if problems:
        print("tiers.tsv and the code disagree:", file=sys.stderr)
        for problem in problems:
            print(f"  {problem}", file=sys.stderr)
        print(
            "regenerate: cargo run -q -p atheer-smart-assist --example route_eval -- "
            "--dump-tiers > tools/basit/tiers.tsv",
            file=sys.stderr,
        )
        return 1

    destructive = sorted(label for label, tier in tree.items() if tier != "none")
    print(f"one definition: {len(tree)} labels, {len(destructive)} destructive, tiers.tsv matches the code")
    print("  destructive: " + " ".join(destructive))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
