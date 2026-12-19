//! The user's Spotify shortcuts: playlists, albums, songs and artists added
//! by their share link, kept in `data\spotify.json`. The Music tab offers
//! them while nothing plays. Titles and covers come from Spotify's public
//! oEmbed service, which needs no account; the covers are kept in
//! `data\spotify\`.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use serde::{Deserialize, Serialize};

use crate::config::data_dir;
use crate::kept;
use crate::log;
use crate::net::{self, Net};
use crate::render::image::decode_pixels;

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

    /// What the Microsoft Store's Spotify takes from a web link: it opens
    /// the page in the app and starts it playing. Its `spotify:` address
    /// only opens the page; `:play` and `?play=true` did nothing.
    pub fn play_link(&self) -> String {
        format!("{}?autoplay=true", self.link())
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

const OEMBED: &str = "https://open.spotify.com/oembed?url=";
/// Spotify's covers are some tens of KB; far more is something else.
const MOST_COVER_BYTES: u32 = 2 * 1024 * 1024;
/// Covers are decoded at most this large (px): sharp at 200 % scaling.
pub const COVER_PX: u32 = 192;
const LONGEST_TITLE: usize = 200;

/// What became of the link pasted last.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub enum Check {
    #[default]
    Idle,
    Checking,
    Added(String),
    NotALink,
    NotFound,
    NoAnswer,
    Already,
    Full,
    NotKept,
}

impl From<NoRoom> for Check {
    fn from(why: NoRoom) -> Check {
        match why {
            NoRoom::Already => Check::Already,
            NoRoom::Full => Check::Full,
        }
    }
}

struct State {
    /// `None` until first asked for.
    list: Option<Vec<Shortcut>>,
    check: Check,
}

impl State {
    fn list(&mut self) -> &mut Vec<Shortcut> {
        self.list.get_or_insert_with(|| load_from(&file()))
    }
}

static STATE: Mutex<State> = Mutex::new(State { list: None, check: Check::Idle });

fn state() -> MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

fn file() -> PathBuf {
    data_dir().join("spotify.json")
}

fn covers_dir() -> PathBuf {
    data_dir().join("spotify")
}

fn cover_file(dir: &Path, id: &str) -> PathBuf {
    dir.join(format!("{id}.jpg"))
}

pub fn list() -> Vec<Shortcut> {
    state().list().clone()
}

pub fn check() -> Check {
    state().check.clone()
}

/// What Spotify says about a link.
#[derive(Debug, PartialEq)]
struct Found {
    title: String,
    /// Where its cover is, when that is one of Spotify's own addresses.
    picture: Option<String>,
}

fn read_answer(v: &serde_json::Value) -> Option<Found> {
    let title: String = v.get("title")?.as_str()?.chars().filter(|c| !c.is_control()).take(LONGEST_TITLE).collect();
    let title = title.trim().to_string();
    if title.is_empty() {
        return None;
    }
    let picture = v.get("thumbnail_url").and_then(|u| u.as_str()).filter(|u| is_cover_url(u)).map(str::to_owned);
    Some(Found { title, picture })
}

/// Only pictures from Spotify's own picture servers are fetched.
fn is_cover_url(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://") else { return false };
    let host = rest.split(['/', '?', '#']).next().unwrap_or("").to_ascii_lowercase();
    // No "@" or port: what stands here is the whole host.
    host.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-') && (host.ends_with(".scdn.co") || host.ends_with(".spotifycdn.com"))
}

fn look_up(net: &Net, kind: Kind, id: &str) -> Result<Found, Check> {
    match net.json(&format!("{OEMBED}{}", net::url_encode(&link(kind, id)))) {
        Ok(Some(v)) => read_answer(&v).ok_or(Check::NotFound),
        Ok(None) => Err(Check::NotFound),
        Err(e) => {
            log::debug(&format!("spotify: {e}"));
            Err(Check::NoAnswer)
        }
    }
}

