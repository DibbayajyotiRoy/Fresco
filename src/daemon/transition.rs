//! The wallpaper transition state machine.
//!
//! This used to live inside `Slideshow`, which is the only reason transitions
//! were an images-only feature: `Phase`, the eased stepping and the base
//! zoom/pan were all fields of a struct that exists solely for slideshows.
//! Nothing in the animation itself is image-specific — every effect here is a
//! property change on the one running player (`gamma`, `video-zoom`,
//! `video-pan-*`, `vf`), and a video answers all four exactly like a still.
//!
//! So the machine lives here instead, in [`Anim`], owned per output. A
//! slideshow advancing to its next image is now one caller among others; a
//! scheduled swap and a user changing the wallpaper are the rest.
//!
//! # Leaving nothing behind
//!
//! Every effect is a *state* the player is left in, so the one failure mode
//! that matters is an animation that stops half-way: a permanently dimmed
//! desktop, a wallpaper stuck off-centre, or — worst, because it also costs
//! GPU forever — a blur that never lifts. [`Anim::settle`] is the single
//! function that returns the player to rest, and it is reachable from every
//! exit: the end of a transition ([`Anim::finish`]), the start of the next one
//! ([`Anim::start`] settles before it arms anything), and a player that is
//! about to be destroyed ([`Anim::forget`], which needs no IPC because the
//! process dies with the filter). There is no fourth way out.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::config::{Transition, Wallpaper};
use crate::dsp::ease_in_out_cubic;

/// Transition durations in ~16ms steps (≈ FADE 0.37s, CROSSFADE 0.2s, SLIDE 0.45s/side).
const FADE_STEPS: u32 = 22;
const CROSSFADE_STEPS: u32 = 12;
const SLIDE_STEPS: u32 = 28;
/// Smooth loop: how long the dip to black lasts, centred on the loop point
/// (half before the wrap, half after). Issue #10.
pub(super) const LOOP_FADE: f64 = 0.35;
/// Longest gap between playback-position samples while a smooth loop is
/// far from its dip. Each sample is an IPC round trip, so this bounds the cost.
/// How long the position may stand still inside the dip before it is given up on.
const LOOP_STALL: Duration = Duration::from_secs(1);
const LOOP_SAMPLE: Duration = Duration::from_millis(500);
/// Shortest gap between samples, so a window that is almost due cannot spin.
const LOOP_MIN_SAMPLE: Duration = Duration::from_millis(20);
/// Ken Burns zoom travel (mpv `video-zoom` log2 units) over one interval.
const KEN_BURNS_ZOOM: f64 = 0.16;
/// Subtle scale "punch" layered onto slide/fade for cinematic depth (~4%).
const SLIDE_PUNCH: f64 = 0.06;
/// `Zoom` is the punch *itself* rather than a garnish on another effect, so it
/// travels further (~16%) and takes ~0.29s a side.
const ZOOM_PUNCH: f64 = 0.22;
const ZOOM_STEPS: u32 = 18;
/// `Blur` defocus depth, in `gblur` sigma (logical pixels), and ~0.26s a side.
/// Short on purpose: this is the one effect that costs GPU while it runs.
const BLUR_SIGMA: f64 = 18.0;
const BLUR_STEPS: u32 = 16;
/// Reveal (xfade) length in seconds, and how many ~16ms ticks the machine waits
/// before lifting the filter — a few past the xfade so it never lifts early.
const REVEAL_SECS: f64 = 0.8;
const REVEAL_STEPS: u32 = 52;

/// Softer ease for the continuous Ken Burns drift.
fn smoothstep(t: f64) -> f64 {
    t * t * (3.0 - 2.0 * t)
}

/// The player properties a transition drives, and nothing else.
///
/// A trait rather than a direct `PlayerHandle` call so the machine can be
/// stepped — and its cleanup asserted — without an mpv instance, which a unit
/// test has no way to build. The daemon's only implementor is `PlayerHandle`,
/// so both backends get the identical engine.
pub(super) trait Surface {
    /// `loadfile replace` — swap the media without touching anything else.
    fn load(&self, path: &Path);
    /// VO gamma, -100..=100; -100 is true black.
    fn gamma(&self, gamma: i32);
    /// `video-zoom` (log2 units) plus `video-pan-x`/`-y`.
    fn zoom_pan(&self, zoom: f64, pan_x: f64, pan_y: f64);
    /// Gaussian defocus by `sigma` logical pixels; `0.0` clears the filter.
    fn blur(&self, sigma: f64);
    /// Screenshots the current frame and loads `next` behind an xfade of
    /// `effect` lasting `secs`. Returns false if it couldn't (screenshot
    /// failed, output size unknown, unsafe path), and in that case it has NOT
    /// loaded anything.
    fn reveal(&self, next: &Path, effect: &str, secs: f64) -> bool;
}

/// Where a transition currently is. `*Out` animates the outgoing wallpaper,
/// the media swap happens between the halves, and `*In` settles the incoming
/// one — so every effect is symmetric around one `loadfile`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Phase {
    /// Nothing is animating; the player is at rest.
    Hold,
    FadeOut {
        step: u32,
        total: u32,
    },
    FadeIn {
        step: u32,
        total: u32,
    },
    SlideOut {
        step: u32,
    },
    SlideIn {
        step: u32,
    },
    ZoomOut {
        step: u32,
    },
    ZoomIn {
        step: u32,
    },
    BlurOut {
        step: u32,
    },
    BlurIn {
        step: u32,
    },
    /// The xfade is playing inside the new file's filter graph; nothing to
    /// send until it is time to lift the filter.
    Reveal {
        step: u32,
    },
}

/// What one tick of the machine did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Step {
    /// Nothing is running (or the change needed no animation at all).
    Idle,
    /// Mid-animation — the caller should keep ticking at `ANIM_TICK`.
    Running,
    /// This tick completed the transition and put the player back at rest.
    Finished,
}

impl Step {
    /// True while the loop must run at animation cadence. The finishing tick
    /// counts, matching the pre-lift behaviour exactly.
    pub(super) fn animating(self) -> bool {
        !matches!(self, Step::Idle)
    }
}

