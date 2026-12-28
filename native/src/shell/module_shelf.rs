// one shelf of the module manager, every source or look on it as a row that opens its page, and that can be dragged into another place

use super::module_hub::adder;
use super::module_parts::{back, dot, flairs, logo, note, power, shelf_name, status, title};
use super::settings_modules::Page;
use super::Shell;
use crate::gfx::Color;
use crate::theme::{bold, SETTINGS_CARD, TEXT};
use crate::ui::{col, icon, id, id_at, row, sub, text, text_raw, El, Ui};
use crate::widgets::{bounce, hover};
use mochy_core::modules::{Module, Shelf};

const ROW: f32 = 92.0;
const GAP: f32 = 10.0;
const PITCH: f32 = ROW + GAP;
const LIFTED: f32 = 0.06;

// your order is the one sources are asked in, so it's the only one that can be dragged
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) enum Sort {
    #[default]
    Yours,
    Name,
    Recent,
}

const SORTS: [(Sort, &str); 3] = [(Sort::Yours, "Your order"), (Sort::Name, "Name"), (Sort::Recent, "Recent")];

pub(super) fn render<'a>(shell: &mut Shell, ui: &mut Ui, shelf: Shelf) -> El<'a> {
    let leave = id("mod-shelf-back");
    if ui.clicked(leave) {
        shell.modules.go(Page::Hub);
    }
    if let Some((sort, _)) = SORTS.into_iter().enumerate().find(|(i, _)| ui.clicked(id_at("mod-sort", *i))).map(|(_, sort)| sort) {
        shell.modules.sort = sort;
    }
    let count = shell.modules.list.iter().filter(|module| module.shelf() == shelf).count();
    let draggable = shell.modules.sort == Sort::Yours && count > 1;
    // the drag follows the settings pane's own scroll, so rows can be carried past the bottom of the window
    let list = shell.modules.scroll_id(super::settings::pane_id(shell));
    let drag = ui.reorder(list, if draggable { count } else { 0 }, PITCH, |i| id_at("mod-grip", i));
    if let Some((from, to, _)) = drag.dropped {
        put(shell, shelf, from, to);
    }
    let modules = sorted(shell, shelf);
    let mut rows = col().w_full().gap(GAP);
    for (i, module) in modules.iter().enumerate() {
        let shift = ui.reorder_shift(&drag, i, sub(list, id(&module.id)), PITCH);
        rows = rows.child(module_row(shell, ui, module, i, draggable.then_some((shift, drag.lifts(i)))));
    }
    let about = match shelf {
        Shelf::Sources => "Mochy looks for each song from the top down, so drag your favourite above YouTube Music.",
        Shelf::Looks => "A look changes how all of Mochy looks and moves. One is on at a time.",
    };
    col()
        .w_full()
        .gap(14.0)
        .child(back(ui, leave))
        .child(col().w_full().gap(6.0).child(title(shelf_name(shelf))).child(note(about)))
        .child_opt((count > 1).then(|| sort_chips(shell, ui)))
        .child(rows)
        .child(adder(shell, ui))
}

fn sorted(shell: &Shell, shelf: Shelf) -> Vec<Module> {
    let mut modules: Vec<Module> = shell.modules.list.iter().filter(|module| module.shelf() == shelf).cloned().collect();
    match shell.modules.sort {
        Sort::Yours => {}
        Sort::Name => modules.sort_by_key(|module| module.name.to_lowercase()),
        Sort::Recent => modules.sort_by_key(|module| std::cmp::Reverse(module.added_at)),
    }
    modules
}

// moves a row right away and saves the new order behind it
fn put(shell: &mut Shell, shelf: Shelf, from: usize, to: usize) {
    let mut ids: Vec<String> = sorted(shell, shelf).into_iter().map(|module| module.id).collect();
    let moved = ids.remove(from);
    ids.insert(to, moved);
    ids.extend(shell.modules.list.iter().filter(|module| module.shelf() != shelf).map(|module| module.id.clone()));
    shell.modules.list.sort_by_key(|module| ids.iter().position(|id| *id == module.id));
    shell.backend.module_sort(ids);
}

fn sort_chips<'a>(shell: &Shell, ui: &mut Ui) -> El<'a> {
    row().gap(8.0).wrap().children(SORTS.iter().enumerate().map(|(i, (sort, label))| {
        let me = id_at("mod-sort", i);
        let on = shell.modules.sort == *sort;
        let lit = hover(ui, me);
        let (fill, ink) = if on { (Color::WHITE, Color::BLACK) } else { (Color::WHITE.with_alpha(0.08 + 0.06 * lit), *TEXT) };
        row().id(me).px(14.0).py(7.0).radius(999.0).bg(fill).scale(bounce(ui, me, 1.0, 0.96)).child(text(*label, bold(12.5, ink).lines(1)))
    }).collect::<Vec<_>>())
}

// its icon, its name, how it's doing and what it brings, with the switch at the end and the lines that drag it
fn module_row<'a>(shell: &mut Shell, ui: &mut Ui, module: &Module, i: usize, drag: Option<(f32, bool)>) -> El<'a> {
    let (me, switch, grip) = (id_at("mod-row", i), id_at("mod-on", i), id_at("mod-grip", i));
    let (shift, lifted) = drag.unwrap_or_default();
    if ui.clicked(me) {
        shell.modules.go(Page::Module(module.id.clone()));
    }
    let lit = hover(ui, me);
    let (doing, color) = status(shell, module);
    let words = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(3.0)
        .child(text_raw(module.name.clone(), bold(18.0, *TEXT).tracking(-0.025).lines(1)))
        .child(row().gap(6.0).align_center().child(dot(color, 7.0)).child(text(doing, bold(12.0, Color::WHITE.with_alpha(0.85)).lines(1))))
        // pills that don't fit on the first line stay out, so a row never grows
        .child(flairs(module).h(20.0).clip().margin(4.0, 0.0, 0.0, 0.0));
    let grip_lit = hover(ui, grip);
    let lines = row().id(grip).size(28.0, 40.0).center().no_shrink().child(icon("list", 15.0, Color::WHITE.with_alpha(0.32 + 0.5 * grip_lit)));
    let mut card = row()
        .id(me)
        .w_full()
        .h(ROW)
        .no_shrink()
        .pad(0.0, 16.0, 0.0, 18.0)
        .gap(16.0)
        .radius(24.0)
        .align_center()
        .bg(SETTINGS_CARD.lerp(Color::WHITE, if lifted { LIFTED } else { LIFTED * 0.6 * lit }))
        .child(logo(shell, module, 54.0, 0.24))
        .child(words)
        .child(power(shell, ui, switch, module))
        .child_opt(drag.map(|_| lines));
    if lifted {
        card = card.shadow(12.0, 28.0, Color::BLACK.with_alpha(0.45)).scale(1.02);
    }
    card.offset(0.0, shift)
}
