//! The Music tab while nothing plays, for somebody with Spotify shortcuts:
//! their covers in a grid; a click opens one in Spotify. The covers are in
//! memory only while the grid is on screen.

use windows::Win32::Graphics::Direct2D::ID2D1Bitmap1;

use super::shortcuts::{self, COVER_PX, Shortcut};
use crate::config::Rgba;
use crate::events::{AppEvent, EventSender};
use crate::layout::RectF;
use crate::log;
use crate::net;
use crate::render::device::RenderDevice;
use crate::render::image::{decode_pixels, upload_pbgra};
use crate::ui::hit::{Action, HitRegion};
use crate::ui::painter::{Align, Painter, TextStyle};

const COLUMNS: usize = 4;
const GAP: f32 = 10.0;
/// Between the rows of a short island: the covers need the room.
const SHORT_GAP: f32 = 6.0;
const SHORT: f32 = 170.0;
const TITLE_H: f32 = 16.0;
/// Between a cover and its title.
const TITLE_GAP: f32 = 2.0;
const LARGEST: f32 = 96.0;
const GLYPH_MUSIC: char = '\u{E8D6}';

/// Which Spotify this PC has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Here {
    /// From the Microsoft Store: takes a web link into the app, playing.
    Store,
    /// The one from spotify.com: opens a page by its `spotify:` address.
    Classic,
    None,
}

/// A cover as read from its file, ready to go to the screen.
#[derive(Debug)]
pub struct Cover {
    id: String,
    w: u32,
    h: u32,
    px: Vec<u8>,
}

fn decoded(id: &str, bytes: &[u8]) -> Option<Cover> {
    let (w, h, px) = decode_pixels(bytes, COVER_PX).map_err(|e| log::debug(&format!("spotify cover decode failed: {e}"))).ok()?;
    Some(Cover { id: id.to_string(), w, h, px })
}

struct Tile {
    what: Shortcut,
    cover: Option<ID2D1Bitmap1>,
}

/// Empty while the grid isn't on screen, or there is nothing to put in it.
#[derive(Default)]
pub struct Grid {
    tiles: Vec<Tile>,
}

impl Grid {
    pub fn is_empty(&self) -> bool {
        self.tiles.is_empty()
    }

    /// Puts `list` on screen. The covers are read and decoded on a thread of
    /// their own and come as `AppEvent::Covers`; those that aren't kept yet
    /// are asked for once more.
    pub fn show(&mut self, tx: &EventSender, list: Vec<Shortcut>) {
        self.set(list.clone());
        if list.is_empty() {
            return;
        }
        let tx = tx.clone();
        net::spawn("spotify covers", move || {
            let (mut kept, mut missing) = (Vec::new(), Vec::new());
            for s in list {
                match shortcuts::cover(&s.id).and_then(|b| decoded(&s.id, &b)) {
                    Some(c) => kept.push(c),
                    None => missing.push(s),
                }
            }
            if !kept.is_empty() {
                tx.send(AppEvent::Covers(kept));
            }
            if missing.is_empty() {
                return;
            }
            let got: Vec<Cover> = shortcuts::fetch_missing(&missing).iter().filter_map(|(id, b)| decoded(id, b)).collect();
            if !got.is_empty() {
                tx.send(AppEvent::Covers(got));
            }
        });
    }

    fn set(&mut self, list: Vec<Shortcut>) {
        self.tiles = list.into_iter().map(|what| Tile { what, cover: None }).collect();
    }

    /// Off screen: the pictures go.
    pub fn hide(&mut self) {
        self.tiles = Vec::new();
    }

    /// Takes the covers that belong to what is on screen; false when none do
    /// (the grid was closed while they were on their way).
    pub fn take(&mut self, dev: &RenderDevice, covers: &[Cover]) -> bool {
        let mut any = false;
        for c in covers {
            for t in self.tiles.iter_mut().filter(|t| t.what.id == c.id) {
                match upload_pbgra(dev, c.w, c.h, &c.px) {
                    Ok(b) => {
                        t.cover = Some(b);
                        any = true;
                    }
                    Err(e) => log::debug(&format!("spotify cover upload failed: {e}")),
                }
            }
        }
        any
    }

