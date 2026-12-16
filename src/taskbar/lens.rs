//! Icons growing under the pointer, the nearest most.

/// How much larger the icon right under the pointer gets.
pub const GROWTH: f32 = 0.35;
/// How far the effect reaches, in buttons.
const REACH: f32 = 2.0;
/// The mac curve: only the icon whose button the pointer is on grows, by
/// three quarters with the pointer in the middle of it and not at all at its
/// edge. A button reaches half its length from its centre.
const MAC_GROWTH: f32 = 0.75;
const MAC_REACH: f32 = 0.5;
/// The bell's width: the square of its spread, in buttons. Halfway from a
/// mac button's middle to its edge the effect is still about 74% in.
const BELL: f32 = 3.04;
/// One frame, and how much the effect comes or goes in it.
pub const FRAME_MS: u32 = 15;
const STEP: f32 = 0.125;
/// How much thicker the dock gets with the effect fully in (DIP), so the
/// largest icon keeps its room.
const SWELL: f32 = 10.0;

/// How the effect falls off with the distance from the pointer.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Fall {
    /// Cosine squared, ending at the reach.
    Cosine,
    /// A bell, shifted so it ends at the reach.
    Bell,
}

/// What the effect is like: how much the icon under the pointer grows, how
/// far it reaches (in buttons) and how it falls off.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Curve {
    pub growth: f32,
    pub reach: f32,
    fall: Fall,
}

/// The usual dock's effect.
pub const CLASSIC: Curve = Curve { growth: GROWTH, reach: REACH, fall: Fall::Cosine };
/// The mac dock's.
pub const MAC: Curve = Curve { growth: MAC_GROWTH, reach: MAC_REACH, fall: Fall::Bell };

impl Curve {
    /// How much of the growth an icon `dist` buttons from the pointer gets:
    /// 1 right under it, 0 at the reach and beyond.
    fn share(&self, dist: f32) -> f32 {
        if dist >= self.reach {
            return 0.0;
        }
        match self.fall {
            Fall::Cosine => {
                let near = (dist / self.reach * std::f32::consts::FRAC_PI_2).cos();
                near * near
            }
            Fall::Bell => {
                let bell = |d: f32| (-d * d / BELL).exp();
                let edge = bell(self.reach);
                ((bell(dist) - edge) / (1.0 - edge)).max(0.0)
            }
        }
    }
}

/// The effect on one dock: the pointer's place along it (DIP), and how far
/// the effect has come in (0 to 1).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Lens {
    pub at: f32,
    pub strength: f32,
    pub on: bool,
}

impl Lens {
    /// How large the icon centred at `centre` is, buttons being `cell` long.
    pub fn scale(&self, centre: f32, cell: f32) -> f32 {
        self.scale_by(&CLASSIC, centre, cell)
    }

    /// The same for a dock whose effect is `curve`.
    pub fn scale_by(&self, curve: &Curve, centre: f32, cell: f32) -> f32 {
        let dist = ((centre - self.at) / cell).abs();
        if dist >= curve.reach || self.strength <= 0.0 {
            return 1.0;
        }
        1.0 + curve.growth * self.eased() * curve.share(dist)
    }

    /// Starts and ends gently.
    fn eased(&self) -> f32 {
        self.strength * self.strength * (3.0 - 2.0 * self.strength)
    }

    /// How much thicker the dock is now (DIP).
    pub fn swell(&self) -> f32 {
        SWELL * self.eased()
    }

    /// The effect fully in, right at `centre`.
    pub fn full(centre: f32) -> Lens {
        Lens { at: centre, strength: 1.0, on: true }
    }

    /// Neither in nor coming.
    pub fn at_rest(&self) -> bool {
        !self.on && self.strength <= 0.0
    }

