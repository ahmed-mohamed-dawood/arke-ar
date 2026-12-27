// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! Where a sentence this PC can carry out on its own plugs in.
//!
//! The Arabic reader that turns "حط الصورة في الشيلف" into a plan is its own feature, and this
//! is the socket it goes into: one trait, one call, and the assistant's own path (local first,
//! then the model, then a plain answer) does not change when it lands. Nothing here calls a
//! model and nothing here reaches the network.

use std::path::Path;

use crate::plan::Plan;

// How `basit` plugs in (its interface is in `basit-interface-ar.md`, and its crate has no
// dependencies and no network):
//
//   * `Parser::load(tables, name_index)` once, at startup: the two JSON files travel inside the
//     exe (`include_str!`), so there is nothing to install next to it.
//   * `parse_with(raw, context_names, selected_names)`: `context_names` is the open folder's
//     listing (the app already builds one for every message) and `selected_names` is the
//     explorer's selection.
//   * `Decision::Full(ir)` / `Decision::Plan(steps)` with `exec_kind == "plan"` becomes the
//     [`Plan`] this trait returns: `exec_id` picks the [`crate::plan::ActionKind`], `scope` and
//     `name`/`selector` pick the files, `target` is the destination, and `guards` are carried
//     onto the card as they are.
//   * `exec_kind == "tool"` (`stage_to_shelf`, `search_files`) is the app's own work: it comes
//     back as an ask, not a plan.
//   * `exec_kind == "command"` / `"request"` / `"menu"` runs the app's command by `exec_id`; no
//     model is asked and no plan is built.
//   * `Question` and `Out` answer in words: what is missing, or that this is outside the app.
//
// The app owns execution and undo; `basit` owns the words. Nothing above is written yet: it waits
// for the crate.

/// Whether a local plan may run at all, judged by its own words.
///
/// The Arabic reader's tables tie "شيلف" to the Recycle Bin, and "حط الصورة في الشيلف" means the
/// shelf, not the bin. A sentence that talks about the shelf or the tray must never delete
/// anything, whatever the tables say: a deletion only runs when the sentence itself asks for one.
/// This is checked here, in the layer that runs the plan, so a wrong table can cost a refused
/// message and not a file.
#[must_use]
pub fn allowed(text: &str, plan: &Plan) -> bool {
    let deletes = plan
        .items
        .iter()
        .any(|item| item.action.kind == crate::plan::ActionKind::MoveToTrash);
    if !deletes {
        return true;
    }
    let lower = text.to_lowercase();
    let shelf = ["شيلف", "رف ", "الرف", "shelf", "tray"];
    if shelf.iter().any(|word| lower.contains(word)) {
        return false;
    }
    let delete_words = [
        "احذف",
        "امسح",
        "حذف",
        "مسح",
        "زبالة",
        "سلة",
        "delete",
        "trash",
        "remove",
    ];
    delete_words.iter().any(|word| lower.contains(word))
}

/// A reader of commands that needs no network.
pub trait LocalReader: Send + Sync {
    /// The plan `text` asks for, when this PC can work it out on its own: `folder` is the one the
    /// user is looking at, and `None` means this is not a command it knows.
    fn read(&self, text: &str, folder: &Path) -> Option<Plan>;
}

/// A question about what is in the folder, answered without a model: no key, no network, no
/// tokens. Counting is the one thing the app already knows and the model would have to be told
/// the whole folder to work out.
///
/// It fires only on a counting question about a kind it can count, and never on a sentence that
/// asks for something to be done: a verb means a plan, and a plan is not this.
pub fn count_answer(
    text: &str,
    tally: &crate::prompt::Tally,
    lang: crate::settings::Lang,
) -> Option<String> {
    let said = text.to_lowercase();
    let counting = ["كام", "كم ", "عدد", "how many", "count"]
        .iter()
        .any(|word| said.contains(word));
    if !counting {
        return None;
    }
    // A change, not a question.
    if [
        "اعمل", "انقل", "امسح", "احذف", "غيّر", "غير ", "rename", "move", "delete", "create",
    ]
    .iter()
    .any(|verb| said.contains(verb))
    {
        return None;
    }
    // An extension named outright wins: "كام pdf هنا" is about that extension, not about documents.
    for (ext, count) in tally.ext.iter() {
        if said.contains(ext.as_str()) {
            return Some(say(*count, ext, lang));
        }
    }
    let kinds: [(&str, &[&str]); 6] = [
        (
            "image",
            &["صور", "صورة", "صوره", "image", "picture", "photo"],
        ),
        ("video", &["فيديو", "فيديوهات", "مقاطع", "video"]),
        (
            "audio",
            &["صوت", "أغاني", "اغاني", "صوتيات", "audio", "song"],
        ),
        ("document", &["مستند", "مستندات", "ورق", "document", "doc "]),
        ("archive", &["أرشيف", "ارشيف", "مضغوط", "archive", "zip"]),
        ("other", &["ملفات", "ملف ", "file"]),
    ];
    for (kind, words) in kinds {
        if words.iter().any(|word| said.contains(word)) {
            let count = tally.kinds.get(kind).copied().unwrap_or(0);
            return Some(say(count, kind, lang));
        }
    }
    if ["فولدر", "مجلد", "folder"]
        .iter()
        .any(|word| said.contains(word))
    {
        return Some(say(tally.folders, "folder", lang));
    }
    None
}

