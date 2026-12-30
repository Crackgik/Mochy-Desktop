// the opening of the app, mochy's logo on black while everything warms up, then it flies to its corner and the page rises in under it

use super::Shell;
use crate::pages::home::Feed;
use crate::gfx::{Color, Gpu, ImageId, Rect, Renderer, RuntimeShader, Scene};
use crate::ui::{id, Curve, Ui};
use resvg::{tiny_skia, usvg};
use std::rc::Rc;

const LOGO: &str = include_str!("../../assets/icons/mochy.svg");
const LOGO_SIZE: f32 = 101.0;
const TINT: Color = Color::hex(0x3b84b5);

// the logo stays this long even when everything is ready sooner, and never waits past the second one
const LOADING: f32 = 2.0;
const PATIENCE: f32 = 5.0;

// the flight is the phone's, and the logo shrinks a little ahead of the move so it isn't big anymore when it crosses the page
const FLIGHT: f32 = 0.66;
const MOVE: Curve = Curve::Bezier(0.55, 0.0, 0.1, 1.0);
const SHRINK: Curve = Curve::Bezier(0.45, 0.0, 0.1, 1.0);

// each piece of the page comes up a little after the one before it
const RISE_AFTER: f32 = 0.08;
const RISE: f32 = 0.52;
const STAGGER: f32 = 0.05;
pub(super) const RISE_FROM: f32 = 56.0;
const RISE_CURVE: Curve = Curve::Bezier(0.2, 0.0, 0.0, 1.0);
const ALL_SETTLED: f32 = RISE_AFTER + RISE + 3.0 * STAGGER;

// where the logo lands, as the corner last drew it
#[derive(Clone, Copy)]
pub(crate) struct Mark {
    pub size: f32,
    pub color: Color,
}

pub(crate) struct Launch {
    shine: Rc<RuntimeShader>,
    logo: ImageId,
    // when the first frame was up and when the logo took off
    began: Option<f32>,
    left: Option<f32>,
    // seconds since those two, as of this frame
    age: f32,
    flown: Option<f32>,
    // holds the opening at one moment, for snapshots of it
    pinned: Option<f32>,
}

impl Launch {
    pub fn new(gpu: &Gpu, renderer: &mut Renderer, scale: f32, pinned: Option<f32>) -> Option<Self> {
        let shine = renderer.shader(gpu, include_str!("../shaders/setup_logo.agsl"));
        let shine = shine.inspect_err(|error| crate::diag::log(&format!("the opening was left out: {error}"))).ok()?;
        let logo = logo_texture(gpu, renderer, (LOGO_SIZE * scale).ceil().max(1.0) as u32)?;
        Some(Self { shine, logo, began: None, left: None, age: 0.0, flown: None, pinned })
    }

    // moves on to this frame, and answers false once there's nothing left to show
    fn step(&mut self, time: f32, ready: bool) -> bool {
        if let Some(at) = self.pinned {
            self.age = at;
            self.flown = Some(at - LOADING).filter(|flown| *flown >= 0.0);
            return true;
        }
        self.age = time - *self.began.get_or_insert(time);
        if self.left.is_none() && self.age >= LOADING && (ready || self.age >= PATIENCE) {
            self.left = Some(time);
        }
        self.flown = self.left.map(|at| time - at);
        self.flown.is_none_or(|flown| flown < ALL_SETTLED)
    }

    fn landed(&self) -> bool {
        self.flown.is_some_and(|flown| flown >= FLIGHT)
    }

    // how far a piece of the page has come up, nothing at zero and in its place at one
    fn risen(&self, order: usize) -> f32 {
        self.flown.map_or(0.0, |flown| RISE_CURVE.at((flown - RISE_AFTER - order as f32 * STAGGER) / RISE))
    }
}

impl Shell {
    pub fn begin_launch(&mut self, gpu: &Gpu, renderer: &mut Renderer, scale: f32, pinned: Option<f32>) {
        if !self.phone {
            self.launch = Launch::new(gpu, renderer, scale, pinned);
        }
    }

    pub(super) fn step_launch(&mut self, time: f32) {
        let ready = self.feed_ready() || matches!(self.home.feed, Feed::Failed);
        let calm = !super::settings_prefs::animations_enabled(&self.settings);
        let Some(launch) = &mut self.launch else { return };
        // without animations the page is simply there once it's loaded
        if !launch.step(time, ready) || (calm && launch.left.is_some()) {
            self.retired_images.extend(self.launch.take().map(|launch| launch.logo));
        }
    }

