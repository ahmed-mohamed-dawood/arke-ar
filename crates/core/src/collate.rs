// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! Name order as File Explorer has it (#331): Windows' sort keys for the user's language, with
//! numbers compared as numbers and case ignored. Atheer's own order (`sort::natural_cmp`) compared
//! everything that isn't ASCII by code point, so names in Japanese, Chinese and other scripts came
//! out in a different order than in File Explorer, most of all with Japanese as the system
//! language.
//!
//! A sort key is bytes that compare the way the names do (`LCMapStringEx` with `LCMAP_SORTKEY`).
//! Comparing two names through Windows on every comparison is five times slower than Atheer's order;
//! a key made once per name and compared as bytes makes sorting faster than before. The keys live
//! only in memory, next to the entry ([`crate::entry::Entry::collation`]); they are never written
//! to disk, since Windows updates can change them. A folder's listing makes them on its own
//! thread, spread over the cores for big folders ([`prepare`]); other lists make them when they
//! are sorted by name.
//!
//! Where Windows can't make keys (other systems, or the call fails) the order is
//! `sort::natural_cmp`, as before.

use std::sync::{Arc, OnceLock};

use crate::entry::Entry;

/// Below this many entries keys are made on the calling thread.
const PARALLEL_FROM: usize = 4096;

/// Whether names are ordered by Windows' sort keys; checked once.
pub fn available() -> bool {
    static AVAILABLE: OnceLock<bool> = OnceLock::new();
    *AVAILABLE.get_or_init(|| imp::key("a10").is_some())
}

/// The sort key for `name`. A name Windows can't make a key for (which a valid name shouldn't
/// be) gets one that sorts after every real key, in natural order among themselves, so the order
/// stays total.
pub(crate) fn key(name: &str) -> Arc<[u8]> {
    let form = sort_form(name);
    imp::key(&form).unwrap_or_else(|| {
        let mut out = vec![0xFF, 0xFF];
        out.extend_from_slice(form.to_lowercase().as_bytes());
        out.into()
    })
}

/// #49: an Arabic name as the alphabet orders it: one letter for the hamza forms, one yaa, the
/// taa marbuta as a haa, no tashkeel and no tatweel, and without the `ال` of the definite article.
/// `الكتاب` sorts with `كتاب`, and `مُحَمَّد` with `محمد`. Other names are handed back as they are.
pub(crate) fn sort_form(name: &str) -> std::borrow::Cow<'_, str> {
    let folded = crate::arabic::fold(name);
    match without_article(&folded) {
        Some(rest) if rest.len() < folded.len() => std::borrow::Cow::Owned(rest.to_owned()),
        _ => folded,
    }
}

/// `text` without a leading `ال` that starts a word (the definite article), or `None`.
fn without_article(text: &str) -> Option<&str> {
    let rest = text.strip_prefix("ال")?;
    let next = rest.chars().next()?;
    // An Arabic letter, not another alef or a lam: `الا` and `الل` are words of their own.
    let letter = matches!(next, '\u{0621}'..='\u{064A}');
    (letter && !matches!(next, 'ا' | 'ل')).then_some(rest)
}

/// A name's place in an alphabetical list: the bytes to sort by, as the user's Windows orders
/// them, with the definite article and the hamza forms folded the way a person reads them
/// ([`sort_form`]). The Start menu's programs are one such list.
pub fn alphabet_key(name: &str) -> Arc<[u8]> {
    key(name)
}

/// Where a group stands among the others: the ones that are not letters first, then Arabic, then
/// Latin — the order the rail is read in, and the order the list is sorted by.
pub fn group_rank(letter: char) -> u8 {
    match letter {
        '#' => 0,
        '\u{0600}'..='\u{06FF}' => 1,
        _ => 2,
    }
}

