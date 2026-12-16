//! The mac style's bounce: an app's icon hops while the app starts, until
//! its first window shows (or it has had long enough). Only the timing is
//! here; the dock draws what it says.

use std::time::{Duration, Instant};

use windows::Win32::UI::WindowsAndMessaging::{SPI_GETCLIENTAREAANIMATION, SystemParametersInfoW, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS};
use windows::core::BOOL;

/// One frame of the hop (ms): about 30 a second. A window timer ticks every
/// 15.6 ms, so 30 is two ticks (32 frames a second, steady) where 16 was
/// one tick or two, by turns (about 40 a second, uneven), and 33 would be
/// three (21 a second).
pub const FRAME_MS: u32 = 30;
/// One hop and the rest before the next, in seconds at the usual pace.
const HOP_S: f32 = 0.5;
const REST_S: f32 = 0.2;
/// An app that shows no window in this long is let be.
const GIVE_UP: Duration = Duration::from_secs(10);

/// How high the icon is, from 0 (down) to 1 (the top of the hop), `t`
/// seconds after the start. A `pace` over 1 takes longer (see `BarSpeed`).
pub fn hop(t: f32, pace: f32) -> f32 {
    let pace = pace.max(0.1);
    let (hop, cycle) = (HOP_S * pace, (HOP_S + REST_S) * pace);
    let u = t.max(0.0) % cycle / hop;
    if u >= 1.0 { 0.0 } else { 4.0 * u * (1.0 - u) }
}

/// Whether Windows lets windows animate (Settings > Accessibility > Visual
/// effects > Animation effects). Off, nothing bounces.
pub fn animations_on() -> bool {
    let mut on = BOOL(1);
    let read = unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some((&mut on as *mut BOOL).cast()), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)) };
    read.is_err() || on.as_bool()
}

/// The apps that are starting, by their group key, and since when.
#[derive(Default)]
pub struct Bounces {
    list: Vec<(String, Instant)>,
}

impl Bounces {
    /// `key` starts bouncing (once, however often it is asked).
    pub fn start(&mut self, key: &str, now: Instant) {
        if !self.list.iter().any(|(k, _)| k == key) {
            self.list.push((key.to_string(), now));
        }
    }

    pub fn is_empty(&self) -> bool {
        self.list.is_empty()
    }

    /// Ends the bounce of the apps that `running` says have a window by now,
    /// and of those given up on.
    pub fn settle(&mut self, now: Instant, running: impl Fn(&str) -> bool) {
        self.list.retain(|(key, since)| !running(key) && now.saturating_duration_since(*since) < GIVE_UP);
    }

    /// How high `key`'s icon is now (0 to 1); 0 when it isn't bouncing.
    pub fn height(&self, key: &str, now: Instant, pace: f32) -> f32 {
        self.list.iter().find(|(k, _)| k == key).map_or(0.0, |(_, since)| hop(now.saturating_duration_since(*since).as_secs_f32(), pace))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hop_goes_up_and_comes_down_and_rests_before_the_next() {
        assert_eq!(hop(0.0, 1.0), 0.0);
        assert!((hop(HOP_S / 2.0, 1.0) - 1.0).abs() < 1e-5, "the top, midway");
        assert!(hop(0.1, 1.0) > 0.0 && hop(0.1, 1.0) < 1.0);
        assert_eq!(hop(HOP_S + 0.05, 1.0), 0.0, "resting");
        assert!((hop(HOP_S + REST_S + HOP_S / 2.0, 1.0) - 1.0).abs() < 1e-4, "and again");
        assert!((0..400).all(|k| (0.0..=1.0).contains(&hop(k as f32 * 0.01, 1.0))));
    }

    #[test]
    fn the_rest_between_hops_repeats_one_height_so_the_dock_need_not_be_drawn_again() {
        // `set_bounce` draws only when a height changed.
        for pace in [0.6f32, 1.0, 1.5] {
            let rest = |t: f32| hop(t * pace, pace);
            assert!((0..20).all(|k| rest(HOP_S + 0.005 + k as f32 * 0.0095) == 0.0), "pace {pace}");
        }
        assert!(FRAME_MS >= 25 && FRAME_MS <= 31, "two timer ticks");
    }

    #[test]
    fn a_calm_dock_hops_slower_and_a_quick_one_faster() {
        assert!((hop(HOP_S * 1.5 / 2.0, 1.5) - 1.0).abs() < 1e-5);
        assert!((hop(HOP_S * 0.6 / 2.0, 0.6) - 1.0).abs() < 1e-5);
        assert_eq!(hop(-1.0, 1.0), 0.0, "never before the start");
    }

    #[test]
    fn an_app_bounces_until_it_has_a_window_or_it_is_given_up_on() {
        let t0 = Instant::now();
        let mut b = Bounces::default();
        assert!(b.is_empty());
        assert_eq!(b.height("a", t0, 1.0), 0.0);
        b.start("a", t0);
        b.start("a", t0 + Duration::from_secs(1));
        b.start("b", t0);
        let at = t0 + Duration::from_millis(250);
        assert!((b.height("a", at, 1.0) - 1.0).abs() < 1e-5, "asked twice, started once");
        assert_eq!(b.height("c", at, 1.0), 0.0);
        // `a` shows a window: its bounce ends, `b`'s goes on.
        b.settle(at, |k| k == "a");
        assert_eq!((b.height("a", at, 1.0), b.is_empty()), (0.0, false));
        assert!(b.height("b", at, 1.0) > 0.0);
        // Nothing shows for long enough.
        b.settle(t0 + GIVE_UP + Duration::from_millis(1), |_| false);
        assert!(b.is_empty());
    }
}
