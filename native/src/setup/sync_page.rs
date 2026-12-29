// the page that pairs a phone, the devices found nearby, the six boxes for the phone's code and a way to skip it

use super::phone::{Found, Phone, Stage};
use super::{at, page, HEIGHT};
use crate::gfx::Color;
use crate::i18n::{tr, tr_str};
use crate::theme::{bold, font};
use crate::ui::{col, div, icon, id, id_at, row, text, text_raw, El, Id, Ui};
use crate::widgets::{bounce, hover};
use std::f32::consts::TAU;

const TILE: Color = Color::hex(0x1c1c1c);
const TILE_LIT: Color = Color::hex(0x2a2a2a);
const PHONE: Color = Color::hex(0x121212);
const QUIET: Color = Color::WHITE.with_alpha(0.60);
const WRONG: Color = Color::hex(0xff6b6b);

const LEFT: f32 = 93.0;
const DIGITS: usize = 6;
// the most phones listed, more than this wouldn't fit above the code
const MOST: usize = 3;

#[derive(Default)]
pub(super) struct SyncPage {
    code: String,
    // the phone that was tapped, only needed when there's more than one
    picked: Option<String>,
    // a code is on its way to the phone
    sent: bool,
}

impl SyncPage {
    // reads the code and sends it as soon as it's whole, true when the person wants to move on
    pub(super) fn update(&mut self, ui: &mut Ui, phone: &mut Phone) -> bool {
        if phone.stage == Stage::Looking {
            // a code that didn't work is cleared so the next one can be typed right away
            if std::mem::take(&mut self.sent) {
                self.code.clear();
            }
            self.read_code(ui, phone);
            for (i, found) in phone.found.iter().take(MOST).enumerate() {
                if ui.clicked(id_at("setup-phone", i)) {
                    self.picked = Some(found.id.clone());
                }
            }
            if let (DIGITS, Some(target)) = (self.code.len(), self.target(&phone.found)) {
                phone.pair(&target, &self.code);
                self.sent = phone.stage == Stage::Pairing;
            }
        }
        ui.clicked(id("setup-skip"))
    }

    // the boxes always take the keyboard, there's nothing else to type into here
    fn read_code(&mut self, ui: &mut Ui, phone: &mut Phone) {
        let me = id("setup-code");
        if !ui.is_focused(me) {
            ui.focus(me);
        }
        let (edited, _) = ui.edit_text(me, &mut self.code, DIGITS, true);
        if edited {
            phone.note = None;
        }
    }

    // the tapped phone, or the only one there is
    fn target(&self, found: &[Found]) -> Option<String> {
        let picked = self.picked.as_ref().filter(|id| found.iter().any(|f| f.id == **id));
        picked.cloned().or_else(|| if let [only] = found { Some(only.id.clone()) } else { None })
    }

    pub(super) fn draw<'a>(&self, ui: &mut Ui, phone: &Phone, time: f32) -> El<'a> {
        let paired = ui.anim(id("setup-paired"), if phone.is_paired() { 1.0 } else { 0.0 }, 0.45, crate::ui::Curve::Ios);
        let steps = "Open Mochy on Android, open the Mochy page, then go to Settings > Integrations and pair a new device";
        let needs = "Version 10.6.9 is required. You can do this anytime you want in Profile > Settings > Integrations and set the device as syncer.";
        page()
            // one under the other, so a longer language pushes the second down instead of running into it
            .child(at(LEFT, 207.0, col().gap(26.0).child(text(steps, bold(34.0, Color::WHITE).line_height(1.15))).child(text(needs, font(22.0, QUIET).line_height(1.18)).max_w(690.0))).w(870.0))
            // the two halves swap places in one move once a phone is paired
            .child(at(LEFT, 449.0, self.looking(ui, phone, time)).opacity(1.0 - paired).offset(-60.0 * paired, 0.0))
            .child(at(LEFT, 449.0, syncing(phone, time)).opacity(paired).offset(60.0 * (1.0 - paired), 0.0))
            .child(at(LEFT, 849.0, later(ui)))
            .child(at(1036.0, 179.0, div().size(570.0, HEIGHT - 179.0 + 120.0).radius(90.0).bg(PHONE)))
    }

    fn looking<'a>(&self, ui: &mut Ui, phone: &Phone, time: f32) -> El<'a> {
        let target = self.target(&phone.found);
        let phones = phone.found.iter().take(MOST).enumerate().map(|(i, found)| {
            let chosen = target.as_ref() == Some(&found.id) && phone.found.len() > 1;
            phone_row(ui, id_at("setup-phone", i), &found.name, chosen)
        });
        let list = col().gap(8.0).children(phones.collect::<Vec<_>>());
        let count = match phone.found.len() {
            0 => tr_str("Looking for your phone…").to_string(),
            1 => tr_str("One device found").to_string(),
            n => tr(format!("{n} devices found").into()).into_owned(),
        };
        // breathes while it's still looking, so it's clear something is going on
        let breath = if phone.found.is_empty() { 0.72 + 0.28 * (TAU * time / 2.2).sin() } else { 1.0 };
        let hint = phone.found.is_empty().then(|| text("Make sure your phone and this computer are on the same Wi-Fi.", font(19.0, Color::WHITE.with_alpha(0.42))));
        div()
            .size(900.0, 380.0)
            .child(at(0.0, 0.0, text(count, font(22.0, QUIET))).opacity(breath))
            .child(at(0.0, 49.0, list.child_opt(hint)).w(657.0))
            .child(at(0.0, 267.0, text("Enter the code on your phone", font(22.0, QUIET))))
            .child(at(0.0, 304.0, self.boxes(ui, phone)))
            .child_opt(self.note(phone).map(|(line, color)| at(316.0, 304.0, row().h(54.0).w(560.0).child(text(line, font(20.0, color))))))
    }