/// The letter an alphabetical list stands `name` under: its first letter once folded, the hamza
/// forms of alef under «أ», a Latin letter upper-cased, and «#» for anything that is not a letter.
pub fn group_letter(name: &str) -> char {
    match sort_form(name).chars().next() {
        // The folded alef is every one of آ أ إ ا: one group, written the way it is read.
        Some('\u{0627}') => 'أ',
        Some(letter) if letter.is_ascii_alphabetic() => letter.to_ascii_uppercase(),
        Some(letter) if letter.is_alphabetic() => letter,
        _ => '#',
    }
}

/// The sort key for `name` in language `locale` (`zh-CN`), for tests that need one language's
/// order whatever the machine's is.
#[cfg(all(test, windows))]
pub(crate) fn key_for(locale: &str, name: &str) -> Option<Arc<[u8]>> {
    imp::key_for(locale, name)
}

/// Makes the keys `entries` don't have yet; on several threads for big lists. Does nothing where
/// names aren't ordered by keys.
pub fn prepare(entries: &[Entry]) {
    if !available() {
        return;
    }
    let threads = std::thread::available_parallelism().map_or(1, std::num::NonZero::get);
    if entries.len() < PARALLEL_FROM || threads < 2 {
        for entry in entries {
            entry.collation();
        }
        return;
    }
    let chunk = entries.len().div_ceil(threads.min(8));
    std::thread::scope(|scope| {
        for part in entries.chunks(chunk) {
            scope.spawn(move || {
                for entry in part {
                    entry.collation();
                }
            });
        }
    });
}

#[cfg(windows)]
mod imp {
    use windows::Win32::Foundation::LPARAM;
    use windows::Win32::Globalization::{
        LCMAP_SORTKEY, LCMapStringEx, NORM_IGNORECASE, SORT_DIGITSASNUMBERS,
    };
    use windows::core::PCWSTR;

    /// What File Explorer's `StrCmpLogicalW` does: case ignored, digits as numbers.
    const FLAGS: u32 = LCMAP_SORTKEY | NORM_IGNORECASE.0 | SORT_DIGITSASNUMBERS.0;

    pub(super) fn key(name: &str) -> Option<std::sync::Arc<[u8]>> {
        key_in(PCWSTR::null(), name)
    }

    /// The key in the given language; tests pin one.
    #[cfg(test)]
    pub(super) fn key_for(locale: &str, name: &str) -> Option<std::sync::Arc<[u8]>> {
        let locale = crate::wide(locale);
        key_in(PCWSTR(locale.as_ptr()), name)
    }

    /// Longest name, in bytes, whose key is made on the stack. Its UTF-16 has no more units.
    const SHORT_NAME: usize = 256;
    /// Longest key, in bytes, made there. A name of usual length has one of about 90.
    const SHORT_KEY: usize = 512;

    /// A name of usual length takes one call and no allocation but the key.
    fn key_in(locale: PCWSTR, name: &str) -> Option<std::sync::Arc<[u8]>> {
        if name.is_empty() {
            return Some(std::sync::Arc::from(&[][..]));
        }
        if name.len() <= SHORT_NAME {
            let mut wide = [0u16; SHORT_NAME];
            let len = wide
                .iter_mut()
                .zip(name.encode_utf16())
                .fold(0, |len, (slot, unit)| {
                    *slot = unit;
                    len + 1
                });
            if let Some(key) = mapped(locale, &wide[..len], &mut [0u16; SHORT_KEY]) {
                return Some(key);
            }
        }
        key_of_any_length(locale, name)
    }

    /// The key of a name whatever its length and its key's: Windows is asked for the size first.
    pub(super) fn key_of_any_length(locale: PCWSTR, name: &str) -> Option<std::sync::Arc<[u8]>> {
        let wide: Vec<u16> = name.encode_utf16().collect();
        // With LCMAP_SORTKEY the destination is bytes and its size is counted in bytes. A null
        // locale name is the user's locale (LOCALE_NAME_USER_DEFAULT).
        // SAFETY: size query only; no buffer.
        let need = unsafe { LCMapStringEx(locale, FLAGS, &wide, None, None, None, LPARAM(0)) };
        let need = usize::try_from(need).ok().filter(|&n| n > 0)?;
        mapped(locale, &wide, &mut vec![0u16; need])
    }

