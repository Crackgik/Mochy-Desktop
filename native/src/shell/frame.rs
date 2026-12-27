// where the rail, the page, the player bar and the side pane sit in the window, all of it read from the look that's on

use super::{phone, window_controls, Metrics, Shell};
use crate::gfx::Rect;
use crate::pages::shelves::Frame;
use crate::ui::{id, Ink, Num, States, Style, Ui};

// a page never gets narrower than this, however much the panels around it ask for
const LEAST_PAGE: f32 = 320.0;

pub(super) struct Places {
    pub main: Rect,
    pub rail: Rect,
    pub bar: Rect,
    pub pane: Rect,
    // beside the page it pushes the page over, otherwise it slides over the page with a scrim
    pub pane_beside: bool,
    pub page: Frame,
    pub styles: Styles,
}

pub(super) struct Styles {
    pub main: Style,
    pub rail: Style,
    pub bar: Style,
    pub pane: Style,
}

// the class the app carries, so a look can keep clear of the buttons each system puts in the corners
fn system(m: &Metrics, mac: bool) -> &'static str {
    match (m.phone, mac) {
        (true, _) => "phone",
        (_, true) => "mac",
        _ => "other",
    }
}

pub(super) fn docked(style: &Style) -> bool {
    style.is("position", "docked")
}

// lays the window out for this frame, pane being how far along its slide the pane is
pub(super) fn places(shell: &Shell, ui: &mut Ui, m: &Metrics, pane: f32) -> Places {
    let rail_open = shell.sidebar_open && m.rail_allowed;
    let states = States::OPEN.when(rail_open).and(States::PLAYING.when(shell.playing())).and(States::EMPTY.when(shell.current.is_none()));
    let app = ui.dress(system(m, shell.mac), states);
    crate::theme::wear(&app);
    let styles = Styles {
        main: ui.part("main", None, States::NONE),
        rail: ui.part("rail", Some(id("rail-part")), States::NONE),
        bar: ui.part("bar", Some(id("bar-part")), States::NONE),
        pane: ui.part("pane", None, States::NONE),
    };
    let content = ui.part("content", Some(id("content-part")), States::NONE);
    let back = ui.part("back", None, States::NONE);

    let paper = styles.main.ink(Ink::Background).unwrap_or(*crate::theme::BG);
    let window = Rect::new(0.0, 0.0, m.width, m.height);
    if m.phone {
        let page = Frame { content_x: phone::GUTTER, gutter: phone::GUTTER, width: m.width, top: m.safe_top + 12.0, bottom: 132.0, back: (phone::GUTTER, m.safe_top + 6.0), paper, lift: 0.0 };
        return Places { main: window, rail: Rect::default(), bar: Rect::default(), pane: window, pane_beside: false, page, styles };
    }

    let gap = app.num(Num::Gap, 0.0);
    let mut room = inside(window, app.sides(Num::PadTop));
    let mut bar = None;
    if docked(&styles.bar) && !styles.bar.hidden() {
        let height = styles.bar.num(Num::Height, 72.0);
        let below = styles.bar.maybe(Num::Bottom).is_some();
        bar = Some(Rect::new(room.x, if below { room.bottom() - height } else { room.y }, room.w, height));
        room = Rect::new(room.x, if below { room.y } else { room.y + height + gap }, room.w, (room.h - height - gap).max(0.0));
    }
    let mut rail = styles.rail.place(window);
    if docked(&styles.rail) && !styles.rail.hidden() && m.rail_allowed {
        let width = styles.rail.num(Num::Width, 60.0);
        rail = Rect::new(room.x, room.y, width, room.h);
        room = Rect::new(room.x + width + gap, room.y, room.w - width - gap, room.h);
    }
    let pane_w = styles.pane.num(Num::Width, 340.0).min(m.width * 0.88);
    let pane_beside = docked(&styles.pane);
    let mut main = room;
    if pane_beside {
        main.w = (room.w - (pane_w + gap) * pane).max(LEAST_PAGE);
    }
    let pane = match pane_beside {
        true => Rect::new(main.right() + gap, room.y, pane_w, room.h),
        false => Rect::new(m.width - (pane_w + gap) * pane, room.y, pane_w, room.h),
    };
    let bar = bar.unwrap_or_else(|| floating_bar(&styles.bar, main));
    let [top, gutter, bottom, content_x] = content.sides(Num::PadTop);
    // the window buttons on windows and linux sit over the page's top right corner
    let top = if shell.mac { top } else { top.max(window_controls::BOTTOM - main.y + 6.0) };
    let back = (back.num(Num::Left, content_x), back.num(Num::Top, 52.0));
    let page = Frame { content_x, gutter, width: main.w, top, bottom, back, paper, lift: 0.0 };
    Places { main, rail, bar, pane, pane_beside, page, styles }
}

// a bar over the page hugs what's in it, so it only needs a strip to sit in the middle of
fn floating_bar(style: &Style, main: Rect) -> Rect {
    let height = style.num(Num::Height, 46.0);
    let (left, right) = (style.num(Num::Left, 24.0), style.num(Num::Right, 24.0));
    let y = match (style.maybe(Num::Top), style.maybe(Num::Bottom)) {
        (None, Some(bottom)) => main.bottom() - bottom - height,
        (top, _) => main.y + top.unwrap_or(24.0),
    };
    Rect::new(main.x + left, y, (main.w - left - right).max(0.0), height)
}

fn inside(rect: Rect, [top, right, bottom, left]: [f32; 4]) -> Rect {
    Rect::new(rect.x + left, rect.y + top, (rect.w - left - right).max(0.0), (rect.h - top - bottom).max(0.0))
}
