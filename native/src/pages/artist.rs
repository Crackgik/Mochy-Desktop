// an artist's page, apple music's moving banner (or its still, or youtube's) behind the round photo and name, about and latest release side by side, then the phone's sections

use super::sections::Look;
use super::shelves::{self, Frame};
use super::Covers;
use crate::backend::ArtistData;
use crate::canvas::{apple_art, apple_art_format, ArtistEditorial};
use crate::gfx::{Color, Fill, ImageId, Rect};
use crate::theme::{bold, font, SURFACE, TEXT, TEXT_SECONDARY};
use crate::ui::{col, div, icon, id, image, paint, row, sub, text, text_raw, El, Num, Painter, States, Ui};
use crate::widgets::look_button;
use mochy_core::youtube::models::{ArtistPage, SongItem, YTItem};

// artist shelves keep their scroll ids apart from home's
const SHELF_BASE: usize = 700;

pub struct ArtistView {
    pub id: String,
    pub name: String,
    pub loaded: Option<Result<ArtistData, String>>,
    // stored apart from loaded so apple music's logo, banner and bio never get dropped if they land before youtube
    pub apple: Option<ArtistEditorial>,
}

pub enum ArtistAction {
    None,
    Back,
    Retry,
    Play(Vec<SongItem>, bool),
    Radio,
    Open(YTItem),
}

impl ArtistView {
    pub fn new(id: String, name: String) -> Self {
        Self { id, name, loaded: None, apple: None }
    }

    pub fn editorial(&self) -> Option<&ArtistEditorial> {
        self.apple.as_ref().or_else(|| self.loaded.as_ref()?.as_ref().ok()?.apple.as_ref())
    }

    // the songs the play and shuffle buttons start
    pub fn songs(&self) -> Vec<SongItem> {
        let Some(Ok(data)) = &self.loaded else { return Vec::new() };
        artist_songs(&data.page)
    }

    // the link to the moving banner, if apple music or its fallback has one
    pub fn video(&self) -> Option<&str> {
        self.editorial()?.preferred_video()
    }

    pub fn hero_height(ui: &mut Ui) -> f32 {
        ui.part_as("hero", "artist", None, States::NONE).num(Num::Height, 480.0)
    }

    // a still for behind the name, quantized so window resizes reuse the same cached banner
    fn still(&self, w: f32, h: f32) -> Option<String> {
        if let Some(t) = self.editorial().and_then(|a| a.preview_frame.as_deref().or(a.banner.as_deref())) {
            let rw = ((w * 2.0).ceil() as u32).div_ceil(128).saturating_mul(128).clamp(512, 1920);
            let rh = ((h * 2.0).ceil() as u32).div_ceil(128).saturating_mul(128).clamp(384, 1080);
            return Some(apple_art(t, rw, rh));
        }
        let Some(Ok(data)) = &self.loaded else { return None };
        data.page.banner.clone().or_else(|| data.page.artist.thumbnail.clone())
    }

    // apple's transparent artist name wordmark fitted cleanly without cropping, matching the phone's artist header
    fn logo(&self, covers: &mut Covers<'_>) -> Option<(ImageId, f32, f32)> {
        let apple = self.editorial()?;
        let tpl = apple.logo.as_deref()?;
        let hinted = apple.logo_aspect.unwrap_or(3.0).clamp(0.6, 12.0);
        let req_w = 900u32;
        let req_h = (req_w as f32 / hinted).round().max(1.0) as u32;
        let url = apple_art_format(tpl, req_w, req_h, "png");
        let max_w = 360.0f32;
        let max_h = 84.0f32;
        let (img, real_aspect) = covers.get_fit(&url, max_w, max_h)?;
        let aspect = real_aspect.clamp(0.6, 12.0);
        let (w, h) = if max_w / max_h > aspect { (max_h * aspect, max_h) } else { (max_w, max_w / aspect) };
        Some((img, w, h))
    }