    /// The next frame; `None` when the effect is fully in or out. A `pace`
    /// over 1 takes longer (see `BarSpeed`).
    pub fn step(self, pace: f32) -> Option<Lens> {
        let to = if self.on { 1.0 } else { 0.0 };
        let by = STEP / pace.max(0.1);
        let strength = if self.on { (self.strength + by).min(1.0) } else { (self.strength - by).max(0.0) };
        (self.strength != to).then_some(Lens { strength, ..self })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_icon_under_the_pointer_grows_most_and_far_ones_not_at_all() {
        let l = Lens { at: 100.0, strength: 1.0, on: true };
        assert!((l.scale(100.0, 36.0) - (1.0 + GROWTH)).abs() < 1e-5);
        let (near, next) = (l.scale(136.0, 36.0), l.scale(160.0, 36.0));
        assert!(near > next && next > 1.0);
        assert_eq!(l.scale(200.0, 36.0), 1.0);
        assert_eq!(Lens { strength: 0.0, ..l }.scale(100.0, 36.0), 1.0);
    }

    #[test]
    fn the_classic_curve_is_the_one_it_always_was() {
        for strength in [0.0, 0.3, 1.0] {
            for k in 0..60 {
                let l = Lens { at: 100.0, strength, on: true };
                let centre = 40.0 + k as f32 * 3.7;
                let old = {
                    let d = ((centre - l.at) / 36.0).abs() / 2.0;
                    if d >= 1.0 || strength <= 0.0 { 1.0 } else { 1.0 + 0.35 * l.eased() * (d * std::f32::consts::FRAC_PI_2).cos().powi(2) }
                };
                assert!((l.scale(centre, 36.0) - old).abs() < 1e-6, "{strength} {centre}");
                assert_eq!(l.scale(centre, 36.0), l.scale_by(&CLASSIC, centre, 36.0));
            }
        }
    }

    #[test]
    fn only_the_mac_icon_under_the_pointer_grows() {
        let cell = 46.8;
        let centres = [0.5, 1.5, 2.5].map(|k| k * cell);
        let scales = |at: f32| centres.map(|c| Lens::full(at).scale_by(&MAC, c, cell));
        let [left, middle, right] = scales(centres[1]);
        assert_eq!((left, right), (1.0, 1.0));
        assert!((middle - 1.75).abs() < 1e-5);
        // Anywhere on the middle button, not only at its centre.
        for k in 1..100 {
            let [left, middle, right] = scales(cell * (1.0 + k as f32 / 100.0));
            assert_eq!((left, right), (1.0, 1.0), "{k}% along the middle button");
            assert!(middle > 1.0, "{k}% along the middle button");
        }
    }

    #[test]
    fn no_mac_icon_grows_with_the_pointer_between_buttons_or_past_them() {
        use super::super::layout::{BUTTON_W, Contents, DOCK_PAD, layout_dock};
        let contents = Contents { search: true, tasks: 5, pinned: 2, chevron: true, ..Contents::default() };
        let parts = layout_dock(62.8, 2000.0, false, contents, BUTTON_W * 1.3);
        let split = parts.split.unwrap();
        let cells: Vec<_> = [parts.start, parts.search.unwrap()].into_iter().chain(parts.tasks.clone()).collect();
        for at in [DOCK_PAD / 2.0, split.x + split.w / 2.0, parts.divider.x + parts.divider.w / 2.0, parts.len - 1.0] {
            for c in &cells {
                assert_eq!(Lens::full(at).scale_by(&MAC, c.x + c.w / 2.0, c.w), 1.0, "pointer at {at}, {c:?}");
            }
        }
    }

    #[test]
    fn the_mac_curve_is_three_quarters_tall_and_ends_at_the_buttons_edge() {
        let l = Lens::full(100.0);
        let at = |buttons: f32| l.scale_by(&MAC, 100.0 + buttons * 46.8, 46.8);
        assert!((at(0.0) - 1.75).abs() < 1e-5, "the icon under the pointer: three quarters larger");
        assert_eq!((at(0.5001), at(1.0), at(3.5)), (1.0, 1.0, 1.0));
        // Smooth: down to next to nothing at the edge without a jump, so one
        // icon has shrunk by the time the next starts to grow.
        let curve: Vec<f32> = (0..=500).map(|k| at(k as f32 / 1000.0)).collect();
        assert!(curve.windows(2).all(|w| w[1] <= w[0] + 1e-6 && w[0] - w[1] < 0.01), "{curve:?}");
        assert!(at(0.499) < 1.01);
        // Not in yet: nothing.
        assert_eq!(Lens { strength: 0.0, ..l }.scale_by(&MAC, 100.0, 46.8), 1.0);
        // Coming in, it is in between.
        let half = Lens { strength: 0.5, ..l }.scale_by(&MAC, 100.0, 46.8);
        assert!((half - 1.375).abs() < 1e-4, "{half}");
    }

    #[test]
    fn mac_icons_never_touch_however_the_pointer_goes_along_the_dock() {
        use super::super::bar::ICON;
        use super::super::layout::BUTTON_W;
        // The buttons are 1.3 times wider and the icons 1.3 times larger,
        // whatever is chosen: the cell is what an icon grows within.
        for icons in [1.0f32, 1.3, 1.95] {
            let (cell, size) = (BUTTON_W * icons, ICON * icons);
            for step in 0..1200 {
                let l = Lens::full(step as f32 * 0.1 - 10.0);
                let sizes: Vec<f32> = (0..14).map(|k| size * l.scale_by(&MAC, (k as f32 + 0.5) * cell, cell)).collect();
                for pair in sizes.windows(2) {
                    let apart = cell - (pair[0] + pair[1]) / 2.0;
                    assert!(apart >= 2.0, "icons {icons}: {pair:?} are only {apart} DIP apart");
                }
            }
        }
    }

    #[test]
    fn the_dock_swells_with_its_icons() {
        assert_eq!(Lens::default().swell(), 0.0);
        assert_eq!(Lens::full(0.0).swell(), SWELL);
        let half = Lens { strength: 0.5, ..Lens::full(0.0) };
        assert!((half.swell() - SWELL / 2.0).abs() < 1e-4);
        assert!(Lens::default().at_rest() && !half.at_rest());
    }

    fn run(mut l: Lens, pace: f32) -> (f32, i32) {
        let mut n = 0;
        while let Some(next) = l.step(pace) {
            (l, n) = (next, n + 1);
        }
        (l.strength, n)
    }

    #[test]
    fn it_comes_and_goes_in_steps_and_then_rests() {
        assert_eq!(run(Lens { at: 0.0, strength: 0.0, on: true }, 1.0), (1.0, 8));
        assert_eq!(run(Lens { at: 0.0, strength: 1.0, on: false }, 1.0), (0.0, 8));
    }

    #[test]
    fn a_calm_dock_zooms_in_more_steps_and_a_quick_one_in_fewer() {
        let steps = |pace| run(Lens { at: 0.0, strength: 0.0, on: true }, pace);
        assert_eq!(steps(1.5).0, 1.0);
        assert!(steps(1.5).1 > 8 && steps(0.6).1 < 8, "{:?} {:?}", steps(1.5), steps(0.6));
    }
}
