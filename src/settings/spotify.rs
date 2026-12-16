//! Settings' "Spotify shortcuts": what the Music tab offers while nothing
//! plays, added by its share link.

use super::widgets::{self, Pointer, faint};
use crate::config::Rgba;
use crate::i18n::{tr, trf};
use crate::layout::RectF;
use crate::music::shortcuts::{Check, Kind, Shortcut};
use crate::ui::painter::{Align, Painter, TextStyle};

const GOOD: Rgba = Rgba(0x5E, 0xD6, 0x7E, 0xFF);
const TROUBLE: Rgba = Rgba(0xFF, 0xC4, 0x4D, 0xFF);
const LINE_H: f32 = 20.0;
const ITEM_H: f32 = 30.0;
/// From the row's top to the button.
const FIRST: f32 = 66.0;
/// The part above the list of shortcuts.
const ABOVE_LIST: f32 = 136.0;
const GLYPH_MUSIC: char = '\u{E8D6}';

/// What a press does here.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SpotifyHit {
    Paste,
    Remove(usize),
}

/// The row's height with `n` shortcuts.
pub fn height(n: usize) -> f32 {
    ABOVE_LIST + n as f32 * ITEM_H + 12.0
}

/// What the last link added came to, and in what colour.
pub fn words(c: &Check) -> (String, Option<Rgba>) {
    match c {
        Check::Idle => (tr("Copy a link with Share in Spotify, then press Paste link.").into(), None),
        Check::Checking => (tr("Checking the link\u{2026}").into(), None),
        Check::Added(title) => (trf("Added {} \u{2713}", &[title]), Some(GOOD)),
        Check::NotALink => (tr("That isn't a Spotify link: copy the link first, then press Paste link.").into(), Some(TROUBLE)),
        Check::NotFound => (tr("Spotify didn't find that: it may be private or removed.").into(), Some(TROUBLE)),
        Check::NoAnswer => (tr("The link didn't answer: check the internet connection, or copy it again.").into(), Some(TROUBLE)),
        Check::Already => (tr("That shortcut is here already.").into(), None),
        Check::Full => (tr("Up to 8 shortcuts can be added.").into(), Some(TROUBLE)),
        Check::NotKept => (tr("The shortcut couldn't be saved.").into(), Some(TROUBLE)),
    }
}

fn kind_word(kind: Kind) -> &'static str {
    match kind {
        Kind::Playlist => tr("Playlist"),
        Kind::Album => tr("Album"),
        Kind::Track => tr("Track"),
        Kind::Artist => tr("Artist"),
    }
}

/// Draws the part below the row's label.
pub fn draw(p: &mut Painter, ptr: &Pointer, r: RectF, list: &[Shortcut], check: &Check, hits: &mut Vec<(RectF, SpotifyHit)>) {
    let x0 = r.x + widgets::INSET;
    let paste = widgets::button(p, ptr, x0, r.y + FIRST, tr("Paste link"));
    hits.push((paste, SpotifyHit::Paste));
    let (said, colour) = words(check);
    let st = TextStyle { size: 12.0, weight: if colour.is_some() { 600 } else { 400 }, color: colour.unwrap_or(faint(0x88)), ellipsis: true, ..TextStyle::default() };
    p.text(&said, RectF { x: x0, y: r.y + FIRST + 38.0, w: r.w - 36.0, h: LINE_H }, &st);
    let mut y = r.y + ABOVE_LIST;
    for (i, s) in list.iter().enumerate() {
        let line = RectF { x: x0, y, w: r.w - 36.0, h: ITEM_H };
        p.icon(GLYPH_MUSIC, RectF { w: 14.0, ..line }, 12.0, faint(0xA8));
        let name = TextStyle { size: 12.5, weight: 600, color: faint(0xFF), ellipsis: true, ..TextStyle::default() };
        p.text(&s.title, RectF { x: line.x + 24.0, w: line.w * 0.64 - 24.0, ..line }, &name);
        let soft = TextStyle { size: 12.0, color: faint(0x88), align: Align::Right, ellipsis: true, ..TextStyle::default() };
        p.text(kind_word(s.kind), RectF { x: line.x + line.w * 0.66, w: line.w * 0.34 - 36.0, ..line }, &soft);
        let x = RectF { x: line.x + line.w - 28.0, w: 28.0, ..line };
        widgets::cross(p, ptr, x, 10.0);
        hits.push((x, SpotifyHit::Remove(i)));
        y += ITEM_H;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::painter::shot;

    fn some() -> Vec<Shortcut> {
        let one = |kind, title: &str| Shortcut { kind, id: "0".repeat(22), title: title.into() };
        vec![one(Kind::Playlist, "Evening drive"), one(Kind::Album, "Slow Roads"), one(Kind::Artist, "The Paper Lanterns"), one(Kind::Track, "Evening over the hills (the long version, live at the old harbour)")]
    }

    #[test]
    fn there_is_a_paste_button_and_a_cross_per_shortcut() {
        let list = some();
        let mut hits = Vec::new();
        shot::take("settings-spotify", 640, height(list.len()) as u32, |p| {
            draw(p, &Pointer::default(), RectF { x: 0.0, y: 0.0, w: 640.0, h: height(list.len()) }, &list, &Check::Added("Evening drive".into()), &mut hits);
        });
        let got: Vec<SpotifyHit> = hits.iter().map(|h| h.1).collect();
        assert_eq!(got, [SpotifyHit::Paste, SpotifyHit::Remove(0), SpotifyHit::Remove(1), SpotifyHit::Remove(2), SpotifyHit::Remove(3)]);
    }

    #[test]
    fn what_a_link_came_to_is_said_plainly() {
        assert_eq!(words(&Check::Added("Mix".into())), ("Added Mix \u{2713}".to_string(), Some(GOOD)));
        assert_eq!(words(&Check::NotFound).1, Some(TROUBLE));
        assert_eq!(words(&Check::Idle).1, None);
    }

    #[test]
    fn the_row_grows_by_a_line_for_each_shortcut() {
        assert_eq!(height(0) + 3.0 * ITEM_H, height(3));
    }
}
