// the page that offers to bring music along, from a file or from another service

use super::sync_page::skip_pill;
use super::{at, page, title};
use crate::gfx::Color;
use crate::i18n::{tr, tr_str};
use crate::importer::progress::{headline, in_short, subline};
use crate::importer::{counted, light_bar, Place};
use crate::imports::{Ask, FileKind, State, Step};
use crate::theme::{bold, font};
use crate::ui::{col, div, icon, id, row, text, El, Ui};
use crate::widgets::{bounce, hover};
use mochy_core::import::account::Service;

const CARD: Color = Color::hex(0x252525);
const CARD_LIT: Color = Color::hex(0x303030);
const QUIET: Color = Color::WHITE.with_alpha(0.60);
const WRONG: Color = Color::hex(0xff6b6b);
const LEFT: f32 = 121.0;
const CARDS_TOP: f32 = 690.0;
const CARD_HEIGHT: f32 = 152.0;
const LOGOS: [(Service, f32, f32); 3] = [(Service::Spotify, 1342.0, 72.0), (Service::Apple, 1452.0, 66.0), (Service::Tidal, 1558.5, 64.0)];

pub(super) enum Choice {
    Onward,
    Ask(Ask),
    // open the pages where someone signs in
    Look(Place),
}

pub(super) fn update(ui: &Ui, state: &State) -> Option<Choice> {
    // a backup being read brings the profile, so where this leads isn't known until it's done
    if matches!(state.step, Step::OpeningFile(_)) {
        return None;
    }
    if ui.clicked(id("setup-skip")) || ui.input.enter {
        return Some(Choice::Onward);
    }
    for (me, kind) in [("setup-zip", FileKind::Phone), ("setup-csv", FileKind::Csv)] {
        if ui.clicked(id(me)) {
            return Some(Choice::Ask(Ask::PickFile(kind)));
        }
    }
    if ui.clicked(id("setup-missing")) {
        return Some(Choice::Look(Place::Files));
    }
    if ui.clicked(id("setup-youtube")) {
        return Some(Choice::Look(Place::Service(Service::YouTube)));
    }
    LOGOS.iter().find(|(service, ..)| ui.clicked(id(service.key()))).map(|(service, ..)| Choice::Look(Place::Service(*service)))
}

pub(super) fn draw<'a>(ui: &mut Ui, state: &State) -> El<'a> {
    let brought = state.import.is_some() || matches!(state.result, Some(Ok(_))) || state.youtube.is_signed_in;
    let divider = |x: f32| at(x, 725.0, div().size(3.0, 86.0).radius(1.5).bg(Color::WHITE.with_alpha(0.42)));
    page()
        .child(at(LEFT, 206.0, text("In case", title())))
        .child(at(LEFT, 322.0, text("you want to import your music?", bold(32.0, Color::WHITE).tracking(-0.053))))
        .child(at(LEFT, 436.0, going_on(ui, state)).w(900.0))
        .child(card(ui, "setup-zip", "fileZip", "Import\nMochy's Zip", (LEFT, 390.0), (39.0, 64.0, 163.0)))
        .child(card(ui, "setup-csv", "fileCsv", "Import\n.csv", (529.0, 258.0), (33.0, 68.0, 126.0)))
        .child(divider(809.0))
        .child(card(ui, "setup-youtube", "youtube", "import/sync to\nyoutube music", (831.0, 374.0), (45.0, 61.0, 125.0)))
        .child(divider(1230.0))
        .child(services(ui))
        .child(at(LEFT, 885.0, skip_pill(ui, if brought { "Next" } else { "Skip" })))
}

