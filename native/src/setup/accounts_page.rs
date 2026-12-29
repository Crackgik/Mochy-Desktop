// the import pages filling the whole setup window, looking the same as they do in settings

use super::motion::Slide;
use super::{WIDTH, WINDOW_WIDTH};
use crate::gfx::{Color, ImageId, Rect, Scene, TextSystem};
use crate::importer::{Around, ImporterUi, Place, COVER};
use crate::imports::{Ask, State};
use crate::shell::settings::back_button;
use crate::theme::{bold, BORDER_GLASS, PILL_ACTIVE, SURFACE_HOVER, TEXT};
use crate::ui::{col, div, icon, id, id_at, row, text, El, Ui};
use crate::widgets::hover;

// these pages are made for the app's own size, and setup's units are smaller than that
const ZOOM: f32 = WIDTH / WINDOW_WIDTH;
const SIDE: f32 = 292.0;
// the mac's traffic lights sit in the corner above
const TOP: f32 = if cfg!(target_os = "macos") { 46.0 } else { 34.0 };
// lines longer than this are tiring to read
const WIDEST: f32 = 760.0;

pub(super) struct AccountsPage {
    // it has a pointer of its own, since everything here is measured in other units
    ui: Ui,
    importer: ImporterUi,
    // back was pressed
    leaves: bool,
}

impl Default for AccountsPage {
    fn default() -> Self {
        Self { ui: Ui::new(), importer: ImporterUi::default(), leaves: false }
    }
}

impl AccountsPage {
    pub(super) fn open(&mut self, place: Place) {
        self.importer.place = Some(place);
    }

    pub(super) fn has_button_at(&self, x: f32, y: f32) -> bool {
        self.ui.over_interactive_at(x / ZOOM, y / ZOOM)
    }

    // true when the person wants to go back
    pub(super) fn leaves(&mut self) -> bool {
        std::mem::take(&mut self.leaves)
    }

    // draws the page and hands back what was asked for, is_live is false while it slides
    pub(super) fn draw(&mut self, outer: &mut Ui, scene: &mut Scene, words: &mut TextSystem, state: &State, cover: &mut dyn FnMut(&str, f32, f32) -> Option<ImageId>, slide: Slide, is_live: bool) -> Vec<Ask> {
        let ui = &mut self.ui;
        pass_on(outer, ui, is_live);
        ui.begin(outer.time(), outer.dt());
        self.leaves |= is_live && (ui.clicked(id("setup-back")) || ui.input.escape);
        for (i, place) in Place::ALL.into_iter().enumerate() {
            if ui.clicked(id_at("setup-place", i)) {
                self.importer.place = Some(place);
            }
        }
        let place = self.importer.place.unwrap_or(Place::Files);
        scene.zoom(ZOOM);
        let window = Rect::new(0.0, 0.0, scene.width(), scene.height());
        let scale = scene.scale();
        let mut cover = |url: &str| cover(url, COVER, scale);
        // an own list of playlists only makes sense once mochy is open
        let mut around = Around { state, asks: Vec::new(), own: &[], cover: &mut cover, tall: window.h };
        let body = self.importer.place_page(place, ui, &mut around);
        let asks = around.asks;
        let pane = col().scroll_y(id_at("setup-pane", place_index(place))).grow(1.0).min_w(0.0).h_full().pad(TOP + 18.0, 56.0, 48.0, 44.0).child(div().w_full().max_w(WIDEST).child(body));
        let whole = row().align_start().w_full().h_full().offset(slide.x / ZOOM, 0.0).opacity(slide.solid).child(side(ui, place)).child(div().w(1.0).h_full().no_shrink().bg(*BORDER_GLASS)).child(pane);
        ui.render(scene, words, whole, window);
        scene.zoom(1.0 / ZOOM);
        if ui.end() {
            outer.keep_moving();
        }
        asks
    }
}

fn place_index(place: Place) -> usize {
    Place::ALL.iter().position(|p| *p == place).unwrap_or_default()
}

// where the pointer is and what it did, in this page's units
fn pass_on(outer: &Ui, ui: &mut Ui, is_live: bool) {
    let input = &outer.input;
    ui.input.pointer = input.pointer.filter(|_| is_live).map(|(x, y)| (x / ZOOM, y / ZOOM));
    if !is_live {
        // a press that was still held when the page left doesn't stay held forever
        ui.input.down = false;
        return;
    }
    if input.pressed {
        ui.pointer_button(true);
    }
    if input.released {
        ui.pointer_button(false);
    }
    ui.input.escape = input.escape;
    ui.input.wheel = input.wheel / ZOOM;
    ui.input.scroll_direct = input.scroll_direct / ZOOM;
}

// the left side, the same as the one in settings
fn side<'a>(ui: &mut Ui, open: Place) -> El<'a> {
    let mut list = col().gap(4.0).pad(16.0, 0.0, 0.0, 0.0);
    for (i, place) in Place::ALL.into_iter().enumerate() {
        let me = id_at("setup-place", i);
        let (is_open, lit) = (place == open, hover(ui, me));
        let badge = row().size(28.0, 28.0).radius(8.0).center().no_shrink().bg(Color::WHITE.with_alpha(if is_open { 0.14 } else { 0.06 })).child(icon(place.icon(), 15.0, Color::WHITE.with_alpha(if is_open { 1.0 } else { 0.80 })));
        list = list.child(
            row()
                .id(me)
                .w_full()
                .min_h(40.0)
                .px(10.0)
                .py(6.0)
                .gap(10.0)
                .radius(10.0)
                .bg(if is_open { *PILL_ACTIVE } else { SURFACE_HOVER.with_alpha(lit) })
                .child(badge)
                .child(text(place.name(), bold(13.5, Color::WHITE.with_alpha(if is_open { 1.0 } else { 0.86 })).lines(1)).grow(1.0).min_w(0.0)),
        );
    }
    col().w(SIDE).h_full().no_shrink().pad(TOP, 16.0, 0.0, 22.0).child(back_button(ui, id("setup-back"), "Back")).child(text("Import", bold(34.0, *TEXT).tracking(-0.03)).margin(2.0, 0.0, 4.0, 6.0)).child(list)
}
