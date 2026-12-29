"""The labels whose action touches a file for good.

**Read from `tiers.tsv`, which the code writes.** Not written here: this set is the gate's own
(`ActionKind::always_confirms` and `ActionKind::destructive` in `crates/smart_assist/src/plan.rs`),
and the file beside this one is its dump. Two copies of this list is how a candidate can look safe
to one tool and dangerous to the other, and a set written here by hand was exactly that copy.

The set is read by both tools that count it: `measure.py` when it says how many sentences that
must be asked about came back as a destructive action, and `train.py` when it chooses between
candidates. `check_tiers.py` runs in CI and fails the run when the file and the code disagree.
"""

from pathlib import Path

TIERS = Path(__file__).with_name("tiers.tsv")

# `always` is a command that asks every time; `threshold` is one that asks when the plan is bigger
# than the sentence. Both touch a file for good, so both are destructive.
DESTRUCTIVE = frozenset(
    label
    for label, tier in (
        line.split("\t", 1)
        for line in TIERS.read_text(encoding="utf-8").splitlines()
        if line.strip() and not line.startswith("#")
    )
    if tier.strip() != "none"
)
