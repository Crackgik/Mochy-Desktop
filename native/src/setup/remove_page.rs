// what windows settings opens when someone uninstalls mochy, one question first and a goodbye after

use super::remove::remove;
use super::{low, page, title};
use crate::backend::Wake;
use crate::gfx::Color;
use crate::theme::{bold, font};
use crate::ui::{col, id, row, text, El, Ui};
use crate::widgets::{bounce, hover};
use std::sync::mpsc::{self, Receiver};
use std::thread;

const TILE: Color = Color::hex(0x252525);
const TILE_LIT: Color = Color::hex(0x333333);
const WRONG: Color = Color::hex(0xff6b6b);

// how long the goodbye stays before the window closes, and when she drops away in it
const GOODBYE: f32 = 4.0;
pub(super) const WAVES_FOR: f32 = 3.2;

pub(super) enum Answer {
    Keep,
    Removed,
}

#[derive(Default)]
pub(super) struct RemovePage {
    working: Option<Receiver<Result<(), &'static str>>>,
    trouble: Option<&'static str>,
}

impl RemovePage {
    // the keyboard does nothing here, so a stray enter never removes anything
    pub(super) fn update(&mut self, ui: &mut Ui, wake: &Wake) -> Option<Answer> {
        if let Some(rx) = &self.working {
            let result = rx.try_recv().ok()?;
            self.working = None;
            self.trouble = result.err();
            return self.trouble.is_none().then_some(Answer::Removed);
        }
        if ui.clicked(id("setup-keep")) {
            return Some(Answer::Keep);
        }
        if ui.clicked(id("setup-remove")) {
            let (tx, rx) = mpsc::channel();
            let wake = wake.clone();
            self.trouble = None;
            let started = thread::Builder::new().name("mochy-removal".into()).spawn(move || {
                let _ = tx.send(remove());
                wake();
            });
            self.working = started.is_ok().then_some(rx);
        }
        None
    }

    pub(super) fn draw<'a>(&self, ui: &mut Ui) -> El<'a> {
        let busy = ui.anim(id("setup-removing"), if self.working.is_some() { 1.0 } else { 0.0 }, 0.3, crate::ui::Curve::Ease);
        let line = self.trouble.unwrap_or("Your library and downloads stay on this computer, so everything is still here if you come back.");
        let color = if self.trouble.is_some() { WRONG } else { Color::WHITE.with_alpha(0.82) };
        let buttons = row()
            .gap(12.0)
            .margin(28.0, 0.0, 0.0, 0.0)
            .opacity(1.0 - 0.5 * busy)
            .child(button(ui, "setup-remove", if self.working.is_some() { "Removing…" } else { "Remove Mochy" }))
            .child(button(ui, "setup-keep", "Keep Mochy"));
        page().child(low(94.0, 82.0, 800.0).child(text("Remove Mochy?", title())).child(text(line, font(28.0, color).line_height(1.3)).max_w(760.0)).child(buttons))
    }
}

pub(super) fn removed<'a>() -> El<'a> {
    let line = "Mochy is off this computer. Come back anytime, your library is still here.";
    page().child(low(94.0, 146.5, 800.0).gap(6.0).child(text("See you soon!", title())).child(text(line, font(28.0, Color::WHITE).line_height(1.3)).max_w(760.0)))
}

pub(super) fn is_over(age: f32) -> bool {
    age >= GOODBYE
}

fn button<'a>(ui: &mut Ui, name: &str, words: &'static str) -> El<'a> {
    let me = id(name);
    let lit = hover(ui, me);
    let press = bounce(ui, me, 1.02, 0.95);
    col().id(me).h(64.0).px(34.0).radius(32.0).center().bg(if lit > 0.5 { TILE_LIT } else { TILE }).scale(press).child(text(words, bold(23.0, Color::WHITE)))
}