    #[allow(clippy::too_many_arguments)]
    pub fn view<'a>(&'a self, ui: &mut Ui, covers: &mut Covers<'_>, frame: &Frame, area: Rect, live: Option<ImageId>, live_fade: f32) -> (El<'a>, ArtistAction) {
        let mut action = ArtistAction::None;
        if ui.clicked(id("artist-back")) {
            action = ArtistAction::Back;
        }
        if ui.clicked(id("artist-retry")) {
            action = ArtistAction::Retry;
        }
        if ui.clicked(id("artist-play")) {
            action = ArtistAction::Play(self.songs(), false);
        }
        if ui.clicked(id("artist-shuffle")) {
            action = ArtistAction::Play(self.songs(), true);
        }
        if ui.clicked(id("artist-radio")) {
            action = ArtistAction::Radio;
        }
        let hero_h = Self::hero_height(ui);
        let scroll = ui.scroll_offset(id("artist"));
        let still = self.still(area.w, hero_h).and_then(|url| covers.get(&url, area.w, hero_h));
        let logo = self.logo(covers);
        let thumb = match &self.loaded {
            Some(Ok(d)) => d.page.artist.thumbnail.clone(),
            _ => None,
        };
        let face = ui.part_as("collection-cover", "artist", None, States::NONE);
        let face_size = face.num(Num::Width, 124.0);
        let photo = thumb.as_deref().and_then(|u| covers.get(u, face_size, face_size));
        let paper = frame.paper;

        // the picture moves at half the page's speed, and fades into the page underneath the name
        let backdrop = paint(move |p: &mut Painter<'_>, r: Rect| {
            let drift = scroll * 0.45;
            let pic = Rect::new(r.x, r.y + drift, r.w, r.h);
            p.scene.push_clip(r, 0.0);
            match (still, live) {
                (_, Some(video)) if live_fade > 0.999 => draw_cover(p, video, pic, 16.0 / 9.0, 1.0),
                (Some(s), video) => {
                    p.scene.image(s, pic, 0.0, 1.0);
                    if let Some(v) = video {
                        draw_cover(p, v, pic, 16.0 / 9.0, live_fade);
                    }
                }
                (None, Some(v)) => draw_cover(p, v, pic, 16.0 / 9.0, live_fade),
                (None, None) => p.scene.fill(pic, 0.0, *SURFACE),
            }
            p.scene.fill(r, 0.0, Color::BLACK.with_alpha(0.22));
            p.scene.fill(r, 0.0, Fill::Linear { from: (0.0, r.y + r.h * 0.38), to: (0.0, r.bottom()), start: paper.with_alpha(0.0), end: paper });
            p.scene.pop_clip();
        })
        .absolute(Some(0.0), Some(0.0), None, Some(0.0))
        .h(hero_h);

        let (subscribers, listeners) = match &self.loaded {
            Some(Ok(d)) => (d.page.subscribers.clone(), d.page.monthly_listeners.clone()),
            _ => (None, None),
        };
        let line = [subscribers, listeners].into_iter().flatten().collect::<Vec<_>>().join(" · ");
        let avatar = match photo {
            Some(img) => image(img).styled(&face).size(face_size, face_size),
            None => row().center().styled(&face).size(face_size, face_size).child(icon("artist", face_size * 0.33, *TEXT_SECONDARY)),
        };
        let buttons = row()
            .gap(12.0)
            .align_center()
            .child(look_button(ui, id("artist-play"), "primary big", Some("play"), "Play"))
            .child(look_button(ui, id("artist-shuffle"), "round big", Some("shuffle"), ""))
            .child(look_button(ui, id("artist-radio"), "round big", Some("radio"), ""));
        let logo_fade = ui.flag(sub(id("artist-logo-fade"), id(&self.id)), logo.is_some(), 0.35);
        let name_style = ui.part_as("collection-title", "artist", None, States::NONE);
        let line_style = ui.part_as("collection-text", "artist", None, States::NONE);
        let heading = match logo {
            Some((img, lw, lh)) => image(img).size(lw, lh).no_shrink().opacity(logo_fade).margin(0.0, 0.0, 6.0, 0.0),
            None => text_raw(self.name.as_str(), name_style.text().lines(2)),
        };
        let name_block = col()
            .grow(1.0)
            .min_w(0.0)
            .gap(6.0)
            .child(avatar.no_shrink())
            .child(heading)
            .child_if(!line.is_empty(), || text(line, line_style.text().lines(1)));
        let hero = div()
            .w_full()
            .h(hero_h)
            .no_shrink()
            .child(backdrop)
            .child(row().absolute(None, Some(frame.gutter), Some(28.0), Some(frame.content_x)).align_end().gap(20.0).child(name_block).child(buttons));

        let mut page = col().scroll_y(id("artist")).w_full().h_full().child(hero);
        match &self.loaded {
            None => page = page.child(text("Opening...", font(14.0, *TEXT_SECONDARY)).margin(20.0, 0.0, 0.0, frame.content_x)),
            Some(Err(message)) => {
                let retry = look_button(ui, id("artist-retry"), "primary", Some("update"), "Try again");
                page = page.child(col().gap(14.0).pad(20.0, 0.0, 0.0, frame.content_x).child(text(crate::i18n::tr(message.clone().into()), font(14.0, *TEXT_SECONDARY))).child(retry));
            }
            Some(Ok(data)) => {
                page = page.child(self.cards(ui, covers, data, frame, &mut action));
                for (i, section) in data.page.sections.iter().enumerate() {
                    if section.items.is_empty() {
                        continue;
                    }
                    page = page.child(shelves::shelf(ui, covers, section, Look::Auto, SHELF_BASE + i, frame, None));
                }
                page = page.child(div().h(frame.bottom.max(24.0)));
            }
        }
        (div().w_full().h_full().child(page), action)
    }

    // about and the latest release, side by side as in the mockup
    fn cards<'a>(&'a self, ui: &mut Ui, covers: &mut Covers<'_>, data: &'a ArtistData, frame: &Frame, action: &mut ArtistAction) -> El<'a> {
        let apple = self.editorial();
        let bio = apple.and_then(|a| a.bio.clone()).or_else(|| data.page.description.clone()).unwrap_or_else(|| format!("{} on YouTube Music.", self.name));
        // the card shows the first paragraph, since the clamp counts lines per paragraph and the rest would spill past it
        let bio = bio.split('\n').map(str::trim).find(|p| !p.is_empty()).unwrap_or_default().to_string();
        let plain = ui.part_as("tile", "artist", None, States::NONE);
        let (title, words) = (ui.style(Some(&plain), "tile-title", None, States::NONE), ui.style(Some(&plain), "tile-text", None, States::NONE));
        let about = col().styled(&plain).w(0.0).grow(1.0).min_w(0.0).clip()
            .child(text("About", title.text()))
            .child(text(bio, words.text().line_height(1.42).lines(4)));

        // youtube's newest album or single when it has one since that's what can open, and apple's details fill in the rest
        let latest_item = data.page.sections.iter().filter(|s| s.items.iter().any(|i| matches!(i, YTItem::Album(_)))).flat_map(|s| s.items.iter()).find(|i| matches!(i, YTItem::Album(_)));
        let apple_latest = apple.and_then(|a| a.latest.clone());
        let me = id("artist-latest");
        if ui.clicked(me) {
            if let Some(item) = latest_item {
                *action = ArtistAction::Open(item.clone());
            }
        }
        let (name, detail, cover) = match (latest_item, &apple_latest) {
            (Some(YTItem::Album(a)), apple) => {
                let kind = apple.as_ref().map(|r| if r.single { "Single" } else { "Album" }).unwrap_or("Album");
                let when = apple.as_ref().and_then(|r| r.date.clone()).or_else(|| a.year.map(|y| y.to_string())).unwrap_or_default();
                (a.title.clone(), if when.is_empty() { kind.to_string() } else { format!("{kind} · {when}") }, Some(a.thumbnail.clone()))
            }
            (_, Some(r)) => (r.name.clone(), r.date.clone().unwrap_or_default(), r.artwork.as_deref().map(|t| apple_art(t, 300, 300))),
            _ => ("Nothing new yet".to_string(), String::new(), None),
        };
        let tile = ui.part_as("tile", "artist", Some(me), States::NONE);
        let art_style = ui.style(Some(&tile), "card-cover", None, States::NONE);
        let art_size = art_style.num(Num::Width, 84.0);
        let art = match cover.as_deref().and_then(|u| covers.get(u, art_size, art_size)) {
            Some(img) => image(img).styled(&art_style).size(art_size, art_size),
            None => div().styled(&art_style).size(art_size, art_size).no_shrink(),
        };
        let latest = col().id(me).styled(&tile).w(0.0).grow(1.0).min_w(0.0)
            .child(text("Latest Release", title.text()))
            .child(row().gap(16.0).align_center().child(art).child(col().grow(1.0).min_w(0.0).gap(4.0).child(text(name, bold(words.num(Num::FontSize, 14.0) + 1.0, *TEXT).lines(2))).child(text(detail, words.text().lines(1)))));
        row().w_full().no_shrink().gap(plain.num(Num::MarginRight, 24.0)).pad(10.0, frame.gutter, 18.0, frame.content_x).child(about).child(latest)
    }
}

// an artist's songs for play and shuffle, from the first section that has songs in it
pub fn artist_songs(page: &ArtistPage) -> Vec<SongItem> {
    page.sections
        .iter()
        .find_map(|s| {
            let songs: Vec<SongItem> = s.items.iter().filter_map(|i| if let YTItem::Song(x) = i { Some(x.clone()) } else { None }).collect();
            (!songs.is_empty()).then_some(songs)
        })
        .unwrap_or_default()
}

// a video frame cropped from the middle to fill the rect, like css object-fit cover
fn draw_cover(p: &mut Painter<'_>, img: ImageId, r: Rect, aspect: f32, alpha: f32) {
    let want = r.w / r.h.max(1.0);
    let uv = if want > aspect {
        let v = aspect / want;
        [0.0, 0.5 - v * 0.5, 1.0, 0.5 + v * 0.5]
    } else {
        let u = want / aspect;
        [0.5 - u * 0.5, 0.0, 0.5 + u * 0.5, 1.0]
    };
    p.scene.image_uv(img, r, uv, 0.0, alpha);
}
