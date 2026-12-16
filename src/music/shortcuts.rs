//! The user's Spotify shortcuts: playlists, albums, songs and artists added
//! by their share link, kept in `data\spotify.json`. The Music tab offers
//! them while nothing plays.

// Used once Settings and the Music tab show them.
#![allow(dead_code)]

use std::io;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::kept;

/// As many as the Music tab's grid shows.
pub const MOST: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Playlist,
    Album,
    Track,
    Artist,
}

impl Kind {
    const ALL: [Kind; 4] = [Kind::Playlist, Kind::Album, Kind::Track, Kind::Artist];

    /// Its name in Spotify's links and URIs.
    fn word(self) -> &'static str {
        match self {
            Kind::Playlist => "playlist",
            Kind::Album => "album",
            Kind::Track => "track",
            Kind::Artist => "artist",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Shortcut {
    pub kind: Kind,
    pub id: String,
    pub title: String,
}

impl Shortcut {
    /// What opens it in the Spotify app.
    pub fn uri(&self) -> String {
        format!("spotify:{}:{}", self.kind.word(), self.id)
    }

    /// What opens it in a browser, on a PC without the app.
    pub fn link(&self) -> String {
        link(self.kind, &self.id)
    }
}

fn link(kind: Kind, id: &str) -> String {
    format!("https://open.spotify.com/{}/{id}", kind.word())
}

/// Spotify's ids are 22 letters and digits. Nothing else gets into an
/// address that is opened or a file name.
fn valid_id(id: &str) -> bool {
    id.len() == 22 && id.bytes().all(|b| b.is_ascii_alphanumeric())
}

/// What a share link points at. Only the kind and the id are taken from it:
/// the text itself is never opened.
pub fn parse_link(text: &str) -> Option<(Kind, String)> {
    let t = text.trim();
    if t.chars().any(char::is_whitespace) {
        return None;
    }
    let path = t.strip_prefix("https://open.spotify.com/")?.split(['?', '#']).next()?;
    let mut parts = path.split('/');
    let mut word = parts.next()?;
    // Links shared from some countries name the language first.
    if word.starts_with("intl-") {
        word = parts.next()?;
    }
    let kind = Kind::ALL.into_iter().find(|k| k.word() == word)?;
    let id = parts.next()?;
    (valid_id(id) && parts.all(str::is_empty)).then(|| (kind, id.to_string()))
}

/// Why a shortcut can't be added.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoRoom {
    Already,
    Full,
}

fn room_for(list: &[Shortcut], kind: Kind, id: &str) -> Result<(), NoRoom> {
    if list.iter().any(|s| s.kind == kind && s.id == id) {
        Err(NoRoom::Already)
    } else if list.len() >= MOST {
        Err(NoRoom::Full)
    } else {
        Ok(())
    }
}

/// The shortcuts in `file`, without any that an edit by hand broke,
/// doubled or added past the most.
fn load_from(file: &Path) -> Vec<Shortcut> {
    let kept: Vec<Shortcut> = kept::load(file);
    let mut out = Vec::new();
    for s in kept {
        if valid_id(&s.id) && room_for(&out, s.kind, &s.id).is_ok() {
            out.push(s);
        }
    }
    out
}

fn save_to(file: &Path, list: &[Shortcut]) -> io::Result<()> {
    kept::save(file, &list)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "37i9dQZF1DXcBWIGoYBM5M";

    fn parsed(text: &str) -> Option<(Kind, String)> {
        parse_link(text)
    }

    fn one(kind: Kind, id: &str) -> Shortcut {
        Shortcut { kind, id: id.into(), title: "A name".into() }
    }

    #[test]
    fn each_kind_of_share_link_is_read() {
        for (word, kind) in [("playlist", Kind::Playlist), ("album", Kind::Album), ("track", Kind::Track), ("artist", Kind::Artist)] {
            assert_eq!(parsed(&format!("https://open.spotify.com/{word}/{ID}")), Some((kind, ID.into())), "{word}");
        }
    }

    #[test]
    fn what_a_share_adds_to_a_link_is_left_out() {
        let want = Some((Kind::Playlist, ID.to_string()));
        for tail in ["?si=abc123", "?si=abc&pt=1", "#top", "/", "/?si=abc"] {
            assert_eq!(parsed(&format!("https://open.spotify.com/playlist/{ID}{tail}")), want, "{tail}");
        }
        assert_eq!(parsed(&format!("  https://open.spotify.com/intl-tr/playlist/{ID}\r\n")), want);
    }

    #[test]
    fn anything_else_is_not_a_shortcut() {
        for text in [
            "",
            "hello",
            "https://open.spotify.com/",
            "https://open.spotify.com/playlist/",
            "https://open.spotify.com/playlist/short",
            "https://open.spotify.com/playlist/37i9dQZF1DXcBWIGoYBM5M/more",
            "https://open.spotify.com/playlist/37i9dQZF1DXcBWIGoYBM.M",
            "https://open.spotify.com/show/37i9dQZF1DXcBWIGoYBM5M",
            "https://open.spotify.com/playlist/37i9dQZF1DXcBWIGoYBM5M and more",
            "http://open.spotify.com/playlist/37i9dQZF1DXcBWIGoYBM5M",
            "https://open.spotify.com.example.com/playlist/37i9dQZF1DXcBWIGoYBM5M",
            "https://example.com/playlist/37i9dQZF1DXcBWIGoYBM5M",
            r"C:\Windows\System32\calc.exe",
        ] {
            assert_eq!(parsed(text), None, "{text}");
        }
    }

    #[test]
    fn it_opens_by_kind_and_id_alone() {
        let s = one(Kind::Album, ID);
        assert_eq!(s.uri(), format!("spotify:album:{ID}"));
        assert_eq!(s.link(), format!("https://open.spotify.com/album/{ID}"));
    }

    #[test]
    fn the_same_thing_is_not_added_twice_and_eight_is_the_most() {
        let mut list: Vec<Shortcut> = (0..MOST).map(|i| one(Kind::Track, &format!("{i:022}"))).collect();
        assert_eq!(room_for(&list, Kind::Track, &list[3].id), Err(NoRoom::Already));
        assert_eq!(room_for(&list, Kind::Track, ID), Err(NoRoom::Full));
        list.pop();
        assert_eq!(room_for(&list, Kind::Track, ID), Ok(()));
    }

    #[test]
    fn what_is_saved_comes_back_in_the_same_order() {
        let file = kept::test_file("spotify-round");
        let list = vec![one(Kind::Playlist, ID), Shortcut { title: "Gece sürüşü".into(), ..one(Kind::Album, "4aawyAB9vmqN3uQ7FjRGTy") }];
        save_to(&file, &list).unwrap();
        assert_eq!(load_from(&file), list);
        let _ = std::fs::remove_file(&file);
    }

    #[test]
    fn a_file_edited_by_hand_gives_only_what_is_sound() {
        let file = kept::test_file("spotify-edited");
        let mut list = vec![one(Kind::Playlist, r"..\..\evil"), one(Kind::Playlist, ID), one(Kind::Playlist, ID)];
        list.extend((0..MOST).map(|i| one(Kind::Track, &format!("{i:022}"))));
        save_to(&file, &list).unwrap();
        let got = load_from(&file);
        assert_eq!(got.len(), MOST);
        assert_eq!(got[0], one(Kind::Playlist, ID));
        assert!(got[1..].iter().all(|s| s.kind == Kind::Track));
        let _ = std::fs::remove_file(&file);
    }

    #[test]
    fn no_file_means_no_shortcuts() {
        assert_eq!(load_from(&kept::test_file("spotify-none")), []);
    }
}