    /// The key of `name`, made in `buf`. `None` if it takes more bytes than `buf` has units.
    fn mapped(locale: PCWSTR, name: &[u16], buf: &mut [u16]) -> Option<std::sync::Arc<[u8]>> {
        // The wrapper passes the slice's length as the size, which the call reads as bytes: `buf`
        // has twice the room it is told about.
        // SAFETY: the call writes at most `buf.len()` bytes into `buf`, which holds twice that.
        let got =
            unsafe { LCMapStringEx(locale, FLAGS, name, Some(&mut *buf), None, None, LPARAM(0)) };
        let got = usize::try_from(got).ok().filter(|&n| n > 0)?;
        // SAFETY: the call wrote `got` bytes at the start of `buf`.
        let bytes = unsafe { std::slice::from_raw_parts(buf.as_ptr().cast::<u8>(), got) };
        Some(std::sync::Arc::from(bytes))
    }
}

#[cfg(not(windows))]
mod imp {
    pub(super) const fn key(_: &str) -> Option<std::sync::Arc<[u8]>> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entry::EntryKind;
    use crate::sort::{SortColumn, SortSpec};

    /// The programs of a Start menu, as a person reads them: the article folded away, the hamza
    /// forms under one letter, and the groups the rail shows coming out of the order itself.
    #[test]
    fn alphabet_order_and_groups() {
        let mut names = vec![
            "الملفات",
            "الحاسبة",
            "الطرفية",
            "الصور",
            "الملاحظات",
            "البريد",
            "الإعدادات",
            "المتصفح",
        ];
        names.sort_by_key(|name| alphabet_key(name));
        assert_eq!(
            names,
            vec![
                "الإعدادات",
                "البريد",
                "الحاسبة",
                "الصور",
                "الطرفية",
                "المتصفح",
                "الملاحظات",
                "الملفات",
            ]
        );
        let mut groups: Vec<char> = Vec::new();
        for name in &names {
            let letter = group_letter(name);
            if groups.last() != Some(&letter) {
                groups.push(letter);
            }
        }
        assert_eq!(groups, vec!['أ', 'ب', 'ح', 'ص', 'ط', 'م']);
        // Anything that is not a letter is one group, and it stands first.
        assert_eq!(group_letter("7-Zip"), '#');
        assert_eq!(group_letter(""), '#');
        assert!(group_rank('#') < group_rank('أ'));
    }

    fn file(name: &str) -> Entry {
        Entry::new(name, EntryKind::File, 0, None, 0)
    }

    fn sorted(names: &[&str]) -> Vec<String> {
        let mut v: Vec<Entry> = names.iter().map(|n| file(n)).collect();
        SortSpec::by(SortColumn::Name, true, false).sort(&mut v);
        v.iter().map(|e| e.name.to_string()).collect()
    }

    /// Atheer's name order is File Explorer's: `StrCmpLogicalW`, in the user's language, for names
    /// in several scripts, with numbers, symbols, case and full-width forms (#331).
    #[cfg(windows)]
    #[test]
    fn names_sort_as_file_explorer_sorts_them() {
        use crate::wide;
        use windows::Win32::UI::Shell::StrCmpLogicalW;
        use windows::core::PCWSTR;
        let names = [
            "写真10.jpg",
            "写真2.jpg",
            "ファイル",
            "ふぁいる",
            "ﾌｧｲﾙ",
            "日本語",
            "東京",
            "资料",
            "資料",
            "報告",
            "会議記録",
            "Éclair",
            "eclair",
            "über",
            "Zebra",
            "zebra",
            "_notes",
            "01 notes",
            "#tag8",
            "#tag008",
            "file10",
            "file2",
            "File1",
            "(1) copy",
            "-dash",
            "~tilde",
            "[x]",
            "ａｂｃ",
            "abc",
            "１２",
            "12",
            "αβγ",
            "Ωmega",
            "кириллица",
            "한국어",
            "a b",
            "a_b",
            "a-b",
        ];
        let mut expected: Vec<&str> = names.to_vec();
        expected.sort_by(|a, b| {
            let (wa, wb) = (wide(a), wide(b));
            // SAFETY: NUL-terminated strings that live through the call.
            let r = unsafe { StrCmpLogicalW(PCWSTR(wa.as_ptr()), PCWSTR(wb.as_ptr())) };
            r.cmp(&0).then_with(|| a.cmp(b))
        });
        assert!(available());
        assert_eq!(sorted(&names), expected);
    }

