// the sign in page in a window of its own, drawn by the system's web view

use super::page::{may_open, script, Cookie, Page, Step, TICK};
use super::say;
use mochy_core::import::account::{Report, Service};
use std::time::{Duration, Instant};
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
#[cfg(target_os = "macos")]
use winit::dpi::PhysicalPosition;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::platform::pump_events::{EventLoopExtPumpEvents, PumpStatus};
use winit::window::{Window, WindowId};
use wry::{NewWindowResponse, WebContext, WebView, WebViewBuilder};

// wide enough for spotify's player, which leaves its library out of a narrow window
const SIZE: LogicalSize<f64> = LogicalSize::new(1060.0, 760.0);
const FRAME: Duration = Duration::from_millis(50);
// without a browser's name some sites turn the mac's web view away, and on windows it already says it's edge
#[cfg(target_os = "macos")]
const SAFARI: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.5 Safari/605.1.15";

struct App {
    service: Service,
    // kept while the page is open, since it holds the folder the page's files live in
    context: WebContext,
    // the page goes before the window it's in
    view: Option<WebView>,
    window: Option<Window>,
    trouble: Option<String>,
}

pub(super) fn show(service: Service, is_over: &dyn Fn() -> bool) -> Result<(), String> {
    let failed = || format!("Couldn't open the sign in page for {}. Try again.", service.name());
    let mut events = event_loop().ok_or_else(failed)?;
    // the page forgets everything when it closes, and this folder is only there because windows wants one
    let folder = std::env::temp_dir().join(format!("mochy-sign-in-{}", std::process::id()));
    let mut app = App { service, context: WebContext::new(Some(folder.clone())), view: None, window: None, trouble: None };
    let mut page = Page::new(service);
    let mut next = Instant::now() + TICK;
    while !is_over() && !matches!(events.pump_app_events(Some(FRAME), &mut app), PumpStatus::Exit(_)) {
        // outside of the events on purpose, reading cookies handles events of its own while it waits
        if Instant::now() >= next {
            if let Some(view) = &app.view {
                look(&mut page, view);
            }
            next = Instant::now() + TICK;
        }
    }
    app.view = None;
    let _ = std::fs::remove_dir_all(folder);
    app.trouble.map_or(Ok(()), Err)
}

#[cfg(target_os = "macos")]
fn event_loop() -> Option<EventLoop<()>> {
    use winit::platform::macos::{ActivationPolicy, EventLoopBuilderExtMacOS};
    // no second mochy in the dock for a window that's only there for a minute
    let events = EventLoop::builder().with_activation_policy(ActivationPolicy::Accessory).with_default_menu(false).build().ok()?;
    super::edit_menu::add();
    Some(events)
}

#[cfg(windows)]
fn event_loop() -> Option<EventLoop<()>> {
    EventLoop::new().ok()
}

fn look(page: &mut Page, view: &WebView) {
    let Ok(address) = view.url() else { return };
    let found = view.cookies().unwrap_or_default();
    let cookies: Vec<Cookie> = found.iter().map(|c| Cookie { name: c.name().into(), value: c.value().into(), domain: c.domain().unwrap_or_default().into() }).collect();
    for step in page.moved(&address).into_iter().chain(page.look(&address, &cookies)) {
        let _ = match step {
            Step::Open(address) => view.load_url(address),
            Step::Run(script) => view.evaluate_script(script),
            Step::Tell(report) => {
                say(&report);
                Ok(())
            }
        };
    }
}

impl App {
    fn open(&mut self, events: &ActiveEventLoop) -> Result<(), String> {
        let service = self.service;
        let look = Window::default_attributes().with_title(format!("Sign in to {}", service.name())).with_inner_size(SIZE);
        let window = events.create_window(look).map_err(|_| "Couldn't open a window for the sign in page. Try again.")?;
        let builder = WebViewBuilder::new_with_web_context(&mut self.context)
            .with_incognito(true)
            .with_autoplay(false)
            .with_url(service.login_url())
            .with_initialization_script_for_main_only(script(service, "window.ipc.postMessage"), true)
            .with_navigation_handler(|address| may_open(&address))
            .with_new_window_req_handler(|address, _| if may_open(&address) { NewWindowResponse::Allow } else { NewWindowResponse::Deny })
            .with_ipc_handler(move |message| {
                // any page can call this, and only the player itself is listened to
                if service.is_player(&message.uri().to_string()) {
                    if let Ok(report) = serde_json::from_str::<Report>(message.body()) {
                        say(&report);
                    }
                }
            });
        let view = place(builder, &window).map_err(|_| no_web_view())?;
        window.focus_window();
        let _ = view.focus();
        self.view = Some(view);
        self.window = Some(window);
        Ok(())
    }
}

// inside the window's own view, since winit crashes as soon as the window loses focus when the page takes that view's place
#[cfg(target_os = "macos")]
fn place(builder: WebViewBuilder, window: &Window) -> wry::Result<WebView> {
    builder.with_user_agent(SAFARI).with_bounds(whole(window)).build_as_child(window)
}

#[cfg(windows)]
fn place(builder: WebViewBuilder, window: &Window) -> wry::Result<WebView> {
    builder.build(window)
}

#[cfg(target_os = "macos")]
fn whole(window: &Window) -> wry::Rect {
    wry::Rect { position: PhysicalPosition::new(0, 0).into(), size: window.inner_size().into() }
}

#[cfg(windows)]
fn no_web_view() -> String {
    "Signing in needs Microsoft's WebView2, which this computer doesn't have. Install it from Microsoft and try again.".into()
}

#[cfg(target_os = "macos")]
fn no_web_view() -> String {
    "Couldn't open the sign in page. Try again.".into()
}

impl ApplicationHandler for App {
    fn resumed(&mut self, events: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        if let Err(why) = self.open(events) {
            self.trouble = Some(why);
            events.exit();
        }
    }

    fn window_event(&mut self, events: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => events.exit(),
            // on windows the page follows the window by itself
            #[cfg(target_os = "macos")]
            WindowEvent::Resized(_) => {
                if let (Some(view), Some(window)) = (&self.view, &self.window) {
                    let _ = view.set_bounds(whole(window));
                }
            }
            _ => {}
        }
    }
}
