// the opening of setup, the loading logo and the girl popping up over it while a circle opens behind her, and her return on the last page

use super::girl::{Girl, LEAVES_AT};
use super::motion::smooth;
use super::{corner, done};
use crate::gfx::{Color, Gpu, ImageId, Rect, Renderer, RuntimeShader, Scene};
use crate::ui::Curve;
use std::rc::Rc;

// the logo stays at least this long, even when everything was ready sooner
pub(super) const LOADING: f32 = 3.0;

// where she stands in the middle of the window, and how big her drawing is there
pub(super) const GIRL_AT: (f32, f32) = (378.0, 92.0);
pub(super) const GIRL_SIZE: f32 = 0.564;

// the circle opens from her chest, and this radius covers the whole window from there
const CIRCLE_AT: (f32, f32) = (866.0, 560.0);
const CIRCLE_FULL: f32 = 1120.0;
// the blue of her eyes, dark enough that her hair stands out on it
const BLUE: Color = Color::hex(0x3b84b5);

const LOGO_AT: (f32, f32) = (868.0, 508.0);
const LOGO_SIZE: f32 = 101.0;

// the welcome starts while she's still on her way out
const WELCOME_AT: f32 = LEAVES_AT + 0.25;

pub(super) struct Intro {
    girl: Girl,
    stage: Rc<RuntimeShader>,
    shine: Rc<RuntimeShader>,
    logo: Option<ImageId>,
    loaded: bool,
    // when she started coming up, none while it's still loading
    entered: Option<f32>,
}

impl Intro {
    // pixels is how many screen pixels one window unit covers
    pub(super) fn new(gpu: &Gpu, renderer: &mut Renderer, pixels: f32) -> Result<Self, String> {
        Ok(Self {
            girl: Girl::load(gpu, renderer, pixels * GIRL_SIZE)?,
            stage: renderer.shader(gpu, include_str!("../shaders/setup_stage.agsl"))?,
            shine: renderer.shader(gpu, include_str!("../shaders/setup_logo.agsl"))?,
            logo: crate::shell::launch::logo_texture(gpu, renderer, (LOGO_SIZE * pixels).ceil().max(1.0) as u32),
            loaded: false,
            entered: None,
        })
    }

    // goes straight to the plain dots, for a window that opens on a later page
    pub(super) fn skip(&mut self) {
        self.entered = Some(-60.0);
    }

    // takes in whatever finished loading, true once nothing is missing
    pub(super) fn pump(&mut self, gpu: &Gpu, renderer: &mut Renderer) -> bool {
        self.loaded = self.loaded || self.girl.pump(gpu, renderer);
        self.loaded
    }

    // when the first page may come in, none while it's still loading
    pub(super) fn welcome_at(&self) -> Option<f32> {
        self.entered.map(|at| at + WELCOME_AT)
    }

    pub(super) fn draw(&mut self, scene: &mut Scene, time: f32) {
        let offset = corner(scene);
        if self.entered.is_none() && self.loaded && time >= LOADING {
            self.entered = Some(time);
        }
        let age = self.entered.map_or(-1.0, |at| time - at);
        let (circle, dark) = circles(age);
        self.draw_stage(scene, offset, (circle, dark), time);

        scene.push_transform(1.0, (0.0, 0.0), offset);
        // she's in front of the logo by the time the circle reaches it, so it just stops being drawn
        if circle < 60.0 {
            self.draw_logo(scene, time);
        }
        if age >= 0.0 {
            self.girl.draw(scene, GIRL_AT, GIRL_SIZE, age, LEAVES_AT, time);
        }
        scene.pop_transform();
    }

    // she comes back up for the last page, and drops away again once she's leaves old
    pub(super) fn draw_goodbye(&self, scene: &mut Scene, age: f32, leaves: f32, time: f32) {
        scene.push_transform(1.0, (0.0, 0.0), corner(scene));
        self.girl.draw(scene, done::GIRL_AT, done::GIRL_SIZE, age, leaves, time);
        scene.pop_transform();
    }

    fn draw_stage(&self, scene: &mut Scene, offset: (f32, f32), (circle, dark): (f32, f32), time: f32) {
        let effect = self
            .stage
            .effect()
            .float("unit", scene.scale())
            .float("time", time)
            .float2("centre", CIRCLE_AT.0 + offset.0, CIRCLE_AT.1 + offset.1)
            .float2("lamp", LOGO_AT.0 + offset.0, LOGO_AT.1 + offset.1)
            .float2("rings", circle, dark)
            .float("glow", smooth(0.1, 1.2, time))
            .float3("tint", BLUE.r, BLUE.g, BLUE.b);
        scene.shader(Rect::new(0.0, 0.0, scene.width(), scene.height()), effect);
    }

    fn draw_logo(&self, scene: &mut Scene, time: f32) {
        let Some(logo) = self.logo else { return };
        let shown = smooth(0.0, 0.8, time);
        let size = LOGO_SIZE * (0.9 + 0.1 * shown);
        let rect = Rect::new(LOGO_AT.0 - size * 0.5, LOGO_AT.1 - size * 0.5, size, size);
        let px = scene.scale();
        let effect = self
            .shine
            .effect()
            .image_stretched("art", logo)
            .float2("size", rect.w * px, rect.h * px)
            .float("time", time)
            .float("shown", shown)
            .float3("tint", BLUE.r, BLUE.g, BLUE.b);
        scene.shader(rect, effect);
    }
}

// how far the blue circle and the dark one after it have opened, age seconds after she started coming up
fn circles(age: f32) -> (f32, f32) {
    let blue = CIRCLE_FULL * Curve::FastOutSlowIn.at((age - 0.2) / 0.8);
    // the dark one keeps growing past the edges so the light on its rim has room to fade out
    let dark = 2.0 * CIRCLE_FULL * Curve::FastOutSlowIn.at((age - 0.42) / 0.9);
    (blue, dark)
}

#[cfg(test)]
mod tests {
    use super::super::girl::BLUE_GONE;
    use super::*;

    #[test]
    fn the_blue_is_gone_right_when_her_two_seconds_start() {
        let farthest = [(0.0, 0.0), (1728.0, 0.0), (0.0, 1015.0), (1728.0, 1015.0)].iter().map(|c: &(f32, f32)| (c.0 - CIRCLE_AT.0).hypot(c.1 - CIRCLE_AT.1)).fold(0.0, f32::max);
        assert!(circles(BLUE_GONE).1 >= farthest);
        assert!(circles(BLUE_GONE - 0.08).1 < farthest);
    }
}
