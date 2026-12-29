// the windows page that asks where mochy and its data should live, then puts them there

use super::install::{inside, install, Places, Trouble, APP_FOLDER, DATA_FOLDER};
use super::welcome::{next_button, NEXT};
use super::{at, page};
use crate::backend::Wake;
use crate::gfx::Color;
use crate::theme::{bold, font};
use crate::ui::{col, div, icon, id, id_at, row, text, text_raw, El, Ui};
use crate::widgets::{bounce, hover};
use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::thread;

const FIELD: Color = Color::hex(0x252525);
const FIELD_LIT: Color = Color::hex(0x2f2f2f);
const WRONG: Color = Color::hex(0xff6b6b);
const WIDTH: f32 = 674.0;
// a longer path than this doesn't fit its field
const LONGEST_PATH: usize = 42;

#[derive(Clone, Copy, PartialEq)]
enum Field {
    App,
    Data,
}

enum Step {
    Copied(f32),
    Finished(Result<PathBuf, Trouble>),
}

// how the person left the page
pub(super) enum Choice {
    Installed(PathBuf),
    WithoutInstalling,
}

#[derive(Default)]
pub(super) struct InstallPage {
    pub(super) places: Places,
    // a library that's already here stays where it is, since its covers remember their full path
    pub(super) has_library: bool,
    // the folder window is open for one of the two
    picking: Option<(Field, Receiver<Option<PathBuf>>)>,
    working: Option<Receiver<Step>>,
    // how much of the program is in place, from 0 to 1
    copied: f32,
    // everything is in place and the installed copy is on its way up
    pub(super) opening: bool,
    pub(super) trouble: Option<Trouble>,
}

impl InstallPage {
    pub(super) fn new(places: Places) -> Self {
        Self { places, has_library: !mochy_core::profiles::first_run(), ..Self::default() }
    }

    fn is_busy(&self) -> bool {
        self.working.is_some() || self.opening
    }

    // ready is false while the page still slides in, when a click was meant for the one before
    pub(super) fn update(&mut self, ui: &mut Ui, ready: bool, wake: &Wake) -> Option<Choice> {
        self.take_folder();
        if let Some(program) = self.take_steps() {
            return Some(Choice::Installed(program));
        }
        if !ready || self.is_busy() || self.picking.is_some() {
            return None;
        }
        if ui.clicked(id("setup-app-folder")) {
            self.pick(Field::App, wake);
        } else if !self.has_library && ui.clicked(id("setup-data-folder")) {
            self.pick(Field::Data, wake);
        } else if ui.clicked(id("setup-no-install")) {
            return Some(Choice::WithoutInstalling);
        } else if ui.input.enter || ui.clicked(id(NEXT)) {
            self.start(wake);
        }
        None
    }

    // the folder window runs on a thread of its own, so the page never freezes behind it
    fn pick(&mut self, field: Field, wake: &Wake) {
        let (tx, rx) = mpsc::channel();
        let wake = wake.clone();
        let title = if field == Field::App { "Where do you want the Mochy app?" } else { "Where do you want your data saved?" };
        let opened = thread::Builder::new().name("mochy-setup-folder".into()).spawn(move || {
            let _ = tx.send(pollster::block_on(crate::system::pick_folder(title)));
            wake();
        });
        self.picking = opened.is_ok().then_some((field, rx));
    }

    fn take_folder(&mut self) {
        let Some((field, rx)) = &self.picking else { return };
        let picked = match rx.try_recv() {
            Err(TryRecvError::Empty) => return,
            other => other.ok().flatten(),
        };
        if let Some(folder) = picked {
            match field {
                Field::App => self.places.app = inside(&folder, APP_FOLDER),
                Field::Data => self.places.data = inside(&folder, DATA_FOLDER),
            }
            self.trouble = None;
        }
        self.picking = None;
    }

    fn start(&mut self, wake: &Wake) {
        let (tx, rx) = mpsc::channel();
        let (places, wake) = (self.places.clone(), wake.clone());
        self.trouble = None;
        self.copied = 0.0;
        let started = thread::Builder::new().name("mochy-setup-install".into()).spawn(move || {
            // only whole percents are worth a frame
            let said = Cell::new(0u32);
            let progress = |done: f32| {
                let percent = (done * 100.0) as u32;
                if said.replace(percent) != percent {
                    let _ = tx.send(Step::Copied(done));
                    wake();
                }
            };
            let result = install(&places, &progress);
            let _ = tx.send(Step::Finished(result));
            wake();
        });
        self.working = started.is_ok().then_some(rx);
    }

    // follows the worker, handing back the installed program once it's all in place
    fn take_steps(&mut self) -> Option<PathBuf> {
        let rx = self.working.as_ref()?;
        let mut finished = None;
        while let Ok(step) = rx.try_recv() {
            match step {
                Step::Copied(done) => self.copied = done,
                Step::Finished(result) => finished = Some(result),
            }
        }
        let result = finished?;
        self.working = None;
        result.map_err(|trouble| self.trouble = Some(trouble)).ok()
    }

    pub(super) fn draw<'a>(&self, ui: &mut Ui) -> El<'a> {
        let busy = ui.anim(id("setup-installing"), if self.is_busy() { 1.0 } else { 0.0 }, 0.3, crate::ui::Curve::Ease);
        let data_label = if self.has_library { "Your library is already here" } else { "Where do you want your data saved?" };
        let fields = col()
            .w(900.0)
            .gap(43.4)
            .child(self.field(ui, Field::App, "Where do you want the Mochy app?", &self.places.app))
            .child(self.field(ui, Field::Data, data_label, &self.places.data));
        page()
            .child(at(94.0, 582.0, fields).opacity(1.0 - 0.45 * busy))
            .child(at(94.0, 916.0, self.footer(ui)))
            .child(at(1448.0, 760.0, next_button(ui, id(NEXT))).opacity(1.0 - 0.6 * busy))
    }

