// the songs of an album or playlist as a table, whose columns and their order the look picks

use super::collection::Action;
use super::Covers;
use crate::backend::Collection;
use crate::gfx::Color;
use crate::theme::{SURFACE, TEXT};
use crate::ui::{col, div, icon, id, id_at, image, row, sub, text, text_raw, El, Ink, Num, Reorder, States, Style, Ui};
use mochy_core::youtube::models::SongItem;

const MORE_W: f32 = 32.0;
const GRIP_W: f32 = 28.0;
const TIME_W: f32 = 64.0;
const NUMBER_W: f32 = 26.0;
const HEAD_H: f32 = 30.0;
// rows further than this many past the edge aren't built
const SPARE_ROWS: isize = 3;
// an album column needs a list at least this wide
const ALBUM_ROOM: f32 = 720.0;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Column {
    Number,
    Cover,
    Title,
    // the title with its artist under it
    Names,
    Artist,
    Album,
    Time,
    More,
}

pub(super) struct Table {
    // the collection part every row sits in
    page: Style,
    columns: Vec<Column>,
    row_h: f32,
    gap: f32,
    between: f32,
    cover: f32,
    pad: (f32, f32),
    artist_w: f32,
    album_w: f32,
}

// the bits of a page every row looks at while it's built
pub(super) struct Listing<'p> {
    pub playing: Option<&'p str>,
    pub editable: bool,
    pub drag: &'p Reorder,
    // where the first row sits down the scrolled page, and how much of it the window shows
    pub first_y: f32,
    pub view_h: f32,
}

impl Table {
    // reads the look once, width is the room the rows have
    pub fn of(ui: &mut Ui, page: &Style, width: f32) -> Self {
        let track = ui.style(Some(page), "track", None, States::NONE);
        let cover = ui.style(Some(&track), "track-cover", None, States::NONE);
        let columns = track.word("content").split_whitespace().filter_map(column).filter(|column| *column != Column::Album || width >= ALBUM_ROOM).collect();
        Self {
            columns,
            row_h: track.num(Num::Height, 52.0),
            gap: track.num(Num::MarginBottom, 2.0),
            between: track.num(Num::Gap, 14.0),
            cover: cover.num(Num::Width, 40.0),
            pad: (track.num(Num::PadLeft, 6.0), track.num(Num::PadRight, 6.0)),
            artist_w: (width * 0.3).round(),
            album_w: (width * 0.22).clamp(130.0, 210.0),
            page: page.clone(),
        }
    }

    // how far apart rows are, which is what scrolling and a drag count in
    pub fn stride(&self) -> f32 {
        self.row_h + self.gap
    }

    pub fn gap(&self) -> f32 {
        self.gap
    }

    pub fn head_height(&self) -> f32 {
        HEAD_H + self.gap
    }

    // the column titles, spaced exactly like a row so they line up with the cells below
    pub fn head<'a>(&self, ui: &mut Ui, editable: bool) -> El<'a> {
        let style = ui.style(Some(&self.page), "track-head", None, States::NONE);
        let words = style.text();
        let rule = style.ink(Ink::Border).map(|ink| (style.num(Num::Border, 1.0), ink));
        let cells = self.columns.iter().map(|column| {
            let (label, width) = (heading(*column), self.width(*column));
            let mut cell = row().align_center().child_if(!label.is_empty(), || text(label, words.clone().lines(1)));
            cell = match width {
                Some(width) => cell.w(width).no_shrink(),
                None => cell.grow(1.0).min_w(0.0),
            };
            if *column == Column::Number {
                cell = cell.justify_center();
            }
            match rule.filter(|_| matches!(column, Column::Artist | Column::Album | Column::Time)) {
                Some((w, ink)) => cell.child(div().absolute(Some(0.0), None, Some(0.0), Some(-self.between + 1.0)).w(w).bg(ink)),
                None => cell,
            }
        });
        row()
            .h(HEAD_H)
            .no_shrink()
            .align_center()
            .gap(self.between)
            .pad(0.0, self.pad.1, 0.0, self.pad.0)
            .children(cells)
            .child_if(editable, || div().w(GRIP_W).no_shrink())
    }

