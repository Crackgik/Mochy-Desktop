// the rows and cards the import pages are built from, looking like the ones in settings

use crate::gfx::Color;
use crate::i18n::tr;
use crate::shell::settings::{card_group, light_badge};
use crate::theme::{bold, font, TEXT, TEXT_SECONDARY};
use crate::ui::{col, div, icon, id, row, sub, text, El, Id, Ui};
use crate::widgets::hover;

const WRONG: Color = Color::hex(0xff8a80);
// how wide the light running along a bar is, as a part of it, when nobody knows how long something takes
const RUNNER: f32 = 0.28;

// the card from settings without the line around it
pub(super) fn plain_card<'a>() -> El<'a> {
    card_group().stroke(0.0, Color::TRANSPARENT)
}

// one line of a card, a round picture, one or two lines of words, and something at its end
pub(super) fn line<'a>(ui: &mut Ui, me: Id, face: El<'a>, title: String, hint: Option<String>, end: Option<El<'a>>) -> El<'a> {
    let lit = hover(ui, me);
    let words = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(2.0)
        .child(text(title, bold(14.0, *TEXT).lines(1)))
        .child_opt(hint.map(|hint| text(hint, font(11.5, *TEXT_SECONDARY).lines(2))));
    row().id(me).w_full().min_h(56.0).px(14.0).py(9.0).gap(13.0).radius(20.0).bg(Color::WHITE.with_alpha(0.05 * lit)).child(face).child(words).child_opt(end)
}

// a row that leads somewhere
pub(super) fn link_row<'a>(ui: &mut Ui, me: Id, picture: &'static str, title: &'static str, hint: Option<String>) -> El<'a> {
    let end = icon("chevron", 13.0, Color::WHITE.with_alpha(0.45));
    line(ui, me, light_badge(picture), tr(title.into()).into_owned(), hint, Some(end))
}

// a row that does something right here
pub(super) fn action_row<'a>(ui: &mut Ui, me: Id, picture: &'static str, title: String, hint: Option<String>) -> El<'a> {
    line(ui, me, light_badge(picture), title, hint, None)
}

// a card with only words on it
pub(super) fn words_card<'a>(message: String, is_wrong: bool) -> El<'a> {
    let color = if is_wrong { WRONG } else { *TEXT };
    plain_card().child(div().w_full().px(14.0).py(12.0).child(text(message, font(14.0, color).line_height(1.45))))
}

// a card for something that's going on, done says how far it is when that's known
pub(super) fn busy_card<'a>(ui: &mut Ui, title: String, hint: Option<String>, done: Option<f32>) -> El<'a> {
    let hint = hint.map(|hint| text(hint, font(12.5, *TEXT_SECONDARY).line_height(1.4)));
    plain_card().child(col().w_full().px(14.0).py(14.0).gap(11.0).child(text(title, bold(15.0, *TEXT))).child(bar(ui, done, 5.0)).child_opt(hint))
}

pub(crate) fn bar<'a>(ui: &mut Ui, done: Option<f32>, height: f32) -> El<'a> {
    let track = div().w_full().h(height).radius(height * 0.5).bg(Color::WHITE.with_alpha(0.10)).clip();
    let light = |from: f32, to: f32| {
        crate::ui::paint(move |p, rect| {
            let (left, right) = (rect.x + rect.w * from.max(0.0), rect.x + rect.w * to.min(1.0));
            if right > left {
                p.scene.fill(crate::gfx::Rect::new(left, rect.y, right - left, rect.h), rect.h * 0.5, Color::WHITE.with_alpha(0.88));
            }
        })
        .w_full()
        .h(height)
    };
    match done {
        Some(done) => {
            let shown = ui.anim(sub(id("imp-bar"), height as u64), done.clamp(0.0, 1.0), 0.4, crate::ui::Curve::Ease);
            track.child(light(0.0, shown))
        }
        None => {
            ui.keep_moving();
            let at = (ui.time() * 0.6).fract() * (1.0 + RUNNER) - RUNNER;
            track.child(light(at, at + RUNNER))
        }
    }
}

// a small note under a card
pub(super) fn note<'a>(line: String) -> El<'a> {
    text(line, font(12.0, *TEXT_SECONDARY).line_height(1.45)).margin(9.0, 8.0, 0.0, 8.0)
}

// the round box at the end of a playlist, white with a tick once it's picked
pub(super) fn tick<'a>(ui: &mut Ui, me: Id, on: bool) -> El<'a> {
    let t = ui.flag(sub(me, 21), on, 0.16);
    row()
        .size(22.0, 22.0)
        .radius(7.0)
        .center()
        .no_shrink()
        .bg(Color::WHITE.with_alpha(0.04 + 0.96 * t))
        .stroke(1.5, Color::WHITE.with_alpha(0.30 + 0.70 * t))
        .child_if(t > 0.01, || icon("check", 13.0, Color::BLACK.with_alpha(t)).scale(0.6 + 0.4 * t))
}

// a long list where only the rows on the screen are laid out, each one this tall
pub(super) fn long_list<'a>(ui: &mut Ui, me: Id, count: usize, height: f32, tall: f32, mut make: impl FnMut(&mut Ui, usize) -> El<'a>) -> El<'a> {
    let top = ui.rect(me).map_or(0.0, |rect| rect.y);
    let (first, last) = on_screen(top, height, tall, count);
    let mut list = div().sensor(me).w_full().h(count as f32 * height);
    for i in first..last {
        list = list.child(div().absolute(Some(i as f32 * height), Some(0.0), None, Some(0.0)).child(make(ui, i)));
    }
    list
}

// the rows to lay out when the list starts at top, with a few extra so a quick scroll never shows a gap
fn on_screen(top: f32, height: f32, tall: f32, count: usize) -> (usize, usize) {
    let first = ((-top / height).floor() - 6.0).max(0.0) as usize;
    let last = (((tall - top) / height).ceil() + 6.0).max(0.0) as usize;
    (first.min(count), last.min(count))
}

// one of these or several of them, in the app's language
pub(crate) fn counted(n: usize, one: &'static str, many: &str) -> String {
    let line = if n == 1 { one.to_string() } else { many.replace("{n}", &n.to_string()) };
    tr(line.into()).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_rows_near_the_window_are_made() {
        assert_eq!(on_screen(100.0, 50.0, 600.0, 1000), (0, 16));
        assert_eq!(on_screen(-5000.0, 50.0, 600.0, 1000), (94, 118));
        assert_eq!(on_screen(-49_900.0, 50.0, 600.0, 1000), (992, 1000));
        assert_eq!(on_screen(5000.0, 50.0, 600.0, 3), (0, 0));
    }

    #[test]
    fn one_of_something_reads_like_one() {
        assert_eq!(counted(1, "1 song", "{n} songs"), "1 song");
        assert_eq!(counted(12, "1 song", "{n} songs"), "12 songs");
    }
}
