// an album or playlist, its cover down the left melting into its own colour or small on top of the list, whichever the look picks

use super::shelves::Frame;
use super::track_table::{Listing, Table};
use super::{Covers, Opened};
use crate::backend::{Collection, CollectionId};
use crate::gfx::{Backdrop, Color, Edge, Fill, Layer, Mask, Rect, Scene};
use crate::theme::{font, TEXT};
use crate::transport::play_glyph;
use crate::ui::{col, div, icon, id, id_at, image, row, text, text_raw, El, Num, Reorder, States, Style, Ui};
use crate::widgets::{look_button, styled_button};

// the cover takes this much of the width, its last stretch fading and blurring into the page's colour
const COVER_FRAC: f32 = 0.48;
const DISSOLVE: f32 = 300.0;

// the table starts this far across and down, clear of the pill, and rows scrolling up fade out over the band above it
const TABLE_FROM: f32 = 0.53;
const TABLE_TOP: f32 = 116.0;
const FADE_FROM: f32 = 60.0;
const FADE_TO: f32 = 112.0;

const LIST_RIGHT: f32 = 32.0;

// a small square copy of the cover is fetched just to read its theme colour from
const THEME_SAMPLE: f32 = 56.0;

pub struct CollectionPage {
    pub opened: Opened,
    pub loaded: Option<Result<Collection, String>>,
    // one of your own playlists, whose songs can be dragged into a new order
    pub editable: bool,
}

pub enum Action {
    None,
    Play(usize),
    Shuffle,
    Download,
    Back,
    Retry,
    // a song's menu, from its ••• (anchored there) or a right click (at the pointer)
    Menu(usize, bool),
}

impl CollectionPage {
    pub fn new(opened: Opened) -> Self {
        Self { opened, loaded: None, editable: false }
    }

    // reads a drag on your own playlist's rows, and a drop moves the song on the page at once so this frame already draws the new order, handing back the song and the one whose spot it took
    pub fn reorder(&mut self, ui: &mut Ui) -> (Reorder, Option<(String, String)>) {
        let count = self.collection().map_or(0, |c| c.songs.len());
        if !self.editable || count == 0 {
            return (Reorder::default(), None);
        }
        let style = ui.part("collection", None, States::NONE);
        let stride = Table::of(ui, &style, 0.0).stride();
        let drag = ui.reorder(id("collection-rows"), count, stride, |i| id_at("collection-grip", i));
        let Some((from, to, _)) = drag.dropped else { return (drag, None) };
        let Some(Ok(collection)) = self.loaded.as_mut() else { return (drag, None) };
        let moved = (collection.songs[from].id.clone(), collection.songs[to].id.clone());
        let song = collection.songs.remove(from);
        collection.songs.insert(to, song);
        (drag, Some(moved))
    }

    fn collection(&self) -> Option<&Collection> {
        self.loaded.as_ref().and_then(|r| r.as_ref().ok())
    }

    pub fn cover(&self) -> Option<&str> {
        self.collection().and_then(|c| c.cover.as_deref()).or(self.opened.cover.as_deref())
    }

    pub fn songs(&self) -> &[mochy_core::youtube::models::SongItem] {
        self.collection().map_or(&[], |c| c.songs.as_slice())
    }

