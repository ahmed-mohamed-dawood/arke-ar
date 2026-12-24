//! The card a resting pointer shows (#5): after three seconds on a row, the item's name, type,
//! size and dates float by the pointer, so what a file is can be known without opening it, moving
//! the selection or opening Quick Look.
//!
//! Nothing is read for it: the card is drawn from the list's own entry, so resting on a row costs
//! nothing and a slow disk is never touched. A setting switches it off, and off means no timer is
//! started at all.

use std::path::PathBuf;
use std::time::Duration;

use arke_core::Entry;
use arke_core::format::format_size;
use arke_core::format::type_label;
use gpui::{
    AnyElement, Context, Pixels, Point, SharedString, Window, anchored, deferred, div, point,
    prelude::*,
};
use rust_i18n::t;

use super::super::Explorer;
use crate::theme::{self, UiFont as _};

/// How long the pointer rests on an item before its card shows: long enough that moving the mouse
/// across the list never shows one.
pub(crate) const HOVER_DELAY: Duration = Duration::from_secs(3);

/// The card on screen: the item, and where the pointer rested when it appeared.
pub(crate) struct HoverShown {
    pub(crate) entry: Entry,
    pub(crate) at: Point<Pixels>,
}

/// What the pointer is on, and the card it shows once it has rested there.
#[derive(Default)]
pub(crate) struct HoverTip {
    /// The item the pointer rests on now, with the number of that rest: a rest that was left and
    /// started again shows the card of the second, never the first.
    resting: Option<(PathBuf, u64)>,
    /// Counts the rests, so one is told from the next.
    rest: u64,
    /// The card on screen, if any.
    pub(crate) shown: Option<HoverShown>,
    /// The rest in progress; dropped (and with it the wait) when the pointer leaves.
    timer: Option<gpui::Task<()>>,
}

impl Explorer {
    /// The pointer came on the row `ix`: after [`HOVER_DELAY`] of resting, the item's card shows.
    /// A move to another row replaces the rest, so only the row the pointer stopped on shows one.
    pub(crate) fn hover_rest(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        if !crate::settings::SettingsStore::global(cx)
            .read(cx)
            .settings
            .hover_preview
        {
            return;
        }
        let Some((path, entry)) = self.hover_item(ix) else {
            return;
        };
        self.hover.rest = self.hover.rest.wrapping_add(1);
        let rest = self.hover.rest;
        self.hover.resting = Some((path.clone(), rest));
        // Another row's card goes at once: the pointer is somewhere else now.
        let had_card = self.hover.shown.take().is_some();
        let at = window.mouse_position();
        let wanted = path.clone();
        self.hover.timer = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(HOVER_DELAY).await;
            let _ = this.update(cx, |this, cx| {
                if this
                    .hover
                    .resting
                    .as_ref()
                    .map(|(path, n)| (path.as_path(), *n))
                    != Some((wanted.as_path(), rest))
                {
                    return;
                }
                this.hover.shown = Some(HoverShown { entry, at });
                cx.notify();
            });
        }));
        if had_card {
            cx.notify();
        }
    }

    /// The pointer left the row it was on: the card goes, and a rest in progress is dropped.
    pub(crate) fn hover_left(&mut self, cx: &mut Context<Self>) {
        let had_card = self.hover.shown.take().is_some();
        self.hover.resting = None;
        self.hover.timer = None;
        if had_card {
            cx.notify();
        }
    }

    /// The item of the row `ix`: its path and the list's entry for it. `None` in search results,
    /// whose rows are hits of another folder and are named there by the results themselves.
    fn hover_item(&self, ix: usize) -> Option<(PathBuf, Entry)> {
        if self.search.mode {
            return None;
        }
        let model = self.model.as_ref()?;
        let entry = self.view()?.get(ix)?.clone();
        Some((model.path.join(&*entry.name), entry))
    }

    /// The card of the item the pointer rested on, over the list. Drawn from the entry alone, so
    /// nothing is read and nothing waits on the disk.
    pub(crate) fn render_hover_card(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let shown = self.hover.shown.as_ref()?;
        if !crate::settings::SettingsStore::global(cx)
            .read(cx)
            .settings
            .hover_preview
        {
            return None;
        }
        let entry = &shown.entry;
        let width = theme::scaled_px(260.);
        let (screen, _) = self.measured.screen;
        // Below the pointer's arrow, and inside the window: a card half off the edge would show
        // half its rows.
        let x = (shown.at.x + theme::s_8())
            .min(screen.width - width - theme::s_8())
            .max(theme::s_8());
        let y = (shown.at.y + theme::scaled_px(20.))
            .min(screen.height - theme::scaled_px(96.))
            .max(theme::s_8());
        let name = arke_core::tree::leaf(&entry.name).to_owned();
        let mut rows: Vec<(SharedString, SharedString)> =
            vec![(t!("col.type").into_owned().into(), type_label(entry).into())];
        if !entry.is_dir_like() {
            rows.push((
                t!("col.size").into_owned().into(),
                format_size(entry.size).into(),
            ));
        }
        if let Some(time) = entry.modified {
            rows.push((
                t!("col.modified").into_owned().into(),
                self.date_text(Some(time), crate::prefs::full_dates()),
            ));
        }
        if let Some(time) = entry.created {
            rows.push((
                t!("col.created").into_owned().into(),
                self.date_text(Some(time), crate::prefs::full_dates()),
            ));
        }
        let card = div()
            .debug_selector(|| "hover-card".to_owned())
            .w(width)
            .p(theme::s_12())
            .rounded(theme::r_8())
            .bg(theme::overlay())
            .shadow(theme::elev_tooltip())
            .flex()
            .flex_col()
            .gap(theme::s_4())
            .ui_font()
            .text_size(theme::fs_12())
            .child(
                div()
                    .font_weight(theme::FW_STRONG)
                    .text_size(theme::fs_13())
                    .text_color(theme::text())
                    .child(SharedString::from(name)),
            )
            .children(rows.into_iter().map(|(key, value)| {
                div()
                    .flex()
                    .gap(theme::s_8())
                    .child(
                        div()
                            .flex_none()
                            .text_color(theme::text_subtle())
                            .child(key),
                    )
                    .child(div().min_w_0().text_color(theme::text_muted()).child(value))
            }));
        Some(
            deferred(anchored().position(point(x, y)).child(card))
                .with_priority(1)
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::HOVER_DELAY;

    #[test]
    fn the_card_waits_three_seconds() {
        assert_eq!(HOVER_DELAY.as_secs(), 3);
    }
}