    /// A key made on the stack is the one Windows gives when it is asked for the size first, and
    /// so is the key of a name, or with a key, too long for that.
    #[cfg(windows)]
    #[test]
    fn keys_are_the_same_however_they_are_made() {
        use windows::core::PCWSTR;
        let names = [
            "a".to_owned(),
            "Report 12 final.txt".to_owned(),
            "写真10 ファイル ﾌｧｲﾙ.jpg".to_owned(),
            "\u{1F389} Über Ωmega кириллица 한국어".to_owned(),
            "0123456789".repeat(25),
            "é".repeat(128),
            "長".repeat(85),
            "長".repeat(255),
            "x".repeat(256),
            "x".repeat(257),
        ];
        for name in names {
            assert_eq!(
                imp::key(&name),
                imp::key_of_any_length(PCWSTR::null(), &name),
                "{name}"
            );
        }
        assert_eq!(imp::key("").as_deref(), Some(&[][..]));
    }

    /// #49: Arabic names are ordered by the Arabic alphabet, the `ال` of the article ignored and
    /// the tashkeel with it: `الكتاب` sorts where `كتاب` does, not under the alef.
    #[test]
    fn arabic_names_sort_by_the_alphabet_without_the_article() {
        // `مُحَمَّد` and `محمد` are one name in the alphabet's eyes, so the exact name settles which
        // of the two comes first: the one without the tashkeel, whose letters come before it.
        assert_eq!(
            sorted(&["الكتاب", "باب", "تاج", "كتاب مقدس", "مُحَمَّد", "محمد"]),
            ["باب", "تاج", "الكتاب", "كتاب مقدس", "محمد", "مُحَمَّد"]
        );
        // The two yaas and the taa marbuta are one letter each, so the order is the alphabet's.
        // The taa marbuta is a haa, so `هدية` is `هديه`: `هدي` is a prefix of it and comes first.
        assert_eq!(
            sorted(&["هدية", "هدي", "مدرسة", "مصطفى", "مصطفي"]),
            ["مدرسة", "مصطفى", "مصطفي", "هدي", "هدية"]
        );
    }

    #[test]
    fn numbers_compare_as_numbers() {
        assert_eq!(
            sorted(&["file10", "file2", "file1"]),
            ["file1", "file2", "file10"]
        );
    }

    /// A name without a Windows key goes after every real one, in a total order.
    #[test]
    #[cfg_attr(not(windows), ignore = "Windows sort keys")]
    fn names_without_a_key_go_last() {
        let mut keys = [key("b"), key("a")];
        keys.sort();
        let lost: Arc<[u8]> = {
            let mut out = vec![0xFF, 0xFF];
            out.extend_from_slice(b"a");
            out.into()
        };
        assert!(keys.iter().all(|k| *k < lost));
    }

    #[test]
    fn big_lists_get_every_key_on_several_threads() {
        let entries: Vec<Entry> = (0..PARALLEL_FROM * 3)
            .map(|i| file(&format!("f{i}")))
            .collect();
        prepare(&entries);
        if available() {
            assert!(entries.iter().all(|e| e.collation.get().is_some()));
        }
    }

    /// Rows of an expanded folder are ordered by their own path, not by the child's name alone.
    #[test]
    fn a_nested_row_gets_a_key_for_its_own_name() {
        let parent = Entry::new("b", EntryKind::Dir, 0, None, 0);
        let child = file("a");
        let _ = child.collation();
        let row = crate::tree::nested(&parent, &child);
        assert_eq!(row.collation(), &*key(&row.name));
    }
}