    // the page's colour behind everything, and the figma-style square cover (or live animated canvas) melting into a flipped stretched blurred bottom via progressive blur
    #[allow(clippy::too_many_arguments)]
    pub fn backdrop(&self, ui: &mut Ui, scene: &mut Scene, covers: &mut Covers<'_>, area: Rect, theme: Color, live_canvas: Option<crate::gfx::ImageId>, canvas_fade: f32) {
        let url = self.cover().map(str::to_string);
        if let Some(u) = &url {
            let _ = covers.get(u, THEME_SAMPLE, THEME_SAMPLE);
        }
        if on_top(ui) {
            // a quiet wash of the cover's colour, the cover itself sits in the list
            let wash = Rect::new(area.x, area.y, area.w, area.h.min(240.0));
            scene.fill(wash, 0.0, Fill::Linear { from: (wash.x, wash.y), to: (wash.x, wash.bottom()), start: theme.with_alpha(0.2), end: Color::TRANSPARENT });
            return;
        }
        scene.fill(area, 0.0, theme);
        let cw = area.w * COVER_FRAC;
        let static_pic = url.as_deref().and_then(|u| covers.get(u, cw, cw));
        let Some(active) = live_canvas.or(static_pic) else { return };

        let rect = Rect::new(area.x, area.y, cw, area.h);
        // a true square cover on top, capped at 74% of the height so the blurred panel below always has room for the title and buttons
        let sq = cw.min(area.h * 0.74);
        let overlap = (sq * 0.14).clamp(48.0, 88.0);
        let top_rect = Rect::new(area.x, area.y, cw, sq);
        let bot_y = (area.y + sq - overlap).max(area.y);
        let bot_rect = Rect::new(area.x, bot_y, cw, area.bottom() - bot_y);
        let glare = url.as_deref().map_or(0.0, |u| covers.glare(u));

        scene.push_layer(Layer::new(rect).mask(Mask::linear((rect.right() - DISSOLVE, 0.0), (rect.right(), 0.0), 1.0, 0.0).eased()));

        // 1. blurred flipped bottom extension underneath so the square cover melts into it with zero seam line
        scene.push_layer(Layer::new(bot_rect).blur(32.0));
        scene.image_uv(active, bot_rect, [0.0, 1.0, 1.0, 0.22], 0.0, 1.0);
        scene.pop_layer();

        // 2. crisp square artwork on top, its bottom edge eased smoothly into the blurred reflection below
        scene.push_layer(Layer::new(top_rect).mask(Mask::linear((0.0, area.y + sq - overlap), (0.0, area.y + sq), 1.0, 0.0).eased()));
        if let Some(st) = static_pic {
            if canvas_fade < 0.999 {
                scene.image(st, top_rect, 0.0, 1.0);
            }
        }
        if let Some(cv) = live_canvas {
            if canvas_fade > 0.001 {
                scene.image(cv, top_rect, 0.0, canvas_fade);
            }
        }
        scene.pop_layer();

        // 3. progressive blur on top across the lower transition so the square cover dissolves silkily into the blurred bottom
        let seam_h = (sq * 0.30).clamp(96.0, 175.0);
        let prog_y = (area.y + sq - seam_h).max(area.y);
        let prog_rect = Rect::new(area.x, prog_y, cw, area.bottom() - prog_y);
        scene.backdrop(Backdrop::progressive(prog_rect, 38.0, Edge::Bottom).ramp(0.62));

        // 4. readability shade under title & play/shuffle controls, inside the horizontal dissolve layer
        let foot_y = (area.y + sq - seam_h * 0.5).max(area.y);
        let foot = Rect::new(area.x, foot_y, cw, area.bottom() - foot_y);
        scene.fill(
            foot,
            0.0,
            Fill::Linear {
                from: (0.0, foot.y),
                to: (0.0, foot.bottom()),
                start: Color::TRANSPARENT,
                end: Color::BLACK.with_alpha(0.52 + 0.28 * glare),
            },
        );
        scene.pop_layer();

        // right-edge progressive blur melting the cover stack smoothly into the theme colour behind the song table
        let band = Backdrop::progressive(Rect::new(rect.right() - DISSOLVE - 50.0, area.y, DISSOLVE + 110.0, area.h), 54.0, Edge::Right);
        scene.backdrop(band.mask(Mask::linear((rect.right(), 0.0), (rect.right() + 60.0, 0.0), 1.0, 0.0)));
    }

