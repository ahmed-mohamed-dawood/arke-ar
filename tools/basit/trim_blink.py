#!/usr/bin/env python3
"""Trim minishlab/blink-multilingual-64M down to the scripts بسيط actually reads.

    python3 trim_blink.py --source /path/to/blink-raw --out work/blink

`--source` holds the three files as they come from the Hub: `model.safetensors` (f32),
`tokenizer.json` and `config.json`. What this writes into `--out`:

    tokenizer.json     the same tokenizer with only the kept tokens, ids renumbered
    keep_ids.json      the original ids kept, ascending, and the old->new map
    embeddings.f32.npy the kept rows of the embedding matrix (still f32)
    MANIFEST.json      every number this run measured

The int8 weights and `canonical_vectors.bin` are NOT made here: those are made by model2vec-rs
itself, because int8 quantisation differs between Python and Rust and a model quantised in one and
read by the other is a model nobody measured.

What is kept, and why:
  * every added token and every special token — the tokenizer's own machinery;
  * every token that is one character after the `##` prefix — the fallback that keeps a foreign
    file name from becoming [UNK];
  * every token whose characters are all Arabic, ASCII letters/digits/punctuation or a path symbol
    — the scripts a file manager reads. Everything else (CJK, Cyrillic, Devanagari, ...) goes.
"""
import argparse
import json
import os
import struct
import sys

DIM_KEYS = ("embeddings",)


def allowed_char(ch):
    o = ord(ch)
    if 0x0600 <= o <= 0x06FF or 0x0750 <= o <= 0x077F or 0x08A0 <= o <= 0x08FF:
        return True  # Arabic
    if 0xFB50 <= o <= 0xFDFF or 0xFE70 <= o <= 0xFEFF:
        return True  # Arabic presentation forms
    if ch in "٠١٢٣٤٥٦٧٨٩۰۱۲۳۴۵۶۷۸۹":
        return True
    if ch.isascii() and (ch.isalnum() or ch in " .,;:!?'\"-_/\\()[]{}@#$%&*+=<>|~`^"):
        return True
    return False


def read_header(path):
    with open(path, "rb") as handle:
        length = struct.unpack("<Q", handle.read(8))[0]
        header = json.loads(handle.read(length))
        start = 8 + length
    return header, start


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--source", required=True)
    parser.add_argument("--out", required=True)
    args = parser.parse_args()
    os.makedirs(args.out, exist_ok=True)

    tokenizer_path = os.path.join(args.source, "tokenizer.json")
    tokenizer = json.load(open(tokenizer_path, encoding="utf-8"))
    vocab = tokenizer["model"]["vocab"]
    added = tokenizer.get("added_tokens", [])
    special_ids = {row["id"] for row in added}

    keep = set(special_ids)
    single = scripted = dropped = 0
    for token, index in vocab.items():
        clean = token[2:] if token.startswith("##") else token
        if not clean:
            dropped += 1
            continue
        if len(clean) == 1:
            keep.add(index)
            single += 1
        elif all(allowed_char(ch) for ch in clean):
            keep.add(index)
            scripted += 1
        else:
            dropped += 1

    kept_ids = sorted(keep)
    old_to_new = {old: new for new, old in enumerate(kept_ids)}

    # Renumber the tokenizer: the vocabulary, the added tokens and the special ids the post
    # processor names all have to agree, or the trimmed file loads and then reads nothing.
    trimmed = json.loads(json.dumps(tokenizer))
    trimmed["model"]["vocab"] = {
        token: old_to_new[index]
        for token, index in vocab.items()
        if index in old_to_new
    }
    for row in trimmed.get("added_tokens", []):
        row["id"] = old_to_new.get(row["id"], row["id"])
    post = trimmed.get("post_processor") or {}
    text = json.dumps(post)
    for old, new in old_to_new.items():
        text = text.replace(f'"ids": [{old}]', f'"ids": [{new}]')
    json.dump(trimmed, open(os.path.join(args.out, "tokenizer.json"), "w", encoding="utf-8"),
              ensure_ascii=False)
    json.dump({"kept_ids": kept_ids, "old_to_new": old_to_new},
              open(os.path.join(args.out, "keep_ids.json"), "w", encoding="utf-8"))

    header, start = read_header(os.path.join(args.source, "model.safetensors"))
    tensor = next((name for name in DIM_KEYS if name in header), None)
    if tensor is None:
        raise SystemExit(f"no embedding tensor in {list(header)}")
    meta = header[tensor]
    rows, dim = meta["shape"]
    with open(os.path.join(args.source, "model.safetensors"), "rb") as handle:
        handle.seek(start + meta["data_offsets"][0])
        blob = handle.read(meta["data_offsets"][1] - meta["data_offsets"][0])
    try:
        import numpy as np
    except ImportError:
        raise SystemExit("pip install numpy")
    full = np.frombuffer(blob, dtype=np.float32).reshape(rows, dim)
    kept_matrix = full[kept_ids]
    np.save(os.path.join(args.out, "embeddings.f32.npy"), kept_matrix)

    manifest = {
        "source_rows": rows,
        "source_dim": dim,
        "source_dtype": meta["dtype"],
        "vocab_entries": len(vocab),
        "added_tokens": len(added),
        "kept_ids": len(kept_ids),
        "kept_single_char": single,
        "kept_scripted": scripted,
        "kept_share": round(len(kept_ids) / rows, 4),
        "dropped": dropped,
        "trimmed_f32_MB": round(kept_matrix.nbytes / 1e6, 2),
        "trimmed_int8_MB_expected": round(kept_matrix.size / 1e6, 2),
        "tokenizer_MB": round(os.path.getsize(os.path.join(args.out, "tokenizer.json")) / 1e6, 2),
        "normalizer": tokenizer.get("normalizer", {}).get("type"),
        "pre_tokenizer": [p.get("type") for p in
                          tokenizer.get("pre_tokenizer", {}).get("pretokenizers", [])],
    }
    json.dump(manifest, open(os.path.join(args.out, "MANIFEST.json"), "w", encoding="utf-8"),
              ensure_ascii=False, indent=1)
    print(json.dumps(manifest, ensure_ascii=False))
    return 0


if __name__ == "__main__":
    sys.exit(main())
