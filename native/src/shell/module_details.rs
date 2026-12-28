// one module's own page, its icon over a wash of its colour, its switch, where it's from, its options and everything else you can do with it

use super::module_parts::{always_on, back, button, can_check, card, dot, flairs, heading, logo, note, own_color, power, status, SOFT};
use super::settings_modules::Page;
use super::Shell;
use crate::gfx::Color;
use crate::own_pictures;
use crate::theme::{bold, font, TEXT};
use crate::ui::{col, div, icon, id, id_at, row, text, text_raw, El, Ui};
use crate::widgets::hover;
use mochy_core::modules::Module;

const WASH: f32 = 260.0;
const PLAIN: Color = Color::hex(0x44444c);
const RED: Color = Color::hex(0xff453a);
const RED_WORDS: Color = Color::hex(0xff8a80);

pub(super) fn render<'a>(shell: &mut Shell, ui: &mut Ui, module: &Module) -> El<'a> {
    let leave = id("mod-page-back");
    if ui.clicked(leave) {
        shell.modules.go(Page::Shelf(module.shelf()));
    }
    col()
        .w_full()
        .gap(10.0)
        .child(wash(shell, module))
        .child(back(ui, leave))
        .child(header(shell, module))
        .child(enable_card(shell, ui, module))
        .child(info_card(shell, module))
        .child_opt(can_check(module).then(|| check_row(shell, ui, module)))
        .child_opt((!module.settings.is_empty()).then(|| options(shell, ui, module)))
        .child_opt((module.stylesheet_name().is_some() && !crate::system::MOBILE).then(|| own_look(shell, ui, module)))
        .child_opt(theme_pages(shell, ui, module))
        .child_opt(module.source.clone().map(|link| latest(shell, ui, link)))
        .child_opt((!module.is_built_in()).then(|| remove(shell, ui, module)))
}

// the icon's colour melting into the pane behind the top of the page, out to its edges
fn wash<'a>(shell: &Shell, module: &Module) -> El<'a> {
    let (top, right, _, left) = shell.settings_ui.pane_pad;
    let tint = match own_pictures::module_icon(module) {
        Some(url) => shell.images.theme(&url).unwrap_or(PLAIN),
        None if module.is_built_in() && module.is_look() => PLAIN,
        None => own_color(module),
    };
    div().absolute(Some(-top), Some(-right), None, Some(-left)).h(WASH).bg_vertical(tint.with_alpha(0.34), tint.with_alpha(0.0))
}

fn header<'a>(shell: &mut Shell, module: &Module) -> El<'a> {
    let (_, color) = status(shell, module);
    let name = row().gap(12.0).align_center().child(text_raw(module.name.clone(), bold(30.0, *TEXT).tracking(-0.03).lines(1)).min_w(0.0)).child(dot(color, 14.0));
    let style = font(14.0, Color::WHITE.with_alpha(0.88)).line_height(1.42);
    let about = if module.is_built_in() { text(module.description.clone(), style) } else { text_raw(module.description.clone(), style) };
    col()
        .w_full()
        .gap(10.0)
        .margin(26.0, 0.0, 10.0, 0.0)
        .child(logo(shell, module, 88.0, 0.22).margin(0.0, 0.0, 6.0, 0.0))
        .child(name)
        .child(flairs(module))
        .child_opt((!module.description.is_empty()).then_some(about))
}

// one switch, on and everything the module adds shows up, off and it's all gone again
fn enable_card<'a>(shell: &mut Shell, ui: &mut Ui, module: &Module) -> El<'a> {
    let tick = row()
        .size(24.0, 24.0)
        .radius(12.0)
        .center()
        .no_shrink()
        .bg(Color::WHITE.with_alpha(if module.enabled { 0.9 } else { 0.3 }))
        .child_if(module.enabled, || icon("check", 13.0, Color::BLACK));
    let about = match module.missing() {
        Some(needs) => needs,
        None if always_on(module) && module.is_look() => "This is the look Mochy goes back to. Switch another one on to change it.",
        None if always_on(module) => "Home, search and your library come from here, so this one stays on.",
        None if module.is_look() => "Mochy wears this look while it's on.",
        None if module.plays_songs() => "Songs play from here when it has them. The order of your sources decides who's asked first.",
        None => "Everything it adds shows up while it's on.",
    };
    let head = row().w_full().gap(12.0).align_center().child(tick).child(text("Enable", bold(15.0, *TEXT)).grow(1.0).min_w(0.0)).child(power(shell, ui, id("mod-enable"), module));
    card().gap(8.0).child(head).child(note(about))
}

