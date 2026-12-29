"""The labels whose action touches a file for good.

One set, read by both tools that count it: `measure.py` when it says how many sentences that must
be asked about came back as a destructive action, and `train.py` when it chooses between
candidates. Two copies of this list is how a candidate can look safe to one tool and dangerous to
the other.
"""

DESTRUCTIVE = {
    "trash", "permanent_delete", "move", "ui_remove", "shelf_remove", "shelf_clear",
    "rename", "rename_seq", "copy", "organize", "empty_trash",
}