    /// What a click on tile `i` opens: in the Store's Spotify, starting it
    /// playing; in the other app, its page; on a PC without Spotify, in the
    /// browser.
    pub fn target(&self, i: usize, here: impl FnOnce() -> Here) -> Option<String> {
        let s = &self.tiles.get(i)?.what;
        Some(match here() {
            Here::Store => s.play_link(),
            Here::Classic => s.uri(),
            Here::None => s.link(),
        })
    }

    pub fn draw(&self, p: &mut Painter, area: RectF, hits: &mut Vec<HitRegion>) {
        let theme = p.theme.clone();
        let faint = Rgba(theme.text.0, theme.text.1, theme.text.2, 0x14);
        for (i, (t, place)) in self.tiles.iter().zip(places(area, self.tiles.len())).enumerate() {
            let radius = (place.cover.w * 0.14).round();
            match &t.cover {
                Some(bmp) => p.image(bmp, place.cover, radius),
                None => {
                    p.round_rect(place.cover, radius, faint);
                    p.icon(GLYPH_MUSIC, place.cover, place.cover.w * 0.36, theme.subtext);
                }
            }
            let st = TextStyle { size: 11.0, weight: 600, color: theme.text, align: Align::Center, ..TextStyle::default() };
            p.text(&t.what.title, place.title, &st);
            hits.push(HitRegion { rect: place.all, action: Action::Shortcut(i), drag: false });
        }
    }
}

/// Where one shortcut goes.
#[derive(Clone, Copy, Debug)]
struct Place {
    cover: RectF,
    title: RectF,
    /// Both, over the column's whole width: what a click hits.
    all: RectF,
}

