// bringing in a file, mochy's own backup from a phone or a csv from another app

use super::parts::{busy_card, link_row, plain_card, words_card};
use super::Around;
use crate::i18n::{tr, tr_str};
use crate::imports::{Ask, FileKind, Step};
use crate::ui::{col, id, El, Ui};

pub(super) fn page<'a>(ui: &mut Ui, around: &mut Around<'_>) -> El<'a> {
    for (me, kind) in [("imp-zip", FileKind::Phone), ("imp-csv", FileKind::Csv)] {
        if ui.clicked(id(me)) {
            around.asks.push(Ask::PickFile(kind));
        }
    }
    let zip = link_row(ui, id("imp-zip"), "fileZip", "Mochy's zip", Some(tr_str("The backup Mochy makes on your phone, with your songs, profile and listening time").into()));
    let csv = link_row(ui, id("imp-csv"), "fileCsv", "CSV file", Some(tr_str("From TuneMyMusic, Exportify, Soundiiz or Mochy").into()));
    let going_on = match &around.state.step {
        Step::OpeningFile(_) => Some(busy_card(ui, tr_str("Opening your file…").into(), None, None)),
        Step::Failed { service: None, message } => Some(words_card(tr(message.clone().into()).into_owned(), true)),
        _ => None,
    };
    col().w_full().gap(12.0).child_opt(going_on).child(plain_card().child(zip).child(csv))
}