    // six boxes in two groups of three, the next one to fill a little brighter
    fn boxes<'a>(&self, ui: &mut Ui, phone: &Phone) -> El<'a> {
        let waiting = phone.stage == Stage::Pairing;
        let digits: Vec<char> = self.code.chars().collect();
        let mut group = row().id(id("setup-code")).gap(6.0).opacity(if waiting { 0.5 } else { 1.0 });
        for i in 0..DIGITS {
            let next = !waiting && i == digits.len();
            let lit = ui.anim(id_at("setup-digit", i), if next { 1.0 } else { 0.0 }, 0.18, crate::ui::Curve::Ease);
            let digit = digits.get(i).map(|d| text_raw(d.to_string(), bold(27.0, Color::WHITE)));
            let tile = row().size(38.0, 54.0).radius(9.0).center().bg(TILE).stroke(1.5, Color::WHITE.with_alpha(0.34 * lit)).child_opt(digit);
            group = group.child(if i == DIGITS / 2 { tile.margin(0.0, 0.0, 0.0, 29.0) } else { tile });
        }
        group
    }

    // what to say beside the code, what went wrong or what's still missing
    fn note(&self, phone: &Phone) -> Option<(String, Color)> {
        if let Some(note) = &phone.note {
            return Some((tr(note.clone().into()).into_owned(), WRONG));
        }
        if phone.stage == Stage::Pairing {
            let name = self.target(&phone.found).and_then(|id| phone.found.iter().find(|f| f.id == id)).map(|f| f.name.clone())?;
            return Some((tr(format!("Pairing with {name}...").into()).into_owned(), QUIET));
        }
        let stuck = self.code.len() == DIGITS && self.target(&phone.found).is_none();
        stuck.then(|| (tr_str(if phone.found.is_empty() { "Your phone hasn't shown up yet. Keep its pairing screen open." } else { "Pick your phone from the list first." }).to_string(), QUIET))
    }
}

fn phone_row<'a>(ui: &mut Ui, me: Id, name: &str, chosen: bool) -> El<'a> {
    let lit = hover(ui, me);
    row()
        .id(me)
        .w_full()
        .h(47.0)
        .px(22.0)
        .gap(11.0)
        .radius(16.0)
        .bg(if chosen { TILE_LIT } else { TILE })
        .child(icon("phone", 21.0, Color::WHITE))
        .child(div().grow(1.0).min_w(0.0).child(text_raw(name.to_string(), bold(18.0, Color::WHITE.with_alpha(0.92 + 0.08 * lit)).lines(1))))
        .child_if(chosen, || icon("check", 20.0, Color::WHITE))
}

// shown once the phone is paired, with a light running along a bar while the library comes over
fn syncing<'a>(phone: &Phone, time: f32) -> El<'a> {
    let Stage::Syncing { name, .. } = &phone.stage else { return div() };
    let run = (time * 0.55).fract();
    let bar = div().size(657.0, 6.0).radius(3.0).bg(TILE_LIT).clip().child(div().absolute(Some(0.0), None, None, Some(-220.0 + 877.0 * run)).size(220.0, 6.0).radius(3.0).bg(Color::WHITE.with_alpha(0.85)));
    let line = tr(format!("Syncing library with {name}...").into()).into_owned();
    col()
        .w(760.0)
        .gap(24.0)
        .child(text(line, bold(27.0, Color::WHITE)))
        .child(bar)
        .child(text("This can take a moment the first time. Keep Mochy open on your phone.", font(20.0, QUIET)))
}

fn later<'a>(ui: &mut Ui) -> El<'a> {
    col().gap(9.0).child(text("Or do it later", font(22.0, QUIET))).child(skip_pill(ui, "Skip"))
}

// the small button that moves on without doing anything here
pub(super) fn skip_pill<'a>(ui: &mut Ui, label: &'static str) -> El<'a> {
    let me = id("setup-skip");
    let lit = hover(ui, me);
    let press = bounce(ui, me, 1.02, 0.95);
    row()
        .id(me)
        .h(47.0)
        .px(22.0)
        .gap(7.0)
        .radius(17.0)
        .self_start()
        .bg(if lit > 0.5 { TILE_LIT } else { TILE })
        .scale(press)
        .child(text(label, bold(18.0, Color::WHITE)))
        .child(icon("arrowRight", 17.0, Color::WHITE).offset(3.0 * lit, 0.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(ids: &[&str]) -> Vec<Found> {
        ids.iter().map(|id| Found { id: id.to_string(), name: id.to_string() }).collect()
    }

    #[test]
    fn a_lone_phone_needs_no_tap() {
        let page = SyncPage::default();
        assert_eq!(page.target(&found(&["a"])).as_deref(), Some("a"));
        assert_eq!(page.target(&found(&["a", "b"])), None);
        assert_eq!(page.target(&[]), None);
    }

    #[test]
    fn a_picked_phone_that_left_is_forgotten() {
        let page = SyncPage { picked: Some("b".into()), ..SyncPage::default() };
        assert_eq!(page.target(&found(&["a", "b"])).as_deref(), Some("b"));
        assert_eq!(page.target(&found(&["a", "c"])), None);
    }
}