/// A wallpaper change being animated on one player.
///
/// One per output — never shared, because two outputs run independent
/// renderers and may be mid-transition at different phases.
pub(super) struct Anim {
    phase: Phase,
    /// Base zoom/pan from the configured crop; animations compose on top, and
    /// it is what [`Anim::settle`] returns the player to.
    base_zoom: f64,
    base_pan_x: f64,
    base_pan_y: f64,
    /// Loaded at the animation's midpoint, then taken — so a swap can happen
    /// at most once per transition even if a phase is re-entered.
    next: Option<PathBuf>,
    /// Whether a video filter (`vf`) is currently on the player — a blur, or a
    /// reveal's xfade. Tracked so `settle` clears `vf` only when this machine
    /// actually set it: writing `vf` forces a filter-chain reinit, and doing
    /// that on every slideshow advance would buy a frame hitch for nothing.
    filtered: bool,
    /// Smooth-loop gamma this machine last put on the player; `0` is neutral.
    /// Non-zero is the only way a loop dip can be on the VO, so `settle` and
    /// `forget` zero it with everything else.
    loop_gamma: i32,
    /// Earliest moment the smooth loop next needs a playback sample; `None`
    /// means sample on the next tick. This, not a fixed cadence, is what keeps
    /// a video far from its loop point off the 16ms loop.
    loop_next: Option<Instant>,
    /// Last sampled position and when it first stopped advancing, so a stalled
    /// player inside the dip window is not polled every frame forever.
    loop_last_pos: Option<f64>,
    loop_stalled_since: Option<Instant>,
}

/// The zoom/pan a wallpaper rests at — its configured crop, or dead centre.
pub(super) fn crop_base(wallpaper: &Wallpaper) -> (f64, f64, f64) {
    wallpaper
        .crop
        .and_then(|c| c.sanitized())
        .map(|c| c.to_mpv_zoom_pan())
        .unwrap_or((0.0, 0.0, 0.0))
}

impl Anim {
    pub(super) fn new(base: (f64, f64, f64)) -> Anim {
        Anim {
            phase: Phase::Hold,
            base_zoom: base.0,
            base_pan_x: base.1,
            base_pan_y: base.2,
            next: None,
            filtered: false,
            loop_gamma: 0,
            loop_next: None,
            loop_last_pos: None,
            loop_stalled_since: None,
        }
    }

    /// The wallpaper's crop changed, so the resting position did too.
    pub(super) fn set_base(&mut self, base: (f64, f64, f64)) {
        self.base_zoom = base.0;
        self.base_pan_x = base.1;
        self.base_pan_y = base.2;
    }

    pub(super) fn running(&self) -> bool {
        !matches!(self.phase, Phase::Hold)
    }

    #[cfg(test)]
    pub(super) fn phase(&self) -> Phase {
        self.phase
    }

    /// Begin a transition to `next` on `surface`.
    ///
    /// This is also the interruption path: a wallpaper changed again while the
    /// last change was still animating arrives here, and the first thing it
    /// does is put the player back at rest, so no effect can survive into the
    /// new transition — or outlive it, if the new one is
    /// [`Transition::None`].
    ///
    /// Returns [`Step::Idle`] when the change needed no animation (the media
    /// is already swapped by then), otherwise [`Step::Running`].
    pub(super) fn start<S: Surface>(
        &mut self,
        transition: Transition,
        next: PathBuf,
        surface: &S,
    ) -> Step {
        self.settle(surface);
        self.next = None;
        // Cleared before the match, not by it: the arms that need no animation
        // return early, and leaving a stale phase behind there would have the
        // interrupted transition carry on over the new wallpaper.
        self.phase = Phase::Hold;
        if let Some(effect) = xfade_effect(transition) {
            return self.start_reveal(effect, &next, surface);
        }
        let phase = match transition {
            // Nothing to animate: swap now. Ken Burns has no swap
            // choreography of its own — its drift is a property of the *dwell*
            // and belongs to the caller — so a change under it is a plain load
            // onto a player that `settle` has just re-centred.
            // The reveal transitions normally return earlier via `xfade_effect`;
            // a plain load is the safe fallback if that mapping ever misses one.
            Transition::None
            | Transition::KenBurns
            | Transition::Wipe
            | Transition::Grow
            | Transition::Outer
            | Transition::Dissolve => {
                surface.load(&next);
                return Step::Idle;
            }
            Transition::Fade => Phase::FadeOut {
                step: 0,
                total: FADE_STEPS,
            },
            Transition::Crossfade => Phase::FadeOut {
                step: 0,
                total: CROSSFADE_STEPS,
            },
            Transition::Slide => Phase::SlideOut { step: 0 },
            Transition::Zoom => Phase::ZoomOut { step: 0 },
            Transition::Blur => Phase::BlurOut { step: 0 },
        };
        self.phase = phase;
        self.next = Some(next);
        Step::Running
    }

    /// Hand the swap to the player's filter graph instead of animating it here.
    /// If the surface can't reveal, a plain load keeps the wallpaper changing,
    /// just without the effect.
    fn start_reveal<S: Surface>(&mut self, effect: &str, next: &Path, surface: &S) -> Step {
        if surface.reveal(next, effect, REVEAL_SECS) {
            // The media is already swapped, so `next` is not stored for a
            // later swap — but the filter is on, and `settle` must lift it.
            self.filtered = true;
            self.phase = Phase::Reveal { step: 0 };
            Step::Running
        } else {
            surface.load(next);
            Step::Idle
        }
    }