    // blocks in the shape of rows while the songs are on their way
    pub fn waiting<'a>(&self) -> impl Iterator<Item = El<'a>> + use<'a> {
        let (height, cover, between, pad) = (self.row_h, self.cover, self.between, self.pad.0);
        let block = |w: f32, h: f32, r: f32| div().size(w, h).no_shrink().radius(r).bg(Color::WHITE.with_alpha(0.1));
        (0..10).map(move |_| row().h(height).no_shrink().align_center().gap(between).px(pad).child(block(cover, cover, 8.0)).child(block(180.0, 12.0, 6.0)))
    }

    // the rows in view with room kept for the rest, so a playlist of thousands costs what fits on screen
    pub fn rows<'a>(&self, ui: &mut Ui, covers: &mut Covers<'_>, collection: &'a Collection, listing: &Listing<'_>, mut list: El<'a>, action: &mut Action) -> El<'a> {
        let count = collection.songs.len();
        let past = ui.scroll_offset(id("collection-rows")) - listing.first_y;
        let row_at = |y: f32, spare: isize| ((y / self.stride()).floor() as isize + spare).clamp(0, count as isize) as usize;
        let start = row_at(past, -SPARE_ROWS);
        let end = row_at(past + listing.view_h, SPARE_ROWS + 1).max(start);
        let room = |rows: usize| div().h((rows as f32 * self.stride() - self.gap).max(0.0)).no_shrink();
        if start > 0 {
            list = list.child(room(start));
        }
        for (i, song) in collection.songs.iter().enumerate().take(end).skip(start) {
            list = list.child(self.row(ui, covers, song, i, listing, action));
        }
        if end < count {
            list = list.child(room(count - end));
        }
        list
    }

    fn row<'a>(&self, ui: &mut Ui, covers: &mut Covers<'_>, song: &'a SongItem, i: usize, listing: &Listing<'_>, action: &mut Action) -> El<'a> {
        let (me, more) = (id_at("collection-row", i), id_at("collection-more", i));
        if ui.clicked(me) {
            *action = Action::Play(i);
        }
        if ui.clicked(more) {
            *action = Action::Menu(i, false);
        }
        if ui.context_clicked(me) || ui.context_clicked(more) {
            *action = Action::Menu(i, true);
        }
        let current = Some(song.id.as_str()) == listing.playing;
        let lifted = listing.editable && listing.drag.lifts(i);
        let style = ui.style(Some(&self.page), "track", Some(me), States::PLAYING.when(current).and(States::OPEN.when(lifted)));
        let mut line = row().id(me).styled(&style).h(self.row_h).margin(0.0, 0.0, 0.0, 0.0).no_shrink().align_center();
        for column in &self.columns {
            line = line.child(self.cell(ui, covers, &style, *column, song, i, current));
        }
        if !listing.editable {
            return line;
        }
        // the grip sits past the menu button, where the phone puts its drag handle
        let grip = id_at("collection-grip", i);
        let shift = ui.reorder_shift(listing.drag, i, id(&song.id), self.stride());
        line.child(round_button(ui, &style, "grip", grip, "list", GRIP_W)).offset(0.0, shift)
    }

    #[allow(clippy::too_many_arguments)]
    fn cell<'a>(&self, ui: &mut Ui, covers: &mut Covers<'_>, row_style: &Style, column: Column, song: &'a SongItem, i: usize, current: bool) -> El<'a> {
        let part = |ui: &mut Ui, tag| ui.style(Some(row_style), tag, None, States::NONE);
        let quiet = |ui: &mut Ui, words: String| text(words, part(ui, "track-text").text().lines(1)).min_w(0.0);
        let cell = match column {
            Column::Number => row().justify_center().child(text((i + 1).to_string(), part(ui, "track-number").text().lines(1))),
            Column::Cover => cover(covers, &part(ui, "track-cover"), song, self.cover, current),
            Column::Title => row().child(text_raw(song.title.as_str(), part(ui, "track-title").text().lines(1)).min_w(0.0)),
            Column::Names => col().gap(2.0).child(text_raw(song.title.as_str(), part(ui, "track-title").text().lines(1))).child(quiet(ui, song.artist_names())),
            Column::Artist => row().child(quiet(ui, song.artist_names())),
            Column::Album => row().child(quiet(ui, song.album.as_ref().map(|album| album.name.clone()).unwrap_or_default())),
            Column::Time => row().child(quiet(ui, song.duration.map(clock).unwrap_or_default())),
            Column::More => return round_button(ui, row_style, "more", id_at("collection-more", i), "more", MORE_W),
        };
        match self.width(column) {
            Some(width) => cell.w(width).no_shrink(),
            None => cell.grow(1.0).min_w(0.0),
        }
    }

    // none takes whatever room the others leave
    fn width(&self, column: Column) -> Option<f32> {
        match column {
            Column::Number => Some(NUMBER_W),
            Column::Cover => Some(self.cover),
            Column::Title | Column::Names => None,
            Column::Artist => Some(self.artist_w),
            Column::Album => Some(self.album_w),
            Column::Time => Some(TIME_W),
            Column::More => Some(MORE_W),
        }
    }
}

fn column(word: &str) -> Option<Column> {
    Some(match word {
        "number" => Column::Number,
        "cover" => Column::Cover,
        "title" => Column::Title,
        "names" => Column::Names,
        "artist" => Column::Artist,
        "album" => Column::Album,
        "time" => Column::Time,
        "more" => Column::More,
        _ => return None,
    })
}

fn heading(column: Column) -> &'static str {
    match column {
        Column::Number => "#",
        Column::Title | Column::Names => "Name",
        Column::Artist => "Artist",
        Column::Album => "Album",
        Column::Time => "Time",
        Column::Cover | Column::More => "",
    }
}

// the song's cover, with a speaker over it while it plays
fn cover<'a>(covers: &mut Covers<'_>, style: &Style, song: &SongItem, size: f32, current: bool) -> El<'a> {
    let art = covers.get(&song.thumbnail, size, size);
    div()
        .bg(*SURFACE)
        .styled(style)
        .size(size, size)
        .no_shrink()
        .clip()
        .child_opt(art.map(|art| image(art).size(size, size)))
        .child_if(current, || div().absolute(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).center().bg(Color::BLACK.with_alpha(0.5)).child(icon("volume", 16.0, *TEXT)))
}

fn round_button<'a>(ui: &mut Ui, inside: &Style, class: &'static str, me: crate::ui::Id, glyph: &'static str, width: f32) -> El<'a> {
    let style = ui.styled(Some(inside), "button", class, Some(sub(me, 0)), States::HOVER.when(ui.under_pointer(me)));
    row().id(me).center().styled(&style).w(width).no_shrink().child(style.icon(glyph, 15.0))
}

fn clock(seconds: i64) -> String {
    let s = seconds.max(0);
    format!("{}:{:02}", s / 60, s % 60)
}
