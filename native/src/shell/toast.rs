// the error toast, a glass pill at the foot of the page saying what went wrong, gone after a few seconds

use super::Shell;
use crate::gfx::{Color, Rect, Scene, TextSystem};
use crate::theme::{bold, TEXT};
use crate::ui::{icon, id, row, text, Ui};
use crate::widgets::icon_button;

// long enough to read a sentence twice
const SHOWN_FOR: f32 = 6.0;

pub(super) struct Toast {
    words: String,
    // something that went well gets a tick instead of the red mark
    good: bool,
    pub(super) since: Option<f32>,
}

impl Shell {
    // toasts are the app's own words, so their formatted lines read in the app's language too
    pub(crate) fn toast(&mut self, message: String) {
        self.say(message, false);
    }

    pub(crate) fn cheer(&mut self, message: String) {
        self.say(message, true);
    }

    fn say(&mut self, message: String, good: bool) {
        self.toast = Some(Toast { words: crate::i18n::tr(message.into()).into_owned(), good, since: None });
    }
}

// foot is where whatever floats at the bottom of the page begins, and the toast sits just above it
pub(super) fn draw(shell: &mut Shell, ui: &mut Ui, scene: &mut Scene, text_system: &mut TextSystem, main: Rect, foot: f32, now: f32) {
    if ui.clicked(id("toast-close")) {
        shell.toast = None;
    }
    // the clock starts the first frame it's seen, so a message raised between frames still gets its full time
    if let Some(toast) = &mut shell.toast {
        let since = *toast.since.get_or_insert(now);
        if now - since > SHOWN_FOR {
            shell.toast = None;
        }
    }
    let on = ui.flag(id("toast"), shell.toast.is_some(), 0.4);
    let Some(toast) = shell.toast.as_ref().filter(|_| on > 0.001) else { return };
    let badge = row().size(20.0, 20.0).radius(10.0).center().no_shrink();
    let badge = match toast.good {
        true => badge.bg(Color::hex(0x30d158)).child(icon("check", 11.0, Color::BLACK)),
        false => badge.bg(Color::hex(0xff453a)).child(text("!", bold(12.0, *TEXT))),
    };
    let style = ui.part("toast", None, crate::ui::States::NONE);
    let pill = row()
        .gap(10.0)
        .pad(8.0, 8.0, 8.0, 12.0)
        .max_w(560.0)
        .align_center()
        .styled(&style)
        .opacity(on)
        .offset(0.0, 16.0 * (1.0 - on))
        .child(badge)
        .child(text(toast.words.clone(), style.text().lines(2)).min_w(0.0))
        .child(icon_button(ui, id("toast-close"), "close", (12.0, 12.0), 24.0, 0.7));
    let bar = row().w_full().justify_center().px(24.0).child(pill);
    ui.render(scene, text_system, bar, Rect::new(main.x, foot - 76.0, main.w, 52.0));
}