    /// One ~16ms tick. Each arm sets exactly the properties its effect needs —
    /// the loop runs at 60fps while this returns [`Step::Running`], so an
    /// extra property per tick is an extra 60 IPC round trips a second.
    pub(super) fn step<S: Surface>(&mut self, surface: &S) -> Step {
        match self.phase {
            Phase::Hold => Step::Idle,
            Phase::FadeOut { step, total } => {
                let e = ease_in_out_cubic(step as f64 / total as f64);
                surface.gamma((-100.0 * e) as i32);
                // Subtle inward "breath" while dimming — cinematic depth.
                surface.zoom_pan(
                    self.base_zoom + SLIDE_PUNCH * e,
                    self.base_pan_x,
                    self.base_pan_y,
                );
                if step >= total {
                    self.swap(surface);
                    self.phase = Phase::FadeIn { step: 0, total };
                } else {
                    self.phase = Phase::FadeOut {
                        step: step + 1,
                        total,
                    };
                }
                Step::Running
            }
            Phase::FadeIn { step, total } => {
                let e = ease_in_out_cubic(step as f64 / total as f64);
                surface.gamma((-100.0 * (1.0 - e)) as i32);
                // Settle the breath back to base as it brightens.
                surface.zoom_pan(
                    self.base_zoom + SLIDE_PUNCH * (1.0 - e),
                    self.base_pan_x,
                    self.base_pan_y,
                );
                if step >= total {
                    self.finish(surface)
                } else {
                    self.phase = Phase::FadeIn {
                        step: step + 1,
                        total,
                    };
                    Step::Running
                }
            }
            Phase::SlideOut { step } => {
                // Eased push out with a slight zoom — a "push", not a flat slide.
                let e = ease_in_out_cubic(step as f64 / SLIDE_STEPS as f64);
                surface.zoom_pan(
                    self.base_zoom + SLIDE_PUNCH * e,
                    self.base_pan_x - e,
                    self.base_pan_y,
                );
                if step >= SLIDE_STEPS {
                    self.swap(surface);
                    surface.zoom_pan(
                        self.base_zoom + SLIDE_PUNCH,
                        self.base_pan_x + 1.0,
                        self.base_pan_y,
                    );
                    self.phase = Phase::SlideIn { step: 0 };
                } else {
                    self.phase = Phase::SlideOut { step: step + 1 };
                }
                Step::Running
            }
            Phase::SlideIn { step } => {
                let e = ease_in_out_cubic(step as f64 / SLIDE_STEPS as f64);
                surface.zoom_pan(
                    self.base_zoom + SLIDE_PUNCH * (1.0 - e),
                    self.base_pan_x + (1.0 - e),
                    self.base_pan_y,
                );
                if step >= SLIDE_STEPS {
                    self.finish(surface)
                } else {
                    self.phase = Phase::SlideIn { step: step + 1 };
                    Step::Running
                }
            }
            Phase::ZoomOut { step } => {
                let e = ease_in_out_cubic(step as f64 / ZOOM_STEPS as f64);
                surface.zoom_pan(
                    self.base_zoom + ZOOM_PUNCH * e,
                    self.base_pan_x,
                    self.base_pan_y,
                );
                if step >= ZOOM_STEPS {
                    self.swap(surface);
                    // The incoming frame picks the move up exactly where the
                    // outgoing one dropped it, so the cut lands inside a
                    // continuous motion instead of interrupting one.
                    surface.zoom_pan(
                        self.base_zoom + ZOOM_PUNCH,
                        self.base_pan_x,
                        self.base_pan_y,
                    );
                    self.phase = Phase::ZoomIn { step: 0 };
                } else {
                    self.phase = Phase::ZoomOut { step: step + 1 };
                }
                Step::Running
            }
            Phase::ZoomIn { step } => {
                let e = ease_in_out_cubic(step as f64 / ZOOM_STEPS as f64);
                surface.zoom_pan(
                    self.base_zoom + ZOOM_PUNCH * (1.0 - e),
                    self.base_pan_x,
                    self.base_pan_y,
                );
                if step >= ZOOM_STEPS {
                    self.finish(surface)
                } else {
                    self.phase = Phase::ZoomIn { step: step + 1 };
                    Step::Running
                }
            }
            Phase::BlurOut { step } => {
                let e = ease_in_out_cubic(step as f64 / BLUR_STEPS as f64);
                self.set_blur(surface, BLUR_SIGMA * e);
                if step >= BLUR_STEPS {
                    // `vf` is a player property, not a per-file one, so the
                    // incoming media arrives already defocused and the swap
                    // itself is never seen.
                    self.swap(surface);
                    self.phase = Phase::BlurIn { step: 0 };
                } else {
                    self.phase = Phase::BlurOut { step: step + 1 };
                }
                Step::Running
            }
            Phase::BlurIn { step } => {
                let e = ease_in_out_cubic(step as f64 / BLUR_STEPS as f64);
                self.set_blur(surface, BLUR_SIGMA * (1.0 - e));
                if step >= BLUR_STEPS {
                    self.finish(surface)
                } else {
                    self.phase = Phase::BlurIn { step: step + 1 };
                    Step::Running
                }
            }
            Phase::Reveal { step } => {
                if step >= REVEAL_STEPS {
                    self.finish(surface)
                } else {
                    self.phase = Phase::Reveal { step: step + 1 };
                    Step::Running
                }
            }
        }
    }

    /// Continuous Ken Burns drift across a slideshow's dwell. `frac` is how far
    /// through the interval we are; `forward` alternates the diagonal each
    /// image so it never feels mechanical.
    pub(super) fn ken_burns<S: Surface>(&self, surface: &S, frac: f64, forward: bool) {
        let e = smoothstep(frac.clamp(0.0, 1.0));
        let dir = if forward { 1.0 } else { -1.0 };
        surface.zoom_pan(
            self.base_zoom + KEN_BURNS_ZOOM * e,
            self.base_pan_x + dir * 0.10 * (e - 0.5),
            self.base_pan_y + dir * 0.05 * (e - 0.5),
        );
    }

    /// Drop transition state without touching the player — for a player that
    /// is going away (respawned, killed, its output parked). The filter and
    /// the VO parameters die with the process, so talking to it would be both
    /// pointless and, mid-teardown, a blocking write to a socket nobody is
    /// reading.
    pub(super) fn forget(&mut self) {
        self.phase = Phase::Hold;
        self.next = None;
        self.filtered = false;
        self.loop_gamma = 0;
        self.loop_next = None;
        self.loop_last_pos = None;
        self.loop_stalled_since = None;
    }

    /// Put the player back at rest: undimmed, at its crop's zoom/pan, and
    /// unfiltered. The one way out — see the module docs.
    fn settle<S: Surface>(&mut self, surface: &S) {
        surface.gamma(0);
        self.loop_gamma = 0;
        self.loop_next = None;
        self.loop_last_pos = None;
        self.loop_stalled_since = None;
        surface.zoom_pan(self.base_zoom, self.base_pan_x, self.base_pan_y);
        if self.filtered {
            surface.blur(0.0);
            self.filtered = false;
        }
    }

