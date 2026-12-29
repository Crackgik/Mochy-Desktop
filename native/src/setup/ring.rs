// the words that keep circling the profile photo, drawn once along a circle and then only turned

use super::greetings::trace;
use crate::gfx::{Color, Gpu, ImageId, Rect, Renderer, Scene, TextStyle, TextSystem, Weight};
use resvg::tiny_skia::{FillRule, Paint, Pixmap, Transform};
use std::f32::consts::{PI, TAU};
use std::sync::mpsc;

const WORDS: &str = "insert your mochy profile picture here";
const SIZE: f32 = 32.0;
// how far the feet of the letters are from the middle, and the square they're all drawn in
const RADIUS: f32 = 180.0;
const SIDE: f32 = 460.0;
// drawn bigger than it's shown, since turning a picture softens it
const DETAIL: f32 = 2.0;
// a full round takes this many seconds
const ROUND: f32 = 26.0;
// the letters shrink when a language needs more room than this share of the circle
const FULLEST: f32 = 0.82;

pub(super) struct Ring {
    picture: Option<ImageId>,
    coming: Option<mpsc::Receiver<Option<(u32, Vec<u8>)>>>,
}

impl Ring {
    // drawn on its own thread, since opening the fonts takes a moment
    pub(super) fn new(unit: f32) -> Self {
        let (tell, coming) = mpsc::channel();
        let _ = std::thread::Builder::new().name("mochy-setup-ring".into()).spawn(move || {
            let _ = tell.send(draw(crate::i18n::tr_str(WORDS), unit * DETAIL));
        });
        Self { picture: None, coming: Some(coming) }
    }

    // true once there's nothing left to wait for
    pub(super) fn pump(&mut self, gpu: &Gpu, renderer: &mut Renderer) -> bool {
        let Some(coming) = &self.coming else { return true };
        match coming.try_recv() {
            Ok(drawn) => self.picture = drawn.map(|(side, pixels)| renderer.upload_image_premul(gpu, side, side, &pixels)),
            Err(mpsc::TryRecvError::Empty) => return false,
            Err(mpsc::TryRecvError::Disconnected) => {}
        }
        self.coming = None;
        true
    }

    pub(super) fn draw(&self, scene: &mut Scene, middle: (f32, f32), solid: f32, time: f32) {
        let Some(picture) = self.picture else { return };
        let place = Rect::new(middle.0 - SIDE * 0.5, middle.1 - SIDE * 0.5, SIDE, SIDE);
        scene.image_rotated(picture, place, (time / ROUND).fract() * TAU, solid);
    }
}

// every letter stands on the circle at its own angle, with the space left over shared between them
fn draw(words: &str, unit: f32) -> Option<(u32, Vec<u8>)> {
    let mut text = TextSystem::new();
    let round = TAU * RADIUS;
    let natural = text.measure(words, &TextStyle::new(SIZE, Weight::SemiBold, Color::WHITE)).0;
    let size = SIZE * (round * FULLEST / natural.max(1.0)).min(1.0);
    let laid = text.layout(words, &TextStyle::new(size, Weight::SemiBold, Color::WHITE), unit);
    // the end meets the start again with a space between them
    let spread = (round - laid.width) / (words.chars().count() + 1) as f32;
    let side = (SIDE * unit).ceil();
    let mut pixmap = Pixmap::new(side as u32, side as u32)?;
    let mut paint = Paint::default();
    paint.set_color_rgba8(255, 255, 255, 255);
    for (i, glyph) in laid.glyphs.iter().enumerate() {
        let half = glyph.advance * 0.5;
        let angle = (glyph.left + half + spread * i as f32) / RADIUS;
        let Some(path) = text.glyph_outline(glyph.key).and_then(|outline| trace(&outline, -half * unit, 0.0)) else { continue };
        let place = Transform::from_translate(0.0, -RADIUS * unit).post_concat(Transform::from_rotate(angle * 180.0 / PI)).post_translate(side * 0.5, side * 0.5);
        pixmap.fill_path(&path, &paint, FillRule::Winding, place, None);
    }
    Some((side as u32, pixmap.take()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_words_go_all_the_way_round() {
        let (side, pixels) = draw(WORDS, 0.5).unwrap();
        let inked = |x0: u32, y0: u32| (y0..y0 + side / 2).any(|y| (x0..x0 + side / 2).any(|x| pixels[((y * side + x) * 4 + 3) as usize] > 128));
        assert!(inked(0, 0) && inked(side / 2, 0) && inked(0, side / 2) && inked(side / 2, side / 2));
        let middle = ((side / 2 * side + side / 2) * 4 + 3) as usize;
        assert_eq!(pixels[middle], 0);
    }
}
