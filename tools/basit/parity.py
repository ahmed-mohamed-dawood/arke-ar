#!/usr/bin/env python3
"""Compare this crate's fastText reader with Facebook's own implementation.

Two implementations of one model file must not disagree about what it says. The reference comes
from the C++ library (the `fasttext` Python binding is that same library) and the other from
`cargo run -p arke-smart-assist-core --bin predict`:

    python3 parity.py --model work/model.ftz --sentences work/sentences.txt

It prints the top-1 agreement, the largest probability difference, and the sentences they disagree
about — the number that says whether the Rust reader may stand in for the C++ one.
"""
import argparse
import json
import subprocess
import sys


def reference(model_path, sentences, k):
    try:
        import fasttext  # the C++ library, through its binding
    except ImportError:
        raise SystemExit("pip install fasttext-wheel (and numpy<2) for the reference side")
    model = fasttext.load_model(model_path)
    out = []
    for text in sentences:
        labels, probs = model.predict(text, k=k)
        out.append(
            {
                "text": text,
                "labels": [label.replace("__label__", "") for label in labels],
                "probs": [round(float(p), 6) for p in probs],
            }
        )
    return out


def ours(predict_bin, model_path, sentences):
    payload = "\n".join(sentences) + "\n"
    result = subprocess.run(
        [predict_bin, model_path], input=payload, capture_output=True, text=True, check=True
    )
    return [json.loads(line) for line in result.stdout.splitlines() if line.strip()]


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--model", required=True)
    parser.add_argument("--sentences", required=True)
    parser.add_argument("--predict-bin", default="target/debug/predict")
    parser.add_argument("--k", type=int, default=3)
    parser.add_argument("--dump", help="write the reference answers here as JSON")
    args = parser.parse_args()

    sentences = [line.rstrip("\n") for line in open(args.sentences, encoding="utf-8") if line.strip()]
    cpp = reference(args.model, sentences, args.k)
    rust = ours(args.predict_bin, args.model, sentences)
    if len(cpp) != len(rust):
        raise SystemExit(f"line counts differ: {len(cpp)} reference, {len(rust)} ours")

    agree = 0
    max_delta = 0.0
    disagree = []
    for expected, got in zip(cpp, rust):
        mine = got[0]["label"] if got else None
        if expected["labels"] and expected["labels"][0] == mine:
            agree += 1
        else:
            disagree.append(
                {"text": expected["text"], "reference": expected["labels"][:1], "ours": mine}
            )
        if got:
            max_delta = max(max_delta, abs(expected["probs"][0] - got[0]["prob"]))

    report = {
        "sentences": len(cpp),
        "top1_agreement": round(agree / max(1, len(cpp)), 4),
        "max_prob_delta": round(max_delta, 6),
        "disagreements": len(disagree),
    }
    print(json.dumps(report, ensure_ascii=False))
    for row in disagree[:10]:
        print("  ", json.dumps(row, ensure_ascii=False))
    if args.dump:
        json.dump(cpp, open(args.dump, "w", encoding="utf-8"), ensure_ascii=False, indent=1)
    return 0 if not disagree else 1


if __name__ == "__main__":
    sys.exit(main())
