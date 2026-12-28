// what a module lets you pick, choices, switches, sliders, colours and lines to type in, saved as soon as you're done with each

use super::module_parts::{note, SOFT};
use super::Shell;
use crate::gfx::Color;
use crate::theme::{bold, TEXT};
use crate::ui::css::color as parse_color;
use crate::ui::{col, div, id, id_at, row, sub, text, text_raw, El, Id, Ui};
use crate::widgets::{bounce, hover, slider, text_field, toggle_switch, TextFieldOpts};
use mochy_core::modules::{Module, Setting};

// the colours offered when a module doesn't bring its own
const SWATCHES: [&str; 8] = ["#e4e4e7", "#f28ba8", "#f2a46b", "#f2d46b", "#8fd98b", "#6bd9c4", "#6bbaf2", "#b98cf2"];
const SECRET_LEN: usize = 200;

#[derive(Default)]
pub(crate) struct Draft {
    text: String,
    unsaved: bool,
}

pub(super) fn option_row<'a>(shell: &mut Shell, ui: &mut Ui, module: &Module, setting: &Setting, index: usize) -> El<'a> {
    let me = sub(id_at("mod-option", index), id(&module.id));
    match setting.kind.as_str() {
        "select" => choices(shell, ui, module, setting, me),
        "toggle" => switch(shell, ui, module, setting, me),
        "range" => range(shell, ui, module, setting, me),
        "color" => color(shell, ui, module, setting, me),
        _ => line(shell, ui, module, setting, me),
    }
}

// a module and whoever wrote it name their own options, but the app's own modules read in your language
fn label<'a>(module: &Module, words: &str) -> El<'a> {
    let style = bold(14.0, *TEXT);
    if module.is_built_in() { text(words.to_string(), style) } else { text_raw(words.to_string(), style) }
}

// shows a new value at once, so a look follows a slider while it moves
fn set(shell: &mut Shell, module: &Module, key: &str, value: String) {
    if let Some(known) = shell.modules.list.iter_mut().find(|known| known.id == module.id) {
        known.values.insert(key.to_string(), value);
    }
}

fn save(shell: &mut Shell, module: &Module) {
    shell.modules.forget_check(&module.id);
    if let Some(now) = shell.modules.find(&module.id) {
        shell.backend.module_save(now);
    }
}

pub(super) fn pick(shell: &mut Shell, module: &Module, setting: &Setting, value: String) {
    set(shell, module, &setting.key, value);
    save(shell, module);
}

fn choices<'a>(shell: &mut Shell, ui: &mut Ui, module: &Module, setting: &Setting, me: Id) -> El<'a> {
    let value = module.value(setting);
    let mut chips = row().gap(6.0).wrap();
    for (i, option) in setting.options.iter().enumerate() {
        let chip = sub(me, 1 + i as u64);
        let on = *option == value;
        if ui.clicked(chip) && !on {
            pick(shell, module, setting, option.clone());
        }
        let lit = hover(ui, chip);
        let (fill, ink) = if on { (Color::WHITE, Color::BLACK) } else { (Color::WHITE.with_alpha(0.09 + 0.07 * lit), *TEXT) };
        chips = chips.child(row().id(chip).px(13.0).py(7.0).radius(999.0).bg(fill).scale(bounce(ui, chip, 1.0, 0.96)).child(text_raw(shown(option), bold(12.5, ink).lines(1))));
    }
    col().w_full().gap(8.0).child(label(module, &setting.label)).child(chips)
}

// names of formats stay in capitals, everything else reads like words
const FORMATS: [&str; 5] = ["flac", "alac", "wav", "aac", "opus"];

// choices come in small letters or as shouted codes with underscores, and read as plain words on screen
pub(super) fn shown(option: &str) -> String {
    let is_code = !FORMATS.iter().any(|format| option.eq_ignore_ascii_case(format)) && option.chars().all(|c| c.is_ascii_uppercase() || c == '_');
    let words = if is_code { option.to_lowercase().replace('_', " ") } else { option.to_string() };
    let mut letters = words.chars();
    letters.next().map(|first| first.to_uppercase().chain(letters).collect()).unwrap_or_default()
}

fn switch<'a>(shell: &mut Shell, ui: &mut Ui, module: &Module, setting: &Setting, me: Id) -> El<'a> {
    let on = module.value(setting) == "true";
    if ui.clicked(me) {
        pick(shell, module, setting, (!on).to_string());
    }
    row().id(me).w_full().align_center().justify_between().child(label(module, &setting.label)).child(toggle_switch(ui, me, on))
}

// the least, the most and the step a slider goes by
fn limits(setting: &Setting) -> (f32, f32, f32) {
    let at = |i: usize, usual: f32| setting.options.get(i).and_then(|text| text.parse::<f32>().ok()).filter(|n| n.is_finite()).unwrap_or(usual);
    let (min, max) = (at(0, 0.0), at(1, 100.0));
    (min, max.max(min), at(2, 1.0).max(0.0))
}

