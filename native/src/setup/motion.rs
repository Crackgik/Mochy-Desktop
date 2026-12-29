// the few curves the setup screens share, all worked out from the clock so a slow frame never throws them off

use crate::ui::Curve;

// how quickly she springs up and how much she overshoots
const SPRING_RATE: f32 = 8.2;
const SPRING_DAMPING: f32 = 0.68;

// how far a page travels sideways, and how long the old one takes to be gone
const SLIDE: f32 = 620.0;
pub(super) const LEAVING: f32 = 0.7;

// 0 before from, 1 after to, easing at both ends
pub(super) fn smooth(from: f32, to: f32, x: f32) -> f32 {
    let t = ((x - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

// a spring let go at zero and settling at one
pub(super) fn spring(t: f32) -> f32 {
    if t <= 0.0 {
        return 0.0;
    }
    let swing = SPRING_RATE * (1.0 - SPRING_DAMPING * SPRING_DAMPING).sqrt();
    let decay = SPRING_DAMPING * SPRING_RATE;
    1.0 - (-decay * t).exp() * ((swing * t).cos() + decay / swing * (swing * t).sin())
}

pub(super) fn spring_speed(t: f32) -> f32 {
    if t <= 0.0 {
        return 0.0;
    }
    let swing = SPRING_RATE * (1.0 - SPRING_DAMPING * SPRING_DAMPING).sqrt();
    let decay = SPRING_DAMPING * SPRING_RATE;
    SPRING_RATE * SPRING_RATE / swing * (-decay * t).exp() * (swing * t).sin()
}

// where a whole page stands while it moves, how far across and down from its place and how solid it is
#[derive(Clone, Copy)]
pub(super) struct Slide {
    pub x: f32,
    pub y: f32,
    pub solid: f32,
}

// the first page comes up from below in one piece, once the girl is on her way out
pub(super) fn rising(age: f32) -> Slide {
    Slide { x: 0.0, y: 150.0 * (1.0 - Curve::Ios.at(age / 0.9)), solid: smooth(0.0, 0.4, age) }
}

// every other page comes in from the right and leaves to the left, always as a whole
pub(super) fn arriving(age: f32) -> Slide {
    Slide { x: SLIDE * (1.0 - Curve::Ios.at(age / 0.8)), y: 0.0, solid: smooth(0.0, 0.35, age) }
}

pub(super) fn leaving(age: f32) -> Slide {
    Slide { x: -SLIDE * Curve::Ios.at(age / LEAVING), y: 0.0, solid: 1.0 - smooth(0.0, 0.3, age) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_spring_overshoots_once_and_settles() {
        assert_eq!(spring(0.0), 0.0);
        assert!((0..100).any(|i| spring(i as f32 * 0.02) > 1.0));
        assert!((spring(3.0) - 1.0).abs() < 0.001);
    }

    #[test]
    fn pages_only_ever_move_left() {
        for i in 0..40 {
            let (now, next) = (i as f32 * 0.02, (i + 1) as f32 * 0.02);
            assert!(arriving(next).x <= arriving(now).x && leaving(next).x <= leaving(now).x);
        }
        assert_eq!((arriving(1.0).x, arriving(1.0).solid), (0.0, 1.0));
        assert_eq!(leaving(LEAVING).solid, 0.0);
    }

    #[test]
    fn the_springs_speed_matches_its_movement() {
        for i in 1..40 {
            let t = i as f32 * 0.04;
            let measured = (spring(t + 0.001) - spring(t - 0.001)) / 0.002;
            assert!((measured - spring_speed(t)).abs() < 0.05, "at {t}");
        }
    }
}