fn fetch_cover(net: &Net, found: &Found) -> Option<Vec<u8>> {
    let bytes = net.bytes_up_to(found.picture.as_deref()?, MOST_COVER_BYTES).map_err(|e| log::debug(&format!("spotify cover: {e}"))).ok()??;
    // Not kept unless it is a picture Windows can read.
    decode_pixels(&bytes, COVER_PX).ok()?;
    Some(bytes)
}

fn write_cover(dir: &Path, id: &str, bytes: Vec<u8>) {
    if let Err(e) = std::fs::create_dir_all(dir).and_then(|_| kept::write(&cover_file(dir, id), bytes)) {
        log::debug(&format!("keeping a spotify cover failed: {e}"));
    }
}

/// Puts `new` at the end of `list`, in memory only once it is on disk.
fn keep_new(list: &mut Vec<Shortcut>, file: &Path, covers: &Path, new: Shortcut, cover: Option<Vec<u8>>) -> Check {
    if let Err(why) = room_for(list, new.kind, &new.id) {
        return why.into();
    }
    let mut next = list.clone();
    next.push(new.clone());
    if let Err(e) = save_to(file, &next) {
        log::debug(&format!("keeping the spotify shortcuts failed: {e}"));
        return Check::NotKept;
    }
    if let Some(bytes) = cover {
        write_cover(covers, &new.id, bytes);
    }
    *list = next;
    Check::Added(new.title)
}

/// Takes shortcut `i` out of `list`, and its cover off the disk.
fn drop_from(list: &mut Vec<Shortcut>, file: &Path, covers: &Path, i: usize) {
    if i >= list.len() {
        return;
    }
    let mut next = list.clone();
    let gone = next.remove(i);
    if let Err(e) = save_to(file, &next) {
        log::debug(&format!("keeping the spotify shortcuts failed: {e}"));
        return;
    }
    if !next.iter().any(|s| s.id == gone.id) {
        let _ = std::fs::remove_file(cover_file(covers, &gone.id));
    }
    *list = next;
}

/// Adds what the link in `text` points at, once Spotify has said what that
/// is; in the background (see `check`). A cover that can't be had now is
/// tried again by `fetch_missing`.
pub fn add(text: &str) {
    let Some((kind, id)) = parse_link(text) else {
        state().check = Check::NotALink;
        return;
    };
    {
        let mut s = state();
        if s.check == Check::Checking {
            // One at a time.
            return;
        }
        if let Err(why) = room_for(s.list(), kind, &id) {
            s.check = why.into();
            return;
        }
        s.check = Check::Checking;
    }
    net::spawn("spotify check", move || {
        let found = Net::new().map_err(|_| Check::NoAnswer).and_then(|net| {
            let found = look_up(&net, kind, &id)?;
            let cover = fetch_cover(&net, &found);
            Ok((found.title, cover))
        });
        let mut s = state();
        s.check = match found {
            Ok((title, cover)) => keep_new(s.list(), &file(), &covers_dir(), Shortcut { kind, id, title }, cover),
            Err(why) => why,
        };
    });
}

pub fn remove(i: usize) {
    let mut s = state();
    drop_from(s.list(), &file(), &covers_dir(), i);
    if s.check != Check::Checking {
        s.check = Check::Idle;
    }
}

/// The kept cover of `id`, as it was downloaded.
pub fn cover(id: &str) -> Option<Vec<u8>> {
    if !valid_id(id) {
        return None;
    }
    kept::read(&cover_file(&covers_dir(), id)).ok()
}

