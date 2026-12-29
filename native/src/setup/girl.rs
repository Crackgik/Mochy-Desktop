// the setup girl, one waving drawing cut into parts that a small shader bends so she breathes, blinks, waves and her shirt ripples

use super::motion::{smooth, spring, spring_speed};
use crate::gfx::{Gpu, ImageId, Rect, Renderer, RuntimeShader, Scene};
use resvg::{tiny_skia, usvg};
use std::f32::consts::TAU;
use std::rc::Rc;
use std::sync::mpsc;

const ART: &str = include_str!("../../assets/setup/girl.svg");
const SHADER: &str = include_str!("../shaders/setup_girl.agsl");

// how far below the window she waits, in window units
const HIDDEN: f32 = 1150.0;
// when the dark circle has swept the last of the solid blue away in the opening
pub(super) const BLUE_GONE: f32 = 0.8;
// she stays two seconds after that, then drops away, and how long the drop takes
pub(super) const LEAVES_AT: f32 = BLUE_GONE + 2.0;
// for the last page, where she keeps you company until the app opens
pub(super) const STAYS: f32 = f32::MAX;
const LEAVING: f32 = 0.6;

#[derive(Clone, Copy, PartialEq)]
enum Follows {
    Body,
    Head,
    // the bottom goes with the chest and the top with the head
    Neck,
}

struct Part {
    name: &'static str,
    // the piece of the drawing this part keeps
    area: Rect,
    follows: Follows,
}

const fn part(name: &'static str, x: f32, y: f32, w: f32, h: f32, follows: Follows) -> Part {
    Part { name, area: Rect::new(x, y, w, h), follows }
}

// back to front, by their group names in the svg
const PARTS: [Part; 16] = [
    part("Trousers", 565.0, 1995.0, 775.0, 309.0, Follows::Body),
    part("Sleeve-lining", 1100.0, 1278.0, 265.0, 185.0, Follows::Body),
    part("Lowered-arm", 1140.0, 1290.0, 420.0, 1014.0, Follows::Body),
    part("Shirt", 425.0, 895.0, 945.0, 1235.0, Follows::Body),
    part("Waving-arm", 130.0, 810.0, 470.0, 890.0, Follows::Body),
    part("Nape", 595.0, 555.0, 465.0, 385.0, Follows::Head),
    part("Neck", 650.0, 760.0, 305.0, 345.0, Follows::Neck),
    part("Skin", 608.0, 310.0, 422.0, 550.0, Follows::Head),
    part("Mouth", 745.0, 695.0, 115.0, 120.0, Follows::Head),
    part("Left-ball", 640.0, 545.0, 140.0, 85.0, Follows::Head),
    part("Left-rim", 640.0, 545.0, 140.0, 85.0, Follows::Head),
    part("Left-lash", 640.0, 545.0, 140.0, 85.0, Follows::Head),
    part("Right-ball", 875.0, 585.0, 140.0, 85.0, Follows::Head),
    part("Right-rim", 875.0, 585.0, 140.0, 85.0, Follows::Head),
    part("Right-lash", 875.0, 585.0, 140.0, 85.0, Follows::Head),
    part("Hair", 430.0, 205.0, 775.0, 760.0, Follows::Head),
];

// one part drawn on the cpu, waiting to be uploaded
struct Cutout {
    index: usize,
    width: u32,
    height: u32,
    pixels: Vec<u8>,
}

// everything that moves on her at one moment, in the drawing's own units
struct Pose {
    drop: f32,
    breath: f32,
    forearm: f32,
    hand: f32,
    tilt: f32,
    head_lift: f32,
    hair: (f32, f32),
    cloth: f32,
    eyes: f32,
    mouth: f32,
}

pub(super) struct Girl {
    shader: Rc<RuntimeShader>,
    art: [Option<ImageId>; PARTS.len()],
    coming: Option<mpsc::Receiver<Cutout>>,
}

impl Girl {
    // starts drawing her parts on another thread, sharp for this many pixels per unit of the drawing
    pub(super) fn load(gpu: &Gpu, renderer: &mut Renderer, scale: f32) -> Result<Self, String> {
        let shader = renderer.shader(gpu, SHADER)?;
        let (tx, rx) = mpsc::channel();
        std::thread::Builder::new()
            .name("mochy-setup-art".into())
            .spawn(move || rasterize(scale, |cutout| tx.send(cutout).is_ok()))
            .map_err(|_| "Couldn't get the setup screen ready.".to_string())?;
        Ok(Self { shader, art: [None; PARTS.len()], coming: Some(rx) })
    }

