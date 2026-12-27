// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! All phrase tables, loaded from `fixtures/tables.json` at runtime.
//! No table is written into the code: the fixture is the only source.

use crate::json::{self, Json};
use std::fs;

#[derive(Clone, Debug, PartialEq)]
pub enum Slot {
    Type(String),
    Ext(Vec<String>),
}

#[derive(Clone, Debug)]
pub struct Tables {
    pub verbs: Vec<(String, String)>,
    pub phrases: Vec<(String, String)>,
    pub carriers: Vec<String>,
    pub polite: Vec<String>,
    pub wrap: Vec<String>,
    pub places: Vec<(String, String)>,
    pub named_folders: Vec<String>,
    pub time: Vec<(String, String)>,
    pub modified_markers: Vec<String>,
    pub num_words: Vec<(String, u32)>,
    pub units: Vec<(String, u64)>,
    pub cmp: Vec<(String, String)>,
    pub sort: Vec<(String, String)>,
    pub tag_markers: Vec<String>,
    pub name_contains: Vec<String>,
    pub name_prefix: Vec<String>,
    pub name_named: Vec<String>,
    pub name_content: Vec<String>,
    pub ctx_this: Vec<String>,
    pub ctx_sel: Vec<String>,
    pub selectors: Vec<(String, Slot)>,
    pub compound: Vec<(String, Slot)>,
    pub guards: Vec<(String, String)>,
    pub neg: Vec<(String, String)>,
    pub cond: Vec<(String, String)>,
    pub meta: Vec<String>,
    pub filler: Vec<String>,
    pub preps: Vec<String>,
    pub drives: Vec<String>,
    pub name_index: Vec<(String, String)>,
    pub max_index_tokens: usize,
    pub vocab: Vec<String>,
    pub exec: Vec<(String, String)>,
}

fn s(v: &Json) -> String {
    match v {
        Json::Str(x) => x.clone(),
        _ => String::new(),
    }
}

fn arr(v: &Json) -> Vec<Json> {
    match v {
        Json::Arr(a) => a.clone(),
        _ => Vec::new(),
    }
}

fn obj<'a>(v: &'a Json, k: &str) -> &'a Json {
    static NULL: Json = Json::Null;
    match v {
        Json::Obj(m) => m.get(k).unwrap_or(&NULL),
        _ => &NULL,
    }
}

fn slot_of(v: &Json) -> Slot {
    if s(obj(v, "kind")) == "ext" {
        Slot::Ext(arr(obj(v, "exts")).iter().map(s).collect())
    } else {
        Slot::Type(s(obj(v, "id")))
    }
}

fn str_pairs(v: &Json) -> Vec<(String, String)> {
    arr(v)
        .iter()
        .map(|p| {
            let a = arr(p);
            (s(&a[0]), s(&a[1]))
        })
        .collect()
}

fn strs(v: &Json) -> Vec<String> {
    arr(v).iter().map(s).collect()
}

/// Longest phrase first, so a longer alias always wins over its own prefix.
fn order<T: Clone>(mut items: Vec<(String, T)>) -> Vec<(String, T)> {
    items.sort_by(|a, b| {
        let wa = a.0.split_whitespace().count();
        let wb = b.0.split_whitespace().count();
        wb.cmp(&wa)
            .then(b.0.chars().count().cmp(&a.0.chars().count()))
            .then(a.0.cmp(&b.0))
    });
    items.dedup_by(|a, b| a.0 == b.0);
    items
}

fn slots(v: &Json) -> Vec<(String, Slot)> {
    let mut out: Vec<(String, Slot)> = Vec::new();
    for p in arr(v) {
        let a = arr(&p);
        out.push((s(&a[0]), slot_of(&a[1])));
    }
    order(out)
}

impl Tables {
    pub fn load(tables_path: &str, index_path: &str) -> Result<Tables, String> {
        let tables = fs::read_to_string(tables_path).map_err(|e| e.to_string())?;
        let index = fs::read_to_string(index_path).map_err(|e| e.to_string())?;
        Tables::from_strs(&tables, &index)
    }

