// the last page, with the girl back on the right while a short countdown runs before the app opens

use super::{low, page, title};
use crate::gfx::Color;
use crate::theme::font;
use crate::ui::{text, El};

// she gets a moment to pop up before the countdown starts
const SETTLE: f32 = 1.0;
const COUNTDOWN: f32 = 3.0;

// where she stands here, and how big her drawing is
pub(super) const GIRL_AT: (f32, f32) = (926.0, 103.0);
pub(super) const GIRL_SIZE: f32 = 0.501;

pub(super) fn is_over(age: f32) -> bool {
    age >= SETTLE + COUNTDOWN
}

// stuck means the app couldn't open itself, so the person has to
pub(super) fn goodbye<'a>(age: f32, stuck: bool) -> El<'a> {
    let left = (COUNTDOWN - (age - SETTLE)).ceil().clamp(1.0, COUNTDOWN) as u32;
    let line = if stuck { "You're set up! Close this window and open Mochy again.".to_string() } else { format!("You're set up! Mochy will restart in {left}s") };
    page()
        .child(low(94.0, 146.5, 880.0).gap(6.0).child(text("Welcome to Mochy!", title())).child(text(crate::i18n::tr(line.into()), font(34.0, Color::WHITE))))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_countdown_gives_her_time_to_arrive() {
        assert!(!is_over(SETTLE + COUNTDOWN - 0.1));
        assert!(is_over(SETTLE + COUNTDOWN));
    }
}