    // uploads one part a frame so the loading light never stutters, true once she's all here
    pub(super) fn pump(&mut self, gpu: &Gpu, renderer: &mut Renderer) -> bool {
        let Some(rx) = &self.coming else { return true };
        match rx.try_recv() {
            Ok(c) => self.art[c.index] = Some(renderer.upload_image_premul(gpu, c.width, c.height, &c.pixels)),
            Err(mpsc::TryRecvError::Empty) => {}
            Err(mpsc::TryRecvError::Disconnected) => self.coming = None,
        }
        self.coming.is_none()
    }

    // draws her with the drawing's corner at x, y, age seconds after she started coming up, dropping away once she's leaves old
    pub(super) fn draw(&self, scene: &mut Scene, (x, y): (f32, f32), size: f32, age: f32, leaves: f32, time: f32) {
        let pose = pose(age, leaves);
        if pose.drop >= HIDDEN {
            return;
        }
        let px = scene.scale();
        for (part, art) in PARTS.iter().zip(self.art) {
            let Some(art) = art else { continue };
            if (part.name.ends_with("ball") && pose.eyes < 0.06) || (part.name.ends_with("rim") && pose.eyes < 0.35) {
                continue;
            }
            let quad = reach(part);
            let rect = Rect::new(x + quad.x * size, y + pose.drop + quad.y * size, quad.w * size, quad.h * size);
            let (follow, blend) = match part.follows {
                Follows::Body => (0.0, 0.0),
                Follows::Head => (1.0, 0.0),
                Follows::Neck => (0.0, 1.0),
            };
            let trail = match part.name {
                "Hair" => 1.0,
                "Nape" => 0.5,
                _ => 0.0,
            };
            let waving = if part.name == "Waving-arm" { 1.0 } else { 0.0 };
            let cloth = if part.name == "Shirt" { pose.cloth } else { 0.0 };
            let [cx, cy, slant, open] = closing(part.name, &pose);
            let effect = self
                .shader
                .effect()
                .image_stretched("art", art)
                .float2("size", rect.w * px, rect.h * px)
                .float4("quad", quad.x, quad.y, quad.w, quad.h)
                .float4("box", part.area.x, part.area.y, part.area.w, part.area.h)
                .float("time", time)
                .float("breath", pose.breath)
                .float("cloth", cloth)
                .float2("arm", pose.forearm * waving, pose.hand * waving)
                .float4("head", pose.tilt, 3.2, 0.0, pose.head_lift)
                .float2("follow", follow, blend)
                .float2("hair", pose.hair.0 * trail, pose.hair.1 * trail)
                .float4("squash", cx, cy, slant, open);
            scene.shader(rect, effect);
        }
    }
}

// the room a part needs around it to move without being cut off
fn reach(part: &Part) -> Rect {
    let a = part.area;
    if part.name == "Waving-arm" {
        Rect::new(a.x - 130.0, a.y - 110.0, a.w + 280.0, a.h + 130.0)
    } else {
        a.outset(30.0)
    }
}

// the slanted line an eye or the mouth closes toward, and how open it is
fn closing(name: &str, pose: &Pose) -> [f32; 4] {
    // the lash keeps some of its height when shut, so it reads as a closed eye instead of a hairline
    let lash = 0.42 + 0.58 * pose.eyes;
    let ball = pose.eyes.max(0.02);
    match name {
        "Left-ball" => [710.0, 619.0, -0.01, ball],
        "Left-lash" => [710.0, 619.0, -0.01, lash],
        "Right-ball" => [920.0, 652.0, 0.26, ball],
        "Right-lash" => [930.0, 653.0, 0.22, lash],
        "Mouth" => [803.0, 704.0, 0.06, pose.mouth],
        _ => [0.0, 0.0, 0.0, 1.0],
    }
}

fn pose(age: f32, leaves: f32) -> Pose {
    // the wave fades in as she arrives and calms down as she leaves
    let wave = smooth(0.25, 0.7, age) * (1.0 - 0.6 * smooth(-0.35, 0.1, age - leaves));
    let swing = TAU * 1.45 * (age - 0.3);
    let breath = |t: f32| 4.5 * (TAU * t / 3.4 - 1.0).sin();
    // the hair feels her speed from a moment ago
    let trail = (-0.022 * fall_speed(age - 0.11, leaves)).clamp(-26.0, 26.0);
    let chatter = 0.10 * (age * 7.0).sin().max(0.0) * (1.0 - smooth(1.2, 1.8, age));
    Pose {
        drop: fall(age, leaves),
        breath: breath(age),
        forearm: wave * (0.02 + 0.085 * swing.sin()),
        // the hand swings a little behind the arm, which is what makes it look loose
        hand: wave * 0.17 * (swing - 0.85).sin(),
        tilt: wave * 0.022 * (swing * 0.5 + 0.4).sin() + 0.01 * (age * 1.3).sin(),
        head_lift: -breath(age - 0.12),
        hair: (wave * 7.0 * (swing * 0.5 - 0.5).sin(), trail),
        cloth: 3.4 + (fall_speed(age, leaves).abs() * 0.004).min(5.0),
        eyes: shut(age - 1.0, 0.10, 0.05, 0.19).min(shut(age - 1.75, 0.12, 0.63, 0.22)).min(shut(later_blink(age), 0.10, 0.05, 0.19)),
        mouth: 0.62 + 0.38 * smooth(0.3, 0.55, age) - chatter,
    }
}

