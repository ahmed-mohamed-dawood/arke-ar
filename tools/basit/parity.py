#!/usr/bin/env python3
"""Compare this crate's fastText reader with Facebook's own implementation.

Two implementations of one model file must not disagree about what it says. The reference comes
from the C++ library (the `fasttext` Python binding is that same library) and the other from
`cargo run -p arke-smart-assist-core --bin predict`:

    python3 parity.py --model work/model.ftz --sentences work/sentences.txt

It prints the top-1 agreement, the largest probability difference, and the sentences they disagree
about — the number that says whether the Rust reader may stand in for the C++ one.

It also prints what the gate does with each answer, which is what the user feels: two readers that
name different labels but ask, act or reject the same way have not disagreed about anything a
person sees. `--dump` writes the reference answers so a later run can be compared without the C++
library installed.

`--unquantised` runs the whole comparison again on the model before quantisation (the `.bin` next
to the `.ftz`). The two runs together name the cause: a delta that is there in the `.bin` as well
is the arithmetic or the softmax; one that appears only in the `.ftz` is quantisation — `qnorm`, the
per-row scale, or the cutoff.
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


def decision(label):
    """What the gate does with a top-1 label: the thing the reader actually sees."""
    if label is None:
        return "none"
    if label == "__ask__":
        return "ask"
    if label == "__out_of_scope__":
        return "reject"
    if label == "compound":
        return "compound"
    return "act"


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
    parser.add_argument(
        "--unquantised",
        help="the same model before quantisation (.bin), compared the same way",
    )
    args = parser.parse_args()

    sentences = [line.rstrip("\n") for line in open(args.sentences, encoding="utf-8") if line.strip()]
    # Each run keeps the exit code it had: a label disagreement fails, whatever the gate says.
    failed = compare(args.model, args, sentences, "ftz")
    if args.unquantised:
        # The same model before quantisation: what the delta is when quantisation is out of it.
        failed = compare(args.unquantised, args, sentences, "bin") or failed
    return failed


def compare(model_path, args, sentences, tag):
    cpp = reference(model_path, sentences, args.k)
    rust = ours(args.predict_bin, model_path, sentences)
    if len(cpp) != len(rust):
        raise SystemExit(f"line counts differ: {len(cpp)} reference, {len(rust)} ours")

    agree = 0
    same_decision = 0
    max_delta = 0.0
    # What each side says the probabilities are out of: a reader that normalises over the k it
    # returned and one that normalises over every label agree on the order and differ by exactly
    # this, which is the shape of a small delta that never moves the top-1.
    sum_gap = [0.0, 0.0]
    disagree = []
    decision_differs = []
    for expected, got in zip(cpp, rust):
        mine = got[0]["label"] if got else None
        theirs = expected["labels"][0] if expected["labels"] else None
        if theirs == mine:
            agree += 1
        else:
            disagree.append(
                {"text": expected["text"], "reference": expected["labels"][:1], "ours": mine}
            )
        if decision(theirs) == decision(mine):
            same_decision += 1
        else:
            decision_differs.append(
                {
                    "text": expected["text"],
                    "reference": theirs,
                    "ours": mine,
                    "gate": [decision(theirs), decision(mine)],
                }
            )
        if got:
            max_delta = max(max_delta, abs(expected["probs"][0] - got[0]["prob"]))
        if expected["probs"]:
            sum_gap[0] = max(sum_gap[0], abs(sum(expected["probs"]) - 1.0))
        # The Rust reader reports what its k probabilities are out of, when it says so at all.
        if got and "prob_sum" in got[0]:
            sum_gap[1] = max(sum_gap[1], abs(got[0]["prob_sum"] - 1.0))

    report = {
        "model": tag,
        "sentences": len(cpp),
        "top1_agreement": round(agree / max(1, len(cpp)), 4),
        "decision_agreement": round(same_decision / max(1, len(cpp)), 4),
        "max_prob_delta": round(max_delta, 6),
        # [the C++ side's, the Rust side's]; the second is 0.0 when the reader reports none.
        "prob_sum_gap": [round(gap, 6) for gap in sum_gap],
        "disagreements": len(disagree),
        "decision_disagreements": len(decision_differs),
    }
    print(json.dumps(report, ensure_ascii=False))
    for row in disagree[:10]:
        print("  ", json.dumps(row, ensure_ascii=False))
    # A label that differs but a gate that does not is not a disagreement the reader can feel; one
    # that differs is the only thing that must be zero before the Rust reader stands in.
    for row in decision_differs[:10]:
        print("  GATE", json.dumps(row, ensure_ascii=False))
    if args.dump:
        # One file per model: the two runs are compared on their own.
        dump = args.dump if tag == "ftz" else f"{args.dump}.{tag}"
        json.dump(cpp, open(dump, "w", encoding="utf-8"), ensure_ascii=False, indent=1)
    return 0 if not disagree else 1


if __name__ == "__main__":
    sys.exit(main())
