// the youtube music account as something to import from, its songs keep their exact ids so nothing has to be looked up

use super::credentials::Credentials;
use super::{Account, Listed, Trouble};
use crate::import::Track;
use crate::youtube::account::{is_signed_in, YouTubeAccount};

pub(super) const LIKED: &str = "LM";

pub(super) async fn connect(credentials: &mut Credentials) -> Result<Option<Account>, Trouble> {
    let Some(cookies) = credentials.cookies.clone().filter(|cookies| is_signed_in(cookies)) else { return Ok(None) };
    let page = credentials.youtube_page.clone().unwrap_or_default();
    let attempt = format!("{cookies}|{page}");
    if credentials.is_tried(&attempt) {
        return Ok(None);
    }
    let Some(account) = YouTubeAccount::sign_in(&cookies, &page).await? else {
        credentials.tried(attempt);
        return Ok(None);
    };
    Ok(Some(account.into()))
}

pub(super) async fn playlists(account: &YouTubeAccount) -> Result<Vec<Listed>, Trouble> {
    let liked = Listed { id: LIKED.into(), name: "Liked Music".into(), is_liked: true, ..Listed::default() };
    let lists = account.playlists().await?.into_iter().map(|list| Listed {
        id: list.id,
        name: list.title,
        songs: list.song_count_text.as_deref().and_then(first_number),
        owner: list.author,
        cover: list.thumbnail,
        is_liked: false,
    });
    Ok(std::iter::once(liked).chain(lists).collect())
}

pub(super) async fn tracks(account: &YouTubeAccount, list: &Listed) -> Result<Vec<Track>, Trouble> {
    let found = account.playlist(&list.id).await?;
    Ok(found.songs.into_iter().map(|remote| remote.song.into()).collect())
}

// how many songs a playlist says it has, written like 1,234 songs
fn first_number(text: &str) -> Option<usize> {
    let digits: String = text.chars().skip_while(|c| !c.is_ascii_digit()).take_while(|c| c.is_ascii_digit() || *c == ',').filter(|c| *c != ',').collect();
    digits.parse().ok()
}

#[cfg(test)]
mod tests {
    #[test]
    fn reads_how_many_songs_a_playlist_has() {
        assert_eq!(super::first_number("1,234 songs"), Some(1234));
        assert_eq!(super::first_number("Playlist"), None);
    }
}