/// The sentence, in the language the app is showing.
fn say(count: usize, what: &str, lang: crate::settings::Lang) -> String {
    // An extension is named as it is: "12 ملف pdf", not "12 ملفات".
    if !matches!(
        what,
        "image" | "video" | "audio" | "document" | "archive" | "folder" | "other"
    ) {
        return match (count, lang) {
            (0, crate::settings::Lang::Ar) => format!("مفيش ملفات {what} في الفولدر ده."),
            (1, crate::settings::Lang::Ar) => format!("في ملف {what} واحد في الفولدر ده."),
            (n, crate::settings::Lang::Ar) => format!("في {n} ملفات {what} في الفولدر ده."),
            (0, crate::settings::Lang::En) => format!("There are no {what} files in this folder."),
            (n, crate::settings::Lang::En) => format!("There are {n} {what} files in this folder."),
        };
    }
    // The plural and the "one" phrase, because "1 صور" is not Arabic.
    let (plural, one) = match what {
        "image" => ("صور", "صورة واحدة"),
        "video" => ("فيديوهات", "فيديو واحد"),
        "audio" => ("ملفات صوتية", "ملف صوتي واحد"),
        "document" => ("مستندات", "مستند واحد"),
        "archive" => ("ملفات مضغوطة", "ملف مضغوط واحد"),
        "folder" => ("فولدرات", "فولدر واحد"),
        "other" => ("ملفات", "ملف واحد"),
        _ => ("ملفات", "ملف واحد"),
    };
    let english = match what {
        "image" => "images",
        "video" => "videos",
        "audio" => "audio files",
        "document" => "documents",
        "archive" => "archives",
        "folder" => "folders",
        "other" => "files",
        _ => "files",
    };
    match lang {
        crate::settings::Lang::En => {
            if count == 0 {
                format!("There are no {english} in this folder.")
            } else {
                format!("There are {count} {english} in this folder.")
            }
        }
        crate::settings::Lang::Ar => match count {
            0 => format!("مفيش {plural} في الفولدر ده."),
            1 => format!("في {one} في الفولدر ده."),
            _ => format!("في {count} {plural} في الفولدر ده."),
        },
    }
}

#[cfg(test)]
#[expect(
    clippy::unwrap_used,
    reason = "a test that cannot set up its own data should fail loudly, not return early"
)]
mod tests {
    use super::*;
    use crate::plan::{Action, ActionKind, PlanItem};

    fn plan(kind: ActionKind) -> Plan {
        Plan {
            summary: String::new(),
            items: vec![PlanItem {
                action: Action {
                    kind,
                    path: "C:/pictures/one.png".into(),
                    to: None,
                    name: None,
                },
                selected: true,
                clash: None,
                refused: None,
            }],
        }
    }

    /// The shelf is not the bin: a sentence about the shelf never deletes, even when the tables
    /// say `move_to_trash`, and a sentence that does ask to delete still may.
    #[test]
    fn a_counting_question_is_answered_without_a_model() {
        let mut tally = crate::prompt::Tally::default();
        for _ in 0..12 {
            tally.add(false, "jpg");
        }
        tally.add(false, "pdf");
        tally.add(true, "");
        let said = count_answer("فين كام صورة هنا", &tally, crate::settings::Lang::Ar)
            .expect("a count, not a model call");
        assert_eq!(said, "في 12 صور في الفولدر ده.");
        assert_eq!(
            count_answer(
                "how many images are here",
                &tally,
                crate::settings::Lang::En
            )
            .expect("a count"),
            "There are 12 images in this folder."
        );
        assert_eq!(
            count_answer("كام pdf هنا", &tally, crate::settings::Lang::Ar).expect("by extension"),
            "في ملف pdf واحد في الفولدر ده."
        );
        assert_eq!(
            count_answer("كام فولدر هنا", &tally, crate::settings::Lang::Ar).expect("folders"),
            "في فولدر واحد في الفولدر ده."
        );
    }

    #[test]
    fn a_change_is_never_answered_as_a_count() {
        let mut tally = crate::prompt::Tally::default();
        tally.add(false, "jpg");
        assert!(count_answer("اعمل فولدر اسمه صور", &tally, crate::settings::Lang::Ar).is_none());
        assert!(count_answer("امسح الصور القديمة", &tally, crate::settings::Lang::Ar).is_none());
        assert!(count_answer("إيه الجديد هنا؟", &tally, crate::settings::Lang::Ar).is_none());
    }

    #[test]
    fn the_shelf_never_deletes() {
        let trash = plan(ActionKind::MoveToTrash);
        assert!(!allowed("حط الصورة في الشيلف", &trash));
        assert!(!allowed("حطها في الرف", &trash));
        assert!(!allowed("put it on the shelf", &trash));
        assert!(allowed("امسح الصورة", &trash));
        assert!(allowed("حطها في السلة", &trash));
        // A move is not a deletion, and nothing about it is refused.
        assert!(allowed("حط الصورة في الشيلف", &plan(ActionKind::MoveFile)));
    }
}