fn info_card<'a>(shell: &Shell, module: &Module) -> El<'a> {
    let from = module.base.split_once("://").map_or(module.base.as_str(), |(_, rest)| rest).trim_end_matches('/').to_string();
    let lines = [
        ("Added", module.added_on()),
        ("Source", Some(crate::i18n::tr(from.into()).into_owned())),
        ("Version", Some(module.version.clone())),
        ("Made by", module.author.clone()),
        ("Status", Some(crate::i18n::tr_str(status(shell, module).0).to_string())),
    ];
    let line = |(name, value): (&'static str, String)| {
        row().w_full().gap(8.0).child(text(name, bold(14.0, *TEXT).lines(1)).no_shrink()).child(text_raw(value, font(14.0, Color::WHITE.with_alpha(0.8)).lines(1)).min_w(0.0))
    };
    let known = lines.into_iter().filter_map(|(name, value)| Some((name, value.filter(|value| !value.is_empty())?)));
    card().gap(5.0).child(text("Module info", bold(11.5, SOFT)).margin(0.0, 0.0, 3.0, 0.0)).children(known.map(line).collect::<Vec<_>>())
}

// asks a source once whether it answers, and says what came back
fn check_row<'a>(shell: &mut Shell, ui: &mut Ui, module: &Module) -> El<'a> {
    let me = id("mod-check");
    let asking = matches!(shell.modules.check(&module.id), Some(None));
    if ui.clicked(me) && !asking {
        shell.modules.start_check(&module.id);
        shell.backend.module_check(module.clone());
    }
    let answer = shell.modules.check(&module.id).flatten().map(|answer| answer.clone().unwrap_or_else(|problem| problem));
    row()
        .w_full()
        .gap(12.0)
        .align_center()
        .child(button(ui, me, Some("update"), if asking { "Checking..." } else { "Check the server" }, false))
        .child_opt(answer.map(|answer| div().min_w(0.0).child(note(answer))))
}

fn options<'a>(shell: &mut Shell, ui: &mut Ui, module: &Module) -> El<'a> {
    let rows: Vec<El> = module.settings.iter().enumerate().map(|(i, setting)| super::module_options::option_row(shell, ui, module, setting, i)).collect();
    col().w_full().child(heading("Options")).child(card().gap(18.0).children(rows))
}

// the app's own looks can be copied to change, and one with a folder of its own opens in an editor
fn own_look<'a>(shell: &mut Shell, ui: &mut Ui, module: &Module) -> El<'a> {
    let section = col().w_full().child(heading("Make it yours"));
    let Some(folder) = module.dir.clone() else {
        let copy = id("mod-copy");
        if ui.clicked(copy) {
            shell.backend.module_copy(module.id.clone());
        }
        return section.child(
            card()
                .gap(12.0)
                .child(note("A look is a stylesheet, like on a web page. Make a copy and change its colours, sizes, layout and animations. Mochy follows every time you save."))
                .child(row().child(button(ui, copy, Some("edit"), "Make my own copy", true))),
        );
    };
    let (edit, show, share) = (id("mod-edit"), id("mod-show"), id("mod-share"));
    if ui.clicked(edit) {
        if let Some(file) = module.stylesheet_name().and_then(|name| module.theme_asset(name)) {
            crate::system::open_text(&file.to_string_lossy());
        }
    }
    if ui.clicked(show) {
        crate::system::open_outside(&folder);
    }
    if ui.clicked(share) {
        shell.backend.module_share(module.clone());
    }
    let buttons = row()
        .gap(8.0)
        .wrap()
        .child(button(ui, edit, Some("edit"), "Edit the stylesheet", true))
        .child(button(ui, show, Some("folder"), "Show its files", false))
        .child(button(ui, share, Some("share"), "Save as .mochypck", false));
    section.child(card().gap(12.0).child(note("Mochy follows every time you save the stylesheet. Its options live in manifest.json, right next to it.")).child(buttons))
}

