// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! Minimal JSON reader: objects, arrays, strings, numbers, bools, null.
//! Written by hand so the crate keeps zero dependencies.

use std::collections::HashMap;

#[derive(Debug, Clone, PartialEq)]
pub enum Json {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Arr(Vec<Json>),
    Obj(HashMap<String, Json>),
}

pub fn parse(src: &str) -> Result<Json, String> {
    let b: Vec<char> = src.chars().collect();
    let mut i = 0usize;
    let v = value(&b, &mut i)?;
    skip_ws(&b, &mut i);
    Ok(v)
}

fn skip_ws(b: &[char], i: &mut usize) {
    while *i < b.len() && (b[*i] == ' ' || b[*i] == '\n' || b[*i] == '\r' || b[*i] == '\t') {
        *i += 1;
    }
}

fn value(b: &[char], i: &mut usize) -> Result<Json, String> {
    skip_ws(b, i);
    if *i >= b.len() {
        return Err("unexpected end".into());
    }
    match b[*i] {
        '{' => object(b, i),
        '[' => array(b, i),
        '"' => Ok(Json::Str(string(b, i)?)),
        't' => {
            *i += 4;
            Ok(Json::Bool(true))
        }
        'f' => {
            *i += 5;
            Ok(Json::Bool(false))
        }
        'n' => {
            *i += 4;
            Ok(Json::Null)
        }
        _ => number(b, i),
    }
}

fn object(b: &[char], i: &mut usize) -> Result<Json, String> {
    *i += 1;
    let mut map = HashMap::new();
    skip_ws(b, i);
    if *i < b.len() && b[*i] == '}' {
        *i += 1;
        return Ok(Json::Obj(map));
    }
    loop {
        skip_ws(b, i);
        let k = string(b, i)?;
        skip_ws(b, i);
        if *i >= b.len() || b[*i] != ':' {
            return Err("expected :".into());
        }
        *i += 1;
        let v = value(b, i)?;
        map.insert(k, v);
        skip_ws(b, i);
        if *i >= b.len() {
            return Err("unterminated object".into());
        }
        match b[*i] {
            ',' => {
                *i += 1;
            }
            '}' => {
                *i += 1;
                return Ok(Json::Obj(map));
            }
            _ => return Err("expected , or }".into()),
        }
    }
}

fn array(b: &[char], i: &mut usize) -> Result<Json, String> {
    *i += 1;
    let mut out = Vec::new();
    skip_ws(b, i);
    if *i < b.len() && b[*i] == ']' {
        *i += 1;
        return Ok(Json::Arr(out));
    }
    loop {
        out.push(value(b, i)?);
        skip_ws(b, i);
        if *i >= b.len() {
            return Err("unterminated array".into());
        }
        match b[*i] {
            ',' => {
                *i += 1;
            }
            ']' => {
                *i += 1;
                return Ok(Json::Arr(out));
            }
            _ => return Err("expected , or ]".into()),
        }
    }
}

fn string(b: &[char], i: &mut usize) -> Result<String, String> {
    skip_ws(b, i);
    if *i >= b.len() || b[*i] != '"' {
        return Err("expected string".into());
    }
    *i += 1;
    let mut s = String::new();
    while *i < b.len() {
        let c = b[*i];
        *i += 1;
        match c {
            '"' => return Ok(s),
            '\\' => {
                if *i >= b.len() {
                    break;
                }
                let e = b[*i];
                *i += 1;
                match e {
                    'n' => s.push('\n'),
                    't' => s.push('\t'),
                    'r' => s.push('\r'),
                    'b' => s.push('\u{8}'),
                    'f' => s.push('\u{c}'),
                    'u' => {
                        let mut code = 0u32;
                        for _ in 0..4 {
                            if *i >= b.len() {
                                return Err("bad escape".into());
                            }
                            let h = b[*i].to_digit(16).ok_or("bad hex")?;
                            code = code * 16 + h;
                            *i += 1;
                        }
                        if let Some(ch) = std::char::from_u32(code) {
                            s.push(ch);
                        }
                    }
                    other => s.push(other),
                }
            }
            _ => s.push(c),
        }
    }
    Err("unterminated string".into())
}

fn number(b: &[char], i: &mut usize) -> Result<Json, String> {
    let start = *i;
    while *i < b.len()
        && (b[*i].is_ascii_digit()
            || b[*i] == '-'
            || b[*i] == '+'
            || b[*i] == '.'
            || b[*i] == 'e'
            || b[*i] == 'E')
    {
        *i += 1;
    }
    let s: String = b[start..*i].iter().collect();
    s.parse::<f64>()
        .map(Json::Num)
        .map_err(|_| format!("bad number {}", s))
}

/// Collect every string value in a tree (used to build the vocabulary).
pub fn all_strings(v: &Json, out: &mut Vec<String>) {
    match v {
        Json::Str(s) => out.push(s.clone()),
        Json::Arr(items) => {
            for it in items {
                all_strings(it, out);
            }
        }
        Json::Obj(map) => {
            for (_, it) in map.iter() {
                all_strings(it, out);
            }
        }
        _ => {}
    }
}