    fn field<'a>(&self, ui: &mut Ui, field: Field, label: &'static str, folder: &Path) -> El<'a> {
        let me = id(if field == Field::App { "setup-app-folder" } else { "setup-data-folder" });
        let fixed = field == Field::Data && self.has_library;
        let lit = if fixed { 0.0 } else { hover(ui, me) };
        let wrong = self.trouble.as_ref().is_some_and(|t| t.about_data == (field == Field::Data));
        let edge = ui.anim(id_at("setup-field-edge", field as usize), if wrong { 1.0 } else { 0.0 }, 0.25, crate::ui::Curve::Ease);
        let words = div().grow(1.0).min_w(0.0).child(text_raw(shorten(&folder.display().to_string()), font(24.0, Color::WHITE.with_alpha(0.64 + 0.2 * lit)).lines(1)));
        let bar = row()
            .id(me)
            .size(WIDTH, 80.0)
            .pad(0.0, 30.0, 0.0, 43.0)
            .gap(20.0)
            .radius(40.0)
            .bg(if lit > 0.5 { FIELD_LIT } else { FIELD })
            .stroke(2.0, WRONG.with_alpha(0.8 * edge))
            .child(words)
            .child_if(!fixed, || icon("folderFilled", 26.0, Color::WHITE.with_alpha(0.66 + 0.3 * lit)));
        col().gap(14.0).child(text(label, bold(33.0, Color::WHITE).line_height(1.2))).child(bar)
    }

    // under the fields, how far along it is, what went wrong, or the way around installing
    fn footer<'a>(&self, ui: &mut Ui) -> El<'a> {
        if self.is_busy() {
            let done = if self.opening { 1.0 } else { self.copied * 0.96 };
            let filled = ui.anim(id("setup-copied"), done, 0.25, crate::ui::Curve::Ease);
            let bar = div().size(WIDTH, 6.0).radius(3.0).bg(FIELD_LIT).clip().child(div().size(WIDTH * filled, 6.0).radius(3.0).bg(Color::WHITE.with_alpha(0.85)));
            let line = if self.opening { "Opening Mochy…" } else { "Installing Mochy…" };
            return col().gap(13.0).child(bar).child(text(line, font(20.0, Color::WHITE.with_alpha(0.6))));
        }
        if let Some(trouble) = &self.trouble {
            return text(trouble.message, font(21.0, WRONG)).w(1200.0);
        }
        let me = id("setup-no-install");
        let lit = hover(ui, me);
        let press = bounce(ui, me, 1.0, 0.97);
        row().id(me).h(34.0).scale(press).child(text("Open Mochy without installing", font(20.0, Color::WHITE.with_alpha(0.42 + 0.4 * lit))))
    }
}

// a long path loses its middle, since the drive and the last folders say the most
fn shorten(path: &str) -> String {
    if path.chars().count() <= LONGEST_PATH {
        return path.to_string();
    }
    let slash = if path.contains('\\') { "\\" } else { "/" };
    let parts: Vec<&str> = path.split(slash).collect();
    let mut end = parts[parts.len() - 1].to_string();
    for part in parts[1..parts.len() - 1].iter().rev() {
        if parts[0].len() + part.chars().count() + end.chars().count() + 4 > LONGEST_PATH {
            break;
        }
        end = format!("{part}{slash}{end}");
    }
    format!("{}{slash}…{slash}{end}", parts[0])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_paths_keep_their_drive_and_their_end() {
        assert_eq!(shorten(r"D:\Mochy Desktop"), r"D:\Mochy Desktop");
        assert_eq!(shorten(r"C:\Users\someone\AppData\Local\Programs\Mochy Desktop"), r"C:\…\AppData\Local\Programs\Mochy Desktop");
        let odd = format!(r"C:\Users\{}\Mochy", "long".repeat(20));
        assert_eq!(shorten(&odd), r"C:\…\Mochy");
    }

    #[test]
    fn a_picked_folder_clears_the_trouble_and_a_closed_picker_changes_nothing() {
        let trouble = || Some(Trouble { about_data: false, message: "" });
        let mut page = InstallPage { trouble: trouble(), ..InstallPage::default() };
        for (picked, app) in [(None, ""), (Some(PathBuf::from("/games")), "/games/Mochy Desktop")] {
            let (tx, rx) = mpsc::channel();
            page.picking = Some((Field::App, rx));
            page.take_folder();
            assert!(page.picking.is_some());
            tx.send(picked).unwrap();
            page.take_folder();
            assert_eq!((page.places.app.as_path(), page.trouble.is_some()), (Path::new(app), app.is_empty()));
            assert!(page.picking.is_none());
        }
    }

    #[test]
    fn a_failed_install_can_be_tried_again() {
        let (tx, rx) = mpsc::channel();
        let mut page = InstallPage { working: Some(rx), ..InstallPage::default() };
        tx.send(Step::Copied(0.5)).unwrap();
        assert!(page.take_steps().is_none() && page.is_busy());
        tx.send(Step::Finished(Err(Trouble { about_data: true, message: "no" }))).unwrap();
        assert!(page.take_steps().is_none() && !page.is_busy() && page.trouble.is_some());
    }
}
