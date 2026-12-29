#!/usr/bin/env python3
"""Build the folder the rows are read in, so a name a sentence mentions is on disk.

`read_eval` reads every sentence in an empty folder by default, which is the case where no name a
plan needs from the listing exists. To measure the other case — the names are there — this writes a
folder holding a file for every word and every two-word run of the corpus's own sentences, and a
directory for the words people name a place with.

It is deliberately generous: it makes *every* name present rather than guessing which one a sentence
meant, so the number it feeds is an upper bound ("if the name is there, what can the reader plan"),
not a picture of a real folder. The words come from the corpus, never from a list written by hand.

    python3 tools/basit/fixtures.py predictions.jsonl work/fixtures
"""
import json
import os
import re
import sys

PLACES = ["Downloads", "Desktop", "Documents", "Pictures", "Music", "Videos", "تحميل", "سطح المكتب",
          "المستندات", "الصور", "الموسيقى", "الفيديوهات"]
SAFE = re.compile(r"[^\w\u0600-\u06FF ._-]+")


def names(text):
    words = [w for w in SAFE.sub(" ", text).split() if len(w) > 1]
    yield from words
    for a, b in zip(words, words[1:]):
        yield f"{a} {b}"


def main():
    source, out = sys.argv[1], sys.argv[2]
    os.makedirs(out, exist_ok=True)
    made = 0
    for line in open(source, encoding="utf-8"):
        line = line.strip()
        if not line:
            continue
        text = json.loads(line).get("text", "")
        for name in names(text):
            path = os.path.join(out, name)
            if len(path) > 200 or os.path.exists(path):
                continue
            try:
                open(path, "w").close()
                made += 1
            except OSError:
                pass
    for place in PLACES:
        path = os.path.join(out, place)
        if not os.path.exists(path):
            os.makedirs(path, exist_ok=True)
            made += 1
    print(f"fixtures: {made} names in {out}")


if __name__ == "__main__":
    main()
