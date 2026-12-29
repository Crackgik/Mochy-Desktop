// finds the phone, pairs with it and waits for the first sync, so the sync page only has to show where things are

use crate::backend::{Backend, LinkReply, Wake};
use std::sync::mpsc;

// a big library can take a while, and the rest of it carries on once the app is open
const LONGEST_SYNC: f32 = 25.0;

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Found {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Stage {
    Looking,
    Pairing,
    Syncing { id: String, name: String },
    Synced,
}

pub(super) struct Phone {
    pub found: Vec<Found>,
    pub stage: Stage,
    // what went wrong last, in words the user can act on
    pub note: Option<String>,
    // when the first sync began, on the setup clock
    syncing_since: Option<f32>,
    opening: Option<mpsc::Receiver<Result<Backend, String>>>,
    backend: Option<Backend>,
    // the library couldn't be opened, so nothing here can be paired or imported
    pub is_closed: bool,
}

impl Phone {
    pub(super) fn new() -> Self {
        Self { found: Vec::new(), stage: Stage::Looking, note: None, syncing_since: None, opening: None, backend: None, is_closed: false }
    }

    // opens the library and starts listening on the wi-fi, on another thread so the page keeps sliding
    pub(super) fn start(&mut self, wake: Wake) {
        if self.opening.is_some() || self.backend.is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.opening = Some(rx);
        let _ = std::thread::Builder::new().name("mochy-setup-link".into()).spawn(move || {
            let _ = tx.send(Backend::start(wake));
        });
    }

    // takes in whatever the link said since the last frame
    pub(super) fn pump(&mut self, time: f32) {
        if let Some(opened) = self.opening.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.opening = None;
            match opened {
                Ok(backend) => self.backend = Some(backend),
                Err(message) => {
                    crate::diag::log(&message);
                    self.is_closed = true;
                    self.note = Some("Couldn't get syncing ready. Skip this for now and try again in Settings.".into());
                }
            }
        }
        let replies: Vec<LinkReply> = self.backend.as_ref().map(|b| b.link_replies().collect()).unwrap_or_default();
        for reply in replies {
            self.hear(reply, time);
        }
        if self.syncing_since.is_some_and(|since| time - since > LONGEST_SYNC) {
            self.stage = Stage::Synced;
        }
    }

    fn hear(&mut self, reply: LinkReply, time: f32) {
        match reply {
            // tvs only pair with phones, so showing one would lead nowhere
            LinkReply::State(state) => {
                self.found = state.nearby.into_iter().filter(|p| p.kind != "tv").map(|p| Found { id: p.id, name: p.name }).collect();
            }
            LinkReply::PairResult(Ok(device)) => self.paired(device.id, device.name, time),
            LinkReply::Paired { id, name } => self.paired(id, name, time),
            LinkReply::PairResult(Err(message)) => {
                self.stage = Stage::Looking;
                self.note = Some(message);
            }
            LinkReply::SyncResult { id, result } => self.synced(&id, result),
            _ => {}
        }
    }

    // the link starts the first sync by itself, and the phone and this side can both report the same pairing
    fn paired(&mut self, id: String, name: String, time: f32) {
        if matches!(self.stage, Stage::Syncing { .. } | Stage::Synced) {
            return;
        }
        self.stage = Stage::Syncing { id, name };
        self.syncing_since = Some(time);
        self.note = None;
    }

    // a first sync that failed still leaves the phone paired, and the app tries again when it opens
    fn synced(&mut self, from: &str, result: Result<String, String>) {
        if !matches!(&self.stage, Stage::Syncing { id, .. } if id == from) {
            return;
        }
        match result {
            Err(message) if message.contains("Already syncing") => {}
            Err(message) => {
                crate::diag::log(&format!("setup's first sync stopped early ({message})"));
                self.stage = Stage::Synced;
            }
            Ok(_) => self.stage = Stage::Synced,
        }
    }

    pub(super) fn pair(&mut self, id: &str, code: &str) {
        let Some(backend) = &self.backend else { return };
        self.stage = Stage::Pairing;
        self.note = None;
        backend.link_pair(Some(id.to_string()), None, code.to_string());
    }

    // the open library and everything around it, once it's there
    pub(super) fn backend(&self) -> Option<&Backend> {
        self.backend.as_ref()
    }

    // true once a phone is paired, even if its first sync is still going
    pub(super) fn is_paired(&self) -> bool {
        matches!(self.stage, Stage::Syncing { .. } | Stage::Synced)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn syncing() -> Phone {
        let mut phone = Phone::new();
        phone.hear(LinkReply::Paired { id: "a".into(), name: "Pixel".into() }, 1.0);
        phone
    }

    #[test]
    fn pairing_waits_for_that_phones_first_sync() {
        let mut phone = syncing();
        phone.hear(LinkReply::SyncResult { id: "b".into(), result: Ok(String::new()) }, 2.0);
        assert!(matches!(phone.stage, Stage::Syncing { .. }));
        phone.hear(LinkReply::SyncResult { id: "a".into(), result: Err("Already syncing".into()) }, 2.0);
        assert!(matches!(phone.stage, Stage::Syncing { .. }));
        phone.hear(LinkReply::SyncResult { id: "a".into(), result: Ok(String::new()) }, 3.0);
        assert_eq!(phone.stage, Stage::Synced);
    }

    #[test]
    fn a_long_sync_never_holds_setup_up() {
        let mut phone = syncing();
        phone.pump(20.0);
        assert!(matches!(phone.stage, Stage::Syncing { .. }));
        phone.pump(1.0 + LONGEST_SYNC + 0.1);
        assert_eq!(phone.stage, Stage::Synced);
    }

    #[test]
    fn a_wrong_code_goes_back_to_looking() {
        let mut phone = Phone::new();
        phone.stage = Stage::Pairing;
        phone.hear(LinkReply::PairResult(Err("That code didn't match.".into())), 1.0);
        assert_eq!(phone.stage, Stage::Looking);
        assert!(phone.note.is_some() && !phone.is_paired());
    }
}