/// Four to a row, the covers as large as the height allows, the whole in
/// the middle of `area`. On whole DIPs, so the titles stay steady.
fn places(area: RectF, n: usize) -> Vec<Place> {
    let rows = n.div_ceil(COLUMNS).max(1) as f32;
    let row_gap = if area.h < SHORT { SHORT_GAP } else { GAP };
    let column = ((area.w - (COLUMNS - 1) as f32 * GAP) / COLUMNS as f32).floor();
    let under = TITLE_GAP + TITLE_H;
    let side = ((area.h - (rows - 1.0) * row_gap) / rows - under).min(column).min(LARGEST).floor().max(0.0);
    let step = side + under + row_gap;
    let top = (area.y + (area.h - (rows * step - row_gap)) / 2.0).floor().max(area.y);
    (0..n)
        .map(|i| {
            let x = area.x + (i % COLUMNS) as f32 * (column + GAP);
            let y = top + (i / COLUMNS) as f32 * step;
            Place {
                cover: RectF { x: (x + (column - side) / 2.0).round(), y, w: side, h: side },
                title: RectF { x, y: y + side + TITLE_GAP, w: column, h: TITLE_H },
                all: RectF { x, y, w: column, h: side + under },
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::music::shortcuts::Kind;
    use crate::panels::PanelId;
    use crate::ui::painter::shot;

    fn some(n: usize) -> Vec<Shortcut> {
        let names = ["Evening drive", "Slow Roads", "The Paper Lanterns", "Rainy window", "Morning run", "Evening over the hills (the long version)", "Focus", "Old favourites"];
        (0..n).map(|i| Shortcut { kind: Kind::Playlist, id: format!("{i:022}"), title: names[i].into() }).collect()
    }

    fn area(w: f32, h: f32) -> RectF {
        RectF { x: 16.0, y: 46.0, w, h }
    }

    #[test]
    fn eight_fit_inside_the_tab_at_every_island_size() {
        for (w, h) in [(504.0, 198.0), (464.0, 198.0), (504.0, 138.0), (464.0, 138.0), (744.0, 338.0)] {
            let a = area(w, h);
            let all = places(a, 8);
            for (i, p) in all.iter().enumerate() {
                assert!(p.all.x >= a.x && p.all.x + p.all.w <= a.x + a.w, "{w}x{h} {i}");
                assert!(p.all.y >= a.y && p.all.y + p.all.h <= a.y + a.h, "{w}x{h} {i}");
                assert!(p.cover.w >= 40.0 && p.cover.w <= LARGEST && p.cover.w == p.cover.h, "{w}x{h}");
                for q in &all[i + 1..] {
                    let apart = p.all.x + p.all.w <= q.all.x || q.all.x + q.all.w <= p.all.x || p.all.y + p.all.h <= q.all.y || q.all.y + q.all.h <= p.all.y;
                    assert!(apart, "{w}x{h}");
                }
            }
        }
    }

    #[test]
    fn the_fifth_starts_a_second_row() {
        let p = places(area(504.0, 198.0), 5);
        assert_eq!(p[3].all.y, p[0].all.y);
        assert!(p[4].all.y > p[0].all.y);
        assert_eq!(p[4].all.x, p[0].all.x);
    }

    #[test]
    fn a_single_row_sits_in_the_middle() {
        let a = area(504.0, 198.0);
        let p = places(a, 3)[0].all;
        assert!(((p.y - a.y) - (a.y + a.h - p.y - p.h)).abs() <= 1.0);
    }

    #[test]
    fn a_click_plays_in_the_store_app_and_opens_the_page_elsewhere() {
        let mut g = Grid::default();
        g.set(some(2));
        assert_eq!(g.target(1, || Here::Store).as_deref(), Some("https://open.spotify.com/playlist/0000000000000000000001?autoplay=true"));
        assert_eq!(g.target(1, || Here::Classic).as_deref(), Some("spotify:playlist:0000000000000000000001"));
        assert_eq!(g.target(1, || Here::None).as_deref(), Some("https://open.spotify.com/playlist/0000000000000000000001"));
        assert_eq!(g.target(2, || Here::Store), None);
    }

    #[test]
    fn closing_leaves_nothing_behind() {
        let mut g = Grid::default();
        g.set(some(8));
        g.hide();
        assert!(g.is_empty() && g.tiles.capacity() == 0);
    }

    #[test]
    fn every_shortcut_can_be_clicked() {
        let mut g = Grid::default();
        g.set(some(8));
        let mut hits = Vec::new();
        shot::take("music-grid-hits", 536, 260, |p| g.draw(p, area(504.0, 198.0), &mut hits));
        let got: Vec<Action> = hits.into_iter().map(|h| h.action).collect();
        assert_eq!(got, (0..8).map(Action::Shortcut).collect::<Vec<_>>());
    }

    fn with_covers(p: &mut Painter, g: &mut Grid) {
        for (i, t) in g.tiles.iter_mut().enumerate() {
            t.cover = Some(shot::landscape(p, 192, 192, i % 6));
        }
    }

    #[test]
    #[ignore = "a picture to look at"]
    fn picture_music_shortcuts() {
        let mut g = Grid::default();
        g.set(some(8));
        shot::tab_as("tab-music-shortcuts", PanelId::Music, |p, area, hits| {
            with_covers(p, &mut g);
            g.draw(p, area, hits);
        });
    }

    #[test]
    #[ignore = "a picture to look at"]
    fn picture_music_shortcuts_without_covers() {
        let mut g = Grid::default();
        g.set(some(6));
        shot::tab_as("tab-music-shortcuts-bare", PanelId::Music, |p, area, hits| g.draw(p, area, hits));
    }

    #[test]
    #[ignore = "a picture to look at"]
    fn picture_music_shortcuts_short_island() {
        let mut g = Grid::default();
        g.set(some(8));
        let full = RectF { x: 0.0, y: 0.0, w: 496.0, h: 200.0 };
        shot::clear("tab-music-shortcuts-short", 496, 200, |p| {
            with_covers(p, &mut g);
            let mut hits = Vec::new();
            let order = crate::panels::panel_order(&crate::config::Config::default().panels);
            let area = crate::ui::tabs::draw_tabs(p, full, &order, PanelId::Music, None, &mut hits);
            g.draw(p, area, &mut hits);
        });
    }
}