    /// Smooth loop: dip the video to black around its loop point, for files
    /// that don't loop seamlessly. Called once per loop tick.
    ///
    /// `wanted` is false when the wallpaper doesn't ask for it or the player is
    /// paused; that puts the dip away at once, so a pause or a settings change
    /// never leaves the desktop dimmed. `sample` yields `(position, duration)`
    /// and is only called when the machine is due to look, so a video far from
    /// its loop point costs one IPC read per [`LOOP_SAMPLE`] rather than one per
    /// tick.
    ///
    /// Returns true while inside the dip, where the caller must tick at
    /// `ANIM_TICK`. While a transition runs it owns gamma and this does nothing:
    /// the transition's own settle clears any dip it left.
    pub(super) fn loop_tick<S: Surface>(
        &mut self,
        surface: &S,
        now: Instant,
        wanted: bool,
        sample: impl FnOnce() -> Option<(f64, f64)>,
    ) -> bool {
        if self.running() {
            self.loop_next = None;
            return false;
        }
        if !wanted {
            self.loop_set(surface, 0);
            self.loop_next = None;
            self.loop_last_pos = None;
            self.loop_stalled_since = None;
            return false;
        }
        if self.loop_next.is_some_and(|t| now < t) {
            return false;
        }
        let Some((pos, dur)) = sample() else {
            self.loop_set(surface, 0);
            self.loop_next = Some(now + LOOP_SAMPLE);
            return false;
        };
        if self.loop_last_pos.is_some_and(|p| (p - pos).abs() < 1e-3) {
            self.loop_stalled_since.get_or_insert(now);
        } else {
            self.loop_stalled_since = None;
        }
        self.loop_last_pos = Some(pos);
        if loop_in_window(pos, dur, self.loop_gamma != 0)
            && self
                .loop_stalled_since
                .is_some_and(|s| now.duration_since(s) > LOOP_STALL)
        {
            // Frozen inside the dip: show the picture and poll slowly until it moves.
            self.loop_set(surface, 0);
            self.loop_next = Some(now + LOOP_SAMPLE);
            return false;
        }
        self.loop_set(surface, loop_gamma(pos, dur, self.loop_gamma != 0));
        if loop_in_window(pos, dur, self.loop_gamma != 0) {
            self.loop_next = None;
            return true;
        }
        let until = Duration::from_secs_f64((dur - LOOP_FADE - pos).max(0.0));
        self.loop_next = Some(now + until.clamp(LOOP_MIN_SAMPLE, LOOP_SAMPLE));
        false
    }

    /// When the smooth loop next needs a tick, for the run loop's sleep. `None`
    /// when it needs none, or when it is inside the dip and ticks every frame.
    pub(super) fn loop_deadline(&self) -> Option<Instant> {
        self.loop_next
    }

    fn loop_set<S: Surface>(&mut self, surface: &S, gamma: i32) {
        if gamma != self.loop_gamma {
            surface.gamma(gamma);
            self.loop_gamma = gamma;
        }
    }

    fn finish<S: Surface>(&mut self, surface: &S) -> Step {
        self.settle(surface);
        self.phase = Phase::Hold;
        self.next = None;
        Step::Finished
    }

    fn swap<S: Surface>(&mut self, surface: &S) {
        if let Some(path) = self.next.take() {
            surface.load(&path);
        }
    }

    fn set_blur<S: Surface>(&mut self, surface: &S, sigma: f64) {
        if sigma <= 0.0 {
            if self.filtered {
                surface.blur(0.0);
                self.filtered = false;
            }
        } else {
            surface.blur(sigma);
            self.filtered = true;
        }
    }
}

/// Gamma for a smooth loop at playback position `pos` of a `dur`-second file.
///
/// `dimmed` says whether the dip is already on the player. Going down is
/// always allowed; coming back up after the wrap is only allowed when we were
/// dimmed, so a video that starts stalled at position 0 is not left black.
/// Result is in `-100..=0`.
pub(super) fn loop_gamma(pos: f64, dur: f64, dimmed: bool) -> i32 {
    let fade_start = dur - LOOP_FADE;
    let g = if pos >= fade_start {
        -100.0 * ((pos - fade_start) / LOOP_FADE)
    } else if pos < LOOP_FADE && dimmed {
        -100.0 * (1.0 - pos / LOOP_FADE)
    } else {
        0.0
    };
    g.round().clamp(-100.0, 0.0) as i32
}

/// Whether `pos` is inside the dip, where the loop must tick every frame.
fn loop_in_window(pos: f64, dur: f64, dimmed: bool) -> bool {
    pos >= dur - LOOP_FADE || (pos < LOOP_FADE && dimmed)
}

/// The `(position, duration)` a smooth loop can use, or `None` when the file
/// is too short to dip twice without the two halves overlapping, or when the
/// player has not reported one yet.
pub(super) fn loop_span(pos: Option<f64>, dur: Option<f64>) -> Option<(f64, f64)> {
    match (pos, dur) {
        (Some(p), Some(d)) if p.is_finite() && d.is_finite() && d > 2.0 * LOOP_FADE + 1.0 => {
            Some((p, d))
        }
        _ => None,
    }
}

/// A `Surface` that records what a transition asked of it, so the machine can
/// be driven and inspected with no mpv anywhere.
#[cfg(test)]
#[derive(Default)]
pub(super) struct Recorder {
    inner: std::cell::RefCell<RecorderState>,
}

#[cfg(test)]
#[derive(Default)]
struct RecorderState {
    gamma: i32,
    zoom: (f64, f64, f64),
    sigma: f64,
    loads: Vec<PathBuf>,
    blur_calls: u32,
    reveals: Vec<String>,
    /// Set by [`Recorder::failing_reveal`]: `reveal` answers false and loads nothing.
    reveal_fails: bool,
}

#[cfg(test)]
impl Recorder {
    /// A player whose screenshot/size step fails, so `reveal` must return false.
    pub(super) fn failing_reveal() -> Recorder {
        let r = Recorder::default();
        r.inner.borrow_mut().reveal_fails = true;
        r
    }
    pub(super) fn reveals(&self) -> Vec<String> {
        self.inner.borrow().reveals.clone()
    }
    pub(super) fn gamma(&self) -> i32 {
        self.inner.borrow().gamma
    }
    pub(super) fn zoom(&self) -> (f64, f64, f64) {
        self.inner.borrow().zoom
    }
    pub(super) fn sigma(&self) -> f64 {
        self.inner.borrow().sigma
    }
    pub(super) fn loads(&self) -> Vec<PathBuf> {
        self.inner.borrow().loads.clone()
    }
    pub(super) fn blur_calls(&self) -> u32 {
        self.inner.borrow().blur_calls
    }
    /// Every effect neutral: undimmed, at `base`, unfiltered.
    pub(super) fn is_neutral(&self, base: (f64, f64, f64)) -> bool {
        let s = self.inner.borrow();
        s.gamma == 0 && s.zoom == base && s.sigma == 0.0
    }
}