// a picture and two lines, x and width of the card, then where the picture starts, its size and where the words start
fn card<'a>(ui: &mut Ui, me: &'static str, picture: &'static str, words: &'static str, (x, width): (f32, f32), (inset, size, lead): (f32, f32, f32)) -> El<'a> {
    let me = id(me);
    let (lit, press) = (hover(ui, me), bounce(ui, me, 1.01, 0.97));
    let face = div().absolute(Some((CARD_HEIGHT - size) * 0.5), None, None, Some(inset)).child(icon(picture, size, Color::WHITE));
    let words = row().absolute(Some(0.0), Some(14.0), None, Some(lead)).h(CARD_HEIGHT).child(text(words, bold(32.0, Color::WHITE).tracking(-0.052).line_height(1.21)).min_w(0.0));
    at(x, CARDS_TOP, div().id(me).size(width, CARD_HEIGHT).radius(32.0).bg(CARD.lerp(CARD_LIT, lit)).scale(press).child(face).child(words))
}

// the three logos share one card, and each is a button of its own
fn services<'a>(ui: &mut Ui) -> El<'a> {
    let left = 1258.0;
    let mut card = div().size(374.0, CARD_HEIGHT).radius(32.0).bg(CARD);
    for (service, middle, size) in LOGOS {
        let me = id(service.key());
        let (lit, press) = (hover(ui, me), bounce(ui, me, 1.06, 0.92));
        let side = 100.0;
        let button = row().id(me).size(side, side).radius(26.0).center().bg(CARD_LIT.with_alpha(lit)).scale(press).child(icon(Place::Service(service).icon(), size, Color::WHITE));
        card = card.child(at(middle - left - side * 0.5, (CARD_HEIGHT - side) * 0.5, button));
    }
    at(left, CARDS_TOP, card)
}

// what's happening with the last thing that was picked
fn going_on<'a>(ui: &mut Ui, state: &State) -> El<'a> {
    let column = col().gap(16.0);
    if matches!(state.step, Step::OpeningFile(_)) {
        return column.child(text("Opening your file…", bold(27.0, Color::WHITE))).child(light_bar(ui, None, 6.0).max_w(657.0));
    }
    if let Step::Failed { service: None, message } = &state.step {
        return column.child(text(tr(message.clone().into()).into_owned(), font(24.0, WRONG).line_height(1.3)));
    }
    if let Some(progress) = &state.import {
        let share = progress.done as f32 / progress.total.max(1) as f32;
        return column
            .child(text(headline(progress), bold(27.0, Color::WHITE)))
            .child(light_bar(ui, Some(share), 6.0).max_w(657.0))
            .child(text(subline(progress), font(20.0, QUIET).line_height(1.35)));
    }
    match &state.result {
        Some(Ok(summary)) => {
            let done = row().gap(14.0).child(icon("check", 28.0, Color::WHITE)).child(text(tr(format!("Your music from {} is here", summary.label).into()).into_owned(), bold(27.0, Color::WHITE)));
            let missing = summary.missing.len();
            let more = (missing > 0).then(|| missing_line(ui, missing));
            column.child(done).child(text(in_short(summary), font(22.0, QUIET))).child_opt(more)
        }
        Some(Err(message)) => column.child(text(tr(message.clone().into()).into_owned(), font(24.0, WRONG).line_height(1.3))),
        None => column,
    }
}

fn missing_line<'a>(ui: &mut Ui, missing: usize) -> El<'a> {
    let me = id("setup-missing");
    let lit = hover(ui, me);
    let line = counted(missing, "1 song couldn't be found", "{n} songs couldn't be found");
    row().id(me).self_start().gap(8.0).child(text(line, font(22.0, Color::WHITE.with_alpha(0.60 + 0.40 * lit)))).child(icon("arrowRight", 17.0, Color::WHITE.with_alpha(0.60 + 0.40 * lit)).offset(3.0 * lit, 0.0))
}

// said when the library couldn't be opened, so nothing on this page would work
pub(super) fn closed() -> State {
    State { step: Step::Failed { service: None, message: tr_str("Couldn't open your library here. You can import your music in Settings once Mochy is open.").into() }, ..State::default() }
}
