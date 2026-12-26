// the app's svg icons from assets/icons, drawn into the glyph atlas so they tint and batch like text

use crate::gfx::{Color, Rect, Scene, TextSystem};
use resvg::{tiny_skia, usvg};
use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::HashMap;

macro_rules! icon_files {
    ($($name:literal),* $(,)?) => {
        &[$(($name, include_str!(concat!("../../assets/icons/", $name, ".svg")))),*]
    };
}

const SOURCES: &[(&str, &str)] = icon_files!(
    "album", "arrowLeft", "arrowRight", "artist", "chevron", "clock", "close", "download", "edit", "expand", "flask", "folder", "folderFilled", "heart", "heartFilled",
    "home", "homeFilled", "library", "libraryFilled", "lyrics", "mochy", "more", "music", "mute", "next", "pause", "phone", "pin",
    "play", "playlistAdd", "playlistPlay", "plus", "pointer", "prev", "profile", "queue", "queueMusic", "radio", "repeat",
    "repeatOne", "search", "searchFilled", "settings", "share", "shuffle", "sidebar", "sidebarExpand", "skipTriangle",
    "skipTriangleBack", "sparkles", "swap", "volume", "winMin", "winMax", "winRestore", "winClose", "lock", "link", "update", "chart",
    "grid", "list", "check", "info", "graphicEq", "fileZip", "fileCsv", "youtube", "spotify", "appleMusic", "tidal", "plug",
);

pub struct Icons {
    // parsed on first use so startup doesn't parse dozens of svgs before the first frame
    trees: RefCell<HashMap<(&'static str, u32), Option<usvg::Tree>>>,
}

impl Default for Icons {
    fn default() -> Self {
        Self::new()
    }
}

impl Icons {
    pub fn new() -> Self {
        Self { trees: RefCell::new(HashMap::with_capacity(SOURCES.len())) }
    }

    // drops parsed svg trees while hidden so they only sit in memory when drawn again
    pub fn trim_background(&self) {
        let mut trees = self.trees.borrow_mut();
        trees.clear();
        trees.shrink_to_fit();
    }

    // draws the icon fitted inside rect (scene units), keeping its shape, in color
    pub fn draw(&self, scene: &mut Scene, text: &mut TextSystem, name: &str, rect: Rect, color: Color) {
        self.draw_weighted(scene, text, name, rect, color, 0.0);
    }

    // the same icon with its lines as thick as asked, in the icon's own units, and zero leaves them as they were drawn
    pub fn draw_weighted(&self, scene: &mut Scene, text: &mut TextSystem, name: &str, rect: Rect, color: Color, weight: f32) {
        let weight = (weight * 10.0).round().max(0.0) as u32;
        let s = scene.scale();
        let (w, h) = ((rect.w * s).round().max(1.0) as u32, (rect.h * s).round().max(1.0) as u32);
        let key = icon_key(name, w, h, weight);
        let slot = text.custom_mask(key, w, h, || {
            let mut trees = self.trees.borrow_mut();
            let Some(&(name, svg)) = SOURCES.iter().find(|(n, _)| *n == name) else { return vec![0; (w * h) as usize] };
            let tree = trees.entry((name, weight)).or_insert_with(|| usvg::Tree::from_str(&thickened(svg, weight), &usvg::Options::default()).ok());
            match tree {
                Some(t) => rasterize(t, w, h),
                None => vec![0; (w * h) as usize],
            }
        });
        if let Some(slot) = slot {
            scene.mask(text, slot, (rect.x * s).round(), (rect.y * s).round(), color);
        }
    }
}

// the lines and the round dots that go with them, in tenths of the icon's units
fn thickened(svg: &'static str, weight: u32) -> Cow<'static, str> {
    let Some((before, rest)) = svg.split_once("stroke-width=\"").filter(|_| weight > 0) else { return svg.into() };
    let Some((_, after)) = rest.split_once('"') else { return svg.into() };
    let weight = weight as f32 / 10.0;
    format!("{before}stroke-width=\"{weight}\"{after}").replace(" r=\"1\"", &format!(" r=\"{}\"", weight * 0.6)).into()
}

fn icon_key(name: &str, w: u32, h: u32, weight: u32) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for b in name.as_bytes() {
        hash = (hash ^ *b as u64).wrapping_mul(0x100_0000_01b3);
    }
    [w, h, weight].into_iter().fold(hash, |hash, part| (hash ^ part as u64).wrapping_mul(0x100_0000_01b3))
}

// the icon's coverage, centred in a w by h box, as one byte a pixel
fn rasterize(tree: &usvg::Tree, w: u32, h: u32) -> Vec<u8> {
    let Some(mut pixmap) = tiny_skia::Pixmap::new(w, h) else { return vec![0; (w * h) as usize] };
    let size = tree.size();
    let fit = (w as f32 / size.width()).min(h as f32 / size.height());
    let (dx, dy) = ((w as f32 - size.width() * fit) * 0.5, (h as f32 - size.height() * fit) * 0.5);
    resvg::render(tree, tiny_skia::Transform::from_row(fit, 0.0, 0.0, fit, dx, dy), &mut pixmap.as_mut());
    pixmap.data().chunks(4).map(|p| p[3]).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_heavier_icon_covers_more() {
        let covered = |weight| {
            let (_, svg) = SOURCES.iter().find(|(name, _)| *name == "queue").unwrap();
            let tree = usvg::Tree::from_str(&thickened(svg, weight), &usvg::Options::default()).unwrap();
            rasterize(&tree, 48, 48).iter().map(|a| *a as u32).sum::<u32>()
        };
        assert!(covered(28) > covered(0));
    }

    #[test]
    fn every_icon_parses_and_draws_something() {
        let options = usvg::Options::default();
        for (name, svg) in SOURCES {
            let tree = usvg::Tree::from_str(svg, &options).unwrap_or_else(|e| panic!("{name} failed to parse: {e}"));
            let mask = rasterize(&tree, 24, 24);
            assert!(mask.iter().any(|a| *a > 0), "{name} came out blank");
        }
    }
}