#[cfg(test)]
impl Surface for Recorder {
    fn load(&self, path: &Path) {
        self.inner.borrow_mut().loads.push(path.to_path_buf());
    }
    fn gamma(&self, gamma: i32) {
        self.inner.borrow_mut().gamma = gamma;
    }
    fn zoom_pan(&self, zoom: f64, pan_x: f64, pan_y: f64) {
        self.inner.borrow_mut().zoom = (zoom, pan_x, pan_y);
    }
    fn blur(&self, sigma: f64) {
        let mut s = self.inner.borrow_mut();
        s.sigma = sigma;
        s.blur_calls += 1;
    }
    fn reveal(&self, next: &Path, effect: &str, _secs: f64) -> bool {
        let mut s = self.inner.borrow_mut();
        s.reveals.push(effect.to_string());
        if s.reveal_fails {
            return false;
        }
        s.loads.push(next.to_path_buf());
        true
    }
}

/// The xfade a reveal transition plays, or `None` for the ones that animate
/// the player's own properties instead.
pub(super) fn xfade_effect(t: Transition) -> Option<&'static str> {
    match t {
        Transition::Wipe => Some("wipeleft"),
        Transition::Grow => Some("circleopen"),
        Transition::Outer => Some("circleclose"),
        Transition::Dissolve => Some("fade"),
        _ => None,
    }
}

