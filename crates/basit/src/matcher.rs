// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! Token-level phrase matching. Every rule works on whole words, never on
//! byte offsets, so any Arabic word is safe to slice.

use crate::tables::Tables;

pub fn is_lit(w: &str) -> bool {
    match w.strip_prefix("lit") {
        Some(rest) => !rest.is_empty() && rest.chars().all(|c| c.is_ascii_digit()),
        None => false,
    }
}

fn article_stripped(tok: &str, want: &str) -> bool {
    matches!(tok.strip_prefix("ال"), Some(r) if r == want)
}

/// One word matches when it equals the wanted word, carries the article, or
/// (first word of a phrase only) carries a conjunction before that.
pub fn word_match(tok: &str, want: &str, conj: bool) -> bool {
    if tok == want || article_stripped(tok, want) {
        return true;
    }
    if conj {
        for p in ["وال", "فال", "و", "ف"] {
            if let Some(rest) = tok.strip_prefix(p) {
                if rest == want || article_stripped(rest, want) {
                    return true;
                }
            }
        }
    }
    false
}

/// Longest match of `phrase` starting at `i`; returns the number of tokens used.
fn match_at(toks: &[String], i: usize, words: &[&str], conj: bool) -> Option<usize> {
    if i + words.len() > toks.len() {
        return None;
    }
    if !word_match(&toks[i], words[0], conj) {
        return None;
    }
    for (k, w) in words.iter().enumerate().skip(1) {
        if !word_match(&toks[i + k], w, false) {
            return None;
        }
    }
    Some(words.len())
}

pub fn find_phrase(toks: &[String], phrase: &str, conj: bool) -> Option<(usize, usize)> {
    let words: Vec<&str> = phrase.split_whitespace().collect();
    if words.is_empty() {
        return None;
    }
    for i in 0..toks.len() {
        if let Some(n) = match_at(toks, i, &words, conj) {
            return Some((i, n));
        }
    }
    None
}

pub fn has(toks: &[String], phrase: &str) -> bool {
    find_phrase(toks, phrase, true).is_some()
}

pub fn has_any(toks: &[String], list: &[String]) -> bool {
    list.iter().any(|p| has(toks, p))
}

pub fn remove_first(toks: &mut Vec<String>, phrase: &str, conj: bool) -> bool {
    match find_phrase(toks, phrase, conj) {
        Some((i, n)) => {
            toks.drain(i..i + n);
            true
        }
        None => false,
    }
}

pub fn remove_all(toks: &mut Vec<String>, phrase: &str, conj: bool) {
    while remove_first(toks, phrase, conj) {}
}

pub fn remove_any(toks: &mut Vec<String>, list: &[String]) {
    for p in list {
        remove_all(toks, p, true);
    }
}

/// First hit in a longest-first table; returns (index, len, value).
pub fn find_table<T: Clone>(
    toks: &[String],
    table: &[(String, T)],
    conj: bool,
) -> Option<(usize, usize, T)> {
    for i in 0..toks.len() {
        for (phrase, val) in table {
            let words: Vec<&str> = phrase.split_whitespace().collect();
            if let Some(n) = match_at(toks, i, &words, conj) {
                return Some((i, n, val.clone()));
            }
        }
    }
    None
}

/// Same as `find_table`, but only for a table keyed by one word.
pub fn lookup_word<T: Clone>(
    toks: &[String],
    i: usize,
    table: &[(String, T)],
    conj: bool,
) -> Option<T> {
    for (phrase, val) in table {
        if phrase.split_whitespace().count() != 1 {
            continue;
        }
        if word_match(&toks[i], phrase, conj) {
            return Some(val.clone());
        }
    }
    None
}

pub fn count(toks: &[String], phrase: &str) -> usize {
    let words: Vec<&str> = phrase.split_whitespace().collect();
    if words.is_empty() {
        return 0;
    }
    let mut n = 0;
    for i in 0..toks.len() {
        if match_at(toks, i, &words, true).is_some() {
            n += 1;
        }
    }
    n
}

pub fn place_key(tables: &Tables, w: &str) -> Option<String> {
    for (phrase, id) in &tables.places {
        if phrase.split_whitespace().count() == 1 && word_match(w, phrase, false) {
            return Some(id.clone());
        }
    }
    None
}
