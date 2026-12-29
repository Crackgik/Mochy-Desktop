// the small marks in the top left corner, the computer's own logo beside mochy's on the welcome and the page's name after it

use super::motion::smooth;
use crate::gfx::{Color, Gpu, ImageId, Rect, Renderer, Scene, TextSystem};
use crate::theme::font;
use crate::ui::{Curve, Ui};
use resvg::{tiny_skia, usvg};

// only one of the two is used on any one system
#[allow(dead_code)]
enum Mark {
    Svg(&'static str),
    Png(&'static [u8]),
}

#[cfg(target_os = "macos")]
const MARK: Mark = Mark::Svg(include_str!("../../assets/setup/apple.svg"));
#[cfg(target_os = "windows")]
const MARK: Mark = Mark::Svg(include_str!("../../assets/setup/windows.svg"));
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
const MARK: Mark = Mark::Png(include_bytes!("../../assets/setup/linux.png"));

// the penguin's picture has an empty edge around it, the other marks fill theirs
const MARK_SIZE: f32 = if cfg!(any(target_os = "macos", target_os = "windows")) { 28.0 } else { 35.0 };

// the mac's traffic lights sit right above, so everything moves down a little there
const TOP: f32 = if cfg!(target_os = "macos") { 96.5 } else { 78.5 };
const LOGO_SIZE: f32 = 31.0;

pub(super) struct Header {
    mark: Option<ImageId>,
}

// the steps up to a page
type Trail = &'static [&'static str];

// how far the header has come in, how far it has changed from the welcome's look to the later pages', the steps of the old and the new page with how far one turned into the other, and how solid it all is
pub(super) struct Look {
    shown: f32,
    changed: f32,
    trails: [Trail; 2],
    turned: f32,
    solid: f32,
}

impl Look {
    // welcome is the welcome page's age, later the time since it was left, and age how long this page has been up
    pub(super) fn new(welcome: f32, later: Option<f32>, trails: [Trail; 2], age: f32, solid: f32) -> Self {
        let changed = later.map_or(0.0, |age| Curve::Ios.at(age / 0.8));
        Self { shown: smooth(0.1, 0.7, welcome), changed, trails, turned: smooth(0.0, 0.35, age), solid }
    }
}

impl Header {
    pub(super) fn new(gpu: &Gpu, renderer: &mut Renderer, unit: f32) -> Self {
        let size = (MARK_SIZE * unit).ceil().max(1.0) as u32;
        let pixels = match MARK {
            Mark::Svg(svg) => draw_svg(svg, size),
            Mark::Png(png) => shrink_png(png, size),
        };
        Self { mark: pixels.map(|p| renderer.upload_image_premul(gpu, size, size, &p)) }
    }

    pub(super) fn draw(&self, ui: &Ui, scene: &mut Scene, text: &mut TextSystem, corner: (f32, f32), look: &Look) {
        scene.push_transform(1.0, (0.0, 0.0), (corner.0, corner.1 - 24.0 * (1.0 - look.shown)));
        scene.push_opacity(look.shown * look.solid);
        // mochy's logo slides into the corner while the computer's mark makes room for it
        let away = -68.0 * look.changed;
        let left = 1.0 - smooth(0.0, 0.5, look.changed);
        if let (Some(mark), true) = (self.mark, left > 0.0) {
            scene.image(mark, centred(83.5 + away, MARK_SIZE), 0.0, 0.52 * left);
            scene.fill(Rect::new(120.0 + away, TOP - 13.5, 3.0, 27.0), 1.5, Color::WHITE.with_alpha(0.62 * left));
        }
        ui.icons.draw(scene, text, "mochy", centred(163.0 + away, LOGO_SIZE), Color::WHITE.with_alpha(0.65));
        steps(scene, text, look);
        scene.pop_opacity();
        scene.pop_transform();
    }
}

// steps both pages share stay put, and the ones after them fade out or slide in
fn steps(scene: &mut Scene, text: &mut TextSystem, look: &Look) {
    let [before, now] = look.trails;
    let shared = before.iter().zip(now).take_while(|(old, new)| old == new).count();
    let start = 128.0 + 60.0 * (1.0 - look.changed);
    let after_shared = trail(scene, text, &now[..shared], 0, start, look.changed);
    trail(scene, text, &before[shared..], shared, after_shared, look.changed * (1.0 - look.turned));
    trail(scene, text, &now[shared..], shared, after_shared + 26.0 * (1.0 - look.turned), look.changed * look.turned);
}

// writes steps one after another from x and hands back where the next one goes
fn trail(scene: &mut Scene, text: &mut TextSystem, steps: &[&'static str], first: usize, mut x: f32, solid: f32) -> f32 {
    let style = font(26.0, Color::WHITE.with_alpha(0.60 * solid));
    for (i, step) in steps.iter().enumerate() {
        let name = crate::i18n::tr_str(step);
        let words = if first + i == 0 { name.to_string() } else { format!("> {name}") };
        let width = if solid > 0.0 { scene.text(text, &words, x, TOP - 16.0, &style).0 } else { text.measure(&words, &style).0 };
        x += width + 7.0;
    }
    x
}

fn centred(x: f32, size: f32) -> Rect {
    Rect::new(x - size * 0.5, TOP - size * 0.5, size, size)
}

fn draw_svg(svg: &str, size: u32) -> Option<Vec<u8>> {
    let tree = usvg::Tree::from_str(svg, &usvg::Options::default()).ok()?;
    let mut pixmap = tiny_skia::Pixmap::new(size, size)?;
    let fit = size as f32 / tree.size().width();
    resvg::render(&tree, tiny_skia::Transform::from_scale(fit, fit), &mut pixmap.as_mut());
    Some(pixmap.take())
}

// scaled down here once, since the gpu skips pixels when it shrinks a picture this much
fn shrink_png(png: &[u8], size: u32) -> Option<Vec<u8>> {
    let picture = image::load_from_memory(png).ok()?.into_rgba8();
    let mut small = image::imageops::resize(&picture, size, size, image::imageops::FilterType::Triangle);
    for pixel in small.pixels_mut() {
        let alpha = u16::from(pixel.0[3]);
        for channel in &mut pixel.0[..3] {
            *channel = (u16::from(*channel) * alpha / 255) as u8;
        }
    }
    Some(small.into_raw())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_systems_mark_draws() {
        let seen = |pixels: Option<Vec<u8>>| pixels.unwrap().chunks(4).any(|p| p[3] > 200);
        assert!(seen(draw_svg(include_str!("../../assets/setup/apple.svg"), 32)));
        assert!(seen(draw_svg(include_str!("../../assets/setup/windows.svg"), 32)));
        assert!(seen(shrink_png(include_bytes!("../../assets/setup/linux.png"), 32)));
    }
}