    /// The same tables, already in memory: the app ships them inside the binary.
    pub fn from_strs(tables: &str, index: &str) -> Result<Tables, String> {
        let raw = tables;
        let v = json::parse(&raw)?;
        let time: Vec<(String, String)> = arr(obj(&v, "time"))
            .iter()
            .map(|p| {
                let a = arr(p);
                let val = match &a[1] {
                    Json::Str(x) => x.clone(),
                    Json::Arr(parts) => parts.iter().map(s).collect::<Vec<_>>().join("|"),
                    other => format!("{:?}", other),
                };
                (s(&a[0]), val)
            })
            .collect();
        let sort: Vec<(String, String)> = arr(obj(&v, "sort"))
            .iter()
            .map(|p| {
                let a = arr(p);
                let val = match &a[1] {
                    Json::Str(x) => x.clone(),
                    Json::Arr(parts) => parts.iter().map(s).collect::<Vec<_>>().join("|"),
                    _ => String::new(),
                };
                (s(&a[0]), val)
            })
            .collect();
        let num_words: Vec<(String, u32)> = arr(obj(&v, "num_words"))
            .iter()
            .map(|p| {
                let a = arr(p);
                let n = match &a[1] {
                    Json::Num(f) => *f as u32,
                    Json::Str(x) => x.parse().unwrap_or(1),
                    _ => 1,
                };
                (s(&a[0]), n)
            })
            .collect();
        let units: Vec<(String, u64)> = arr(obj(&v, "units"))
            .iter()
            .map(|p| {
                let a = arr(p);
                let n = match &a[1] {
                    Json::Num(f) => *f as u64,
                    Json::Str(x) => x.parse().unwrap_or(1),
                    _ => 1,
                };
                (s(&a[0]), n)
            })
            .collect();
        let mut name_index: Vec<(String, String)> = Vec::new();
        {
            let idx = json::parse(index)?;
            match obj(&idx, "names") {
                Json::Obj(m) => {
                    for (k, val) in m {
                        name_index.push((k.clone(), s(val)));
                    }
                }
                _ => {}
            }
        }
        let max_index_tokens = name_index
            .iter()
            .map(|(k, _)| k.split_whitespace().count())
            .max()
            .unwrap_or(1);
        Ok(Tables {
            verbs: order(str_pairs(obj(&v, "verbs"))),
            phrases: order(str_pairs(obj(&v, "phrases"))),
            carriers: strs(obj(&v, "carriers")),
            polite: strs(obj(&v, "polite")),
            wrap: order(strs(obj(&v, "wrap")).into_iter().map(|x| (x, ())).collect())
                .into_iter()
                .map(|(x, _)| x)
                .collect(),
            places: order(str_pairs(obj(&v, "places"))),
            named_folders: strs(obj(&v, "named_folders")),
            time: order(time),
            modified_markers: strs(obj(&v, "modified_markers")),
            num_words: order(num_words),
            units: order(units),
            cmp: order(str_pairs(obj(&v, "cmp"))),
            sort: order(sort),
            tag_markers: strs(obj(&v, "tag_markers")),
            name_contains: order(
                strs(obj(&v, "name_contains"))
                    .into_iter()
                    .map(|x| (x, ()))
                    .collect(),
            )
            .into_iter()
            .map(|(x, _)| x)
            .collect(),
            name_prefix: strs(obj(&v, "name_prefix")),
            name_named: strs(obj(&v, "name_named")),
            name_content: strs(obj(&v, "name_content")),
            ctx_this: order(
                strs(obj(&v, "ctx_this"))
                    .into_iter()
                    .map(|x| (x, ()))
                    .collect(),
            )
            .into_iter()
            .map(|(x, _)| x)
            .collect(),
            ctx_sel: order(
                strs(obj(&v, "ctx_sel"))
                    .into_iter()
                    .map(|x| (x, ()))
                    .collect(),
            )
            .into_iter()
            .map(|(x, _)| x)
            .collect(),
            selectors: slots(obj(&v, "selectors")),
            compound: slots(obj(&v, "compound")),
            guards: order(str_pairs(obj(&v, "guards"))),
            neg: order(str_pairs(obj(&v, "neg"))),
            cond: order(str_pairs(obj(&v, "cond"))),
            meta: order(strs(obj(&v, "meta")).into_iter().map(|x| (x, ())).collect())
                .into_iter()
                .map(|(x, _)| x)
                .collect(),
            filler: strs(obj(&v, "filler")),
            preps: strs(obj(&v, "preps")),
            drives: strs(obj(&v, "drives")),
            name_index,
            max_index_tokens,
            vocab: strs(obj(&v, "vocab")),
            exec: arr(obj(&v, "exec"))
                .iter()
                .map(|row| {
                    let a = arr(row);
                    let kind = s(&a[1]);
                    let id = a.get(2).map(s).unwrap_or_default();
                    (
                        s(&a[0]),
                        if id.is_empty() {
                            kind
                        } else {
                            format!("{}|{}", kind, id)
                        },
                    )
                })
                .collect(),
        })
    }
}