/// One more try for the covers of `wanted`, which aren't kept; gives back
/// those it got. Waits for the network: for a `net::spawn` thread.
pub fn fetch_missing(wanted: &[Shortcut]) -> Vec<(String, Vec<u8>)> {
    let Ok(net) = Net::new() else { return Vec::new() };
    let mut got = Vec::new();
    for w in wanted {
        let found = match look_up(&net, w.kind, &w.id) {
            Ok(f) => f,
            // Offline: the others won't do better.
            Err(Check::NoAnswer) => break,
            Err(_) => continue,
        };
        let Some(bytes) = fetch_cover(&net, &found) else { continue };
        let mut s = state();
        // It may have been removed while this was on its way.
        if s.list().iter().any(|x| x.id == w.id) {
            write_cover(&covers_dir(), &w.id, bytes.clone());
            got.push((w.id.clone(), bytes));
        }
    }
    got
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
        assert_eq!(s.play_link(), format!("https://open.spotify.com/album/{ID}?autoplay=true"));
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
    fn the_title_and_the_cover_are_taken_from_spotifys_answer() {
        let v = serde_json::json!({ "title": " Today’s Top Hits ", "type": "rich", "thumbnail_url": "https://i.scdn.co/image/ab67706f", "thumbnail_width": 300 });
        assert_eq!(read_answer(&v), Some(Found { title: "Today’s Top Hits".into(), picture: Some("https://i.scdn.co/image/ab67706f".into()) }));
    }

    #[test]
    fn an_answer_without_a_cover_still_names_the_shortcut() {
        let v = serde_json::json!({ "title": "Mix" });
        assert_eq!(read_answer(&v), Some(Found { title: "Mix".into(), picture: None }));
        assert_eq!(read_answer(&serde_json::json!({ "title": "  " })), None);
        assert_eq!(read_answer(&serde_json::json!({ "error": "no" })), None);
    }

    #[test]
    fn covers_come_only_from_spotifys_picture_servers() {
        for url in ["https://i.scdn.co/image/ab67", "https://image-cdn-fa.spotifycdn.com/image/ab67"] {
            assert!(is_cover_url(url), "{url}");
        }
        for url in [
            "http://i.scdn.co/image/ab67",
            "https://scdn.co.example.com/a",
            "https://evilscdn.co/a",
            "https://i.scdn.co@example.com/a",
            "https://example.com/?u=https://i.scdn.co/a",
            "file:///C:/a.jpg",
        ] {
            assert!(!is_cover_url(url), "{url}");
        }
    }

    /// A list file and a covers folder of this test's own.
    fn places(name: &str) -> (PathBuf, PathBuf) {
        let file = kept::test_file(name);
        let dir = file.with_extension("covers");
        let _ = std::fs::remove_file(&file);
        let _ = std::fs::remove_dir_all(&dir);
        (file, dir)
    }

    #[test]
    fn a_new_shortcut_is_kept_with_its_cover_and_removed_with_it() {
        let (file, dir) = places("spotify-keep");
        let mut list = Vec::new();
        assert_eq!(keep_new(&mut list, &file, &dir, one(Kind::Playlist, ID), Some(vec![1, 2, 3])), Check::Added("A name".into()));
        assert_eq!(load_from(&file), list);
        assert_eq!(kept::read(&cover_file(&dir, ID)).unwrap(), [1, 2, 3]);
        drop_from(&mut list, &file, &dir, 0);
        assert!(list.is_empty() && load_from(&file).is_empty());
        assert!(!cover_file(&dir, ID).exists());
        let _ = std::fs::remove_file(&file);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_shortcut_added_meanwhile_is_not_added_again() {
        let (file, dir) = places("spotify-twice");
        let mut list = vec![one(Kind::Playlist, ID)];
        assert_eq!(keep_new(&mut list, &file, &dir, one(Kind::Playlist, ID), None), Check::Already);
        assert_eq!(list.len(), 1);
        assert!(!file.exists());
    }

    #[test]
    fn what_cannot_be_saved_is_not_shown_as_added() {
        let (file, dir) = places("spotify-unsaved");
        let nowhere = file.with_extension("missing").join("spotify.json");
        let mut list = Vec::new();
        assert_eq!(keep_new(&mut list, &nowhere, &dir, one(Kind::Playlist, ID), None), Check::NotKept);
        assert!(list.is_empty());
    }

    #[test]
    fn removing_one_that_is_not_there_changes_nothing() {
        let (file, dir) = places("spotify-nothere");
        let mut list = vec![one(Kind::Playlist, ID)];
        drop_from(&mut list, &file, &dir, 5);
        assert_eq!(list.len(), 1);
        assert!(!file.exists());
    }

    #[test]
    fn no_file_means_no_shortcuts() {
        assert_eq!(load_from(&kept::test_file("spotify-none")), []);
    }
}