// the longer she stays the more she needs to blink, so this starts over every few seconds after the opening's own two
fn later_blink(age: f32) -> f32 {
    if age < 4.0 {
        return -1.0;
    }
    (age - 4.0).rem_euclid(3.4) - 0.4
}

// how far down she is, springing up into place, then a small hop before she drops out of sight
fn fall(age: f32, leaves: f32) -> f32 {
    let t = ((age - leaves) / LEAVING).clamp(0.0, 1.0);
    HIDDEN * (1.0 - spring(age)) + HIDDEN * t * t * (1.6 * t - 0.6)
}

fn fall_speed(age: f32, leaves: f32) -> f32 {
    let t = ((age - leaves) / LEAVING).clamp(0.0, 1.0);
    -HIDDEN * spring_speed(age) + HIDDEN * (4.8 * t * t - 1.2 * t) / LEAVING
}

// 1 with the eyes open and 0 shut, closing at zero, holding, then opening again
fn shut(t: f32, closing: f32, held: f32, opening: f32) -> f32 {
    let open_from = closing + held;
    1.0 - smooth(0.0, closing, t) + smooth(open_from, open_from + opening, t)
}

// draws each part into its own picture, stopping early if nobody's waiting for them anymore
fn rasterize(scale: f32, mut hand_over: impl FnMut(Cutout) -> bool) {
    let Ok(tree) = usvg::Tree::from_str(ART, &usvg::Options::default()) else { return };
    for (index, part) in PARTS.iter().enumerate() {
        let Some(cutout) = cut(&tree, index, part, scale) else { continue };
        if !hand_over(cutout) {
            return;
        }
    }
}

fn cut(tree: &usvg::Tree, index: usize, part: &Part, scale: f32) -> Option<Cutout> {
    let node = tree.node_by_id(part.name)?;
    let bounds = node.abs_layer_bounding_box()?;
    let (width, height) = ((part.area.w * scale).ceil().max(1.0) as u32, (part.area.h * scale).ceil().max(1.0) as u32);
    let mut pixmap = tiny_skia::Pixmap::new(width, height)?;
    // resvg puts a lone part's own corner at zero, so this moves it back to where it sits in the drawing
    let place = tiny_skia::Transform::from_scale(width as f32 / part.area.w, height as f32 / part.area.h)
        .pre_translate(bounds.x() - part.area.x, bounds.y() - part.area.y);
    resvg::render_node(node, place, &mut pixmap.as_mut())?;
    Some(Cutout { index, width, height, pixels: pixmap.take() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_part_is_in_the_drawing() {
        let mut drawn = Vec::new();
        rasterize(0.2, |c| {
            assert!(c.pixels.iter().any(|v| *v > 0), "{} came out blank", PARTS[c.index].name);
            drawn.push(c.index);
            true
        });
        assert_eq!(drawn.len(), PARTS.len());
    }

    #[test]
    fn she_starts_and_ends_out_of_sight() {
        assert_eq!(fall(0.0, LEAVES_AT), HIDDEN);
        assert!(fall(2.5, LEAVES_AT).abs() < 1.0);
        assert!(fall(LEAVES_AT + LEAVING, LEAVES_AT) >= HIDDEN - 0.5);
        assert!(fall(60.0, STAYS).abs() < 0.01);
    }

    // she springs up past her place, and the end of the drawing must never come up into the window with her
    #[test]
    fn her_legs_always_reach_below_the_window() {
        let end = PARTS.iter().find(|p| p.name == "Trousers").map(|p| p.area.y + p.area.h).unwrap();
        for (at, size, leaves) in [(super::super::intro::GIRL_AT, super::super::intro::GIRL_SIZE, LEAVES_AT), (super::super::done::GIRL_AT, super::super::done::GIRL_SIZE, STAYS)] {
            let highest = (0..500).map(|i| fall(i as f32 * 0.01, leaves)).fold(f32::MAX, f32::min);
            assert!(highest < 0.0);
            assert!(at.1 + highest + end * size > super::super::HEIGHT);
        }
    }

    #[test]
    fn eyes_open_again_after_a_blink() {
        assert_eq!(shut(-0.1, 0.1, 0.05, 0.19), 1.0);
        assert_eq!(shut(0.12, 0.1, 0.05, 0.19), 0.0);
        assert_eq!(shut(0.5, 0.1, 0.05, 0.19), 1.0);
    }
}