    // playing is the song playing now, if any, so its row and the play pill can show it
    #[allow(clippy::too_many_arguments)]
    pub fn view<'a>(&'a self, ui: &mut Ui, covers: &mut Covers<'_>, frame: &Frame, area: Rect, playing: Option<&str>, sounding: bool, drag: &Reorder) -> (El<'a>, Action) {
        let mut action = [("collection-back", Action::Back), ("collection-play", Action::Play(0)), ("collection-shuffle", Action::Shuffle), ("collection-retry", Action::Retry), ("collection-download", Action::Download)]
            .into_iter()
            .find_map(|(me, action)| ui.clicked(id(me)).then_some(action))
            .unwrap_or(Action::None);
        let style = ui.part("collection", None, States::NONE);
        let mine = self.songs().iter().any(|s| Some(s.id.as_str()) == playing);
        let words = self.words(ui, &style, mine && sounding);
        let listing = |first_y| Listing { playing, editable: self.editable, drag, first_y, view_h: area.h };
        if on_top(ui) {
            let (top, right, bottom, left) = (style.num(Num::PadTop, frame.top), frame.gutter, frame.bottom, frame.content_x);
            let table = Table::of(ui, &style, frame.width - left - right);
            let (cover, size) = self.small_cover(ui, covers, &style);
            let heading = row().w_full().h(size).no_shrink().gap(20.0).align_center().margin(0.0, 0.0, 16.0, 0.0).child(cover).child(words.grow(1.0).min_w(0.0));
            let first_y = top + size + 16.0 + table.gap() + table.head_height();
            let list = col().scroll_y(id("collection-rows")).w_full().h_full().gap(table.gap()).pad(top, right, bottom, left).child(heading);
            let list = self.songs_in(ui, covers, &table, list, listing(first_y), &mut action);
            return (list, action);
        }
        let cw = area.w * COVER_FRAC;
        // the words keep clear of the open menu too, which moves the page's own margin
        let pad_x = (cw * 0.12).clamp(36.0, 96.0).max(frame.content_x);
        let words = words.absolute(None, None, Some(area.h * 0.08), Some(pad_x)).w((cw - pad_x * 1.5).max(180.0));
        // the column titles scroll with the songs, so the list reads as one table
        let (table_x, top) = (area.w * TABLE_FROM, frame.back.1.max(TABLE_TOP));
        let table = Table::of(ui, &style, area.w - table_x - LIST_RIGHT);
        // the bar runs alongside the songs, below the column titles and the fade band the page paints over the top
        let list = col()
            .scroll_y(id("collection-rows"))
            .scrollbar_clear(top.max(FADE_TO), 24.0)
            .grow(1.0)
            .min_h(0.0)
            .gap(table.gap())
            .pad(top, LIST_RIGHT, 60.0, 0.0);
        let list = self.songs_in(ui, covers, &table, list, listing(top + table.head_height()), &mut action);
        let side = col().absolute(Some(0.0), Some(0.0), Some(0.0), Some(table_x)).child(list);
        (div().w_full().h_full().child(words).child(side), action)
    }

    // the column titles and the songs under them, or what stands in for the songs
    fn songs_in<'a>(&'a self, ui: &mut Ui, covers: &mut Covers<'_>, table: &Table, list: El<'a>, listing: Listing<'_>, action: &mut Action) -> El<'a> {
        let list = list.child(table.head(ui, self.editable));
        match &self.loaded {
            None => list.children(table.waiting()),
            Some(Err(message)) => list
                .child(text_raw(crate::i18n::tr(message.as_str().into()), font(15.0, Color::WHITE.with_alpha(0.75))))
                .child(look_button(ui, id("collection-retry"), "primary", None, "Try again").self_start().margin(10.0, 0.0, 0.0, 0.0)),
            Some(Ok(collection)) => table.rows(ui, covers, collection, &listing, list, action),
        }
    }

    // the title, the line under it and the buttons
    fn words<'a>(&'a self, ui: &mut Ui, style: &Style, sounding: bool) -> El<'a> {
        let (title, subtitle) = match self.collection() {
            Some(c) => (c.title.as_str(), c.subtitle.as_str()),
            None => (self.opened.title.as_str(), ""),
        };
        let (big, small) = (ui.style(Some(style), "collection-title", None, States::NONE), ui.style(Some(style), "collection-text", None, States::NONE));
        let can_download = matches!(self.opened.id, CollectionId::Playlist(_)) && self.collection().is_some_and(|c| !c.songs.is_empty() || c.continuation.is_some());
        let buttons = row()
            .wrap()
            .gap(9.0)
            .align_center()
            .margin(14.0, 0.0, 0.0, 0.0)
            .child(play_button(ui, style, sounding))
            .child(button(ui, style, "collection-shuffle", "round", "shuffle", ""))
            .child_if(can_download, || button(ui, style, "collection-download", "", "download", "Download playlist"));
        col()
            .child(text_raw(title, big.text().lines(2)))
            .child_if(!subtitle.is_empty(), || text_raw(subtitle, small.text().lines(1)).margin(4.0, 0.0, 0.0, 0.0))
            .child(buttons)
    }

    fn small_cover<'a>(&self, ui: &mut Ui, covers: &mut Covers<'_>, style: &Style) -> (El<'a>, f32) {
        let cover = ui.style(Some(style), "collection-cover", None, States::NONE);
        let size = cover.num(Num::Width, 172.0);
        let box_of = |el: El<'a>| el.styled(&cover).size(size, size).no_shrink();
        let art = self.cover().and_then(|url| covers.get(url, size, size));
        (art.map_or_else(|| box_of(row().center().child(icon("music", size * 0.2, *TEXT))), |art| box_of(image(art))), size)
    }

    // the page's own colour over the band above the table so rows scrolling up fade out instead of being cut off, a gradient costs nothing where a mask layer would redraw the whole table
    pub fn top_fade(&self, ui: &mut Ui, scene: &mut Scene, area: Rect, theme: Color) {
        if on_top(ui) {
            return;
        }
        let x = area.x + area.w * TABLE_FROM;
        let band = Rect::new(x, area.y, area.right() - x, FADE_TO);
        let solid = Rect::new(x, area.y, band.w, FADE_FROM);
        scene.fill(solid, 0.0, theme);
        scene.fill(Rect::new(x, area.y + FADE_FROM, band.w, FADE_TO - FADE_FROM), 0.0, Fill::Linear { from: (0.0, area.y + FADE_FROM), to: (0.0, area.y + FADE_TO), start: theme, end: theme.with_alpha(0.0) });
    }
}

// whether the look wants the cover small above a full width list, which is also the only way it fits a phone
pub fn on_top(ui: &mut Ui) -> bool {
    ui.part("collection", None, States::NONE).is("layout", "table")
}

fn button<'a>(ui: &mut Ui, inside: &Style, me: &str, class: &'static str, glyph: &'static str, words: &'static str) -> El<'a> {
    let style = ui.styled(Some(inside), "button", class, Some(id(me)), States::NONE);
    styled_button(&style, id(me), Some(glyph), words)
}

fn play_button<'a>(ui: &mut Ui, inside: &Style, sounding: bool) -> El<'a> {
    let me = id("collection-play");
    let style = ui.styled(Some(inside), "button", "primary", Some(me), States::NONE);
    let size = style.num(Num::IconSize, 12.0);
    let glyph = play_glyph(ui, me, sounding, (size, size * 1.17), style.color());
    row().id(me).center().styled(&style).child(glyph).child(text(if sounding { "Pause" } else { "Play" }, style.text().lines(1)))
}
