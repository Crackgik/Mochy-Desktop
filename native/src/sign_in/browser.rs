// the sign in page on linux, shown by a chromium style browser that's already installed, since there's no web view every linux has

use super::link::{ask, Link};
use super::page::{script, Cookie, Page, Step, TICK};
use super::say;
use mochy_core::import::account::{Report, Service};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const BROWSERS: [&str; 10] = ["google-chrome-stable", "google-chrome", "chromium", "chromium-browser", "brave-browser", "brave", "microsoft-edge-stable", "microsoft-edge", "vivaldi-stable", "vivaldi"];
const MISSING: &str = "Signing in on Linux needs Chrome, Chromium, Brave, Edge or Vivaldi. Install one of them and try again, or bring your songs in as a CSV file.";
const START: Duration = Duration::from_secs(20);
// how the page's script reaches this window
const POST: &str = "mochyReport";

// the browser with a profile of its own, both gone once this is dropped
struct Browser {
    child: Child,
    folder: PathBuf,
}

impl Drop for Browser {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

fn find() -> Option<PathBuf> {
    let folders: Vec<PathBuf> = std::env::split_paths(&std::env::var_os("PATH")?).collect();
    BROWSERS.iter().flat_map(|name| folders.iter().map(move |folder| folder.join(name))).find(|path| path.is_file())
}

// a browser from a snap can only see its own folder
fn folder_for(program: &Path) -> PathBuf {
    let name = format!("mochy-sign-in-{}", std::process::id());
    let real = std::fs::canonicalize(program).unwrap_or_default();
    let is_snap = program.starts_with("/snap") || real.ends_with("snap") || program.ends_with("chromium-browser") && Path::new("/snap/bin/chromium").exists();
    match std::env::var_os("HOME") {
        Some(home) if is_snap => Path::new(&home).join("snap/chromium/common").join(name),
        _ => std::env::temp_dir().join(name),
    }
}

pub(super) fn show(service: Service, is_over: &dyn Fn() -> bool) -> Result<(), String> {
    show_with(&find().ok_or(MISSING)?, service, is_over)
}

fn show_with(program: &Path, service: Service, is_over: &dyn Fn() -> bool) -> Result<(), String> {
    let failed = |_| "Couldn't open the sign in page in your browser. Try again.".to_string();
    let port = TcpListener::bind(("127.0.0.1", 0)).and_then(|free| free.local_addr()).map_err(failed)?.port();
    let folder = folder_for(program);
    std::fs::create_dir_all(&folder).map_err(failed)?;
    let mut command = Command::new(program);
    command.args(["--no-first-run", "--no-default-browser-check", "--password-store=basic", "--window-size=1060,760"]);
    command.arg(format!("--app={}", service.login_url())).arg(format!("--user-data-dir={}", folder.display())).arg(format!("--remote-debugging-port={port}"));
    let child = command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().map_err(failed)?;
    let _browser = Browser { child, folder };
    let mut link = find_page(port, is_over).map_err(failed)?;
    // the line ends when the window is closed, which is how this is meant to end
    let _ = watch(&mut link, service, is_over);
    Ok(())
}

fn find_page(port: u16, is_over: &dyn Fn() -> bool) -> std::io::Result<Link> {
    let end = Instant::now() + START;
    loop {
        let pages = ask(port, "/json/list");
        // a browser's own pages can be open next to the real one
        let is_it = |page: &&Value| page["type"] == "page" && page["url"].as_str().is_some_and(|url| url.starts_with("https://"));
        let page = pages.as_ref().ok().and_then(Value::as_array).and_then(|pages| pages.iter().find(is_it));
        if let Some(id) = page.and_then(|page| page["id"].as_str()) {
            return Link::connect(port, &format!("/devtools/page/{id}"));
        }
        if Instant::now() > end || is_over() {
            return Err(std::io::ErrorKind::TimedOut.into());
        }
        std::thread::sleep(Duration::from_millis(150));
    }
}

fn watch(link: &mut Link, service: Service, is_over: &dyn Fn() -> bool) -> std::io::Result<()> {
    // youtube only needs its cookies, so google's pages are left completely alone
    if service != Service::YouTube {
        link.send("Runtime.enable", json!({}))?;
        link.send("Runtime.addBinding", json!({ "name": POST }))?;
        link.send("Page.enable", json!({}))?;
        let hook = script(service, &format!("window.{POST}"));
        // once for the page that's already loading, and by itself on every page after it
        link.send("Page.addScriptToEvaluateOnNewDocument", json!({ "source": hook }))?;
        link.send("Runtime.evaluate", json!({ "expression": hook }))?;
    }
    let mut page = Page::new(service);
    let mut origins: HashMap<i64, String> = HashMap::new();
    let mut address = String::new();
    let (mut asked_address, mut asked_cookies) = (0, 0);
    let mut next = Instant::now() + TICK;
    while !is_over() {
        if Instant::now() >= next {
            asked_address = link.send("Page.getFrameTree", json!({}))?;
            asked_cookies = link.send("Network.getCookies", json!({ "urls": sites(service) }))?;
            next = Instant::now() + TICK;
        }
        let Some(said) = link.next()? else { continue };
        let id = said["id"].as_u64().unwrap_or(0);
        if id != 0 && id == asked_address {
            address = said["result"]["frameTree"]["frame"]["url"].as_str().unwrap_or_default().to_string();
        } else if id != 0 && id == asked_cookies {
            for step in page.moved(&address).into_iter().chain(page.look(&address, &cookies(&said["result"]["cookies"]))) {
                match step {
                    Step::Open(address) => link.send("Page.navigate", json!({ "url": address }))?,
                    Step::Run(script) => link.send("Runtime.evaluate", json!({ "expression": script }))?,
                    Step::Tell(report) => {
                        say(&report);
                        0
                    }
                };
            }
        }
        let details = &said["params"];
        match said["method"].as_str() {
            Some("Runtime.executionContextCreated") => {
                let context = &details["context"];
                origins.insert(context["id"].as_i64().unwrap_or(-1), format!("{}/", context["origin"].as_str().unwrap_or_default()));
            }
            // any page can call this, and only the player itself is listened to
            Some("Runtime.bindingCalled") if origins.get(&details["executionContextId"].as_i64().unwrap_or(-1)).is_some_and(|origin| service.is_player(origin)) => {
                if let Some(report) = details["payload"].as_str().and_then(|raw| serde_json::from_str::<Report>(raw).ok()) {
                    say(&report);
                }
            }
            _ => {}
        }
    }
    Ok(())
}

// where the cookies that matter live
fn sites(service: Service) -> Vec<String> {
    service.player_hosts().iter().map(|host| format!("https://{host}/")).collect()
}

fn cookies(found: &Value) -> Vec<Cookie> {
    let text = |cookie: &Value, name: &str| cookie[name].as_str().unwrap_or_default().to_string();
    found.as_array().into_iter().flatten().map(|c| Cookie { name: text(c, "name"), value: text(c, "value"), domain: text(c, "domain") }).collect()
}