    // nothing under the black can be clicked while it's still there
    pub(super) fn is_loading(&self) -> bool {
        self.launch.as_ref().is_some_and(|launch| launch.flown.is_none())
    }

    // the corner leaves its own mark out until the flying one has landed on it
    pub(super) fn mark_is_flying(&self) -> bool {
        self.launch.as_ref().is_some_and(|launch| !launch.landed())
    }

    // how far up one piece of the page is, none when the opening is over and it's simply there
    pub(super) fn risen(&self, order: usize) -> Option<f32> {
        self.launch.as_ref().map(|launch| launch.risen(order))
    }
}

// draws one piece of the page on its way into place
pub(super) fn rising(scene: &mut Scene, risen: Option<f32>, from: (f32, f32), draw: impl FnOnce(&mut Scene)) {
    let Some(risen) = risen else { return draw(scene) };
    scene.push_transform(1.0, (0.0, 0.0), (from.0 * (1.0 - risen), from.1 * (1.0 - risen)));
    scene.push_opacity(risen);
    draw(scene);
    scene.pop_opacity();
    scene.pop_transform();
}

pub(super) fn draw(shell: &Shell, ui: &Ui, scene: &mut Scene) {
    let Some(launch) = &shell.launch else { return };
    let window = Rect::new(0.0, 0.0, scene.width(), scene.height());
    let along = launch.flown.map_or(0.0, |flown| (flown / FLIGHT).clamp(0.0, 1.0));
    let black = 1.0 - smooth(0.18, 0.7, along);
    if black > 0.0 {
        scene.fill(window, 0.0, Color::BLACK.with_alpha(black));
    }
    if launch.landed() {
        return;
    }
    let middle = (window.w * 0.5, window.h * 0.5);
    let shown = smooth(0.0, 0.7, launch.age);
    let start = LOGO_SIZE * (0.9 + 0.1 * shown);
    // a look without a corner mark, or the who's listening screen, has nowhere to land so the logo fades where it is
    let target = shell.mark.filter(|_| !shell.profiles.gate).and_then(|mark| Some((mark, ui.rect(id("corner-logo"))?)));
    let (at, size, settled, seen, rest) = match target {
        Some((mark, corner)) => {
            let there = (corner.x + corner.w * 0.5, corner.y + corner.h * 0.5);
            let moved = MOVE.at(along);
            let at = (middle.0 + (there.0 - middle.0) * moved, middle.1 + (there.1 - middle.1) * moved);
            (at, start * (mark.size / start).powf(SHRINK.at(along)), smooth(0.2, 0.75, along), shown, mark.color)
        }
        None => (middle, start, 0.0, shown * (1.0 - smooth(0.1, 0.6, along)), Color::WHITE),
    };
    let rect = Rect::new(at.0 - size * 0.5, at.1 - size * 0.5, size, size);
    let px = scene.scale();
    let effect = launch
        .shine
        .effect()
        .image_stretched("art", launch.logo)
        .float2("size", rect.w * px, rect.h * px)
        .float("time", launch.age)
        .float("shown", seen)
        .float3("tint", TINT.r, TINT.g, TINT.b)
        .float("settled", settled)
        .float4("rest", rest.r, rest.g, rest.b, rest.a);
    scene.shader(rect, effect);
}

fn smooth(from: f32, to: f32, x: f32) -> f32 {
    super::lyrics_anim::smoothstep((x - from) / (to - from))
}

// mochy's logo at the size it's shown in, also what setup opens with
pub(crate) fn logo_texture(gpu: &Gpu, renderer: &mut Renderer, size: u32) -> Option<ImageId> {
    let tree = usvg::Tree::from_str(LOGO, &usvg::Options::default()).ok()?;
    let mut pixmap = tiny_skia::Pixmap::new(size, size)?;
    let fit = size as f32 / tree.size().width();
    resvg::render(&tree, tiny_skia::Transform::from_scale(fit, fit), &mut pixmap.as_mut());
    Some(renderer.upload_image_premul(gpu, size, size, pixmap.data()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_logo_shader_is_written_right() {
        crate::gfx::agsl_check(include_str!("../shaders/setup_logo.agsl")).unwrap();
    }

    #[test]
    fn everything_is_in_place_when_the_opening_ends() {
        for order in 0..=3 {
            assert!(RISE_CURVE.at((ALL_SETTLED - RISE_AFTER - order as f32 * STAGGER) / RISE) > 0.999);
        }
        assert!(FLIGHT < ALL_SETTLED);
    }
}
