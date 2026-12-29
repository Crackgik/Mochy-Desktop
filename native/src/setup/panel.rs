// the gray side of the profile page, a panel with a wavy edge that slides in from the right with the photo's circle on it

use super::motion::LEAVING;
use super::ring::Ring;
use super::{corner, WIDTH};
use crate::gfx::{Color, Gpu, ImageId, Rect, Renderer, RuntimeShader, Scene, TextSystem};
use crate::ui::{div, id, image, paint, Curve, Ui};
use crate::widgets::{bounce, hover};
use std::rc::Rc;

pub(super) const PHOTO: &str = "setup-photo";

const PAINT: Color = Color::hex(0x252525);
const CIRCLE: Color = Color::hex(0x4b4b4b);
// where the edge waves around, and how far it can reach to either side
const EDGE: f32 = 970.0;
const REACH: f32 = 34.0;
const MIDDLE: (f32, f32) = (1337.0, 507.0);
const RADIUS: f32 = 152.5;
const PLUS: (f32, f32) = (129.0, 15.0);
const ARRIVING: f32 = 0.95;

pub(super) struct Panel {
    wave: Rc<RuntimeShader>,
    ring: Ring,
}

// how much of the way off to the right it still is, 0 in its place and 1 out of the window
pub(super) fn coming(age: f32) -> f32 {
    1.0 - Curve::Ios.at(age / ARRIVING)
}

pub(super) fn going(age: f32) -> f32 {
    Curve::Ios.at(age / LEAVING)
}

impl Panel {
    pub(super) fn new(gpu: &Gpu, renderer: &mut Renderer, unit: f32) -> Result<Self, String> {
        Ok(Self { wave: renderer.shader(gpu, include_str!("../shaders/setup_wave.agsl"))?, ring: Ring::new(unit) })
    }

    pub(super) fn pump(&mut self, gpu: &Gpu, renderer: &mut Renderer) -> bool {
        self.ring.pump(gpu, renderer)
    }

    // away is how far off it is, and photo the picture that was picked
    pub(super) fn draw(&self, ui: &mut Ui, scene: &mut Scene, text: &mut TextSystem, photo: Option<ImageId>, away: f32, time: f32) {
        let (left, top) = corner(scene);
        let shift = left + (WIDTH - EDGE + REACH) * away;
        let (edge, tall) = (EDGE + shift, scene.height());
        let wave = self.wave.effect().float("unit", scene.scale()).float("time", time).float("middle", REACH).float3("paint", PAINT.r, PAINT.g, PAINT.b);
        scene.shader(Rect::new(edge - REACH, 0.0, REACH * 2.0, tall), wave);
        // a sliver of overlap, or the two would show a seam between them while they slide
        scene.fill(Rect::new(edge + REACH - 2.0, 0.0, (scene.width() - edge).max(0.0), tall), 0.0, PAINT);

        let middle = (MIDDLE.0 + shift, MIDDLE.1 + top);
        self.ring.draw(scene, middle, 1.0, time);
        circle(ui, scene, text, middle, photo);
    }
}

fn circle(ui: &mut Ui, scene: &mut Scene, text: &mut TextSystem, middle: (f32, f32), photo: Option<ImageId>) {
    let me = id(PHOTO);
    let (lit, press) = (hover(ui, me), bounce(ui, me, 1.03, 0.96));
    let shown = ui.flag(id("setup-photo-in"), photo.is_some(), 0.45);
    let plus = paint(move |p, rect| {
        let (x, y) = (rect.x + rect.w * 0.5, rect.y + rect.h * 0.5);
        let (long, thick) = PLUS;
        let color = Color::WHITE.with_alpha(1.0 - shown);
        p.scene.fill(Rect::new(x - long * 0.5, y - thick * 0.5, long, thick), thick * 0.5, color);
        p.scene.fill(Rect::new(x - thick * 0.5, y - long * 0.5, thick, long), thick * 0.5, color);
    });
    let side = RADIUS * 2.0;
    let fill = |el: crate::ui::El<'static>| el.absolute(Some(0.0), None, None, Some(0.0)).size(side, side);
    let button = div()
        .id(me)
        .size(side, side)
        .radius(RADIUS)
        .bg(CIRCLE.lerp(Color::hex(0x5a5a5a), lit))
        .scale(press)
        .child_if(shown < 1.0, || fill(plus))
        .child_opt(photo.map(|photo| fill(image(photo)).radius(RADIUS).opacity(shown * (1.0 - 0.18 * lit))));
    ui.render(scene, text, button, Rect::new(middle.0 - RADIUS, middle.1 - RADIUS, side, side));
}

#[cfg(test)]
mod tests {
    use super::super::HEIGHT;
    use super::*;

    #[test]
    fn it_only_comes_from_the_right_and_leaves_to_the_right() {
        for i in 0..40 {
            let (now, next) = (i as f32 * 0.025, (i + 1) as f32 * 0.025);
            assert!(coming(next) <= coming(now) && going(next) >= going(now));
        }
        assert_eq!((coming(0.0), coming(ARRIVING)), (1.0, 0.0));
        assert_eq!((going(0.0), going(LEAVING)), (0.0, 1.0));
        // the plus and the ring sit well inside the part that's always gray
        assert!(MIDDLE.0 - 230.0 > EDGE + REACH && MIDDLE.1 < HEIGHT);
    }
}
