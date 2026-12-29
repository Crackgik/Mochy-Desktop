// the two pages with only a few big words on them, the welcome and the title before syncing

use super::{at, low, page, title};
use crate::gfx::Color;
use crate::theme::bold;
use crate::ui::{icon, id, row, text, El, Id, Ui};
use crate::widgets::{bounce, hover};

pub(super) const NEXT: &str = "setup-next";

const BUTTON: f32 = 133.0;
// the arrow's size next to the button's
const ARROW: f32 = 0.925;

// installs is true when mochy still has to be put in place, which only windows leaves to us
pub(super) fn greeting<'a>(ui: &mut Ui, installs: bool) -> El<'a> {
    let line = if installs { "Let's install Mochy on your device and start listening!" } else { "Let's get Mochy ready and start listening!" };
    page()
        .child(low(120.0, 120.6, 1290.0).child(text("Welcome!", title())).child(text(line, bold(42.0, Color::WHITE.with_alpha(0.82)).line_height(1.15))))
        .child(at(1448.0, 760.0, next_button(ui, id(NEXT))))
}

pub(super) fn sync_title<'a>() -> El<'a> {
    let line = if cfg!(target_os = "macos") { "Let's sync your Mac\nto Mochy on Android!" } else { "Let's sync your PC\nto Mochy on Android!" };
    page().child(at(127.0, 391.0, text(line, title()).max_w(1500.0)))
}

// the big round arrow that turns the page
pub(super) fn next_button<'a>(ui: &mut Ui, me: Id) -> El<'a> {
    round_button(ui, me, BUTTON)
}

pub(super) fn round_button<'a>(ui: &mut Ui, me: Id, size: f32) -> El<'a> {
    let lit = hover(ui, me);
    let press = bounce(ui, me, 1.05, 0.93);
    row()
        .id(me)
        .size(size, size)
        .radius(size * 0.5)
        .center()
        .bg(Color::rgba(0.255 + 0.09 * lit, 0.255 + 0.09 * lit, 0.255 + 0.09 * lit, 1.0))
        .scale(press)
        .child(icon("chevron", size * ARROW, Color::WHITE.with_alpha(0.42 + 0.40 * lit)).offset(size * (0.03 + 0.038 * lit), 0.0))
}
