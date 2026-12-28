// the module store, the public list of modules anyone can add with one press

use super::module_parts::{back, button, card, note, title};
use super::settings_modules::Page;
use super::Shell;
use crate::gfx::Color;
use crate::theme::{bold, font, TEXT};
use crate::ui::{col, id, id_at, row, text_raw, El, Ui};
use mochy_core::modules::CatalogEntry;

pub(super) fn render<'a>(shell: &mut Shell, ui: &mut Ui) -> El<'a> {
    let (leave, again) = (id("mod-store-back"), id("mod-store-again"));
    if ui.clicked(leave) {
        shell.modules.go(Page::Hub);
    }
    if !shell.modules.catalog_loading && (shell.modules.catalog.is_none() || ui.clicked(again)) {
        shell.modules.catalog_loading = true;
        shell.backend.module_catalog();
    }
    let page = col()
        .w_full()
        .gap(14.0)
        .child(back(ui, leave))
        .child(col().w_full().gap(6.0).child(title("Module store")).child(note("Other people made these, so only add the ones you trust.")));
    if shell.modules.catalog_loading {
        return page.child(note("Looking for modules..."));
    }
    let entries = match shell.modules.catalog.clone() {
        Some(Ok(entries)) => entries,
        Some(Err(problem)) => return page.child(note(problem)).child(again_button(ui, again)),
        None => return page,
    };
    if entries.is_empty() {
        return page.child(note("The store is empty right now. Check back later.")).child(again_button(ui, again));
    }
    let rows: Vec<El> = entries.iter().enumerate().map(|(i, entry)| entry_row(shell, ui, entry, i)).collect();
    page.child(col().w_full().gap(10.0).children(rows)).child(again_button(ui, again))
}

fn again_button<'a>(ui: &mut Ui, me: crate::ui::Id) -> El<'a> {
    row().child(button(ui, me, Some("update"), "Look again", false))
}

fn entry_row<'a>(shell: &mut Shell, ui: &mut Ui, entry: &CatalogEntry, i: usize) -> El<'a> {
    let me = id_at("mod-store-add", i);
    let here = shell.modules.list.iter().any(|module| module.source.as_deref() == Some(entry.url.as_str()));
    let busy = shell.modules.adding;
    if ui.clicked(me) && !busy && !here {
        shell.modules.adding = true;
        shell.backend.module_add(entry.url.clone());
    }
    let author = entry.author.clone().filter(|name| !name.is_empty());
    let words = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(3.0)
        .child(text_raw(entry.name.clone(), bold(16.0, *TEXT).lines(1)))
        .child_opt(author.map(|name| text_raw(name, font(12.0, Color::WHITE.with_alpha(0.45)).lines(1))))
        .child_opt((!entry.description.is_empty()).then(|| text_raw(entry.description.clone(), font(13.0, super::module_parts::SOFT).line_height(1.4).lines(3))));
    let label = if here { "Added" } else { "Add" };
    card().flex_row().gap(14.0).align_center().child(words).child(button(ui, me, None, label, !here && !busy))
}