// the settings pages a theme from the phone brings, and moving the player's parts around
fn theme_pages<'a>(shell: &mut Shell, ui: &mut Ui, module: &Module) -> Option<El<'a>> {
    let theme = module.theme.as_ref().filter(|_| module.enabled && module.stylesheet_name().is_none())?;
    let pages = theme["pages"].as_array().into_iter().flatten().filter(|page| page["inSettings"] == true);
    let mut entries: Vec<(String, String)> = pages.filter_map(|page| Some((page["id"].as_str()?.to_string(), page["title"].as_str()?.to_string()))).collect();
    entries.insert(0, (super::module_editor::PAGE.to_string(), crate::i18n::tr("Edit player layout".into()).into_owned()));
    let mut rows = card().pad(6.0, 6.0, 6.0, 6.0);
    for (i, (page, title)) in entries.into_iter().enumerate() {
        let me = id_at("mod-theme-page", i);
        if ui.clicked(me) {
            shell.modules.editor = (page == super::module_editor::PAGE).then(|| super::module_editor::Editor::new(module));
            shell.modules.theme_page = Some((module.id.clone(), page));
        }
        let lit = hover(ui, me);
        rows = rows.child(
            row().id(me).w_full().min_h(46.0).px(12.0).radius(16.0).align_center().justify_between().bg(Color::WHITE.with_alpha(0.07 * lit))
                .child(text_raw(title, bold(14.0, *TEXT).lines(1)))
                .child(icon("chevron", 12.0, SOFT)),
        );
    }
    Some(col().w_full().child(heading("More")).child(rows))
}

fn latest<'a>(shell: &mut Shell, ui: &mut Ui, link: String) -> El<'a> {
    let me = id("mod-latest");
    let busy = shell.modules.adding;
    if ui.clicked(me) && !busy {
        shell.modules.adding = true;
        shell.backend.module_add(link);
    }
    row().margin(6.0, 0.0, 0.0, 0.0).child(button(ui, me, Some("download"), if busy { "Updating..." } else { "Get the latest version" }, false))
}

// asks once more first, since its files and options are gone after
fn remove<'a>(shell: &mut Shell, ui: &mut Ui, module: &Module) -> El<'a> {
    let (me, keep, sure) = (id("mod-remove"), id("mod-keep"), id("mod-remove-sure"));
    if ui.clicked(me) {
        shell.modules.removing = Some(module.id.clone());
    }
    if ui.clicked(keep) {
        shell.modules.removing = None;
    }
    let card = card().margin(12.0, 0.0, 0.0, 0.0);
    if shell.modules.removing.as_deref() != Some(module.id.as_str()) {
        let lit = hover(ui, me);
        let words = row().gap(12.0).align_center().child(icon("close", 14.0, RED_WORDS)).child(text("Remove module", bold(15.0, RED_WORDS)));
        return card.id(me).bg(RED.with_alpha(0.18 + 0.08 * lit)).child(words);
    }
    if ui.clicked(sure) {
        shell.backend.module_remove(module.id.clone());
        shell.modules.go(Page::Shelf(module.shelf()));
    }
    let question = if module.is_look() { "Remove this look? Everything you changed in it goes too." } else { "Remove this module? What you filled in goes too." };
    let buttons = row().gap(8.0).child(button(ui, sure, None, "Remove", true)).child(button(ui, keep, None, "Keep it", false));
    card.bg(RED.with_alpha(0.18)).gap(12.0).child(text(question, bold(14.0, *TEXT).line_height(1.4))).child(buttons)
}
