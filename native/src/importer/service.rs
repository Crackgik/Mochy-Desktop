// one service's page, signing in on its own site, then picking playlists and reading them

use super::parts::{action_row, busy_card, link_row, note, plain_card, words_card};
use super::{youtube, Around, ImporterUi, Place};
use crate::i18n::{tr, tr_str};
use crate::imports::{Ask, State, Step};
use crate::ui::{col, id, El, Ui};
use mochy_core::import::account::Service;

// what a place's row says under its name
pub(super) fn hint(place: Place, state: &State) -> Option<String> {
    let line = match place {
        Place::Service(Service::YouTube) => match &state.youtube.name {
            Some(name) if state.youtube.is_signed_in => return Some(signed_in_as(Some(name), Service::YouTube)),
            _ if state.youtube.is_signed_in => "Signed in",
            _ => "Bring your music in and keep it in sync",
        },
        Place::Service(_) => "Playlists and liked songs",
        Place::Files => "Mochy's zip or a CSV",
    };
    Some(tr_str(line).into())
}

pub(super) fn signed_in_as(name: Option<&String>, service: Service) -> String {
    let line = name.map_or_else(|| format!("Signed in to {}", service.name()), |name| format!("Signed in as {name}"));
    tr(line.into()).into_owned()
}

impl ImporterUi {
    pub(super) fn service_page<'a>(&mut self, service: Service, ui: &mut Ui, around: &mut Around<'_>) -> Vec<El<'a>> {
        if ui.clicked(id("imp-sign-in")) {
            around.asks.push(Ask::SignIn(service));
        }
        if ui.clicked(id("imp-cancel")) {
            around.asks.push(Ask::Back);
        }
        if let Some(step) = self.step_page(service, ui, around) {
            return vec![step];
        }
        if service == Service::YouTube && around.state.youtube.is_signed_in {
            return youtube::page(ui, around);
        }
        vec![sign_in(ui, service)]
    }

    // what this service is busy with, none while it isn't doing anything
    fn step_page<'a>(&mut self, service: Service, ui: &mut Ui, around: &mut Around<'_>) -> Option<El<'a>> {
        let state = around.state;
        let cancel = |ui: &mut Ui, label: &'static str| plain_card().child(action_row(ui, id("imp-cancel"), "close", tr_str(label).into(), None));
        let page = col().w_full().gap(10.0);
        Some(match &state.step {
            Step::SigningIn(at) if *at == service => {
                let title = tr(format!("Sign in to {}", service.name()).into()).into_owned();
                let hint = tr_str("Finish in the window that just opened. Your playlists show up here right after.").into();
                page.child(busy_card(ui, title, Some(hint), None)).child(cancel(ui, "Cancel"))
            }
            Step::Loading(at) if *at == service => {
                page.child(busy_card(ui, tr_str("Looking up your playlists…").into(), None, None)).child(cancel(ui, "Cancel"))
            }
            Step::Reading { service: at, list, done, total } if *at == service => {
                let title = tr(format!("Reading {list}").into()).into_owned();
                let count = tr(format!("{} of {total} playlists", done + 1).into()).into_owned();
                let share = *done as f32 / (*total).max(1) as f32;
                page.child(busy_card(ui, title, Some(count), Some(share))).child(cancel(ui, "Stop"))
            }
            Step::Failed { service: Some(at), message } if *at == service => {
                let again = action_row(ui, id("imp-sign-in"), "repeat", tr_str("Try again").into(), None);
                let leave = action_row(ui, id("imp-cancel"), "close", tr_str("Cancel").into(), None);
                page.child(words_card(tr(message.clone().into()).into_owned(), true)).child(plain_card().child(again).child(leave))
            }
            Step::Choosing { service: at, name, lists } if *at == service => {
                self.keep_picks(state);
                self.choose(service, name.as_ref(), lists, ui, around)
            }
            _ => return None,
        })
    }
}

fn sign_in<'a>(ui: &mut Ui, service: Service) -> El<'a> {
    let title = match service {
        Service::Spotify => "Sign in to Spotify",
        Service::Apple => "Sign in to Apple Music",
        Service::Tidal => "Sign in to Tidal",
        Service::YouTube => "Sign in to YouTube Music",
    };
    let hint = tr(format!("On {}'s own page. Mochy only reads your playlists and liked songs", if service == Service::YouTube { "Google" } else { service.name() }).into());
    let after = if service == Service::YouTube {
        "Mochy stays signed in on this computer, so it can keep your likes and playlists the same here and on YouTube Music. You can sign out here anytime."
    } else {
        "Mochy forgets the sign in as soon as your songs are read."
    };
    let icon = Place::Service(service).icon();
    let hint = if service == Service::YouTube { tr_str("On Google's own page").to_string() } else { hint.into_owned() };
    col().w_full().child(plain_card().child(link_row(ui, id("imp-sign-in"), icon, title, Some(hint)))).child(note(tr_str(after).into()))
}
