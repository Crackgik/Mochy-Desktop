// how an import is going, and what it came to once it's over, with the songs that couldn't be found

use super::parts::{action_row, busy_card, counted, long_list, plain_card, words_card};
use super::Around;
use crate::i18n::{tr, tr_str};
use crate::imports::{Ask, Step};
use crate::shell::settings::section_title;
use crate::theme::{bold, font, TEXT, TEXT_SECONDARY};
use crate::ui::{col, id, row, text, El, Ui};
use mochy_core::import::job::{Progress, Summary};
use mochy_core::import::Track;

const MISSING_ROW: f32 = 48.0;

// nothing while there's nothing to tell
pub(super) fn cards<'a>(ui: &mut Ui, around: &mut Around<'_>) -> Vec<El<'a>> {
    let state = around.state;
    let mut cards = Vec::new();
    if let Some(progress) = &state.import {
        cards.push(going(ui, around, progress));
    } else if let Some(result) = &state.result {
        // reading the next account has its own card, and two of them would only confuse
        if !matches!(state.step, Step::Reading { .. }) {
            cards.push(over(ui, around, result, &state.unread));
        }
    }
    cards
}

fn going<'a>(ui: &mut Ui, around: &mut Around<'_>, progress: &Progress) -> El<'a> {
    if ui.clicked(id("imp-stop")) {
        around.asks.push(Ask::CancelImport);
    }
    let share = progress.done as f32 / progress.total.max(1) as f32;
    let card = busy_card(ui, headline(progress), Some(subline(progress)), Some(share));
    let stop = plain_card().child(action_row(ui, id("imp-stop"), "close", tr_str("Stop import").into(), None));
    col().w_full().gap(10.0).margin(0.0, 0.0, 18.0, 0.0).child(card).child(stop)
}

pub(crate) fn headline(progress: &Progress) -> String {
    tr(format!("{} of {} songs", progress.done, progress.total).into()).into_owned()
}

pub(crate) fn subline(progress: &Progress) -> String {
    if progress.waiting {
        return tr_str("Waiting for the internet to come back…").into();
    }
    let list = progress.list.clone().unwrap_or_else(|| tr_str("Liked songs").into());
    format!("{list}\n{}", tr_str("You can leave this page, the import keeps going."))
}

fn over<'a>(ui: &mut Ui, around: &mut Around<'_>, result: &Result<std::sync::Arc<Summary>, String>, unread: &[String]) -> El<'a> {
    if ui.clicked(id("imp-done")) {
        around.asks.push(Ask::SeenResult);
    }
    let done = action_row(ui, id("imp-done"), "check", tr_str("Done").into(), None);
    let card = col().w_full().gap(10.0).margin(0.0, 0.0, 18.0, 0.0);
    let summary = match result {
        Err(message) => return card.child(words_card(tr(message.clone().into()).into_owned(), true)).child(plain_card().child(done)),
        Ok(summary) => summary,
    };
    let mut rows = plain_card().child(done);
    if !summary.missing.is_empty() {
        if ui.clicked(id("imp-copy")) {
            crate::system::copy_text(as_text(&summary.missing));
        }
        rows = rows.child(action_row(ui, id("imp-copy"), "share", tr_str("Copy songs not found").into(), None));
    }
    let lines = numbers(summary).into_iter().map(|(label, value)| number_line(label, value));
    let head = text(tr(format!("Your music from {} is here", summary.label).into()).into_owned(), bold(15.0, *TEXT));
    let words = col().w_full().px(14.0).py(14.0).gap(7.0).child(head).children(lines.collect::<Vec<_>>());
    let unread = (!unread.is_empty()).then(|| words_card(tr(format!("Couldn't read {}", unread.join(", ")).into()).into_owned(), true));
    card.child(plain_card().child(words)).child_opt(unread).child(rows).child_opt(missing(ui, &summary.missing, around.tall))
}

fn numbers(summary: &Summary) -> Vec<(&'static str, usize)> {
    let brought = &summary.brought;
    let all = [
        ("Songs liked", brought.liked),
        ("New playlists", brought.playlists),
        ("Songs in playlists", brought.in_playlists),
        ("Plays", brought.plays),
        ("Not found", summary.missing.len()),
    ];
    let some: Vec<_> = all.into_iter().filter(|(_, n)| *n > 0).collect();
    // bringing the same thing in twice adds nothing, which is worth saying instead of an empty card
    if some.is_empty() { vec![("New songs", 0)] } else { some }
}

fn number_line<'a>(label: &'static str, value: usize) -> El<'a> {
    row().w_full().justify_between().child(text(label, font(13.0, *TEXT_SECONDARY))).child(text(value.to_string(), bold(13.0, *TEXT)))
}

fn missing<'a>(ui: &mut Ui, missing: &[Track], tall: f32) -> Option<El<'a>> {
    if missing.is_empty() {
        return None;
    }
    let rows = long_list(ui, id("imp-missing"), missing.len(), MISSING_ROW, tall, |_, i| {
        let track = &missing[i];
        col()
            .h(MISSING_ROW)
            .px(14.0)
            .gap(2.0)
            .justify_center()
            .child(text(track.title.clone(), bold(13.5, *TEXT).lines(1)))
            .child(text(track.artist.clone(), font(11.5, *TEXT_SECONDARY).lines(1)))
    });
    Some(col().w_full().child(section_title("Not found")).child(plain_card().child(rows)))
}

fn as_text(tracks: &[Track]) -> String {
    let lines: Vec<String> = tracks.iter().map(|t| if t.artist.is_empty() { t.title.clone() } else { format!("{} - {}", t.title, t.artist) }).collect();
    lines.join("\n")
}

// the whole import in one sentence, for setup
pub(crate) fn in_short(summary: &Summary) -> String {
    let brought = &summary.brought;
    let songs = brought.liked + brought.in_playlists;
    let parts = [
        (songs, counted(songs, "1 song", "{n} songs")),
        (brought.playlists, counted(brought.playlists, "1 playlist", "{n} playlists")),
        (brought.plays, counted(brought.plays, "1 play", "{n} plays")),
    ];
    let parts: Vec<String> = parts.into_iter().filter(|(n, _)| *n > 0).map(|(_, words)| words).collect();
    if parts.is_empty() { tr_str("Everything in there was already here.").into() } else { parts.join(" · ") }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mochy_core::library::Brought;

    #[test]
    fn a_summary_only_lists_what_came_in() {
        let summary = Summary { label: "Mochy".into(), brought: Brought { liked: 87, playlists: 1, in_playlists: 211, plays: 0 }, missing: Vec::new() };
        assert_eq!(numbers(&summary), [("Songs liked", 87), ("New playlists", 1), ("Songs in playlists", 211)]);
        assert_eq!(in_short(&summary), "298 songs · 1 playlist");
        assert_eq!(in_short(&Summary::default()), "Everything in there was already here.");
    }
}