fn range<'a>(shell: &mut Shell, ui: &mut Ui, module: &Module, setting: &Setting, me: Id) -> El<'a> {
    let (min, max, step) = limits(setting);
    let value = module.value(setting).parse::<f32>().unwrap_or(min).clamp(min, max);
    let (bar, moved) = slider(ui, me, value, min, max, step);
    if let Some(moved) = moved {
        set(shell, module, &setting.key, tidy(moved));
        *ui.memory::<bool>(me) = true;
    }
    // it only goes to disk once the slider is let go
    if !ui.dragging(me) && std::mem::take(ui.memory::<bool>(me)) {
        save(shell, module);
    }
    let head = row().w_full().justify_between().align_center().child(label(module, &setting.label)).child(text_raw(tidy(moved.unwrap_or(value)), bold(13.0, SOFT)));
    col().w_full().gap(6.0).child(head).child(bar)
}

// whole numbers without a dot, and others without a long tail
fn tidy(number: f32) -> String {
    let rounded = (number * 1000.0).round() / 1000.0;
    rounded.to_string()
}

fn color<'a>(shell: &mut Shell, ui: &mut Ui, module: &Module, setting: &Setting, me: Id) -> El<'a> {
    let value = module.value(setting);
    let own: Vec<String> = if setting.options.is_empty() { SWATCHES.map(String::from).to_vec() } else { setting.options.clone() };
    let mut dots = row().gap(8.0).wrap().align_center();
    for (i, swatch) in own.iter().enumerate() {
        let dot = sub(me, 1 + i as u64);
        let Some(fill) = parse_color(swatch) else { continue };
        if ui.clicked(dot) {
            pick(shell, module, setting, swatch.clone());
        }
        let ring = if swatch.eq_ignore_ascii_case(&value) { Color::WHITE } else { Color::WHITE.with_alpha(0.0) };
        let inside = div().size(22.0, 22.0).radius(11.0).bg(fill);
        dots = dots.child(row().id(dot).size(30.0, 30.0).radius(15.0).center().stroke(2.0, ring).scale(bounce(ui, dot, 1.06, 0.92)).child(inside));
    }
    let field = field(shell, ui, module, setting, sub(me, 99), "#ffffff", |typed| parse_color(typed).is_some());
    let head = row().w_full().gap(12.0).justify_between().align_center().child(label(module, &setting.label)).child(div().w(118.0).no_shrink().child(field));
    col().w_full().gap(8.0).child(head).child(dots)
}

fn line<'a>(shell: &mut Shell, ui: &mut Ui, module: &Module, setting: &Setting, me: Id) -> El<'a> {
    let field = field(shell, ui, module, setting, me, "", |_| true);
    let block = col().w_full().gap(8.0).child(label(module, &setting.label)).child(field);
    block.child_opt((setting.kind == "secret").then(|| note("Only kept on this computer.")))
}

// a line of text that saves on enter or once you click somewhere else, when what's in it makes sense
fn field<'a>(shell: &mut Shell, ui: &mut Ui, module: &Module, setting: &Setting, me: Id, hint: &str, fits: fn(&str) -> bool) -> El<'a> {
    let value = module.value(setting);
    let key = (module.id.clone(), setting.key.clone());
    let typing = ui.is_focused(me);
    let mut draft = shell.modules.drafts.remove(&key).unwrap_or_default();
    if !typing && !draft.unsaved {
        draft.text = value.clone();
    }
    let options = TextFieldOpts { placeholder: hint, max_len: SECRET_LEN, height: 38.0, radius: 14.0, hidden: setting.kind == "secret", ..TextFieldOpts::default() };
    let (field, edited, entered) = text_field(ui, me, &mut draft.text, options);
    draft.unsaved |= edited;
    if draft.unsaved && (entered || !typing) {
        draft.unsaved = false;
        let typed = draft.text.trim().to_string();
        if typed != value && fits(&typed) {
            pick(shell, module, setting, typed);
        }
    }
    shell.modules.drafts.insert(key, draft);
    field
}

#[cfg(test)]
mod tests {
    #[test]
    fn choices_read_as_words() {
        let names = ["AUTO_LOSSLESS", "HIGH", "FLAC", "320 kbps", "off"].map(super::shown);
        assert_eq!(names, ["Auto lossless", "High", "FLAC", "320 kbps", "Off"]);
    }

    use super::*;

    fn slider_with(options: &[&str]) -> Setting {
        Setting { key: "k".into(), label: "K".into(), kind: "range".into(), default: "0".into(), options: options.iter().map(|text| text.to_string()).collect() }
    }

    #[test]
    fn a_slider_with_odd_limits_still_has_a_range() {
        assert_eq!(limits(&slider_with(&["0", "24", "1"])), (0.0, 24.0, 1.0));
        assert_eq!(limits(&slider_with(&[])), (0.0, 100.0, 1.0));
        assert_eq!(limits(&slider_with(&["9", "3", "NaN"])), (9.0, 9.0, 1.0));
    }

    #[test]
    fn numbers_and_choices_read_well() {
        assert_eq!((tidy(12.0), tidy(0.1 + 0.2)), ("12".to_string(), "0.3".to_string()));
        assert_eq!((shown("round"), shown("320")), ("Round".to_string(), "320".to_string()));
    }

    #[test]
    fn every_offered_colour_is_one() {
        assert!(SWATCHES.iter().all(|swatch| parse_color(swatch).is_some()));
    }
}
