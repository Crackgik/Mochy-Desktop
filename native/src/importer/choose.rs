// picking which of an account's playlists come over, laid out like the phone's page for it

use super::parts::{action_row, counted, line, long_list, plain_card, tick, words_card};
use super::service::signed_in_as;
use super::{Around, ImporterUi};
use crate::gfx::Color;
use crate::i18n::{tr, tr_str};
use crate::imports::Ask;
use crate::shell::settings::light_badge;
use crate::theme::{bold, TEXT_SECONDARY};
use crate::ui::{col, icon, id, id_at, image, row, text, El, Ui};
use mochy_core::import::account::{Listed, Service};

const ROW: f32 = 58.0;
pub(crate) const COVER: f32 = 38.0;

impl ImporterUi {
    pub(super) fn choose<'a>(&mut self, service: Service, name: Option<&String>, lists: &[Listed], ui: &mut Ui, around: &mut Around<'_>) -> El<'a> {
        let all_picked = !lists.is_empty() && self.picked.len() == lists.len();
        if ui.clicked(id("imp-all")) {
            self.picked = if all_picked { Default::default() } else { lists.iter().map(|list| list.id.clone()).collect() };
        }
        for (i, list) in lists.iter().enumerate() {
            if ui.clicked(id_at("imp-list", i)) && !self.picked.remove(&list.id) {
                self.picked.insert(list.id.clone());
            }
        }
        if ui.clicked(id("imp-bring")) && !self.picked.is_empty() {
            around.asks.push(Ask::Bring(lists.iter().filter(|list| self.picked.contains(&list.id)).cloned().collect()));
        }

        let picked = self.picked.len();
        let bring = if picked == 0 { tr_str("Choose what to import").to_string() } else { counted(picked, "Import 1 selected", "Import {n} selected") };
        let account = action_row(ui, id("imp-sign-in"), "artist", signed_in_as(name, service), Some(tr_str("Use another account").into()));
        let bring = action_row(ui, id("imp-bring"), "playlistAdd", bring, None).opacity(if picked == 0 { 0.45 } else { 1.0 });
        let all = action_row(ui, id("imp-all"), "check", tr_str(if all_picked { "Select none" } else { "Select all" }).into(), None);
        let page = col().w_full().child(plain_card().child(account).child(bring).child(all));
        if lists.is_empty() {
            return page.gap(10.0).child(words_card(tr_str("No playlists in this account.").into(), false));
        }
        let title = tr(format!("{} in your library", lists.len()).into()).into_owned();
        let rows = long_list(ui, id("imp-lists"), lists.len(), ROW, around.tall, |ui, i| self.list_row(ui, i, &lists[i], around));
        page.child(text(title, bold(12.5, *TEXT_SECONDARY).tracking(0.01)).margin(18.0, 0.0, 8.0, 8.0)).child(plain_card().child(rows))
    }

    fn list_row<'a>(&self, ui: &mut Ui, index: usize, list: &Listed, around: &mut Around<'_>) -> El<'a> {
        let me = id_at("imp-list", index);
        let songs = list.songs.map(|n| counted(n, "1 song", "{n} songs"));
        let hint = [songs, list.owner.clone()].into_iter().flatten().collect::<Vec<_>>().join(" · ");
        let cover = list.cover.as_deref().and_then(|url| (around.cover)(url));
        let face = match cover {
            Some(cover) => image(cover).size(COVER, COVER).radius(COVER * 0.5),
            None if list.cover.is_some() => row().size(COVER, COVER).radius(COVER * 0.5).no_shrink().center().bg(Color::WHITE.with_alpha(0.07)).child(icon("music", 16.0, Color::WHITE.with_alpha(0.4))),
            None => light_badge(if list.is_liked { "heartFilled" } else { "queueMusic" }).size(COVER, COVER).radius(COVER * 0.5),
        };
        let end = tick(ui, me, self.picked.contains(&list.id));
        line(ui, me, face, list.name.clone(), (!hint.is_empty()).then_some(hint), Some(end)).h(ROW)
    }
}