/// The `lavfi` graph that xfades the screenshot `shot` (the outgoing frame)
/// into the new file's first frame. Both inputs are scaled and cropped to the
/// output, so the crossfade lines up whatever size the source is.
///
/// `None` for a zero size, or a `shot` path that lavfi would misparse: its
/// filter-graph syntax has no escaping we rely on, so such a path is refused
/// rather than quoted.
pub(super) fn reveal_graph(shot: &Path, effect: &str, secs: f64, w: u32, h: u32) -> Option<String> {
    if w == 0 || h == 0 {
        return None;
    }
    let shot = shot.to_string_lossy();
    if shot.contains(|c: char| {
        c.is_whitespace() || matches!(c, '\'' | '\\' | ':' | ',' | ';' | '[' | ']' | '=')
    }) {
        return None;
    }
    let cover = format!(
        "scale={w}:{h}:force_original_aspect_ratio=increase,crop={w}:{h},setsar=1,fps=30,format=yuv420p,settb=AVTB"
    );
    Some(format!(
        "lavfi=[movie={shot},loop=-1:1:0,{cover}[old];[in]{cover}[n];[old][n]xfade=transition={effect}:duration={secs}:offset=0[out]]"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [Transition; 7] = [
        Transition::None,
        Transition::Crossfade,
        Transition::Fade,
        Transition::Slide,
        Transition::KenBurns,
        Transition::Zoom,
        Transition::Blur,
    ];
    /// The animated ones — the variants that arm a phase rather than swapping
    /// on the spot.
    const ANIMATED: [Transition; 5] = [
        Transition::Crossfade,
        Transition::Fade,
        Transition::Slide,
        Transition::Zoom,
        Transition::Blur,
    ];

    const BASE: (f64, f64, f64) = (0.0, 0.0, 0.0);
    /// A cropped wallpaper: rest is *not* the origin, so a machine that
    /// "resets" by writing zeros would be caught.
    const CROPPED: (f64, f64, f64) = (0.35, -0.2, 0.1);

    fn next() -> PathBuf {
        PathBuf::from("/tmp/next.mp4")
    }

    /// Drive one transition to completion. Returns the ticks it took.
    fn run(anim: &mut Anim, r: &Recorder, t: Transition) -> u32 {
        anim.start(t, next(), r);
        let mut ticks = 0;
        while anim.running() {
            assert!(ticks < 1000, "{t:?} never finished");
            anim.step(r);
            ticks += 1;
        }
        ticks
    }

    /// Whatever the effect, the wallpaper it leaves behind is a wallpaper the
    /// user can live with: undimmed, at its crop, in focus. This is the whole
    /// safety property — a half-applied effect *persists*, which is strictly
    /// worse than having no transition at all.
    #[test]
    fn every_transition_ends_with_the_player_back_at_rest() {
        for base in [BASE, CROPPED] {
            for t in ALL {
                let r = Recorder::default();
                let mut anim = Anim::new(base);
                run(&mut anim, &r, t);
                assert!(
                    r.is_neutral(base),
                    "{t:?} at base {base:?} left gamma {} zoom {:?} sigma {}",
                    r.gamma(),
                    r.zoom(),
                    r.sigma()
                );
                assert_eq!(r.loads(), vec![next()], "{t:?} must swap exactly once");
                assert!(!anim.running(), "{t:?} must end in Hold");
            }
        }
    }

    /// The media swap sits between the two halves — never at the start (which
    /// would show the new wallpaper being animated out) and never at the end.
    #[test]
    fn the_swap_lands_between_the_out_and_in_halves() {
        for t in ANIMATED {
            let r = Recorder::default();
            let mut anim = Anim::new(BASE);
            anim.start(t, next(), &r);
            let mut outs = 0;
            let mut swapped_after = None;
            let mut ticks = 0;
            while anim.running() {
                let outgoing = matches!(
                    anim.phase(),
                    Phase::FadeOut { .. }
                        | Phase::SlideOut { .. }
                        | Phase::ZoomOut { .. }
                        | Phase::BlurOut { .. }
                );
                anim.step(&r);
                ticks += 1;
                if outgoing {
                    outs += 1;
                }
                if swapped_after.is_none() && !r.loads().is_empty() {
                    swapped_after = Some(ticks);
                }
            }
            let swap = swapped_after.expect("{t:?} never loaded the new media");
            assert_eq!(swap, outs, "{t:?} must swap on the last outgoing tick");
            assert!(swap > 1 && swap < ticks, "{t:?} swapped at {swap}/{ticks}");
        }
    }

    /// The dip goes all the way to black and all the way back, monotonically —
    /// the look the fade has always had.
    #[test]
    fn the_fade_dips_to_true_black_and_returns() {
        let r = Recorder::default();
        let mut anim = Anim::new(BASE);
        anim.start(Transition::Fade, next(), &r);
        let mut darkest = 0;
        let mut prev = 0;
        let mut brightening = false;
        while anim.running() {
            anim.step(&r);
            let g = r.gamma();
            darkest = darkest.min(g);
            if g > prev {
                brightening = true;
            }
            assert!(!brightening || g >= prev, "the fade must not re-dim");
            prev = g;
        }
        assert_eq!(darkest, -100, "the dip must reach true black");
        assert_eq!(r.gamma(), 0, "and come all the way back");
        // Crossfade is the same shape, just fewer steps.
        let mut fast = Anim::new(BASE);
        let short = run(&mut fast, &Recorder::default(), Transition::Crossfade);
        let mut slow = Anim::new(BASE);
        let long = run(&mut slow, &Recorder::default(), Transition::Fade);
        assert!(
            short < long,
            "crossfade is the quicker dip: {short} vs {long}"
        );
    }

    /// `Zoom` is a single continuous move through the cut: in on the outgoing
    /// frame, and out again from exactly where it stopped.
    #[test]
    fn zoom_punches_in_and_settles_back_out() {
        let r = Recorder::default();
        let mut anim = Anim::new(CROPPED);
        anim.start(Transition::Zoom, next(), &r);
        let mut peak = f64::MIN;
        let mut at_swap = None;
        while anim.running() {
            let last_out = matches!(anim.phase(), Phase::ZoomOut { step } if step >= ZOOM_STEPS);
            anim.step(&r);
            peak = peak.max(r.zoom().0);
            if last_out {
                at_swap = Some(r.zoom().0);
            }
        }
        assert!(peak > CROPPED.0, "the punch must actually zoom in");
        assert_eq!(
            at_swap,
            Some(peak),
            "the incoming frame must start at the punch, not at rest"
        );
        assert_eq!(r.zoom(), CROPPED, "and settle back onto the crop");
        assert_eq!(r.blur_calls(), 0, "zoom is free — it must not touch vf");
    }

    /// `Blur` ramps the sigma with the same easing as everything else, and the
    /// filter is off again at the end. It is the only effect that costs
    /// anything while it runs, so it must also be the only one that sets `vf`.
    #[test]
    fn blur_defocuses_and_always_lifts() {
        let r = Recorder::default();
        let mut anim = Anim::new(CROPPED);
        anim.start(Transition::Blur, next(), &r);
        let mut peak: f64 = 0.0;
        while anim.running() {
            anim.step(&r);
            peak = peak.max(r.sigma());
        }
        assert!(peak > 1.0, "the defocus must be visible, got sigma {peak}");
        assert_eq!(r.sigma(), 0.0, "and the filter must be gone at the end");
        assert!(r.blur_calls() > 2, "the sigma must ramp, not jump");

        // Nobody else may write `vf`: a filter reinit on every slideshow
        // advance would buy a frame hitch for no effect at all.
        for t in ALL.into_iter().filter(|t| *t != Transition::Blur) {
            let r = Recorder::default();
            let mut anim = Anim::new(CROPPED);
            run(&mut anim, &r, t);
            assert_eq!(r.blur_calls(), 0, "{t:?} must never touch vf");
        }
    }

    /// A wallpaper changed again mid-transition — the interruption the daemon
    /// actually sees, because a second change arrives as another `start`. The
    /// interrupted effect must not survive into the new one, and if the new
    /// one is `None` it must not survive at all.
    #[test]
    fn an_interrupted_transition_leaves_nothing_behind() {
        for t in ANIMATED {
            // Interrupt at every single tick, not just a plausible one.
            for cut in 0..200 {
                let r = Recorder::default();
                let mut anim = Anim::new(CROPPED);
                anim.start(t, next(), &r);
                let mut ticks = 0;
                while anim.running() && ticks < cut {
                    anim.step(&r);
                    ticks += 1;
                }
                if !anim.running() {
                    break; // ran past the end; earlier cuts already covered it
                }
                // The user picks a different wallpaper, with no transition.
                anim.start(Transition::None, PathBuf::from("/tmp/other.mp4"), &r);
                assert!(
                    r.is_neutral(CROPPED),
                    "{t:?} interrupted at tick {cut} left gamma {} zoom {:?} sigma {}",
                    r.gamma(),
                    r.zoom(),
                    r.sigma()
                );
                assert!(!anim.running());
                assert_eq!(
                    r.loads().last(),
                    Some(&PathBuf::from("/tmp/other.mp4")),
                    "the newest wallpaper must be the one showing"
                );
            }
        }
    }

    /// The same interruption, but into another *animated* transition: the new
    /// effect owns the player from its first tick, and the old one's residue
    /// must be gone before that tick — most of all the blur, which the new
    /// transition may have no reason to ever write.
    #[test]
    fn one_transition_interrupting_another_still_clears_the_blur() {
        for first in ANIMATED {
            for second in ANIMATED {
                let r = Recorder::default();
                let mut anim = Anim::new(BASE);
                anim.start(first, next(), &r);
                for _ in 0..5 {
                    anim.step(&r);
                }
                anim.start(second, PathBuf::from("/tmp/other.mp4"), &r);
                if second != Transition::Blur {
                    assert_eq!(
                        r.sigma(),
                        0.0,
                        "{first:?} -> {second:?} carried a blur across"
                    );
                }
                while anim.running() {
                    anim.step(&r);
                }
                assert!(
                    r.is_neutral(BASE),
                    "{first:?} -> {second:?} ended dirty: gamma {} zoom {:?} sigma {}",
                    r.gamma(),
                    r.zoom(),
                    r.sigma()
                );
            }
        }
    }

    /// A renderer that dies mid-transition takes the filter with it, so
    /// `forget` must drop the state *without* IPC — and must not leave the
    /// machine believing a blur is still on, which would make the next
    /// transition clear a filter on a player that never had one.
    #[test]
    fn forgetting_a_dead_renderer_needs_no_ipc_and_leaves_no_debt() {
        let r = Recorder::default();
        let mut anim = Anim::new(CROPPED);
        anim.start(Transition::Blur, next(), &r);
        for _ in 0..6 {
            anim.step(&r);
        }
        assert!(r.sigma() > 0.0, "staging: the blur is on");
        let before = r.blur_calls();
        anim.forget();
        assert!(!anim.running(), "a dead renderer's transition is over");
        assert_eq!(r.blur_calls(), before, "forget must not talk to the player");

        // The replacement renderer is clean; the machine must agree.
        let fresh = Recorder::default();
        anim.start(Transition::Fade, next(), &fresh);
        assert_eq!(
            fresh.blur_calls(),
            0,
            "a fresh player must not be told to clear a filter it never had"
        );
        while anim.running() {
            anim.step(&fresh);
        }
        assert!(fresh.is_neutral(CROPPED));
    }

    /// A crop change moves where "rest" is, and the machine must settle onto
    /// the new one — not the crop the transition started under.
    #[test]
    fn the_resting_position_follows_the_crop() {
        let r = Recorder::default();
        let mut anim = Anim::new(BASE);
        anim.set_base(CROPPED);
        run(&mut anim, &r, Transition::Slide);
        assert_eq!(r.zoom(), CROPPED);
    }

    /// Ken Burns drifts across the dwell and hands back a centred frame.
    #[test]
    fn ken_burns_drifts_and_then_recentres() {
        let r = Recorder::default();
        let anim = Anim::new(BASE);
        anim.ken_burns(&r, 0.0, true);
        let start = r.zoom();
        anim.ken_burns(&r, 1.0, true);
        let end = r.zoom();
        assert!(end.0 > start.0, "the drift must zoom in over the interval");
        assert!(end.1 > start.1, "and pan");
        // The alternate image drifts the other way.
        anim.ken_burns(&r, 1.0, false);
        assert!(r.zoom().1 < end.1, "the diagonal must alternate");

        let mut anim = Anim::new(BASE);
        run(&mut anim, &r, Transition::KenBurns);
        assert!(r.is_neutral(BASE), "the next image starts centred");
    }

    #[test]
    fn the_easing_is_symmetric_and_bounded() {
        assert_eq!(ease_in_out_cubic(0.0), 0.0);
        assert_eq!(ease_in_out_cubic(1.0), 1.0);
        assert!((ease_in_out_cubic(0.5) - 0.5).abs() < 1e-12);
        for i in 0..=100 {
            let t = f64::from(i) / 100.0;
            let e = ease_in_out_cubic(t);
            assert!((0.0..=1.0).contains(&e), "{t} -> {e}");
            assert!(
                (e + ease_in_out_cubic(1.0 - t) - 1.0).abs() < 1e-12,
                "the ease must be symmetric at {t}"
            );
        }
    }

    const REVEALS: [Transition; 4] = [
        Transition::Wipe,
        Transition::Grow,
        Transition::Outer,
        Transition::Dissolve,
    ];

    #[test]
    fn reveal_graph_is_the_xfade_of_the_screenshot_into_the_new_file() {
        let g = reveal_graph(
            Path::new("/run/user/1000/fresco/mpv-HDMI-A-1.jpg"),
            "wipeleft",
            0.8,
            1920,
            1080,
        )
        .unwrap();
        let cover = "scale=1920:1080:force_original_aspect_ratio=increase,crop=1920:1080,setsar=1,fps=30,format=yuv420p,settb=AVTB";
        assert_eq!(
            g,
            format!(
                "lavfi=[movie=/run/user/1000/fresco/mpv-HDMI-A-1.jpg,loop=-1:1:0,{cover}[old];[in]{cover}[n];[old][n]xfade=transition=wipeleft:duration=0.8:offset=0[out]]"
            )
        );
    }

    #[test]
    fn reveal_graph_refuses_a_path_lavfi_would_misparse_and_a_zero_size() {
        let ok = Path::new("/run/user/1000/fresco/mpv-HDMI-A-1.jpg");
        assert!(reveal_graph(Path::new("/run/a,b.jpg"), "fade", 0.8, 1920, 1080).is_none());
        assert!(reveal_graph(Path::new("/run/a b.jpg"), "fade", 0.8, 1920, 1080).is_none());
        assert!(reveal_graph(ok, "fade", 0.8, 0, 1080).is_none());
        assert!(reveal_graph(ok, "fade", 0.8, 1920, 0).is_none());
    }

    /// A reveal is one `start` that arms a phase, runs its ticks, and finishes
    /// with the filter lifted — and the file it loaded was loaded exactly once,
    /// by the reveal, not again by a later swap.
    #[test]
    fn a_reveal_runs_then_finishes_and_lifts_the_filter() {
        for t in REVEALS {
            let r = Recorder::default();
            let mut anim = Anim::new(CROPPED);
            assert_eq!(anim.start(t, next(), &r), Step::Running, "{t:?}");
            assert_eq!(r.loads(), vec![next()], "{t:?} loads via the reveal");
            assert_eq!(r.blur_calls(), 0, "{t:?} must not lift before it has run");
            let mut last = Step::Running;
            while anim.running() {
                last = anim.step(&r);
            }
            assert_eq!(last, Step::Finished, "{t:?}");
            assert_eq!(r.loads(), vec![next()], "{t:?} must swap exactly once");
            assert_eq!(r.blur_calls(), 1, "{t:?} must lift the vf it set");
            assert!(r.is_neutral(CROPPED), "{t:?} must end at rest");
        }
        let r = Recorder::default();
        let mut anim = Anim::new(BASE);
        anim.start(Transition::Wipe, next(), &r);
        assert_eq!(r.reveals(), vec!["wipeleft".to_string()]);
    }

    /// If the player can't reveal, the wallpaper still changes — by a plain
    /// load, with nothing left running and no filter to lift.
    #[test]
    fn a_failed_reveal_falls_back_to_a_plain_load() {
        let r = Recorder::failing_reveal();
        let mut anim = Anim::new(BASE);
        assert_eq!(anim.start(Transition::Wipe, next(), &r), Step::Idle);
        assert!(!anim.running());
        assert_eq!(r.reveals(), vec!["wipeleft".to_string()]);
        assert_eq!(r.loads(), vec![next()], "the fallback loads the file once");
        assert_eq!(
            r.blur_calls(),
            0,
            "nothing was filtered, so nothing to lift"
        );
    }

    /// Interrupting a reveal mid-run must lift its filter before the new
    /// wallpaper takes over — the new `start` settles first.
    #[test]
    fn interrupting_a_reveal_clears_the_filter_first() {
        let r = Recorder::default();
        let mut anim = Anim::new(BASE);
        anim.start(Transition::Dissolve, next(), &r);
        for _ in 0..5 {
            anim.step(&r);
        }
        assert_eq!(r.blur_calls(), 0, "staging: the filter is still on");
        anim.start(Transition::None, PathBuf::from("/tmp/other.mp4"), &r);
        assert_eq!(
            r.blur_calls(),
            1,
            "the filter is lifted before the new load"
        );
        assert!(r.is_neutral(BASE));
        assert_eq!(
            r.loads().last(),
            Some(&PathBuf::from("/tmp/other.mp4")),
            "the newest wallpaper must be the one showing"
        );
    }
}

#[cfg(test)]
mod loop_tests {
    use super::*;

    const BASE: (f64, f64, f64) = (0.0, 0.0, 0.0);
    const DUR: f64 = 5.0;
    /// Mid-clip position of a file whose duration is `DUR`.
    const MID: f64 = 2.0;

    #[test]
    fn gamma_curve_before_mid_out_wrap_mid_in_and_after() {
        // Well before the window: neutral.
        assert_eq!(loop_gamma(MID, DUR, false), 0);
        // Start of the dip, halfway down, and at the wrap.
        assert_eq!(loop_gamma(DUR - LOOP_FADE, DUR, false), 0);
        assert_eq!(loop_gamma(DUR - LOOP_FADE / 2.0, DUR, false), -50);
        assert_eq!(loop_gamma(DUR, DUR, false), -100);
        // Just after the wrap, climbing back while still dimmed.
        assert_eq!(loop_gamma(LOOP_FADE / 2.0, DUR, true), -50);
        // Past the dip: neutral again, whether or not we were dimmed.
        assert_eq!(loop_gamma(LOOP_FADE + 0.1, DUR, true), 0);
        // A fresh start is not dipped (a stalled file at 0 must not go black).
        assert_eq!(loop_gamma(0.0, DUR, false), 0);
    }

    #[test]
    fn short_or_unknown_media_is_not_eligible() {
        assert!(loop_span(Some(1.0), Some(DUR)).is_some());
        assert!(loop_span(Some(1.0), Some(2.0 * LOOP_FADE + 1.0)).is_none());
        assert!(loop_span(Some(1.0), None).is_none());
        assert!(loop_span(None, Some(DUR)).is_none());
    }

    /// Feed the machine a real-time playback of a `DUR`-second clip, one
    /// sample per 16ms tick, and check the dip goes down and comes back.
    #[test]
    fn a_full_loop_dips_and_returns_to_neutral() {
        let r = Recorder::default();
        let mut anim = Anim::new(BASE);
        let t0 = Instant::now();
        let mut darkest = 0;
        let mut fast_ticks = 0;
        let ticks = 3 * 62 * 5;
        for k in 0..ticks {
            let t = k as f64 * 0.016;
            let pos = t % DUR;
            let now = t0 + Duration::from_secs_f64(t);
            if anim.loop_tick(&r, now, true, || Some((pos, DUR))) {
                fast_ticks += 1;
            }
            darkest = darkest.min(r.gamma());
        }
        assert_eq!(darkest, -100, "the wrap must reach true black");
        assert!(fast_ticks > 0 && fast_ticks < ticks / 2);
        // Stop mid-clip: the last thing we did is a neutral frame.
        anim.loop_tick(&r, t0 + Duration::from_secs(100), true, || Some((MID, DUR)));
        assert_eq!(r.gamma(), 0);
    }

    /// Far from the window the machine must not ask for a sample every tick.
    #[test]
    fn far_from_the_dip_it_samples_only_when_due() {
        let r = Recorder::default();
        let mut anim = Anim::new(BASE);
        let t0 = Instant::now();
        let mut samples = 0;
        for k in 0..100 {
            let now = t0 + Duration::from_millis(k * 16);
            anim.loop_tick(&r, now, true, || {
                samples += 1;
                Some((MID, DUR))
            });
        }
        // 1.6s at 500ms cadence: a handful of reads, never 100.
        assert!(samples <= 4, "sampled {samples} times");
        assert!(anim.loop_deadline().is_some());
    }

    #[test]
    fn turning_it_off_mid_dip_restores_neutral() {
        let r = Recorder::default();
        let mut anim = Anim::new(BASE);
        let now = Instant::now();
        anim.loop_tick(&r, now, true, || Some((DUR - LOOP_FADE / 2.0, DUR)));
        assert_eq!(r.gamma(), -50);
        assert!(!anim.loop_tick(&r, now, false, || panic!("must not sample")));
        assert_eq!(r.gamma(), 0);
        assert!(anim.loop_deadline().is_none());
    }

    #[test]
    fn pausing_mid_dip_restores_neutral() {
        let r = Recorder::default();
        let mut anim = Anim::new(BASE);
        let now = Instant::now();
        anim.loop_tick(&r, now, true, || Some((DUR, DUR)));
        assert_eq!(r.gamma(), -100);
        // `wanted` is false while paused.
        anim.loop_tick(&r, now, false, || None);
        assert_eq!(r.gamma(), 0);
    }

    #[test]
    fn a_wallpaper_change_mid_dip_leaves_no_dim_behind() {
        let r = Recorder::default();
        let mut anim = Anim::new(BASE);
        let now = Instant::now();
        anim.loop_tick(&r, now, true, || Some((DUR, DUR)));
        assert_eq!(r.gamma(), -100);
        // A plain cut (Transition::None) settles the player and must clear it.
        anim.start(Transition::None, PathBuf::from("/tmp/other.mp4"), &r);
        assert_eq!(r.gamma(), 0);
        assert!(anim.loop_deadline().is_none());
        // The machine forgot its dip, so the next wanted tick samples rather
        // than assuming the old gamma is still on the player.
        assert!(!anim.loop_tick(&r, now, true, || Some((MID, DUR))));
        assert_eq!(r.gamma(), 0);
    }

    #[test]
    fn forget_drops_the_dip_with_the_player() {
        let r = Recorder::default();
        let mut anim = Anim::new(BASE);
        let now = Instant::now();
        anim.loop_tick(&r, now, true, || Some((DUR, DUR)));
        anim.forget();
        assert!(anim.loop_deadline().is_none());
        anim.loop_tick(&r, now, true, || Some((DUR - LOOP_FADE / 2.0, DUR)));
        assert_eq!(r.gamma(), -50, "forget must not leave a stale gamma");
    }

    #[test]
    fn a_stalled_player_in_the_dip_is_restored_and_polled_slowly() {
        let r = Recorder::default();
        let mut anim = Anim::new(BASE);
        let t0 = Instant::now();
        let stuck = DUR - LOOP_FADE / 2.0;
        let mut fast_after_stall = 0;
        for k in 0..200u64 {
            let now = t0 + Duration::from_millis(k * 16);
            let fast = anim.loop_tick(&r, now, true, || Some((stuck, DUR)));
            if k * 16 > 1100 && fast {
                fast_after_stall += 1;
            }
        }
        assert_eq!(r.gamma(), 0, "a frozen player must not stay dimmed");
        assert_eq!(fast_after_stall, 0);
        assert!(anim.loop_deadline().is_some());
        // Position moves again: the dip resumes.
        let now = t0 + Duration::from_secs(10);
        assert!(anim.loop_tick(&r, now, true, || Some((DUR - 0.1, DUR))));
        assert!(r.gamma() < 0);
    }

    #[test]
    fn a_running_transition_owns_gamma() {
        let r = Recorder::default();
        let mut anim = Anim::new(BASE);
        anim.start(Transition::Fade, PathBuf::from("/tmp/other.mp4"), &r);
        assert!(!anim.loop_tick(&r, Instant::now(), true, || panic!("must not sample")));
        assert!(anim.loop_deadline().is_none());
    }
}
