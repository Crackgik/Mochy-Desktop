// the app's colours and measurements in one place, every one of them set by the look that's on

// the whole palette is here even where nothing native uses a colour yet
#![allow(dead_code)]

use crate::gfx::{Color, TextStyle, Weight};
use crate::ui::css::{number_of, shade_of, Style};
use std::ops::Deref;
use std::sync::atomic::{AtomicPtr, Ordering};

// a colour the look decides, read like a plain one with a star in front
pub struct Shade(usize);
// the same for a size
pub struct Measure(usize);

pub static BG: Shade = Shade(0);
pub static PANEL: Shade = Shade(1);
pub static SURFACE: Shade = Shade(2);
pub static SURFACE_HOVER: Shade = Shade(3);
pub static PILL_ACTIVE: Shade = Shade(4);
pub static BORDER_SUBTLE: Shade = Shade(5);
pub static BORDER_GLASS: Shade = Shade(6);
pub static TEXT: Shade = Shade(7);
pub static TEXT_SECONDARY: Shade = Shade(8);
pub static TEXT_TERTIARY: Shade = Shade(9);
pub static ACCENT: Shade = Shade(10);
pub static ACCENT_INK: Shade = Shade(11);
pub static GLASS_TINT: Shade = Shade(12);
// menus and the cards inside them
pub static MENU: Shade = Shade(13);
pub static MENU_TILE: Shade = Shade(14);
pub static MENU_LIT: Shade = Shade(15);
// the settings window and the cards on its pages
pub static SETTINGS: Shade = Shade(16);
pub static SETTINGS_CARD: Shade = Shade(17);

pub static GLASS_BLUR: Measure = Measure(0);
pub static GLASS_SATURATION: Measure = Measure(1);
pub static PANEL_RADIUS: Measure = Measure(2);
// how much letters are pulled together at body and at title sizes
static TRACKING_BODY: Measure = Measure(3);
static TRACKING_TITLE: Measure = Measure(4);

// the quick hover and colour fades
pub const HOVER: f32 = 0.16;

const SHADES: usize = 18;
const MEASURES: usize = 5;

#[derive(Clone, Copy, Debug, PartialEq)]
struct Palette {
    shades: [Color; SHADES],
    measures: [f32; MEASURES],
}

// the variables a look sets on the app, in the order of the numbers above
const SHADE_NAMES: [&str; SHADES] = [
    "--bg", "--panel", "--surface", "--surface-hover", "--pill-active", "--border", "--border-glass", "--text", "--text-secondary", "--text-tertiary", "--accent",
    "--accent-ink", "--glass", "--menu", "--menu-tile", "--menu-hover", "--settings", "--settings-card",
];
const MEASURE_NAMES: [&str; MEASURES] = ["--glass-blur", "--glass-saturation", "--panel-radius", "--tracking-body", "--tracking-title"];

// what's there until the first look has loaded, and for a variable a look got wrong
const PLAIN: Palette = Palette {
    shades: [
        Color::BLACK,
        Color::hex(0x111113),
        Color::hex(0x1d1d20),
        Color::hex(0x2a2a2e),
        Color::hex(0x2c2c2c),
        Color::WHITE.with_alpha(0.06),
        Color::WHITE.with_alpha(0.08),
        Color::WHITE,
        Color::WHITE.with_alpha(0.64),
        Color::WHITE.with_alpha(0.38),
        Color::hex(0xf1f1f2),
        Color::hex(0x0b0b0c),
        Color::rgba(20.0 / 255.0, 20.0 / 255.0, 22.0 / 255.0, 0.72),
        Color::hex(0x232323),
        Color::hex(0x333333),
        Color::hex(0x414141),
        Color::hex(0x151515),
        Color::hex(0x1f1f1f),
    ],
    measures: [48.0, 1.8, 0.0, -0.04, -0.04],
};

// null means the plain palette, and one that was replaced is left alone since a frame could still be reading it, a few hundred bytes per change of look
static CURRENT: AtomicPtr<Palette> = AtomicPtr::new(std::ptr::null_mut());

fn palette() -> &'static Palette {
    let current = CURRENT.load(Ordering::Acquire);
    // only wear ever stores here, and what it stores is never freed
    unsafe { current.as_ref() }.unwrap_or(&PLAIN)
}

// takes the look's own variables over, from the style of the whole app
pub fn wear(app: &Style) {
    let mut next = PLAIN;
    for (shade, name) in next.shades.iter_mut().zip(SHADE_NAMES) {
        *shade = app.var(name).and_then(shade_of).unwrap_or(*shade);
    }
    for (measure, name) in next.measures.iter_mut().zip(MEASURE_NAMES) {
        *measure = app.var(name).and_then(number_of).unwrap_or(*measure);
    }
    if next != *palette() {
        CURRENT.store(Box::into_raw(Box::new(next)), Ordering::Release);
    }
}

impl Deref for Shade {
    type Target = Color;

    fn deref(&self) -> &Color {
        &palette().shades[self.0]
    }
}

impl Deref for Measure {
    type Target = f32;

    fn deref(&self) -> &f32 {
        &palette().measures[self.0]
    }
}

// small writing stays open enough to read and big titles are pulled together
fn tracking(size: f32) -> f32 {
    if size < 22.0 { *TRACKING_BODY } else { *TRACKING_TITLE }
}

// body text is inter semibold at 13px, and every other size scales from it
pub fn font(size: f32, color: Color) -> TextStyle {
    TextStyle::new(size, Weight::SemiBold, color).tracking(tracking(size))
}

pub fn bold(size: f32, color: Color) -> TextStyle {
    TextStyle::new(size, Weight::Bold, color).tracking(tracking(size))
}
