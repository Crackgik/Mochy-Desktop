// the app's pages as a small menu, for looks whose rail is away and put a page button in the bar instead

use super::sheet::{GAP, PAD, ROW_H};
use super::{settings_prefs, Shell, Tab};
use crate::theme::{bold, font, MENU_LIT, MENU_TILE, TEXT};
use crate::ui::{col, div, icon, id, row, text_raw, El, Ui};
use crate::widgets::hover;

pub(super) const WIDTH: f32 = 232.0;

// the same ids the rail's items carry, so a click does the same thing from either place
const PAGES: [(&str, &str, Tab, [&str; 2]); 5] = [
    ("nav-home", "Home", Tab::Home, ["home", "homeFilled"]),
    ("nav-library", "Library", Tab::Library, ["library", "libraryFilled"]),
    ("nav-search", "Search", Tab::Search, ["search", "searchFilled"]),
    ("nav-local", "Local", Tab::Local, ["folder", "folderFilled"]),
    ("nav-downloads", "Downloads", Tab::Downloads, ["download", "download"]),
];

pub(super) fn clicks(shell: &mut Shell, ui: &Ui) {
    let picked = PAGES.iter().any(|page| ui.clicked(id(page.0))) || ui.clicked(id("rail-settings")) || ui.clicked(id("rail-profile"));
    if picked {
        shell.sheet.close();
    }
}

pub(super) fn build<'a>(shell: &Shell, ui: &mut Ui) -> (Vec<El<'a>>, f32) {
    let mut pages = col().w_full().radius(16.0).bg(*MENU_TILE).clip();
    for (me, label, tab, glyphs) in PAGES {
        let open = shell.tab == tab;
        pages = pages.child(line(ui, me, glyphs[open as usize], label.into(), open));
    }
    let name = settings_prefs::profile_name(&shell.settings);
    let name = if name.is_empty() { "Profile".to_string() } else { name };
    let own = col().w_full().radius(16.0).bg(*MENU_TILE).clip()
        .child(line(ui, "rail-settings", "settings", "Settings".into(), false))
        .child(line(ui, "rail-profile", "profile", name, false));
    let rows = (PAGES.len() + 2) as f32;
    (vec![pages, own], PAD * 2.0 + GAP + rows * ROW_H)
}

fn line<'a>(ui: &mut Ui, me: &str, glyph: &'static str, label: String, open: bool) -> El<'a> {
    let me = id(me);
    let lit = hover(ui, me);
    let words = crate::i18n::tr(label.into()).into_owned();
    let style = if open { bold(13.5, *TEXT) } else { font(13.5, *TEXT) };
    row()
        .id(me)
        .h(ROW_H)
        .px(14.0)
        .gap(12.0)
        .bg(MENU_LIT.with_alpha(lit))
        .child(icon(glyph, 16.0, TEXT.with_alpha(0.86)))
        .child(text_raw(words, style.lines(1)).grow(1.0).min_w(0.0))
        .child_if(open, || div().size(6.0, 6.0).radius(3.0).no_shrink().bg(*TEXT))
}
