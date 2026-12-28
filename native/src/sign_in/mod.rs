// signing in to a music service on its own web page, shown by a second small mochy so a page can never slow down or crash the app

#[cfg(target_os = "linux")]
mod browser;
#[cfg(target_os = "macos")]
mod edit_menu;
#[cfg(any(target_os = "linux", test))]
mod link;
mod page;
#[cfg(any(target_os = "macos", windows))]
mod window;

use mochy_core::import::account::{Report, Service};
use std::io::{BufRead, BufReader, Read, Write};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::mpsc::UnboundedSender;

pub(crate) const FLAG: &str = "--sign-in";
// how the second mochy says that it can't show the page, with the reason to show instead
const TROUBLE: &str = "mochy-trouble";
// how long the second mochy gets to close its page and tidy up
const GOODBYE: Duration = Duration::from_secs(3);

// set once the first mochy is done with the page, or gone
static IS_OVER: AtomicBool = AtomicBool::new(false);

// the open sign in page, closed again when this is dropped
pub struct SignIn {
    child: Option<Child>,
    trouble: Arc<Mutex<Option<String>>>,
}

impl SignIn {
    // opens the page and passes on what it sees, tell is let go of once the page is closed
    pub fn open(service: Service, tell: UnboundedSender<Report>) -> Result<Self, String> {
        if cfg!(any(target_os = "android", target_os = "ios")) {
            return Err(format!("Signing in to {} doesn't work on this device yet.", service.name()));
        }
        let failed = |_| "Couldn't open the sign in page. Try again.".to_string();
        let mut command = Command::new(std::env::current_exe().map_err(failed)?);
        command.arg(FLAG).arg(service.key()).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
        let mut child = command.spawn().map_err(failed)?;
        let words = child.stdout.take().map(BufReader::new);
        let sign_in = Self { child: Some(child), trouble: Arc::default() };
        let trouble = sign_in.trouble.clone();
        std::thread::spawn(move || {
            for report in words.into_iter().flat_map(|words| words.lines().map_while(Result::ok)).filter_map(|line| serde_json::from_str::<Report>(&line).ok()) {
                if report.name == page::SEEN {
                    crate::diag::log(&format!("[sign in] {} is at {}", service.name(), report.value));
                } else if report.name == TROUBLE {
                    *trouble.lock().unwrap_or_else(|e| e.into_inner()) = Some(report.value);
                } else if tell.send(report).is_err() {
                    break;
                }
            }
        });
        Ok(sign_in)
    }

    // why the page couldn't be shown, none when it was simply closed
    pub fn trouble(&self) -> Option<String> {
        self.trouble.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
}

impl Drop for SignIn {
    fn drop(&mut self) {
        let Some(mut child) = self.child.take() else { return };
        // hanging up is what tells it to close, waiting for that happens out of the way
        drop(child.stdin.take());
        std::thread::spawn(move || {
            let step = Duration::from_millis(50);
            for _ in 0..GOODBYE.as_millis() / step.as_millis() {
                if !matches!(child.try_wait(), Ok(None)) {
                    return;
                }
                std::thread::sleep(step);
            }
            let _ = child.kill();
            let _ = child.wait();
        });
    }
}

// the second mochy, which only shows the page and writes down what it sees for the first one
pub(crate) fn run(service: &str) {
    let Some(service) = Service::from_key(service) else { return };
    // nothing is ever said on this line, it only ends when the first mochy hangs up or is gone
    std::thread::spawn(|| {
        let _ = std::io::stdin().read_to_end(&mut Vec::new());
        IS_OVER.store(true, Ordering::Relaxed);
    });
    #[cfg(any(target_os = "macos", windows))]
    let shown = window::show(service, &is_over);
    #[cfg(target_os = "linux")]
    let shown = browser::show(service, &is_over);
    #[cfg(not(any(target_os = "macos", windows, target_os = "linux")))]
    let shown: Result<(), String> = Ok(());
    if let Err(why) = shown {
        say(&Report { name: TROUBLE.into(), value: why, url: String::new() });
    }
}

fn is_over() -> bool {
    IS_OVER.load(Ordering::Relaxed)
}

// one line for the first mochy
fn say(report: &Report) {
    let Ok(line) = serde_json::to_string(report) else { return };
    let mut out = std::io::stdout().lock();
    if writeln!(out, "{line}").and_then(|()| out.flush()).is_err() {
        IS_OVER.store(true, Ordering::Relaxed);
    }
}
