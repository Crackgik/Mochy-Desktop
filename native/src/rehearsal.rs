// clicks, drags and typing played into a headless run with --do, so a snapshot can show what's behind a button

use crate::ui::Ui;
use std::time::{Duration, Instant};

const FRAME: f32 = 1.0 / 60.0;
// an answer from the backend or a picture comes in real time, while the frames here don't
const ANSWER: Duration = Duration::from_millis(400);

#[derive(Debug, PartialEq)]
enum Step {
    Click(f32, f32),
    Drag((f32, f32), (f32, f32)),
    Scroll((f32, f32), f32),
    Type(String),
    Enter,
    Wait(f32),
}

// steps are split by semicolons, like click:620,400;type:hello;enter;scroll:620,400>300;drag:10,20>10,90;wait:2
fn read(script: &str) -> Result<Vec<Step>, String> {
    let number = |text: &str| text.trim().parse::<f32>().map_err(|_| format!("{text} isn't a number."));
    let point = |text: &str| -> Result<(f32, f32), String> {
        let (x, y) = text.split_once(',').ok_or_else(|| format!("{text} isn't a place, write it like 620,400."))?;
        Ok((number(x)?, number(y)?))
    };
    script.split(';').map(str::trim).filter(|step| !step.is_empty()).map(|step| {
        let (kind, rest) = step.split_once(':').unwrap_or((step, ""));
        Ok(match kind {
            "click" => point(rest).map(|(x, y)| Step::Click(x, y))?,
            "drag" => {
                let (from, to) = rest.split_once('>').ok_or("A drag needs two places, like 10,20>10,90.")?;
                Step::Drag(point(from)?, point(to)?)
            }
            "scroll" => {
                let (at, by) = rest.split_once('>').ok_or("A scroll needs a place and how far, like 620,400>300.")?;
                Step::Scroll(point(at)?, number(by)?)
            }
            "type" => Step::Type(rest.to_string()),
            "enter" => Step::Enter,
            "wait" => Step::Wait(number(rest)?),
            _ => return Err(format!("{kind} isn't something a rehearsal can do.")),
        })
    }).collect()
}

// draws the frames each step needs and gives back the time it ended at
pub(crate) fn play(script: &str, ui: &mut Ui, mut now: f32, draw: &mut dyn FnMut(&mut Ui, f32)) -> Result<f32, String> {
    let steps = read(script)?;
    let mut frames = |ui: &mut Ui, count: usize| {
        for _ in 0..count {
            now += FRAME;
            draw(ui, now);
        }
    };
    for step in steps {
        match step {
            Step::Click(x, y) => drag(ui, (x, y), (x, y), &mut frames),
            Step::Drag(from, to) => drag(ui, from, to, &mut frames),
            Step::Scroll(at, by) => {
                ui.input.pointer = Some(at);
                frames(ui, 2);
                ui.input.scroll_direct = by;
            }
            Step::Type(text) => ui.input.typed = text,
            Step::Enter => ui.input.enter = true,
            Step::Wait(secs) => frames(ui, (secs.clamp(0.0, 60.0) / FRAME) as usize),
        }
        frames(ui, 2);
        let answered = Instant::now() + ANSWER;
        while Instant::now() < answered {
            std::thread::sleep(Duration::from_millis(40));
            frames(ui, 1);
        }
        // whatever the step set in motion comes to rest before the next one
        frames(ui, 45);
    }
    Ok(now)
}

fn drag(ui: &mut Ui, from: (f32, f32), to: (f32, f32), frames: &mut dyn FnMut(&mut Ui, usize)) {
    ui.input.pointer = Some(from);
    frames(ui, 2);
    ui.input.pressed = true;
    ui.input.down = true;
    frames(ui, 1);
    let stops = if from == to { 0 } else { 12 };
    for stop in 1..=stops {
        let along = stop as f32 / stops as f32;
        ui.input.pointer = Some((from.0 + (to.0 - from.0) * along, from.1 + (to.1 - from.1) * along));
        frames(ui, 1);
    }
    ui.input.released = true;
    ui.input.down = false;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_script_reads_step_by_step() {
        let steps = read("click:620,400; type:a:b;enter;drag:1,2>3,4;scroll:5,6>-30;wait:2").unwrap();
        let wanted = [Step::Click(620.0, 400.0), Step::Type("a:b".into()), Step::Enter, Step::Drag((1.0, 2.0), (3.0, 4.0)), Step::Scroll((5.0, 6.0), -30.0), Step::Wait(2.0)];
        assert_eq!(steps, wanted);
        assert!(read("click:here").is_err() && read("dance").is_err() && read("drag:1,2").is_err());
    }
}
