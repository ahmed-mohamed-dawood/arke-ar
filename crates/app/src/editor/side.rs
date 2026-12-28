//! The list beside the text: the files of the folder the open file is in, and how much of the
//! window it takes.
//!
//! One editor, three widths: put away, a rail of icons, or the list. Which one is a setting, not a
//! different screen, so the text keeps the same code whichever is chosen.

use std::path::PathBuf;

use gpui::{AnyElement, ClickEvent, Context, SharedString, Window, div, prelude::*, px};

use super::Editor;
use crate::theme;

/// How much of the window the list takes.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Side {
    /// Nothing but the text.
    Hidden,
    /// The list, beside the text.
    Fixed,
    /// A rail of icons; the list opens from it.
    Collapsed,
}

impl Side {
    /// The next of the three, in the order the key walks them: away, the list, the rail.
    pub(crate) fn next(self) -> Self {
        match self {
            Self::Hidden => Self::Fixed,
            Self::Fixed => Self::Collapsed,
            Self::Collapsed => Self::Hidden,
        }
    }

    /// Whether the list is drawn at all.
    pub(crate) fn shows(self) -> bool {
        !matches!(self, Self::Hidden)
    }
}

/// One file of the folder, as the list shows it.
pub(crate) struct Row {
    pub(crate) name: String,
    pub(crate) dir: bool,
    pub(crate) path: PathBuf,
    /// The file this window has open.
    pub(crate) open: bool,
}

/// The list, as wide as the setting says; nothing when it is put away.
pub(crate) fn bar(
    rows: &[Row],
    side: Side,
    heading: &str,
    cx: &mut Context<Editor>,
) -> Option<AnyElement> {
    match side {
        Side::Hidden => None,
        Side::Collapsed => Some(rail().into_any_element()),
        Side::Fixed => Some(fixed(rows, heading, cx).into_any_element()),
    }
}

/// The rail: one button, which the window's key also walks.
fn rail() -> impl IntoElement {
    div()
        .id("side-rail")
        .w(px(56.))
        .h_full()
        .flex()
        .flex_col()
        .items_center()
        .pt(px(10.))
        .bg(theme::surface())
        .border_l(px(1.))
        .border_color(theme::line())
        .child(
            div()
                .w(px(34.))
                .h(px(34.))
                .rounded(px(9.))
                .bg(theme::wash_strong()),
        )
}

/// The list: every file of the folder, the open one marked.
fn fixed(rows: &[Row], heading: &str, cx: &mut Context<Editor>) -> impl IntoElement {
    let mut list = div().flex().flex_col().gap(px(2.)).overflow_hidden();
    for row in rows {
        let text = if row.open {
            theme::text()
        } else {
            theme::text_muted()
        };
        let icon = if row.dir {
            theme::text_subtle()
        } else {
            theme::line_strong()
        };
        let path = row.path.clone();
        list = list.child(
            div()
                .id(SharedString::from(format!("row-{}", row.name)))
                .flex()
                .items_center()
                .gap(px(8.))
                .px(px(10.))
                .py(px(5.))
                .rounded(px(8.))
                .cursor_pointer()
                .on_click(cx.listener(
                    move |editor: &mut Editor,
                          _: &ClickEvent,
                          window: &mut Window,
                          cx: &mut Context<Editor>| {
                        editor.open_file(path.clone(), window, cx);
                    },
                ))
                .bg(if row.open {
                    theme::wash_strong()
                } else {
                    theme::wash()
                })
                .child(
                    div()
                        .w(px(12.))
                        .h(px(12.))
                        .rounded(px(3.))
                        .border(px(1.))
                        .border_color(icon),
                )
                .child(
                    div()
                        .text_size(px(13.))
                        .text_color(text)
                        .child(row.name.clone()),
                ),
        );
    }
    div()
        .id("side")
        .w(px(330.))
        .h_full()
        .flex()
        .flex_col()
        .p(px(10.))
        .bg(theme::surface())
        .border_l(px(1.))
        .border_color(theme::line())
        .child(
            div()
                .px(px(10.))
                .py(px(6.))
                .text_size(px(11.))
                .text_color(theme::text_subtle())
                .child(heading.to_owned()),
        )
        .child(list)
}

/// The files of `folder`, the one at `open` marked, for the list: folders first, then by name.
pub(crate) fn rows_of(
    folder: &std::path::Path,
    open: &std::path::Path,
    list: impl Iterator<Item = (String, bool)>,
) -> Vec<Row> {
    let mut rows: Vec<Row> = list
        .map(|(name, dir)| Row {
            path: folder.join(&name),
            open: folder.join(&name) == open,
            dir,
            name,
        })
        .collect();
    rows.sort_by(|a, b| b.dir.cmp(&a.dir).then_with(|| a.name.cmp(&b.name)));
    rows
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    /// The key walks the three widths and comes back to where it started.
    #[test]
    fn the_key_walks_the_three_widths() {
        assert_eq!(Side::Hidden.next(), Side::Fixed);
        assert_eq!(Side::Fixed.next(), Side::Collapsed);
        assert_eq!(Side::Collapsed.next(), Side::Hidden);
        assert!(!Side::Hidden.shows());
        assert!(Side::Fixed.shows() && Side::Collapsed.shows());
    }

    /// Folders come first, then the files by name, and the open one is marked.
    #[test]
    fn folders_first_then_names() {
        let folder = Path::new(r"C:\w");
        let rows = rows_of(
            folder,
            &folder.join("ب.txt"),
            vec![
                ("ب.txt".to_owned(), false),
                ("مجلد".to_owned(), true),
                ("أ.txt".to_owned(), false),
            ]
            .into_iter(),
        );
        assert!(rows[0].dir);
        assert_eq!(rows[1].name, "أ.txt");
        assert_eq!(rows[2].name, "ب.txt");
        assert!(rows[2].open);
        assert!(!rows[1].open);
    }
}
