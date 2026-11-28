use std::collections::BTreeMap;
use std::path::PathBuf;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    #[default]
    Video,
    Playlist,
    Image,
    Slideshow,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Fit {
    #[default]
    Cover,
    Contain,
    Stretch,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Scaling {
    #[default]
    Balanced,
    High,
}

/// How hard Fresco works to cut GPU load, trading image sharpness for battery
/// and heat.
///
/// Two earlier designs were measured and abandoned. The 1.1.32 frame-rate cap
/// was actively harmful: `fps` is a *software* filter, so putting it in a
/// VA-API pipeline forced every frame back off the GPU and roughly DOUBLED
/// video-engine load. The 1.1.33 decoder-level skipping (`vd-lavc-skipframe`)
/// was merely useless: for a hardware-decoded wallpaper the load is
/// **Render/3D (~99%)**, not decode (~17%), so skipping frames inside
/// libavcodec saved nothing measurable.
///
/// What actually works is reducing the per-frame *scaler* cost — the thing the
/// render engine is busy with (see [`video_scalers`]). Confirmed with
/// `turbostat` on Alder Lake-N (Intel N150): at 4K, GPU power fell 2.77 W ->
/// 1.60 W on Reduced (-42%) and -> 0.99 W on Minimum (-65%); at 1080p, Reduced
/// halved GPU power (1.37 W -> 0.63 W) and Minimum added nothing further.
/// No frame is ever dropped and hardware decoding is untouched.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum PowerSaving {
    /// Quality scalers (spline36 / lanczos, dithering, linear-light
    /// downscaling) — the sharpest image and the most GPU work.
    Full,
    /// Cheap bilinear scaling with dithering kept. The default: at 1080p it
    /// captures nearly all the available saving, and the softening is hard to
    /// see on a wallpaper sitting behind windows.
    #[default]
    Reduced,
    /// Bilinear everywhere with no dithering — the largest saving, and worth it
    /// mainly for 4K sources, where it roughly halves GPU power again.
    Minimum,
}

/// The GPU scaler configuration applied to a video wallpaper. All fields are
/// mpv option values; [`VideoScalers::to_options`] turns them into `(key,
/// value)` pairs the daemon sets either as spawn options or live properties.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VideoScalers {
    pub scale: &'static str,
    pub cscale: &'static str,
    pub dscale: &'static str,
    pub dither: bool,
    pub correct_downscaling: bool,
    pub linear_downscaling: bool,
}

impl VideoScalers {
    /// mpv `(option, value)` pairs for these scalers, in a stable order.
    pub fn to_options(self) -> [(&'static str, &'static str); 6] {
        let yn = |b| if b { "yes" } else { "no" };
        [
            ("scale", self.scale),
            ("cscale", self.cscale),
            ("dscale", self.dscale),
            ("dither-depth", if self.dither { "auto" } else { "no" }),
            ("correct-downscaling", yn(self.correct_downscaling)),
            ("linear-downscaling", yn(self.linear_downscaling)),
        ]
    }
}

/// Choose the video scalers for a wallpaper.
///
/// Power saving trades image sharpness for GPU-render load — the *right* lever,
/// because the load that pegs weak Intel GPUs for a video wallpaper is
/// Render/3D (per-frame shading), not decode. Our quality defaults (spline36 /
/// lanczos with linear-light downscaling + dithering) are several texture
/// samples and extra passes per pixel; `bilinear` with no extra passes is a
/// fraction of that. It can only reduce or match GPU work, never increase it —
/// unlike the 1.1.32 `fps` filter, which forced frames off the GPU.
///
/// Rotation safety: a *custom* chroma scaler on rotated video corrupts chroma
/// into a green cast (see the note in `mpv/player.rs`). `cscale` is therefore
/// only ever non-`bilinear` in `Full` on unrotated video; every cheaper level,
/// and all rotated video, uses `bilinear` chroma — mpv's default, which is safe.
pub fn video_scalers(scaling: Scaling, power: PowerSaving, rotated: bool) -> VideoScalers {
    match power {
        PowerSaving::Full => {
            let hi = matches!(scaling, Scaling::High);
            let luma = if hi { "lanczos" } else { "spline36" };
            VideoScalers {
                scale: luma,
                cscale: if rotated { "bilinear" } else { luma },
                dscale: if hi { "lanczos" } else { "mitchell" },
                dither: true,
                correct_downscaling: true,
                linear_downscaling: true,
            }
        }
        // Cheap luma, drop the expensive linear-light downscaling passes; keep
        // a decent downscale filter and dithering so it isn't ugly.
        PowerSaving::Reduced => VideoScalers {
            scale: "bilinear",
            cscale: "bilinear",
            dscale: "mitchell",
            dither: true,
            correct_downscaling: false,
            linear_downscaling: false,
        },
        // Cheapest path mpv offers: bilinear everywhere, no dither pass.
        PowerSaving::Minimum => VideoScalers {
            scale: "bilinear",
            cscale: "bilinear",
            dscale: "bilinear",
            dither: false,
            correct_downscaling: false,
            linear_downscaling: false,
        },
    }
}

// ─── GPU detection + hardware-decoder choice ─────────────────────────────────

/// PCI vendor id of Intel GPUs, as written in `/sys/class/drm/card*/device/vendor`.
pub const PCI_VENDOR_INTEL: &str = "0x8086";
/// PCI vendor id of NVIDIA GPUs.
pub const PCI_VENDOR_NVIDIA: &str = "0x10de";
/// PCI vendor id of AMD/ATI GPUs.
pub const PCI_VENDOR_AMD: &str = "0x1002";

/// Which GPU vendors the machine has. Hybrid laptops set more than one flag.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct GpuVendors {
    pub intel: bool,
    pub nvidia: bool,
    pub amd: bool,
}

impl GpuVendors {
    /// Classify raw sysfs `vendor` file contents. Pure so it is unit-testable;
    /// tolerant of the trailing newline sysfs writes and of case, and silently
    /// ignores vendors we don't special-case (virtio, vmware, …).
    pub fn from_vendor_ids<I, S>(ids: I) -> GpuVendors
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let mut v = GpuVendors::default();
        for id in ids {
            match id.as_ref().trim().to_ascii_lowercase().as_str() {
                PCI_VENDOR_INTEL => v.intel = true,
                PCI_VENDOR_NVIDIA => v.nvidia = true,
                PCI_VENDOR_AMD => v.amd = true,
                _ => {}
            }
        }
        v
    }

    /// Scan `<drm_root>/card*/device/vendor` (normally `/sys/class/drm`).
    /// Connector entries like `card0-eDP-1` also match the prefix; they either
    /// lack a readable `device/vendor` or name their card's vendor, so they are
    /// harmless (flags, not counts). Unreadable root → no vendors.
    pub fn scan(drm_root: &std::path::Path) -> GpuVendors {
        let Ok(dir) = std::fs::read_dir(drm_root) else {
            return GpuVendors::default();
        };
        GpuVendors::from_vendor_ids(dir.flatten().filter_map(|entry| {
            if !entry.file_name().to_string_lossy().starts_with("card") {
                return None;
            }
            std::fs::read_to_string(entry.path().join("device/vendor")).ok()
        }))
    }

    /// Short human list for logs, e.g. `"intel+nvidia"` (`"none"` if empty).
    pub fn describe(self) -> String {
        let names: Vec<&str> = [
            (self.intel, "intel"),
            (self.nvidia, "nvidia"),
            (self.amd, "amd"),
        ]
        .into_iter()
        .filter_map(|(on, n)| on.then_some(n))
        .collect();
        if names.is_empty() {
            "none".into()
        } else {
            names.join("+")
        }
    }
}

/// GPU vendors of this machine, scanned from sysfs once and cached — GPUs do
/// not appear or vanish while the daemon runs, and both renderers ask on every
/// spawn / rotation change. The first call logs the result at info level.
pub fn gpu_vendors() -> GpuVendors {
    static CACHE: std::sync::OnceLock<GpuVendors> = std::sync::OnceLock::new();
    *CACHE.get_or_init(|| {
        let v = GpuVendors::scan(std::path::Path::new("/sys/class/drm"));
        log::info!("GPU vendors detected: {}", v.describe());
        v
    })
}

/// Choose mpv's `hwdec` value. Pure: callers supply the detection result and
/// the `FRESCO_HWDEC` value (see [`hwdec`] for the wrapper that reads both).
///
/// * `env_override` — `FRESCO_HWDEC`, if set and non-empty, is returned
///   verbatim. It's a diagnostic lever: a reporter can try `nvdec`,
///   `nvdec-copy`, `vaapi` or `no` without a rebuild.
/// * NVIDIA present — try NVDEC first. On hybrid Intel+NVIDIA laptops `vo=gpu`
///   renders on the NVIDIA GL context, and `auto-safe` alone lands on
///   `vaapi-copy` (decode on the iGPU → read back to RAM → re-upload to NVIDIA),
///   which is what cost a 1440p30 wallpaper ~25% CPU on an MX130. NVDEC
///   surfaces interop directly with that GL context. The fallbacks keep
///   NVIDIA-with-broken-CUDA setups decoding in hardware.
/// * Rotated video always stays on a copy-back mode: native hw surfaces +
///   `video-rotate` corrupt chroma on some driver stacks (see mpv/player.rs).
///   `nvdec-copy` still decodes on the GPU; only the upload path changes.
///
/// Every value is an mpv comma-separated priority list, valid as-is both via
/// libmpv/IPC property sets and on an mpv config-file line (`key=value`, where
/// the value runs to end of line — see `build_mpv_opts` in mpvpaper.rs).
pub fn select_hwdec(nvidia: bool, rotated: bool, env_override: Option<&str>) -> String {
    if let Some(v) = env_override.map(str::trim).filter(|v| !v.is_empty()) {
        return v.to_string();
    }
    match (nvidia, rotated) {
        (true, false) => "nvdec,vaapi,auto-safe",
        (true, true) => "nvdec-copy,auto-copy",
        (false, false) => "auto-safe",
        (false, true) => "auto-copy",
    }
    .to_string()
}

/// The `hwdec` value for this machine: cached GPU detection + `FRESCO_HWDEC`.
/// The chosen values are logged once (per rotation state) at info level so a
/// bug report's log shows what we asked mpv for, next to what it actually
/// picked (`hwdec-current`, surfaced in the status badge).
pub fn hwdec(rotated: bool) -> String {
    hwdec_logged(rotated)
}

/// Fresco's per-user state directory (`<state>/fresco`). Does not create it.
pub fn state_dir() -> PathBuf {
    dirs::state_dir()
        .or_else(dirs::data_local_dir)
        .unwrap_or_else(std::env::temp_dir)
        .join("fresco")
}

/// Where mpv should write its own log for renderer `tag`, when `FRESCO_MPV_LOG`
/// is set (to anything but empty or `0`). Off by default: the file is verbose.
///
/// It exists for decoder reports. The badge says which decoder mpv ended up
/// on, but not why it skipped the ones before it in the `hwdec` list — a
/// missing CUDA library, a libmpv built without NVDEC, an interop the GL
/// context can't do. mpv only says that in its own log, which the embedded
/// X11 renderer otherwise never writes anywhere.
pub fn mpv_log_file(tag: &str) -> Option<std::path::PathBuf> {
    let on = std::env::var("FRESCO_MPV_LOG").ok()?;
    if matches!(on.trim(), "" | "0") {
        return None;
    }
    let dir = dirs::state_dir()
        .or_else(dirs::data_local_dir)?
        .join("fresco");
    std::fs::create_dir_all(&dir).ok()?;
    let safe: String = tag
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    Some(dir.join(format!("mpv-{safe}.log")))
}

fn hwdec_logged(rotated: bool) -> String {
    let env = std::env::var("FRESCO_HWDEC").ok();
    let choice = select_hwdec(gpu_vendors().nvidia, rotated, env.as_deref());
    static LOGGED: [std::sync::Once; 2] = [std::sync::Once::new(), std::sync::Once::new()];
    LOGGED[rotated as usize].call_once(|| {
        let src = if env.as_deref().is_some_and(|e| !e.trim().is_empty()) {
            " (FRESCO_HWDEC override)"
        } else {
            ""
        };
        log::info!(
            "hwdec for {} video: {choice}{src}",
            if rotated { "rotated" } else { "unrotated" }
        );
    });
    choice
}

/// How Fresco deals with Deepin DDE's covering desktop window (issue #2).
/// `Auto` probes the desktop window's visual depth and picks for itself;
/// `Transparent` forces the DBus transparent-wallpaper strategy; `Restack`
/// forces stacking our windows above DDE's desktop (icons may be hidden);
/// `Mirror` (experimental, opt-in) does the same and then copies DDE's icons
/// onto the wallpaper so they stay visible (`daemon::caja_mirror`).
/// The `FRESCO_DDE_MODE` env var overrides this key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum DdeMode {
    #[default]
    Auto,
    Transparent,
    Restack,
    Mirror,
}

/// Light/dark preference. `System` follows the desktop's color scheme.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum ThemeMode {
    #[default]
    System,
    Light,
    Dark,
}

/// Accent color applied across the UI (works in both light and dark).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Accent {
    #[default]
    Blue,
    Teal,
    Green,
    Amber,
    Coral,
    Graphite,
}

/// Normalized crop rectangle (all values in 0.0..=1.0, relative to source).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Crop {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl Crop {
    /// Convert this crop rect to mpv `(video-zoom, video-pan-x, video-pan-y)`.
    /// Uses VO-side zoom/pan so hardware decode stays zero-copy (never `vf=crop`).
    /// The daemon sets these as mpv properties.
    pub fn to_mpv_zoom_pan(&self) -> (f64, f64, f64) {
        // video-zoom = log2(1/w): zoom so crop.w of the source fills the screen width.
        let zoom = (1.0_f64 / self.w).log2();
        let cx = self.x + self.w / 2.0;
        let cy = self.y + self.h / 2.0;
        // mpv pan is in post-zoom display units: (0.5 - center) / size.
        let pan_x = (0.5 - cx) / self.w;
        let pan_y = (0.5 - cy) / self.h;
        (zoom, pan_x, pan_y)
    }

    /// Clamp to sane bounds; returns None if the rect is degenerate.
    pub fn sanitized(self) -> Option<Crop> {
        let w = self.w.clamp(0.01, 1.0);
        let h = self.h.clamp(0.01, 1.0);
        let x = self.x.clamp(0.0, 1.0 - w);
        let y = self.y.clamp(0.0, 1.0 - h);
        if w < 1.0 || h < 1.0 {
            Some(Crop { x, y, w, h })
        } else {
            None // full-frame crop == no crop
        }
    }
}

/// Transition effect played when the wallpaper changes.
///
/// Applies to a slideshow advancing to its next image **and** to a change of
/// wallpaper generally, video included. It used to be images only — not because
/// video was hard, but because the state machine driving it lived inside
/// `Slideshow`. Every effect here is a property change on the one running
/// player (`gamma`, `video-zoom`, `video-pan-*`, a filter), so none of them
/// needs a second decoder and none of them costs anything once it has finished.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Transition {
    #[default]
    None,
    /// Dip through black. Historically distinct from [`Transition::Fade`] only
    /// in taking more steps — mpv cannot cross-dissolve two files from one
    /// decoder, so this has never been a true dissolve despite the name.
    ///
    /// Deprecated in the UI as of 1.2: the picker offers one honest "fade
    /// through black" row, and `Config::migrate` rewrites a stored
    /// `"crossfade"` to [`Transition::Fade`]. The variant stays so every
    /// `transition = "crossfade"` already on disk keeps deserialising, and the
    /// daemon keeps playing it for anyone who hand-writes it back.
    Crossfade,
    Fade,
    Slide,
    KenBurns,
    /// Punch in on the outgoing frame, settle out on the incoming one.
    Zoom,
    /// Defocus out and back in, via a gaussian blur filter. The one effect here
    /// that costs anything while it runs, and the reason it is opt-in.
    Blur,
    /// Old wallpaper is wiped away from left to right by the new one.
    Wipe,
    /// The new wallpaper opens outward from a circle at the centre.
    Grow,
    /// The old wallpaper closes into a circle at the centre, revealing the new one.
    Outer,
    /// A true cross-dissolve: the old and new wallpapers blend pixel by pixel.
    Dissolve,
}

/// A set of images cycled on a timer. Either a `folder` (all images inside) or
/// an explicit `paths` list of hand-picked images.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Slideshow {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<PathBuf>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub paths: Vec<PathBuf>,
    #[serde(default = "default_interval")]
    pub interval_s: u64,
    /// Also scan the `folder`'s subfolders (depth-bounded; see
    /// `media::MAX_SCAN_DEPTH`). The GUI's "Include subfolders" choice used to
    /// apply only to importing files one by one: the daemon's folder scan was
    /// always flat, so a slideshow made from a folder of subfolders was empty.
    /// Absent in older configs, which stay flat.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub recursive: bool,
    /// Where the transition used to live, back when only slideshows had one.
    /// Superseded by [`Wallpaper::transition`], which applies to any wallpaper
    /// change; `Config::migrate` lifts this up into it. Still parsed, still
    /// written in step with the wallpaper-level value, so a config saved by
    /// this version keeps working on an older daemon.
    #[serde(default)]
    pub transition: Transition,
}

fn default_interval() -> u64 {
    30
}

/// Time-of-day wallpaper schedule (ROADMAP 3.3). Evaluated by the daemon (the
/// always-running process); the engine itself is a pure function in
/// `crate::schedule` so it stays unit-testable and platform-neutral.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Schedule {
    #[serde(default)]
    pub mode: ScheduleMode,
    /// daynight/solar: what plays during the day / night.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub day: Option<Wallpaper>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub night: Option<Wallpaper>,
    /// daynight/solar (#130): optional pool per slot. While the slot is active
    /// the daemon shows a random file from it, kept until the slot changes;
    /// `day`/`night` are the fallback when the pool is empty.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub day_source: Option<CycleSource>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub night_source: Option<CycleSource>,
    /// daynight: manual switch times, "HH:MM" 24h local.
    #[serde(default = "default_day_start")]
    pub day_start: String,
    #[serde(default = "default_night_start")]
    pub night_start: String,
    /// solar: manual coordinates (no geoclue — privacy + dependency weight).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lat: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lon: Option<f64>,
    /// times: arbitrary slots; the latest slot at or before now wins (wrapping
    /// past midnight to the previous day's last slot).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub at: Vec<TimeSlot>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum ScheduleMode {
    #[default]
    Daynight,
    Times,
    Solar,
}

/// One "from this local time, show this wallpaper" rule.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TimeSlot {
    /// "HH:MM", 24h local wall clock.
    pub time: String,
    pub wallpaper: Wallpaper,
}

fn default_day_start() -> String {
    "07:00".into()
}

fn default_night_start() -> String {
    "19:00".into()
}

/// Things drawn *on top of* the wallpaper (WIDGETS_ROADMAP W1). Absent from
/// `config.toml` until the user turns something on — the same shape as
/// [`Config::browser_wallpaper`] and [`Config::schedule`], so every config
/// written by an earlier Fresco keeps parsing untouched and no one who never
/// asks for widgets ever sees the key.
///
/// A block rather than loose `lyrics_*` keys on [`Config`] because lyrics is
/// the first widget, not the only planned one; the clock and visualiser land
/// beside it here rather than spraying another dozen top-level keys.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct Widgets {
    /// Now-playing / synced-lyrics overlay — the only widget in v1.
    #[serde(default)]
    pub lyrics: Lyrics,
    /// Wall-clock overlay; see [`Clock`].
    #[serde(default)]
    pub clock: Clock,
    /// Audio spectrum overlay; see [`Visualizer`]. The only widget that listens
    /// to the machine's sound, and the only one that redraws continuously.
    #[serde(default)]
    pub visualizer: Visualizer,
    /// Spinning album-art disc; see [`Disc`].
    #[serde(default)]
    pub disc: Disc,
    /// Several time zones as text-only digital times; see [`WorldClock`].
    #[serde(default)]
    pub world_clock: WorldClock,
    /// Which output the widgets are drawn on, by RandR/wl-output connector name
    /// (e.g. "DP-1"). `None` = **every** output.
    ///
    /// This lives on the widgets block and *not* on [`Wallpaper`] deliberately:
    /// a [`Wallpaper`] describes a piece of media and is reused verbatim as a
    /// per-monitor override value in [`Config::monitors`] — it is already keyed
    /// *by* connector there, so a `monitor` field inside it would be either
    /// redundant or contradictory. "Which screen" is a property of the widget
    /// layer, which has exactly one instance.
    ///
    /// Every output by default. The first cut drew on one screen, reasoning that
    /// a mirrored lyric is triple the libass work for no extra information —
    /// but the wallpaper itself is on every screen, so a widget on one reads as
    /// half-broken rather than as a saving. Naming a connector here is the way
    /// back to a single screen, and to that saving.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub monitor: Option<String>,
    /// Which palette every widget card is drawn in. See [`WidgetTheme`].
    ///
    /// One key for the whole layer and not one per widget: four cards on one
    /// wallpaper, half of them dark glass and half light, is not a system.
    #[serde(default)]
    pub theme: WidgetTheme,
}

/// The palette the on-wallpaper widgets are drawn in.
///
/// TOML spellings are the variant names lowercased: `"auto"`, `"light"`,
/// `"dark"`.
///
/// # What `Auto` resolves to, and why it is not [`Config::theme_mode`]
///
/// **`Auto` is dark.** Not "follow the desktop", not "follow the app theme" —
/// dark, always, unless the user says otherwise.
///
/// [`Config::theme_mode`] describes the *app's own chrome*, which is a window
/// with a known background. A widget is drawn on **someone's wallpaper**, and
/// the desktop's light/dark preference carries no information at all about what
/// is behind it: a light desktop theme over a dark photo is completely ordinary,
/// and following it would flip the widget's legibility on a signal unrelated to
/// the thing it has to stay legible against. The daemon has never read
/// `theme_mode` and this is not the key to start with.
///
/// The contrast model itself points the same way. `widgetkit`'s dark palette is
/// fitted against a **white** worst-case backdrop and its light palette against
/// a black one — and of the two, "a dark card over a bright wallpaper" is the
/// case every alpha in the spec was chosen for. Dark also costs less: the dark
/// shadow bleed is 52 lu against light's 84, which at 4K is 104 device pixels of
/// buffer per side instead of 168, and three of the six light accents fail AA on
/// a bare light card where none of the dark ones do.
///
/// So `Light` is a deliberate opt-in for someone whose wallpapers are
/// consistently bright, and it is the only way to get it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum WidgetTheme {
    /// Resolve for the user — which today, and for the reasons above, means
    /// [`WidgetTheme::Dark`].
    #[default]
    Auto,
    /// Translucent near-white cards with near-black ink.
    Light,
    /// Translucent near-black cards with white ink.
    Dark,
}

/// Synced-lyric overlay settings.
///
/// Lyrics are looked up **locally first** — a `.lrc` sidecar next to the audio
/// file, or a match inside [`Lyrics::folder`] — and only then online, from
/// LRCLIB, cached per-user under the XDG cache dir. Local-only was the original
/// design because it carries zero licensing exposure, but almost nobody
/// streaming from a browser has `.lrc` files on disk, so it showed nothing for
/// most people. There is deliberately no key for the online source: enabling
/// the widget enables the lookup, and a cache miss sends the track title and
/// artist to a third party. Fresco neither hosts nor licenses lyric content —
/// it fetches on demand and never bundles or redistributes a corpus.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Lyrics {
    /// Master switch. **False by default**, and that is a product decision, not
    /// an oversight: an overlay that appears unasked on someone's desktop is a
    /// bug report, and the roadmap's power budget only holds because nothing is
    /// created — no MPRIS watcher, no overlay, no wakeups — until this is true.
    #[serde(default)]
    pub enabled: bool,
    /// Visual preset. Presets rather than a pile of font/colour/shadow knobs:
    /// a small opinionated set is what makes this feel designed instead of
    /// configurable.
    #[serde(default)]
    pub style: LyricStylePreset,
    /// Where on the screen the lyric sits (9-point grid).
    #[serde(default)]
    pub anchor: LyricAnchor,
    /// Distance in pixels from the anchored screen edge(s). Keeps the text off
    /// panels, docks and rounded corners, which every desktop places differently.
    #[serde(default = "default_lyric_margin")]
    pub margin_px: u32,
    /// Lyric type size in points. Sized to be readable from across a room while
    /// still fitting a long line on a 1080p screen.
    #[serde(default = "default_lyric_font_size")]
    pub font_size_pt: u32,
    /// Tint the lyric with the app accent ([`Config::accent`]) so the overlay
    /// matches the rest of Fresco. Set false to let [`Lyrics::colour`], or the
    /// preset's own colour, stand — some wallpapers fight an accent.
    ///
    /// **Wins over [`Lyrics::colour`]**: while this is on the accent is the
    /// fill and the colour key is ignored, which is what the GUI says by
    /// grinding the colour row out when the switch is on.
    #[serde(default = "default_true")]
    pub accent_follow: bool,
    /// Lyric fill colour as `#RRGGBB`, used only when `accent_follow` is off.
    ///
    /// Absent by default, and absent means *the preset chooses* — Karaoke's
    /// amber, Card's near-black ink, white for the rest. That is the difference
    /// between an option and a regression: a plain `String` default would have
    /// repainted every existing accent-free Karaoke lyric white the moment this
    /// key shipped. Set it and it overrides the preset's fill; clear it and the
    /// preset has its colour back. The outline is not exposed: it is what keeps
    /// the text legible over arbitrary video, not decoration.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "de_opt_hex_colour"
    )]
    pub colour: Option<String>,
    /// Also show the upcoming line, dimmed. Off by default: two lines is twice
    /// the desktop covered, and it only helps if you are singing along.
    #[serde(default)]
    pub show_next_line: bool,
    /// Show the track title and artist alongside the lyric line.
    ///
    /// Off by default, and deliberately a choice rather than something Fresco
    /// decides: the lyric line is what people turn this widget on for, and a
    /// title/artist block is a second, permanent piece of furniture on the
    /// wallpaper — it is there between songs and during instrumentals, where
    /// the lyric line is not. Plenty of people already have that readout in a
    /// panel applet or on the player itself and do not want a third copy of it.
    /// Plenty of others want the wallpaper to be the now-playing display. Both
    /// are right, so it is a switch, and the quieter of the two is the default.
    ///
    /// Costs no extra wakeups: the title changes when the track does, which is
    /// an MPRIS event the widget is already listening for.
    #[serde(default)]
    pub show_track_info: bool,
    /// Global sync correction in milliseconds, added to every `.lrc` timestamp.
    /// Positive = show each line later.
    ///
    /// Every lyrics tool needs this knob because the error is in the *data*:
    /// `.lrc` files are hand-timed by strangers, some against a different
    /// master or a version with a longer intro, so a file can sit a second off
    /// no matter how exact our own clock is. Player and pipeline latency add to
    /// it. Cheaper to expose one slider than to pretend the timestamps are true.
    #[serde(default)]
    pub offset_ms: i32,
    /// Optional folder searched for `.lrc` sidecars when none sits next to the
    /// audio file — for libraries where lyrics are kept apart from the music,
    /// or where the music lives somewhere Fresco cannot write.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<PathBuf>,
}

fn default_lyric_margin() -> u32 {
    48
}

fn default_lyric_font_size() -> u32 {
    28
}

impl Default for Lyrics {
    fn default() -> Self {
        Lyrics {
            enabled: false,
            style: LyricStylePreset::default(),
            anchor: LyricAnchor::default(),
            margin_px: default_lyric_margin(),
            font_size_pt: default_lyric_font_size(),
            accent_follow: true,
            colour: None,
            show_next_line: false,
            show_track_info: false,
            offset_ms: 0,
            folder: None,
        }
    }
}

/// The look of the lyric overlay. Each preset fixes font weight, colour,
/// outline and emphasis together, so the user picks a *feeling* instead of
/// assembling one out of a dozen fields that mostly combine into something ugly.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum LyricStylePreset {
    /// One quiet line, no decoration. The default, because a wallpaper widget
    /// should be noticed only when you look for it.
    #[default]
    Minimal,
    /// Bold and high-contrast, sized for singing along.
    Karaoke,
    /// Outlined film-subtitle look — the most legible over busy video.
    Subtitle,
    /// The line inside a soft rounded panel, so it stays readable even where
    /// the wallpaper behind it is bright.
    Card,
}

/// Nine-point placement grid for the lyric overlay. Anchors rather than raw
/// coordinates: an anchor stays correct when the resolution, orientation or
/// output changes, where a pixel position quietly ends up off-screen.
///
/// TOML spellings are the variant names lowercased with no separator —
/// `"topleft"`, `"midcenter"`, `"bottomcenter"` — matching how
/// [`Transition::KenBurns`] already serialises as `"kenburns"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum LyricAnchor {
    TopLeft,
    TopCenter,
    TopRight,
    MidLeft,
    MidCenter,
    MidRight,
    BottomLeft,
    /// The default: where subtitles have always gone, and the strip of desktop
    /// least likely to be hidden by a window or covered in icons.
    #[default]
    BottomCenter,
    BottomRight,
}

/// Wall-clock overlay settings.
///
/// Deliberately a *mirror* of [`crate::clock::ClockStyle`] rather than that type
/// re-exported: `config` is the stable, hand-audited public shape of
/// `config.toml` and must not inherit fields — or renames — from a renderer that
/// is free to change. The daemon owns the one small mapping between the two, and
/// pays for it by being the only place that has to change when the renderer
/// grows a knob we do not want to promise users forever. Two fields of
/// `ClockStyle` are intentionally absent here: `colour` (the general fill is a
/// theming decision Fresco makes from [`Config::accent`], not a text field to
/// mistype — the opt-in `number_colour`/`dot_colour` below are the
/// exception) and anything not listed below.
///
/// The clock does *not* need MPRIS, a network, or anything playing — unlike
/// [`Lyrics`] it always has something to draw. That makes the power discipline
/// below the only thing standing between this widget and a permanently busy
/// desktop, which is why `show_seconds` gets a paragraph of its own.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Clock {
    /// Master switch. **False by default**, for the same reason [`Lyrics`] is:
    /// a widget that appears on someone's wallpaper without being asked for is
    /// a bug report, not a feature announcement. Nothing is created — no timer,
    /// no overlay, no wakeups — until this is true.
    #[serde(default)]
    pub enabled: bool,
    /// Which look to draw. Presets rather than a pile of font/weight/tracking
    /// knobs, on the same bargain [`LyricStylePreset`] makes.
    #[serde(default)]
    pub theme: ClockThemeCfg,
    /// Where on the screen the clock sits (the same 9-point grid as the lyric
    /// overlay — one placement vocabulary for every widget, so "top right"
    /// means the same thing and is spelled the same way everywhere).
    ///
    /// Defaults to [`LyricAnchor::TopRight`]: desktop icons start at the
    /// *top-left* on every desktop Fresco supports, panels and docks own the
    /// bottom edge, and lyrics already default to bottom-centre — so this is
    /// the corner where both widgets can be on at once without either being
    /// covered.
    #[serde(default = "default_clock_anchor")]
    pub anchor: LyricAnchor,
    /// Size of the time line in points. Much larger than the lyric default: a
    /// clock is read at a glance from across the room, where a lyric is read
    /// deliberately. Roughly 6% of the height of a 1080p screen.
    #[serde(default = "default_clock_font_size")]
    pub font_size_pt: u32,
    /// Distance in pixels from the anchored screen edge(s). Keeps the digits
    /// off panels, docks and rounded corners, which every desktop places
    /// differently.
    #[serde(default = "default_clock_margin")]
    pub margin_px: u32,
    /// Show seconds. **Off by default, and that is a power decision.**
    ///
    /// A clock without seconds changes its text once a minute, so the widget
    /// layer sleeps until the top of the next minute and the machine records no
    /// wakeups attributable to Fresco. Turning seconds on makes the text change
    /// every second: one redraw a minute becomes sixty, a **60× increase in
    /// wakeups and composite passes** for the whole widget layer, permanently,
    /// on an idle desktop (WIDGETS_ROADMAP "Power model": the clock is budgeted
    /// at 1/minute, and 1 Hz *only if seconds are enabled*). That is a real
    /// cost on a fanless laptop and it buys a digit pair few people look at, so
    /// it is opt-in — never a default, and never enabled on the user's behalf.
    ///
    /// [`ClockThemeCfg::Wordy`] ignores this: there is no way to say "and
    /// seventeen seconds", so the renderer drops it and keeps the cheap tick.
    #[serde(default)]
    pub show_seconds: bool,
    /// Show the date under the time. Off by default — the date is a second line
    /// of desktop covered for something most people can already see in their
    /// panel clock.
    ///
    /// Two themes overrule this on purpose: [`ClockThemeCfg::Stacked`] *is*
    /// "time with the date beneath it" and always shows it, and
    /// [`ClockThemeCfg::Minimal`] is defined as time only and never does. Both
    /// are free — the date changes at midnight either way.
    #[serde(default)]
    pub show_date: bool,
    /// 24-hour clock. **On by default**, for three reasons that all point the
    /// same way: `HH:MM` is unambiguous without a meridiem suffix, it is a
    /// fixed width so a right-anchored overlay does not shift as 09:59 becomes
    /// 10:00, and the rest of the config already speaks it ([`Schedule::day_start`]
    /// is 24-hour `HH:MM`).
    #[serde(default = "default_true")]
    pub use_24h: bool,
    /// Draw the clock in the app accent ([`Config::accent`]) so the overlay
    /// matches the rest of Fresco. On by default, matching [`Lyrics::accent_follow`];
    /// set false to get plain white, which some wallpapers need.
    #[serde(default = "default_true")]
    pub accent_follow: bool,
    /// Colour of the hero digits as `#RRGGBB`. Absent means the theme's own
    /// ink, so a config written before this key renders the same. When set it
    /// wins over `accent_follow`.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "de_opt_hex_colour"
    )]
    pub number_colour: Option<String>,
    /// NOS only: colour of the lit ring dots and the caption's legend dot as
    /// `#RRGGBB`. Absent means the theme's NOS red; the unlit dots never change.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "de_opt_hex_colour"
    )]
    pub dot_colour: Option<String>,
    /// 0 (invisible) to 255 (solid) for the whole card, shadow included. Solid
    /// by default; the card is faded as one object, as [`Disc::opacity`] is.
    #[serde(default = "default_clock_opacity")]
    pub opacity: u8,
    /// Show the "time left today" line. On by default; off drops the row (on
    /// NOS, the ring's caption, so the ring is left unlabelled).
    #[serde(default = "default_true")]
    pub show_day_left: bool,
}

fn default_clock_opacity() -> u8 {
    255
}

fn default_clock_anchor() -> LyricAnchor {
    LyricAnchor::TopRight
}

fn default_clock_font_size() -> u32 {
    64
}

fn default_clock_margin() -> u32 {
    56
}

impl Default for Clock {
    fn default() -> Self {
        Clock {
            enabled: false,
            theme: ClockThemeCfg::default(),
            anchor: default_clock_anchor(),
            font_size_pt: default_clock_font_size(),
            margin_px: default_clock_margin(),
            show_seconds: false,
            show_date: false,
            use_24h: true,
            accent_follow: true,
            number_colour: None,
            dot_colour: None,
            opacity: default_clock_opacity(),
            show_day_left: true,
        }
    }
}

/// The look of the clock overlay — the config-file spelling of
/// [`crate::clock::ClockTheme`], variant for variant.
///
/// TOML spellings are the variant names lowercased: `"digital"`, `"minimal"`,
/// `"segment"`, `"stacked"`, `"wordy"`, matching how [`LyricStylePreset`]
/// already serialises.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum ClockThemeCfg {
    /// Clean, large, bold `HH:MM`. A clock should read at a glance and then be
    /// forgotten.
    Digital,
    /// Thin, small, wide-set and lower case. Time only — no date, ever.
    Minimal,
    /// Seven-segment LED feel: monospace, heavy tracking, and a glow.
    Segment,
    /// Big time with the date stacked beneath it. The date is the theme, so it
    /// is shown whatever [`Clock::show_date`] says.
    Stacked,
    /// The time spelled out — "half past ten". Rounded to the nearest five
    /// minutes, because that is how people say it, and consequently the one
    /// theme that cannot show seconds.
    Wordy,
    /// A rounded card carrying the digital time, weekday and date, with an
    /// analog face drawn beneath them. The most decorative theme and the most
    /// drawing work per repaint — it is a vector card, ticks and hands, not
    /// just text — so it costs more than the others at the same cadence.
    Card,
    /// **NOS** — a near-square squircle with dot-matrix numerals and a ring of
    /// discrete dots carrying the day's progress. Monochrome plus one red,
    /// flat, sparse.
    ///
    /// A *theme* and not a palette, deliberately. [`Widgets::theme`] decides
    /// light or dark for the whole widget layer and NOS renders in both;
    /// putting a form language into the palette key would have made "dark" and
    /// "NOS" mutually exclusive, which they are not, and would have applied one
    /// widget's look to the other three. It also does not replace the existing
    /// looks: an upgrade that repainted every user's clock into a new shape is
    /// not a design decision, it is an unrequested change to someone's desktop.
    ///
    /// It is the default, and one of the two themes the picker offers: the
    /// other six are being reworked, and offering looks that are mid-rework
    /// would ship a picker whose entries disagree with each other. The renderer
    /// still carries them all — see `clock::ClockTheme::ALL` — so restoring one
    /// is a line in `CLOCK_THEMES_SHOWN`, not a re-implementation.
    #[default]
    Nos,
    /// **Lock screen** — the date above a large, centred time, with no card,
    /// the way a phone or laptop lock screen shows it. The date is part of the
    /// look, so it is shown whatever [`Clock::show_date`] says. Spelled
    /// `"lockscreen"` in `config.toml`, the label with its space removed.
    #[serde(rename = "lockscreen")]
    Lock,
}

/// Audio-spectrum overlay settings.
///
/// Two costs are stated here rather than buried, because both are real and
/// neither is a matter of taste.
///
/// **It captures your system audio output.** The visualiser has no way to know
/// what the music looks like without listening to it: the daemon opens a
/// monitor source on PipeWire or PulseAudio and reads the mix your speakers are
/// playing — every application's sound, not just the music player's. That is a
/// genuine privacy surface, and it is a different one from [`Lyrics`], which
/// only ever asks MPRIS for a track title. Nothing is analysed, stored or sent
/// anywhere — the samples become bar heights and are dropped — but a capture
/// stream is a capture stream, and some desktops will show a recording
/// indicator while one is open. So this is [`Visualizer::enabled`]-gated,
/// **false by default**, and nothing opens a capture device until a person
/// deliberately turns it on. It is never enabled on the user's behalf, and no
/// migration will ever turn it on for an existing config.
///
/// **It is the one widget that legitimately redraws continuously.** Lyrics
/// repaint when the line changes — a handful of times a minute — and the clock
/// repaints once a minute unless [`Clock::show_seconds`] is set. The visualiser
/// has to repaint every frame while sound is playing, because a spectrum that
/// updates at 1 Hz is not a spectrum. That is tens of composite passes a second
/// for as long as the music runs, and it is the most expensive thing the widget
/// layer can be asked to do. It costs meaningfully more power than the other
/// widgets; on a fanless laptop it is the difference between an idle machine
/// and a warm one. The daemon stops pushing frames when the audio is silent, so
/// the bill is only paid while something is actually playing — but while it is
/// playing, it is paid in full.
///
/// The fields below mirror `crate::visualizer::VisualStyleCfg` rather than
/// re-exporting it, on exactly the bargain [`Clock`] documents: this module is
/// the hand-audited public shape of `config.toml` and must not inherit renames
/// from a renderer that is free to change. One of that struct's fields is
/// deliberately absent — `gap_px`, because the spacing between bars is part of
/// what makes each style look like itself and nothing good comes of letting it
/// be set to zero.
///
/// # Colour
///
/// Three keys, and one rule between them. [`Visualizer::accent_follow`] wins:
/// while it is on, the spectrum is drawn in [`Config::accent`] and
/// [`Visualizer::colour`] is ignored (the GUI greys it out to say so). With it
/// off, `colour` is the fill. [`Visualizer::gradient`] then decides whether
/// that fill is flat or the near end of a ramp to
/// [`Visualizer::colour_end`] — see [`GradientMode`], and note that the ramp's
/// near end is whichever of accent/`colour` is in force, so the two settings
/// compose instead of contradicting.
///
/// An unreadable hex in any of them falls back to white on the way in rather
/// than reaching the renderer: `config.toml` is hand-editable, and a malformed
/// colour must cost the tint and never the overlay.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Visualizer {
    /// Master switch. **False by default** — see the type docs: turning this on
    /// is what opens an audio capture stream and starts the continuous redraw.
    /// Neither happens until it is true.
    #[serde(default)]
    pub enabled: bool,
    /// Which silhouette to draw.
    #[serde(default)]
    pub style: VisualizerStyleCfg,
    /// Where on the screen the visualiser box sits (the same 9-point grid as
    /// every other widget — one placement vocabulary, spelled one way).
    ///
    /// Defaults to [`LyricAnchor::BottomCenter`], matching the renderer's own
    /// default: a spectrum reads as a floor the sound stands on, which only
    /// works along the bottom edge.
    #[serde(default)]
    pub anchor: LyricAnchor,
    /// Box width as a percentage of the screen width. A percentage and not
    /// pixels because this is the axis people think about proportionally
    /// ("about half the screen"), and because it stays right on an ultrawide.
    #[serde(default = "default_visualizer_width_pct")]
    pub width_pct: u32,
    /// Box height in pixels at 1080p, scaled with the screen.
    #[serde(default = "default_visualizer_height_px")]
    pub height_px: u32,
    /// Distance in pixels from the anchored screen edge(s). Ignored on
    /// whichever axis the anchor is centred, exactly as in the lyric widget.
    #[serde(default = "default_visualizer_margin_px")]
    pub margin_px: u32,
    /// How many frequency bands the spectrum is split into — the number of bars,
    /// dots or wave control points.
    ///
    /// More bands is more detail and slightly more work per frame, but the real
    /// limit is optical: past roughly two hundred the bars are thinner than the
    /// gaps between them and the whole thing reads as noise, so the renderer
    /// folds anything larger down before drawing.
    #[serde(default = "default_visualizer_bands")]
    pub bands: u32,
    /// Draw the spectrum in the app accent ([`Config::accent`]) so the overlay
    /// matches the rest of Fresco. On by default, matching [`Lyrics::accent_follow`]
    /// and [`Clock::accent_follow`]. **Wins over [`Visualizer::colour`]** — see
    /// the type docs.
    #[serde(default = "default_true")]
    pub accent_follow: bool,
    /// Fill colour as `#RRGGBB`, used when `accent_follow` is off, and the near
    /// end of the ramp when a gradient is on.
    ///
    /// Defaults to white, which is what the renderer has always drawn with the
    /// accent switched off. Not a theming decision Fresco can make on the
    /// user's behalf: a spectrum sits on the wallpaper, and the colour that
    /// works over a given wallpaper is not the colour of the app's buttons.
    #[serde(default = "default_widget_colour", deserialize_with = "de_hex_colour")]
    pub colour: String,
    /// Whether the colour varies across the bars, and how. See [`GradientMode`].
    #[serde(default)]
    pub gradient: GradientMode,
    /// The far end of the ramp as `#RRGGBB`. Used by [`GradientMode::Linear`]
    /// only; the other modes ignore it.
    #[serde(default = "default_widget_colour", deserialize_with = "de_hex_colour")]
    pub colour_end: String,
    /// 0 (invisible) to 255 (solid). Below full opacity by default: a spectrum
    /// is motion, and motion at full strength over a wallpaper pulls the eye
    /// away from everything else on the desktop.
    #[serde(default = "default_visualizer_opacity")]
    pub opacity: u8,
    /// Round the ends of the shapes — rounded bar caps, circular dots, curved
    /// wave segments. Off gives the same layout with hard edges.
    #[serde(default = "default_true")]
    pub rounded: bool,
}

fn default_visualizer_width_pct() -> u32 {
    60
}

fn default_visualizer_height_px() -> u32 {
    120
}

fn default_visualizer_margin_px() -> u32 {
    48
}

fn default_visualizer_bands() -> u32 {
    32
}

fn default_visualizer_opacity() -> u8 {
    220
}

impl Default for Visualizer {
    fn default() -> Self {
        Visualizer {
            enabled: false,
            style: VisualizerStyleCfg::default(),
            anchor: LyricAnchor::BottomCenter,
            width_pct: default_visualizer_width_pct(),
            height_px: default_visualizer_height_px(),
            margin_px: default_visualizer_margin_px(),
            bands: default_visualizer_bands(),
            accent_follow: true,
            colour: default_widget_colour(),
            gradient: GradientMode::default(),
            colour_end: default_widget_colour(),
            opacity: default_visualizer_opacity(),
            rounded: true,
        }
    }
}

/// The colour every widget falls back to: plain white, which is what the
/// renderers draw with no accent and no preference.
fn default_widget_colour() -> String {
    "#FFFFFF".to_string()
}

/// `#RGB` / `#RRGGBB` → a normalised `#RRGGBB`, or `None`.
///
/// The same rule `crate::lyrics` parses colours with, applied here so a
/// malformed value is caught at the edge of the program instead of somewhere
/// inside an ASS payload. Written out rather than imported because this module
/// is the hand-audited shape of `config.toml` and does not take its validation
/// from a renderer that is free to change.
fn normalise_hex(raw: &str) -> Option<String> {
    let h = raw.trim();
    let h = h.strip_prefix('#').unwrap_or(h);
    if !h.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    match h.len() {
        // Shorthand doubles each nibble, so `f` is 0xFF and not 0xF0.
        3 => {
            let mut out = String::with_capacity(7);
            out.push('#');
            for c in h.chars() {
                out.push(c.to_ascii_uppercase());
                out.push(c.to_ascii_uppercase());
            }
            Some(out)
        }
        6 => Some(format!("#{}", h.to_ascii_uppercase())),
        _ => None,
    }
}

/// Read a `#RRGGBB` colour, falling back to white on anything unusable.
///
/// Deserialising rather than validating later is the point: every consumer of
/// these fields — renderer, GUI colour button, daemon — then gets a value it
/// can trust, and the one place that has to know what a colour looks like is
/// this one.
fn de_hex_colour<'de, D>(d: D) -> std::result::Result<String, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let raw = String::deserialize(d)?;
    Ok(normalise_hex(&raw).unwrap_or_else(default_widget_colour))
}

/// Read [`crate::i18n::Language`] leniently: a code this build does not
/// recognise becomes `System` rather than failing the whole file.
///
/// `Language`'s own `Deserialize` (derived from its `#[serde(rename)]`s) is
/// strict, which is right for everything else — but here it means a config
/// written by a newer Fresco, or a config.toml a user hand-edited with a
/// typo, takes down `toml::from_str` for the *entire* file, and both binaries
/// respond to that with `Config::load().unwrap_or_default()`, silently
/// resetting every other setting along with it. One unknown language should
/// cost the user their language setting, not their whole config.
fn de_language<'de, D>(d: D) -> std::result::Result<crate::i18n::Language, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let raw = String::deserialize(d)?;
    Ok(crate::i18n::Language::from_code_lenient(&raw))
}

/// Read an optional `#RRGGBB` colour. Unusable input becomes `None` — for
/// [`Lyrics::colour`] that means "keep the preset's own colour", which is a
/// better answer to a typo than a white lyric.
fn de_opt_hex_colour<'de, D>(d: D) -> std::result::Result<Option<String>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let raw = Option::<String>::deserialize(d)?;
    Ok(raw.as_deref().and_then(normalise_hex))
}

/// How the visualiser's colour varies across the bars — the config-file
/// spelling of `crate::visualizer::Gradient`, variant for variant.
///
/// ASS has no gradient primitive: a ramp is drawn by giving each bar (or each
/// small run of bars) its own flat fill, stepping the colour along. That is why
/// this is a small closed set of modes rather than a list of colour stops —
/// every extra stop is more work in every frame, forever, on the one widget
/// that already redraws continuously.
///
/// TOML spellings are the variant names lowercased: `"none"`, `"linear"`,
/// `"spectrum"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum GradientMode {
    /// One flat colour across the whole widget. The default: a spectrum is
    /// already busy, and the colour should be something the user asks for.
    #[default]
    None,
    /// Ramp from the fill colour (or the accent) to [`Visualizer::colour_end`].
    Linear,
    /// A fixed hue sweep, red round to violet. Ignores both colour keys —
    /// which is the point of having it: it is the classic visualiser look and
    /// it needs no colour picking at all.
    Spectrum,
}

/// The look of the visualiser — the config-file spelling of
/// [`crate::visualizer::VisualStyle`], variant for variant.
///
/// Named `VisualizerStyleCfg` and not `VisualStyleCfg` on purpose: the
/// renderer already has a `VisualStyleCfg`, and it is a *struct* holding a
/// fully resolved look. Two types one word apart, one an enum and one a struct,
/// both in scope wherever the daemon maps between them, is a trap; the extra
/// syllable buys a name that cannot be confused for it.
///
/// TOML spellings are the variant names lowercased: `"bars"`, `"mirror"`,
/// `"wave"`, `"dots"`, `"ring"`, matching how [`ClockThemeCfg`] already
/// serialises.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum VisualizerStyleCfg {
    /// Classic spectrum bars rising from a floor. The default, because it is
    /// the shape everyone already reads as "this is the music".
    #[default]
    Bars,
    /// Bars mirrored about a centre line — the symmetric "equaliser" look.
    Mirror,
    /// One continuous filled silhouette instead of discrete bars.
    Wave,
    /// A row of dots that ride up and down and grow with their band.
    Dots,
    /// Bars radiating outward from a hub ring.
    Ring,
}

/// Album-art disc overlay settings.
///
/// The cover of whatever is playing, drawn as a record that turns while the
/// track does. Like [`Lyrics`] it needs a media player reporting over MPRIS,
/// and like [`Lyrics`] it draws nothing at all when nothing is playing — but
/// unlike lyrics it reads no files of the user's and opens no capture device.
/// The artwork comes from the player's own metadata.
///
/// **Spinning is not free.** A still disc is drawn once per track and then
/// costs nothing; with [`Disc::spin`] on it is re-rendered continuously for as
/// long as playback runs, which puts it in the same power bracket as the
/// [`Visualizer`] rather than the same one as [`Lyrics`] and [`Clock`] (both of
/// which repaint only when their content changes). It is still on by default —
/// a record that does not turn is a circle, and the motion is the entire point
/// of the widget — but the switch is there, and turning it off makes this the
/// cheapest widget Fresco has. Rotation stops with playback either way: a
/// paused track holds its angle instead of spinning on.
///
/// The geometry knobs of `crate::artwork::DiscCfg` — label size, spindle-hole
/// size, rim darkening — are deliberately *not* here. They are what make the
/// thing read as a record at all, and there is no setting of them a user wants
/// that the renderer's proportions do not already give.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Disc {
    /// Master switch. **False by default**, for the same reason every other
    /// widget is: an overlay that appears on someone's wallpaper unasked is a
    /// bug report, not a feature announcement. No MPRIS watcher, no artwork
    /// fetch, no overlay and no wakeups exist until this is true.
    #[serde(default)]
    pub enabled: bool,
    /// Where on the screen the disc sits (the same 9-point grid as every other
    /// widget).
    ///
    /// Defaults to [`LyricAnchor::BottomRight`], the last corner left: desktop
    /// icons start top-left on every desktop Fresco supports, [`Clock`] defaults
    /// to top-right, and lyrics and the visualiser both default to
    /// bottom-centre. This is the one anchor at which every widget can be on at
    /// once without any of them landing on another.
    #[serde(default = "default_disc_anchor")]
    pub anchor: LyricAnchor,
    /// Diameter of the disc in pixels at 1080p, scaled with the screen. Sized
    /// to be recognisable as the album you are listening to without becoming a
    /// poster.
    #[serde(default = "default_disc_size_px")]
    pub size_px: u32,
    /// Distance in pixels from the anchored screen edge(s). Keeps the disc off
    /// panels, docks and rounded corners, which every desktop places
    /// differently.
    #[serde(default = "default_disc_margin_px")]
    pub margin_px: u32,
    /// Turn the disc while the track plays, at 33⅓ rpm — the speed of the LP
    /// the widget is imitating.
    ///
    /// **On by default, and the one power knob of this widget.** Spinning means
    /// the disc is re-rendered continuously during playback instead of once per
    /// track; see the type docs. Off keeps the artwork and the record styling
    /// and pays for neither, which is the right setting on a laptop running on
    /// battery.
    #[serde(default = "default_true")]
    pub spin: bool,
    /// 0 (invisible) to 255 (solid). Full by default — this widget *is* the
    /// artwork, and a faded cover looks like a rendering fault rather than a
    /// choice.
    #[serde(default = "default_disc_opacity")]
    pub opacity: u8,
}

fn default_disc_anchor() -> LyricAnchor {
    LyricAnchor::BottomRight
}

fn default_disc_size_px() -> u32 {
    220
}

fn default_disc_margin_px() -> u32 {
    48
}

fn default_disc_opacity() -> u8 {
    255
}

impl Default for Disc {
    fn default() -> Self {
        Disc {
            enabled: false,
            anchor: default_disc_anchor(),
            size_px: default_disc_size_px(),
            margin_px: default_disc_margin_px(),
            spin: true,
            opacity: default_disc_opacity(),
        }
    }
}

/// World-clock overlay settings: a few cities, each as `Tokyo  9:41 PM`.
///
/// Text only — no card, scrim or background; legibility comes from a soft text
/// shadow alone (see `widgetkit::cards::worldclock`). It repaints at most once a
/// minute, since every zone's displayed time changes on a minute boundary.
///
/// Two homes, one setting. By default it is drawn on the wallpaper widget layer
/// like the other widgets, which means windows cover it. [`float_on_top`]
/// instead lifts it into its own always-on-top, click-through window; where the
/// session cannot do that (no layer-shell, no X11 override-redirect) the daemon
/// falls back to the widget layer rather than dropping the clock.
///
/// [`float_on_top`]: WorldClock::float_on_top
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WorldClock {
    /// Master switch. **False by default**, like every widget: nothing is
    /// created and no timer runs until this is true.
    pub enabled: bool,
    /// The zones to show, top to bottom. Empty draws nothing even when enabled.
    pub zones: Vec<WorldZone>,
    /// "Float above windows": draw as an always-on-top, click-through overlay
    /// instead of on the wallpaper layer. **Off by default**: it is the only
    /// widget that sits over the user's work, so it is strictly opt-in.
    pub float_on_top: bool,
    /// Where on the screen the block sits (the shared 9-point grid). Top-right,
    /// like [`Clock`].
    pub anchor: LyricAnchor,
    /// Size of the time column in points (logical units at 1080p).
    pub font_size_pt: u32,
    /// Distance in pixels from the anchored screen edge(s).
    pub margin_px: u32,
}

impl Default for WorldClock {
    fn default() -> Self {
        WorldClock {
            enabled: false,
            zones: Vec::new(),
            float_on_top: false,
            anchor: LyricAnchor::TopRight,
            font_size_pt: 22,
            margin_px: 48,
        }
    }
}

/// One row of the [`WorldClock`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorldZone {
    /// IANA zone name, e.g. `"Asia/Tokyo"`. An unknown name is kept in the file
    /// (the GUI validates on entry) and simply skipped when drawing.
    pub tz: String,
    /// Text shown before the time. Empty means derive it from [`WorldZone::tz`]
    /// (`"America/New_York"` -> `"New York"`); see `crate::worldclock::label_for`.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub label: String,
}

/// `[lockscreen]` — Fresco's own widgets drawn on the OS lock screen, in place
/// of the distro's default lock-screen clock and status area. Absent from
/// `config.toml` until the user turns it on, the same shape as
/// [`Config::schedule`] and [`Config::widgets`]: a config written before this
/// feature existed keeps parsing untouched, and nobody who never asks for it
/// ever sees the key.
///
/// # Fresco draws; it never authenticates
///
/// This block reaches a **renderer only**. Unlocking the session — the
/// password prompt, PAM, the decision that the session is actually unlocked —
/// stays exactly where it already lives: `swaylock-plugin` on wlroots/COSMIC,
/// `xsecurelock` or the desktop's own screensaver on X11, `kscreenlocker` on
/// KDE. Those lockers already support handing their background to another
/// process; this struct configures Fresco's side of that arrangement — the
/// wallpaper and the widgets laid over it — and nothing declared here, or in
/// [`crate::lockscreen`], ever sees a password or talks to PAM.
///
/// # A second, smaller widget list
///
/// [`LockScreen::widgets`] is its own set, not a reuse of [`Config::widgets`]:
/// a lock screen is semi-public — anyone standing at the machine sees it, not
/// only its owner — so its defaults lean more private (no lyrics or avatar
/// unless asked) and its vocabulary is deliberately smaller. See
/// [`crate::lockscreen::LockWidget`] for what is left out, and why.
///
/// # What actually resolves this
///
/// This struct is only the on-disk shape and enforces nothing by itself — a
/// hand-edited `dim = 5.0` parses fine. Clamping, the clock theme a preset
/// implies when [`LockScreen::clock_theme`] is unset, and what the greeting
/// resolves to are decided by [`crate::lockscreen::resolve`], which both the
/// GUI (to preview a preset) and the daemon (to actually draw the lock screen)
/// call against this value.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LockScreen {
    /// Master switch. **False by default**, for the same reason every other
    /// overlay in this file is: taking over the system lock screen is not
    /// something Fresco does uninvited.
    #[serde(default)]
    pub enabled: bool,
    /// Which overall look to draw. See [`LockPreset`].
    #[serde(default)]
    pub preset: LockPreset,
    /// Whether the wallpaper plays as live video behind the lock screen, or
    /// falls back to a still frame; see [`LiveVideo`].
    #[serde(default)]
    pub live_video: LiveVideo,
    /// How much to darken the wallpaper under the lock widgets: `0.0`
    /// (untouched) to `1.0` (black). Clamped to `0.0..=0.8` on resolve — past
    /// that point the wallpaper underneath is not doing anything a plain black
    /// background would not, which defeats the point of a wallpaper lock
    /// screen. See [`crate::lockscreen::resolve`].
    #[serde(default = "default_lock_dim")]
    pub dim: f32,
    /// Gaussian blur over a still frame, as a **slider position**: `0.0`
    /// (sharp) to `1.0` (softest). Clamped to that range on resolve.
    ///
    /// This is *not* the blur radius. The radius grows with the square of
    /// this value, so the low end of the slider gets fine control — see
    /// [`crate::lockscreen::blur_radius_for`], the one place that turns this
    /// number into a radius. Which scale a stored number is on is recorded in
    /// [`LockScreen::blur_curve`].
    ///
    /// **Still-frame hosts only.** A live-video wallpaper would need every
    /// decoded frame pushed back through a blur filter for as long as the
    /// screen stays locked, which is exactly the per-frame render cost
    /// [`PowerSaving`] exists to avoid elsewhere in this file; a still frame is
    /// blurred once, when the lock screen appears, and costs nothing after.
    #[serde(default)]
    pub blur: f32,
    /// Which scale [`LockScreen::blur`] is stored on. `0` — what serde fills
    /// in for every config written before this key existed — is the original
    /// linear scale (`blur` was the radius itself, as a fraction of the output
    /// height); [`LOCK_BLUR_CURVE`] is the curved slider position described on
    /// `blur`. [`Config::load_from`] folds the old scale onto the new one the
    /// first time it sees it (see [`LockScreen::migrate_blur`]), so a person's
    /// existing look is preserved and the next save writes the new scale.
    #[serde(default)]
    pub blur_curve: u8,
    /// Override the preset's own clock look. `None` — the default — takes
    /// whichever [`crate::clock::ClockTheme`] the preset was designed around,
    /// so picking a preset is one decision instead of two.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clock_theme: Option<crate::clock::ClockTheme>,
    /// Override the greeting line. `None` — the default — resolves to "Good
    /// morning, `<first name>`" (time of day plus whatever the host's
    /// user-info provider knows); `Some(String::new())` removes the line
    /// entirely, for someone who wants the other widgets but not a message
    /// addressed to them by name. Any other string is shown verbatim, with no
    /// time-of-day or name substitution.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub greeting: Option<String>,
    /// The lock screen's own wallpaper, independent of what plays on the
    /// desktop. `None` — the default, and what every config written before this
    /// key existed says — follows the desktop wallpaper; every consumer reads
    /// the result through [`Config::lock_source`]. Declared above `widgets` for
    /// the same reason `Wallpaper::transition` sits above `crop`: both serialise
    /// as tables, and TOML wants plain values first.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wallpaper: Option<Wallpaper>,
    /// Which of Fresco's own widgets are drawn on the lock screen. See
    /// [`LockWidgets`].
    #[serde(default)]
    pub widgets: LockWidgets,
}

fn default_lock_dim() -> f32 {
    0.2
}

/// The current scale of [`LockScreen::blur`]: a position on the curve
/// [`crate::lockscreen::blur_radius_for`] defines. `0` (absent) is the old
/// linear scale.
pub const LOCK_BLUR_CURVE: u8 = 1;

impl LockScreen {
    /// Fold a blur stored on the old linear scale onto the current curve, so
    /// the radius it produced is the radius it still produces. Idempotent: a
    /// value already on [`LOCK_BLUR_CURVE`] is left alone.
    ///
    /// Anything the old scale allowed beyond what the curve can reach
    /// (`blur > 0.3`, already a field of colour blobs) saturates at the new
    /// maximum rather than being rejected.
    pub fn migrate_blur(&mut self) {
        if self.blur_curve < LOCK_BLUR_CURVE {
            self.blur = crate::lockscreen::legacy_blur_to_percent(self.blur) / 100.0;
            self.blur_curve = LOCK_BLUR_CURVE;
        }
    }
}

impl Default for LockScreen {
    fn default() -> Self {
        LockScreen {
            enabled: false,
            preset: LockPreset::default(),
            live_video: LiveVideo::default(),
            dim: default_lock_dim(),
            blur: 0.0,
            blur_curve: LOCK_BLUR_CURVE,
            clock_theme: None,
            greeting: None,
            wallpaper: None,
            widgets: LockWidgets::default(),
        }
    }
}

/// The overall look of the lock screen. Each preset fixes a clock theme and a
/// widget arrangement together, on the same bargain [`LyricStylePreset`] and
/// [`ClockThemeCfg`] already make: a person picks a *feeling*, not a pile of
/// layout knobs that mostly combine into something ugly.
///
/// TOML spellings are the variant names lowercased: `"classic"`, `"minimal"`,
/// `"glass"`, `"bigtype"`, `"terminal"`. The daemon maps each variant onto
/// `widgetkit::lockscene::LockArrangement` 1:1 — picking a preset is a
/// complete answer, never a partial one the daemon has to interpret further.
/// See `crate::lockscreen::LockPreset::default_clock_theme` for the clock look
/// each one implies.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum LockPreset {
    /// The default: the date above a large, centred time, no card — the way a
    /// phone or laptop lock screen has always looked.
    #[default]
    Classic,
    /// Time only, small and out of the way.
    Minimal,
    /// A translucent card carrying the clock and the rest of the widgets.
    Glass,
    /// One oversized time that dominates the screen.
    BigType,
    /// Dot-matrix digits, monochrome and sparse.
    Terminal,
}

/// Whether the wallpaper plays as live video behind the lock screen, or falls
/// back to a still frame; see `crate::lockscreen::LiveVideo::plays`.
///
/// TOML spellings are the variant names lowercased: `"ac"`, `"always"`,
/// `"never"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum LiveVideo {
    /// Play while on mains power; fall back to a still frame plus the widgets
    /// on battery. **The default**, and deliberately conservative: a locked
    /// screen still decodes and composites a full frame for as long as it
    /// stays on screen, which on a laptop can be hours, and a still frame with
    /// widgets that repaint at 1 Hz costs close to nothing next to that.
    #[default]
    Ac,
    /// Always play, on battery or not.
    Always,
    /// Never play; always show a still frame, even on mains power.
    Never,
}

/// Which of Fresco's own widgets are drawn on the lock screen — a separate
/// list from the desktop overlay's [`Widgets`], because a lock screen is seen
/// by anyone standing at the machine and its defaults are chosen accordingly.
/// See [`crate::lockscreen::LockWidget`] for the resolved, ordered form of
/// this list, and for the widget kinds deliberately left out entirely.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct LockWidgets {
    /// The time. On by default — it is most of what a lock screen is for.
    #[serde(default = "default_true")]
    pub clock: bool,
    /// The date. On by default, and free: it changes once a day.
    #[serde(default = "default_true")]
    pub date: bool,
    /// "Good morning, `<first name>`" (or [`LockScreen::greeting`]'s
    /// override). On by default; it reveals a first name to whoever is
    /// standing at the machine, which is no more than most phone and desktop
    /// lock screens already show.
    #[serde(default = "default_true")]
    pub greeting: bool,
    /// The user's profile picture. **Off by default** — a photo identifies
    /// someone more directly than a first name does, and unlike the greeting
    /// it has no "leave it blank" middle ground, so the safer default is to
    /// ask first.
    #[serde(default)]
    pub avatar: bool,
    /// The playing track's title, artist and transport state. On by default:
    /// "what is this machine doing right now" is information lock screens
    /// have shown across every desktop for years.
    #[serde(default = "default_true")]
    pub now_playing: bool,
    /// The playing track's cover art. On by default, alongside
    /// [`LockWidgets::now_playing`] — a title with no cover beside it reads as
    /// unfinished rather than as a choice.
    #[serde(default = "default_true")]
    pub album_art: bool,
    /// Battery level and charge state. On by default. This flag only says the
    /// user wants it: [`crate::lockscreen::resolve`] takes no host state, so a
    /// machine with no battery still has this widget filtered out by the host
    /// at draw time, not here.
    #[serde(default = "default_true")]
    pub battery: bool,
    /// Synced lyrics for the playing track. **Off by default, and a privacy
    /// default, not a taste one**: the desktop's own [`Lyrics`] overlay is
    /// already opt-in for the same reason, but a lock screen is more exposed —
    /// visible to anyone walking past a machine its owner cannot see — so
    /// lyrics must never appear there merely because they are already on for
    /// the desktop.
    #[serde(default)]
    pub lyrics: bool,
    /// An audio-spectrum visualiser. **Off by default**, matching
    /// [`Visualizer::enabled`] — see its type docs for why: it opens a capture
    /// stream on the machine's audio output, and that is never turned on
    /// without the user asking, on the lock screen or off it.
    #[serde(default)]
    pub visualizer: bool,
}

impl Default for LockWidgets {
    fn default() -> Self {
        LockWidgets {
            clock: true,
            date: true,
            greeting: true,
            avatar: false,
            now_playing: true,
            album_art: true,
            battery: true,
            lyrics: false,
            visualizer: false,
        }
    }
}

fn default_volume() -> u8 {
    50
}

fn default_true() -> bool {
    true
}

/// Seconds the wallpaper steps aside once DDE raises its desktop window, so the
/// icons the user just clicked stay usable. Long enough to read a folder and
/// double-click something; short enough that a desktop nobody is touching shows
/// the live wallpaper. See [`Config::dde_icon_peek_secs`].
pub const DEFAULT_DDE_ICON_PEEK_SECS: u32 = 10;

fn default_dde_icon_peek_secs() -> u32 {
    DEFAULT_DDE_ICON_PEEK_SECS
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Wallpaper {
    #[serde(default)]
    pub kind: Kind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<PathBuf>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub paths: Vec<PathBuf>,
    #[serde(default)]
    pub shuffle: bool,
    #[serde(default)]
    pub fit: Fit,
    /// Clockwise rotation in degrees: 0, 90, 180, or 270.
    #[serde(default)]
    pub rotation: u16,
    /// Effect played when this wallpaper comes up — video included, not just a
    /// slideshow advancing. Declared here rather than on [`Slideshow`] because
    /// a transition is a property of the *change*, and every wallpaper kind now
    /// gets one. Must stay above `crop`: TOML forbids a bare value after a
    /// sub-table, and `crop`/`slideshow` both serialise as tables.
    ///
    /// `None` is "Default": inherit [`Config::transition`]. `Some(Transition::None)`
    /// is an explicit "no effect" for this wallpaper. Configs written before
    /// config version 2 wrote `"none"` for the inherit case; see `Config::migrate`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transition: Option<Transition>,
    /// Dip to black around the loop point of a video, for files that don't
    /// loop seamlessly (issue #10). Opt-in; see `transition::LOOP_FADE`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub smooth_loop: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub crop: Option<Crop>,
    #[serde(default = "default_true")]
    pub mute: bool,
    #[serde(default = "default_volume")]
    pub volume: u8,
    /// Per-wallpaper power-saving override. `None` inherits the global
    /// [`Config::power_saving`]; `Some(_)` overrides it for this wallpaper —
    /// e.g. leave one showpiece clip on Full while everything else saves power.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub power_saving: Option<PowerSaving>,
    /// Deprecated 1.1.32 per-wallpaper frame-rate cap; parsed for backward
    /// compatibility and migrated on load. Never applied. See
    /// [`Config::power_saving`].
    #[serde(default, skip_serializing)]
    pub framerate: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slideshow: Option<Slideshow>,
}

impl Wallpaper {
    /// The single media path to load for video/image/playlist-of-one.
    /// Returns None for slideshows (the daemon drives those frame by frame).
    pub fn effective_path(&self) -> Option<&std::path::Path> {
        self.path
            .as_deref()
            .or_else(|| self.paths.first().map(|p| p.as_path()))
    }

    /// Same kind and the same media (file, or playlist items): what the
    /// pickers call "already playing".
    pub fn same_media(&self, other: &Wallpaper) -> bool {
        self.kind == other.kind
            && self.effective_path() == other.effective_path()
            && self.paths == other.paths
    }

    /// Whether anything is set to play: a media file, or a slideshow (which
    /// has no single path). The daemon builds a renderer only for these.
    pub fn is_configured(&self) -> bool {
        self.effective_path().is_some() || self.kind == Kind::Slideshow
    }

    /// Power-saving level actually applied to this wallpaper: the per-wallpaper
    /// override if set, otherwise the `global` default.
    pub fn effective_power_saving(&self, global: PowerSaving) -> PowerSaving {
        self.power_saving.unwrap_or(global)
    }
}

impl Default for Wallpaper {
    fn default() -> Self {
        Wallpaper {
            kind: Kind::default(),
            path: None,
            paths: Vec::new(),
            shuffle: false,
            fit: Fit::default(),
            rotation: 0,
            transition: None,
            smooth_loop: false,
            crop: None,
            mute: true,
            volume: default_volume(),
            power_saving: None,
            framerate: None,
            slideshow: None,
        }
    }
}

/// What pool the daemon auto-cycler draws from.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "lowercase")]
pub enum CycleSource {
    /// The whole library, honouring the saved sort and folder view.
    #[default]
    Library,
    /// Only entries filed in this collection.
    Collection(String),
    /// A filesystem folder watched outside the library.
    Folder(PathBuf),
}

fn default_auto_cycle_interval() -> u32 {
    30
}

/// Daemon-side timed wallpaper cycling.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AutoCycle {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default = "default_auto_cycle_interval")]
    pub interval_min: u32,
    #[serde(default)]
    pub shuffle: bool,
    #[serde(default)]
    pub source: CycleSource,
}

impl Default for AutoCycle {
    fn default() -> Self {
        AutoCycle {
            enabled: false,
            interval_min: default_auto_cycle_interval(),
            shuffle: false,
            source: CycleSource::Library,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Config {
    #[serde(default = "default_version")]
    pub version: u32,
    /// Restore wallpaper on login (autostart entry present).
    #[serde(default = "default_true")]
    pub autostart: bool,
    /// False after the user hits Stop — autostart must not resurrect it. This
    /// is the *desktop* wallpaper's switch only: with `[lockscreen].enabled`
    /// the daemon still runs, with no desktop renderer, for the lock screen
    /// (see [`Config::daemon_wanted`]).
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub pause_on_battery: bool,
    /// Pause an output while any large window (not just fullscreen/maximized)
    /// covers most of the screen. The threshold is 90% of the monitor area, so
    /// normal apps and non-fullscreen games also pause the wallpaper.
    #[serde(default, alias = "pause_on_maximized")]
    pub pause_on_covered: bool,
    /// Multi-monitor: pause the wallpaper on every screen except the one with
    /// the focused window, so a weak machine only decodes one video.
    #[serde(default)]
    pub pause_other_monitors: bool,
    #[serde(default)]
    pub scaling: Scaling,
    /// Global decode-load reduction; see [`PowerSaving`].
    #[serde(default)]
    pub power_saving: PowerSaving,
    /// Default transition for any wallpaper change that does not set its own;
    /// see [`Config::effective_transition`]. Absent = no global default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transition: Option<Transition>,
    /// Use tiny mpv buffers and fewer decode threads. For low-RAM machines.
    #[serde(default)]
    pub low_memory: bool,
    /// One switch for "use as little as possible" — gaming and older PCs.
    ///
    /// Never rewrites the settings below it: the daemon and GUI ask the
    /// `Config::effective_*` helpers instead of reading the raw fields, so
    /// turning this off puts every individual setting back exactly as the user
    /// left it. While on: widgets off (and with them the audio capture),
    /// Minimum power saving, low-memory buffers, pause when any large window
    /// covers the screen, no hover previews or proxy clips, no auto-cycle.
    #[serde(default)]
    pub performance_mode: bool,
    /// Deprecated 1.1.32 frame-rate cap, in fps. Retained only so configs
    /// written by 1.1.32 still parse; the value is migrated to
    /// [`Config::power_saving`] on load (see `Config::migrate`) and never
    /// applied to mpv — the filter it drove made decode load worse, not better.
    #[serde(default, skip_serializing)]
    pub framerate: u16,
    /// Deepin DDE strategy (auto | transparent | restack); see [`DdeMode`].
    #[serde(default)]
    pub dde_mode: DdeMode,
    /// Seconds the wallpaper stays out of the way after DDE raises its desktop
    /// window — i.e. how long the desktop icons remain usable once clicked.
    /// Restack mode only, since that is the only mode where the wallpaper
    /// covers them at all. 0 = never yield. Env: `FRESCO_DDE_ICON_PEEK`.
    #[serde(default = "default_dde_icon_peek_secs")]
    pub dde_icon_peek_secs: u32,
    /// Light/dark preference (System follows the desktop).
    #[serde(default)]
    pub theme_mode: ThemeMode,
    /// UI language (System follows `LC_ALL`/`LC_MESSAGES`/`LANG`).
    ///
    /// A sibling of [`Config::theme_mode`], and explicit for the same reason it
    /// is: the desktop's own setting is the right default but the wrong
    /// mandate. Running an English locale while wanting a Chinese UI is a
    /// common, deliberate setup, so the inference needs an override.
    #[serde(default, deserialize_with = "de_language")]
    pub language: crate::i18n::Language,
    /// UI accent color.
    #[serde(default)]
    pub accent: Accent,
    #[serde(default)]
    pub wallpaper: Wallpaper,
    /// Last app version whose "What's new" notes the user has already seen.
    #[serde(default)]
    pub last_seen_version: String,
    /// Unix epoch (seconds) of first run; drives the one-time feedback prompt.
    #[serde(default)]
    pub first_run_epoch: u64,
    /// True once the (one-time, opt-in) feedback prompt has been shown.
    #[serde(default)]
    pub feedback_prompted: bool,
    /// Periodic desktop reminder to send feedback (once a week until the user
    /// submits once, after which it stops for good).
    ///
    /// Exposed as a Settings switch: this is the only notification Fresco
    /// raises on its own schedule, so turning it off is what "stop notifying
    /// me" means, and a user should not have to find a TOML file to do it.
    #[serde(default = "default_true")]
    pub feedback_reminders: bool,
    /// Library cards play a muted, looping preview while hovered.
    ///
    /// A Settings switch, and also the thing Fresco itself turns off when it
    /// finds it died while a preview was showing (see
    /// `gui::hover_preview::startup`): a preview is a GTK video decoder living
    /// inside the GUI process, and on a few GPU/driver pairings GTK's renderer
    /// takes the whole app down with it. Off is a complete off — no decoder,
    /// no proxy clips generated, the card just keeps its thumbnail.
    #[serde(default = "default_true")]
    pub hover_previews: bool,
    /// Full anonymous usage telemetry (daily ping with a random install id,
    /// feature counts, error kinds). Opt-out via the Settings switch or
    /// config.toml. False does NOT mean total silence: see
    /// [`Config::telemetry_consent_version`].
    #[serde(default = "default_true")]
    pub telemetry: bool,
    /// Whether the telemetry consent dialog was answered. Nothing is ever sent
    /// before this is true — consent-first, like a cookie banner but honest
    /// (no dark patterns, both buttons equal weight).
    #[serde(default)]
    pub telemetry_prompted: bool,
    /// Which revision of the consent terms the answer above was given under.
    ///
    /// This exists because declining is no longer total silence: declining the
    /// optional statistics still sends a daily install id + country check-in
    /// (see [`crate::telemetry::minimal_heartbeat`]). Someone who declined
    /// under an earlier revision agreed to something different, so re-asking
    /// them once is the only honest way to change what declining means. Bump
    /// [`crate::telemetry::CONSENT_VERSION`] whenever the terms change again,
    /// and every install below it is asked exactly once more.
    #[serde(default)]
    pub telemetry_consent_version: u32,
    /// Whether the user has agreed, in the one-time dialog, to let the audio
    /// visualiser listen to the computer's sound output.
    ///
    /// A sibling of [`Config::telemetry_prompted`] and for the same reason.
    /// [`Visualizer`] is the only thing Fresco ships that opens a capture
    /// stream on the system mix — every application's sound, not just the
    /// music player's — and a capture stream that starts because a switch was
    /// flipped in a settings dialog is not consent. So the flag is separate
    /// from [`Visualizer::enabled`]: enabling the widget says what you want,
    /// this says you were told what it costs.
    ///
    /// **False by default, and enforced on load**, not merely in the GUI:
    /// [`Config::load_from`] switches the visualiser back off if this is not
    /// set, so hand-editing `enabled = true` into `config.toml` cannot start a
    /// capture the user was never asked about. Every process reads its config
    /// through that function, the daemon included.
    #[serde(default)]
    pub audio_capture_consented: bool,
    /// Local browser bridge (127.0.0.1 only): lets the Fresco browser
    /// extension mirror the wallpaper on new tabs. Off by default — nothing
    /// listens on any port unless the user opts in.
    #[serde(default)]
    pub browser_bridge: bool,
    /// Optional wallpaper shown ONLY in the browser (new-tab extension),
    /// independent of the desktop. None = mirror the desktop wallpaper.
    /// Follows the per-monitor override pattern: absent from config.toml
    /// unless set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub browser_wallpaper: Option<Wallpaper>,
    /// Successful wallpaper applies so far — the star nudge stays silent until
    /// the user has visibly gotten value (3+ applies).
    #[serde(default)]
    pub apply_count: u32,
    /// Unix epoch (seconds) of the last "star Fresco on GitHub" nudge, so it
    /// repeats at most once every 2 days.
    #[serde(default)]
    pub last_star_nudge: u64,
    /// Whether the one-time "What can Fresco do?" feature tour was shown.
    #[serde(default)]
    pub tour_shown: bool,
    /// Highest onboarding revision this install has been walked through.
    /// Versioned rather than boolean so a release that introduces a flow worth
    /// teaching can re-show it to *existing* users (who already have
    /// `tour_shown = true` and would otherwise never see it) by bumping
    /// `ONBOARDING_VERSION`. 0 means "never shown".
    #[serde(default)]
    pub onboarding_version: u32,
    /// IDs of admin notifications already shown, so each appears only once.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub seen_notifications: Vec<String>,
    /// Per-monitor overrides keyed by RandR connector name (e.g. "HDMI-1").
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub monitors: BTreeMap<String, Wallpaper>,
    /// Per-workspace (virtual desktop) wallpapers, keyed by workspace id: the
    /// 1-based X11 desktop number, or the sway / Hyprland workspace name. Empty
    /// = the feature is off and no workspace is ever queried (issue #124).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub workspaces: BTreeMap<String, Wallpaper>,
    /// Unix epoch (seconds) of the last GitHub Releases check, so the client
    /// self-throttles to roughly once every 24h.
    #[serde(default)]
    pub last_update_check: u64,
    /// The latest version the user chose "Later" for, so the banner doesn't
    /// re-appear for that same version on the next check.
    #[serde(default)]
    pub update_skipped_version: String,
    /// Show a system-tray icon owned by the daemon. On desktops without a tray
    /// host (e.g. stock GNOME) the icon is simply absent and Fresco keeps
    /// working.
    #[serde(default = "default_true")]
    pub tray_icon: bool,
    /// Optional time-of-day schedule for the default wallpaper (v1: does not
    /// apply to per-monitor overrides). Absent = no scheduling.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schedule: Option<Schedule>,
    /// Temporarily suspend the schedule WITHOUT deleting it — the quick
    /// on/off switch in the menu flips this, so users don't lose their
    /// configured day/night setup just to pause it.
    #[serde(default)]
    pub schedule_paused: bool,
    /// Daemon-side timed wallpaper cycling.
    #[serde(default)]
    pub auto_cycle: AutoCycle,
    /// Optional overlay widgets drawn on top of the wallpaper; see [`Widgets`].
    /// Absent = no widgets, which is what every config written before this
    /// feature existed says, so they all keep their current behaviour.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub widgets: Option<Widgets>,
    /// Optional lock-screen takeover: Fresco's own widgets drawn on the OS
    /// lock screen instead of the distro's defaults; see [`LockScreen`].
    /// Absent = the system lock screen is untouched, which is what every
    /// config written before this feature existed says, so they all keep
    /// their current behaviour.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lockscreen: Option<LockScreen>,
}

/// Config schema version written by this release. Version 1 is everything
/// before per-wallpaper "Default" existed (absent `version` reads as 1).
const CONFIG_VERSION: u32 = 2;

fn default_version() -> u32 {
    1
}

/// Bring one [`Wallpaper`]'s transition up to date.
///
/// Two changes in one pass, both of which have to survive a config written by
/// an older release:
///
/// * The effect used to be stored on `slideshow.transition`. An explicit
///   wallpaper-level value always wins; only a wallpaper still sitting on the
///   default inherits the slideshow's.
/// * `crossfade` never cross-dissolved anything — one decoder cannot show two
///   files at once, so it was always a short dip through black. It is folded
///   onto [`Transition::Fade`] so the file and the picker cannot disagree
///   about which of the two identical effects is running. The dip gets
///   marginally longer; nothing else about it changes.
///
/// * Before config version 2, `transition = "none"` meant "inherit" (there was
///   no other way to say it). `legacy` turns that into unset, so the inherit
///   case keeps meaning inherit and an explicit `"none"` from now on means
///   "no effect here".
///
/// The slideshow's own copy is kept in step rather than cleared, so a config
/// saved by this version still reads correctly on a daemon that only knows
/// about `slideshow.transition`.
fn migrate_wallpaper(w: &mut Wallpaper, legacy: bool) {
    if legacy && w.transition == Some(Transition::None) {
        w.transition = None;
    }
    if w.transition.is_none() {
        if let Some(ss) = w
            .slideshow
            .as_ref()
            .filter(|ss| ss.transition != Transition::None)
        {
            w.transition = Some(ss.transition);
        }
    }
    if w.transition == Some(Transition::Crossfade) {
        w.transition = Some(Transition::Fade);
    }
    if let Some(ss) = w.slideshow.as_mut() {
        ss.transition = w.transition.unwrap_or_default();
    }
}

/// Translate a deprecated 1.1.32 frame-rate cap into a power-saving level.
/// Any cap meant "I want less load", which is what `Reduced` delivers — this
/// time without making decode worse.
fn power_saving_from_legacy_framerate(fps: u16) -> Option<PowerSaving> {
    (fps > 0).then_some(PowerSaving::Reduced)
}

impl Default for Config {
    fn default() -> Self {
        Config {
            version: CONFIG_VERSION,
            autostart: true,
            enabled: true,
            pause_on_battery: false,
            pause_on_covered: false,
            pause_other_monitors: false,
            scaling: Scaling::default(),
            power_saving: PowerSaving::default(),
            transition: None,
            low_memory: false,
            performance_mode: false,
            framerate: 0,
            dde_mode: DdeMode::default(),
            dde_icon_peek_secs: default_dde_icon_peek_secs(),
            theme_mode: ThemeMode::default(),
            language: crate::i18n::Language::default(),
            accent: Accent::default(),
            wallpaper: Wallpaper::default(),
            last_seen_version: String::new(),
            first_run_epoch: 0,
            feedback_prompted: false,
            feedback_reminders: true,
            hover_previews: true,
            telemetry: true,
            telemetry_prompted: false,
            telemetry_consent_version: 0,
            audio_capture_consented: false,
            browser_bridge: false,
            browser_wallpaper: None,
            apply_count: 0,
            last_star_nudge: 0,
            tour_shown: false,
            onboarding_version: 0,
            seen_notifications: Vec::new(),
            monitors: BTreeMap::new(),
            workspaces: BTreeMap::new(),
            last_update_check: 0,
            update_skipped_version: String::new(),
            tray_icon: true,
            schedule: None,
            schedule_paused: false,
            auto_cycle: AutoCycle::default(),
            widgets: None,
            lockscreen: None,
        }
    }
}

impl Config {
    pub fn path() -> PathBuf {
        dirs::config_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("fresco")
            .join("config.toml")
    }

    pub fn load() -> Result<Config> {
        Self::load_from(&Self::path())
    }

    pub fn load_from(path: &std::path::Path) -> Result<Config> {
        if !path.exists() {
            return Ok(Config::default());
        }
        let text =
            std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
        let mut cfg: Config =
            toml::from_str(&text).with_context(|| format!("parsing {}", path.display()))?;
        cfg.migrate();
        cfg.enforce_audio_consent();
        Ok(cfg)
    }

    /// Refuse to run the visualiser until the audio-capture dialog has been
    /// answered — see [`Config::audio_capture_consented`].
    ///
    /// Here rather than in the GUI because the GUI is not the only writer of
    /// `config.toml` and not the only reader of it. This runs inside
    /// [`Config::load_from`], which is how every process in the program —
    /// `fresco`, `frescod`, the CLI — obtains its configuration, so there is
    /// no path by which a capture device opens without the flag. The daemon
    /// needs no check of its own; if one is ever added it must be exactly this
    /// one.
    ///
    /// It clears `enabled` rather than remembering it: a stored "on, but not
    /// really" is a state the GUI would then have to render, and the switch is
    /// one click.
    ///
    /// Covers [`LockWidgets::visualizer`] as well as [`Visualizer::enabled`]:
    /// the lock screen opened a second place a visualiser flag can be set, but
    /// it did not open a second capture stream or a second consent — it is the
    /// same audio-output capture either way, so it is gated by exactly the same
    /// flag.
    fn enforce_audio_consent(&mut self) {
        if self.audio_capture_consented {
            return;
        }
        if let Some(w) = self.widgets.as_mut() {
            w.visualizer.enabled = false;
        }
        if let Some(l) = self.lockscreen.as_mut() {
            l.widgets.visualizer = false;
        }
    }

    /// Fold deprecated keys into their replacements. Runs on every load and is
    /// idempotent; the migrated value is persisted on the next save (the old
    /// keys are `skip_serializing`, so they disappear then).
    fn migrate(&mut self) {
        // 1.1.32's frame-rate cap -> power saving. Only fills a value left at
        // the default, so an explicit `power_saving` in the file always wins.
        // (Now largely moot: 1.1.32 configs have no `power_saving` key at all,
        // so serde already defaults them to Reduced — the same target.)
        if self.power_saving == PowerSaving::default() {
            if let Some(p) = power_saving_from_legacy_framerate(self.framerate) {
                self.power_saving = p;
            }
        }
        self.framerate = 0;
        if self.wallpaper.power_saving.is_none() {
            self.wallpaper.power_saving = self
                .wallpaper
                .framerate
                .and_then(power_saving_from_legacy_framerate);
        }
        self.wallpaper.framerate = None;
        // Transitions moved off `Slideshow` and onto `Wallpaper` when the
        // effect stopped being a slideshow-only feature. Lift the old key up
        // and fold `crossfade` onto the fade it always actually was, wherever
        // a Wallpaper can appear — the default, per-monitor overrides, the
        // browser bridge's wallpaper, and both halves of a schedule.
        // Pre-version-2 files also spelled "inherit" as `"none"`; see
        // `migrate_wallpaper`.
        let legacy = self.version < CONFIG_VERSION;
        migrate_wallpaper(&mut self.wallpaper, legacy);
        for w in self.monitors.values_mut() {
            migrate_wallpaper(w, legacy);
        }
        if let Some(w) = self.browser_wallpaper.as_mut() {
            migrate_wallpaper(w, legacy);
        }
        if let Some(w) = self.lockscreen.as_mut().and_then(|l| l.wallpaper.as_mut()) {
            migrate_wallpaper(w, legacy);
        }
        if let Some(sched) = self.schedule.as_mut() {
            for w in [sched.day.as_mut(), sched.night.as_mut()]
                .into_iter()
                .flatten()
            {
                migrate_wallpaper(w, legacy);
            }
        }
        self.version = CONFIG_VERSION;
        // `widgets` needs nothing here: it has never shipped under another
        // name, so no released config can contain a deprecated spelling of it.
        // `lockscreen` has no deprecated *key*, but 1.1.46's `blur` was a
        // linear radius and is now a position on a curve; fold it over once.
        if let Some(l) = self.lockscreen.as_mut() {
            l.migrate_blur();
        }
    }

    pub fn save(&self) -> Result<()> {
        self.save_to(&Self::path())
    }

    pub fn save_to(&self, path: &std::path::Path) -> Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let text = toml::to_string_pretty(self)?;
        // Write-then-rename so a crash mid-write can't corrupt the config.
        let tmp = path.with_extension("toml.tmp");
        std::fs::write(&tmp, text)?;
        std::fs::rename(&tmp, path)?;
        Ok(())
    }

    /// Whether the daemon has anything to do: the desktop wallpaper, or the
    /// lock screen. With only the lock screen on it runs with no desktop
    /// renderer at all (see [`Config::enabled`]).
    pub fn daemon_wanted(&self) -> bool {
        self.enabled || self.lockscreen.as_ref().is_some_and(|l| l.enabled)
    }

    /// Turn the desktop wallpaper off. Returns whether the daemon must keep
    /// running (the lock screen is on); otherwise the caller stops it. The
    /// picked wallpaper is kept while the lock screen can still follow it,
    /// since `enabled = false` alone already stops it playing.
    pub fn stop_desktop(&mut self) -> bool {
        self.enabled = false;
        let keep = self.daemon_wanted();
        if !keep {
            self.wallpaper.path = None;
            self.wallpaper.paths.clear();
            self.wallpaper.slideshow = None;
            self.monitors.clear();
        }
        keep
    }

    /// The widgets to run: none in [`Config::performance_mode`], and none
    /// while the desktop wallpaper is off. `None` stops every widget, the
    /// now-playing worker and the audio capture, except that the lock screen
    /// still asks for the worker while locked (its Now Playing and Album Art
    /// widgets, run by the lock engine). The lock screen's Lyrics and
    /// Visualizer widgets are desktop overlays, so they do nothing while the
    /// desktop wallpaper is off.
    pub fn effective_widgets(&self) -> Option<&Widgets> {
        if self.performance_mode || !self.enabled {
            None
        } else {
            self.widgets.as_ref()
        }
    }

    /// Power saving for `w`: Minimum in [`Config::performance_mode`], whatever
    /// the wallpaper's own override says; otherwise the usual override-then-global.
    pub fn effective_power_saving(&self, w: &Wallpaper) -> PowerSaving {
        if self.performance_mode {
            PowerSaving::Minimum
        } else {
            w.effective_power_saving(self.power_saving)
        }
    }

    pub fn effective_low_memory(&self) -> bool {
        self.performance_mode || self.low_memory
    }

    /// Fullscreen windows always pause the wallpaper; this is the extra "or
    /// any window covering 90% of the screen" half.
    pub fn effective_pause_on_covered(&self) -> bool {
        self.performance_mode || self.pause_on_covered
    }

    pub fn effective_hover_previews(&self) -> bool {
        self.hover_previews && !self.performance_mode
    }

    /// Effective wallpaper for a connector, honoring per-monitor overrides.
    pub fn wallpaper_for(&self, connector: &str) -> &Wallpaper {
        self.monitors.get(connector).unwrap_or(&self.wallpaper)
    }

    /// Transition for a change to `wp`: the per-wallpaper value if it has one
    /// (`Some`, even `Some(Transition::None)`), otherwise the global
    /// [`Config::transition`], otherwise none.
    pub fn effective_transition(&self, wp: &Wallpaper) -> Transition {
        wp.transition.or(self.transition).unwrap_or_default()
    }

    /// What the lock screen shows: [`LockScreen::wallpaper`] when the user
    /// picked one (the same on every output), otherwise the desktop wallpaper —
    /// the per-monitor override for `connector` when given, else the default.
    /// The one place lock-screen consumers choose their source.
    pub fn lock_source(&self, connector: Option<&str>) -> &Wallpaper {
        match self.lockscreen.as_ref().and_then(|l| l.wallpaper.as_ref()) {
            Some(own) => own,
            None => connector.map_or(&self.wallpaper, |c| self.wallpaper_for(c)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gpu_vendors_classify_sysfs_ids() {
        // Hybrid laptop: sysfs writes a trailing newline; unknown vendors ignored.
        let v = GpuVendors::from_vendor_ids(["0x8086\n", "0x10DE\n", "0x1af4"]);
        assert_eq!(
            v,
            GpuVendors {
                intel: true,
                nvidia: true,
                amd: false
            }
        );
        assert_eq!(v.describe(), "intel+nvidia");
        let none = GpuVendors::from_vendor_ids(Vec::<String>::new());
        assert_eq!(none, GpuVendors::default());
        assert_eq!(none.describe(), "none");
        assert!(GpuVendors::from_vendor_ids(["0x1002"]).amd);
    }

    #[test]
    fn gpu_vendors_scan_reads_card_dirs_only() {
        let root = std::env::temp_dir().join(format!("fresco-drm-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        for (dir, vendor) in [
            ("card0", "0x8086\n"),
            ("card1", "0x10de\n"),
            ("renderD128", "0x1002\n"),
        ] {
            std::fs::create_dir_all(root.join(dir).join("device")).unwrap();
            std::fs::write(root.join(dir).join("device/vendor"), vendor).unwrap();
        }
        let v = GpuVendors::scan(&root);
        std::fs::remove_dir_all(&root).ok();
        // renderD* is not a card entry, so AMD must not be reported.
        assert_eq!(
            v,
            GpuVendors {
                intel: true,
                nvidia: true,
                amd: false
            }
        );
        assert_eq!(GpuVendors::scan(&root), GpuVendors::default());
    }

    #[test]
    fn hwdec_selection_matrix() {
        assert_eq!(select_hwdec(false, false, None), "auto-safe");
        assert_eq!(select_hwdec(false, true, None), "auto-copy");
        assert_eq!(select_hwdec(true, false, None), "nvdec,vaapi,auto-safe");
        // Rotated stays copy-back even on NVIDIA (chroma corruption otherwise).
        assert_eq!(select_hwdec(true, true, None), "nvdec-copy,auto-copy");
        // A non-empty override wins verbatim for every combination.
        for nv in [false, true] {
            for rot in [false, true] {
                assert_eq!(select_hwdec(nv, rot, Some("nvdec-copy")), "nvdec-copy");
                assert_eq!(select_hwdec(nv, rot, Some("no")), "no");
                // Empty / blank override is ignored.
                assert_eq!(select_hwdec(nv, rot, Some("")), select_hwdec(nv, rot, None));
                assert_eq!(
                    select_hwdec(nv, rot, Some("  ")),
                    select_hwdec(nv, rot, None)
                );
            }
        }
    }

    #[test]
    fn defaults_from_empty_toml() {
        // An empty file has no `version`, so it reads as legacy (1); loading
        // migrates it to the current version, which is what the default is.
        let mut cfg: Config = toml::from_str("").unwrap();
        assert_eq!(cfg.version, 1);
        cfg.migrate();
        assert_eq!(cfg, Config::default());
        assert!(cfg.autostart);
        assert!(cfg.enabled);
        assert!(cfg.wallpaper.mute);
        assert_eq!(cfg.wallpaper.volume, 50);
        // Absent power_saving key → Reduced: measured to capture nearly all the
        // available GPU saving at 1080p for a barely-visible softening.
        assert_eq!(cfg.power_saving, PowerSaving::Reduced);
        // A config written before 1.1.38 has no icon-peek key, and must still
        // get the peek — that is the whole fix for the Deepin icon report.
        assert_eq!(cfg.dde_icon_peek_secs, DEFAULT_DDE_ICON_PEEK_SECS);
        assert_ne!(DEFAULT_DDE_ICON_PEEK_SECS, 0);
    }

    /// Hover previews are on for everyone who never touched the switch — an
    /// upgrade must not silently turn the feature off — and an explicit `false`
    /// (the user's choice, or the crash sentinel's) survives a save/load.
    #[test]
    fn hover_previews_default_on_and_round_trip_off() {
        assert!(Config::default().hover_previews);
        let absent: Config = toml::from_str("autostart = true").unwrap();
        assert!(
            absent.hover_previews,
            "an old config.toml lost the previews"
        );

        let off: Config = toml::from_str("hover_previews = false").unwrap();
        assert!(!off.hover_previews);
        let back: Config = toml::from_str(&toml::to_string(&off).unwrap()).unwrap();
        assert!(!back.hover_previews, "the off switch did not persist");
    }

    /// An explicit `0` must survive; it is the documented "never yield" escape
    /// hatch, and a `#[serde(default)]` that swallowed it would be a bug.
    #[test]
    fn icon_peek_zero_is_kept() {
        let cfg: Config = toml::from_str("dde_icon_peek_secs = 0").unwrap();
        assert_eq!(cfg.dde_icon_peek_secs, 0);
        let back: Config = toml::from_str(&toml::to_string(&cfg).unwrap()).unwrap();
        assert_eq!(back.dde_icon_peek_secs, 0);
    }

    /// The Deepin icon-mirror opt-in round-trips as the string "mirror", and a
    /// config without the key keeps the default (Auto = restack on dde-shell).
    #[test]
    fn dde_mode_mirror_round_trips() {
        let cfg: Config = toml::from_str("dde_mode = \"mirror\"").unwrap();
        assert_eq!(cfg.dde_mode, DdeMode::Mirror);
        assert!(toml::to_string(&cfg)
            .unwrap()
            .contains("dde_mode = \"mirror\""));
        assert_eq!(Config::default().dde_mode, DdeMode::Auto);
    }

    #[test]
    fn power_saving_reduces_scaler_cost() {
        // Full = quality scalers; cheaper levels drop to bilinear + fewer passes.
        let full = video_scalers(Scaling::Balanced, PowerSaving::Full, false);
        assert_eq!(full.scale, "spline36");
        assert!(full.correct_downscaling && full.linear_downscaling && full.dither);

        let reduced = video_scalers(Scaling::Balanced, PowerSaving::Reduced, false);
        assert_eq!(reduced.scale, "bilinear");
        assert!(!reduced.correct_downscaling && !reduced.linear_downscaling);

        let min = video_scalers(Scaling::High, PowerSaving::Minimum, false);
        assert_eq!(min.scale, "bilinear");
        assert_eq!(min.dscale, "bilinear");
        assert!(!min.dither);
        // High quality is overridden downward by Minimum — power saving wins.
        assert_ne!(min.scale, "lanczos");
    }

    #[test]
    fn chroma_scaler_is_bilinear_whenever_rotated_or_saving() {
        // The green-cast bug: a custom cscale on ROTATED video corrupts chroma.
        // cscale may only be non-bilinear in Full + unrotated.
        assert_ne!(
            video_scalers(Scaling::High, PowerSaving::Full, false).cscale,
            "bilinear"
        );
        assert_eq!(
            video_scalers(Scaling::High, PowerSaving::Full, true).cscale,
            "bilinear"
        );
        for power in [PowerSaving::Reduced, PowerSaving::Minimum] {
            for rotated in [false, true] {
                assert_eq!(
                    video_scalers(Scaling::High, power, rotated).cscale,
                    "bilinear"
                );
            }
        }
    }

    #[test]
    fn legacy_framerate_migrates_to_power_saving() {
        // A config written by 1.1.32 must still load, and its frame-rate cap
        // becomes the equivalent intent: reduce load.
        let cfg: Config = toml::from_str("framerate = 30").unwrap();
        let mut cfg = cfg;
        cfg.migrate();
        assert_eq!(cfg.power_saving, PowerSaving::Reduced);
        assert_eq!(cfg.framerate, 0, "legacy key must not survive migration");

        // framerate = 0 meant "original rate". There is no power_saving key to
        // preserve, so such a config lands on the current default like any
        // other — the legacy key must simply not push it further.
        let mut untouched: Config = toml::from_str("framerate = 0").unwrap();
        untouched.migrate();
        assert_eq!(untouched.power_saving, PowerSaving::default());

        // An explicit power_saving always wins over the legacy key.
        let mut explicit: Config =
            toml::from_str("framerate = 30\npower_saving = \"minimum\"").unwrap();
        explicit.migrate();
        assert_eq!(explicit.power_saving, PowerSaving::Minimum);
    }

    #[test]
    fn effective_transition_per_wallpaper_beats_global_beats_none() {
        let mut cfg = Config::default();
        let mut wp = Wallpaper::default();
        assert_eq!(cfg.effective_transition(&wp), Transition::None);

        cfg.transition = Some(Transition::Fade);
        assert_eq!(cfg.effective_transition(&wp), Transition::Fade);

        wp.transition = Some(Transition::Zoom);
        assert_eq!(cfg.effective_transition(&wp), Transition::Zoom);

        // An explicit "None" on the wallpaper overrides the global default.
        wp.transition = Some(Transition::None);
        assert_eq!(cfg.effective_transition(&wp), Transition::None);

        // A global default written as absent stays absent on disk.
        let text = toml::to_string(&Config::default()).unwrap();
        let top: toml::Value = toml::from_str(&text).unwrap();
        assert!(top.get("transition").is_none(), "{text}");
    }

    #[test]
    fn global_transition_key_is_optional_and_round_trips() {
        let old: Config = toml::from_str("").unwrap();
        assert_eq!(old.transition, None);
        let top: toml::Value = toml::from_str(&toml::to_string(&old).unwrap()).unwrap();
        assert!(top.get("transition").is_none());
        let new: Config = toml::from_str("transition = \"fade\"\n").unwrap();
        assert_eq!(new.transition, Some(Transition::Fade));
        let back: Config = toml::from_str(&toml::to_string(&new).unwrap()).unwrap();
        assert_eq!(back.transition, Some(Transition::Fade));
    }

    /// Per-workspace wallpapers are new: a config written before them loads with
    /// an empty map, the key stays off disk while unused, and entries round-trip.
    #[test]
    fn workspace_wallpapers_are_optional_and_round_trip() {
        let old: Config = toml::from_str("autostart = true").unwrap();
        assert!(old.workspaces.is_empty());
        let top: toml::Value = toml::from_str(&toml::to_string(&old).unwrap()).unwrap();
        assert!(top.get("workspaces").is_none());

        let mut cfg = Config::default();
        cfg.workspaces.insert(
            "2".to_string(),
            Wallpaper {
                path: Some(std::path::PathBuf::from("/a.mp4")),
                ..Wallpaper::default()
            },
        );
        let back: Config = toml::from_str(&toml::to_string(&cfg).unwrap()).unwrap();
        assert_eq!(back.workspaces, cfg.workspaces);
    }

    /// `smooth_loop` (issue #10) is opt-in: a config written before it existed
    /// must parse to off, an off value must not be written back, and an on
    /// value must survive a save.
    #[test]
    fn smooth_loop_is_optional_off_by_default_and_round_trips() {
        let old: Wallpaper = toml::from_str("kind = \"video\"\npath = \"/v.mp4\"\n").unwrap();
        assert!(!old.smooth_loop);
        let off = toml::to_string(&old).unwrap();
        assert!(!off.contains("smooth_loop"), "{off}");
        let on = Wallpaper {
            smooth_loop: true,
            ..old
        };
        let text = toml::to_string(&on).unwrap();
        assert!(text.contains("smooth_loop = true"), "{text}");
        let back: Wallpaper = toml::from_str(&text).unwrap();
        assert!(back.smooth_loop);
    }

    /// A config that names the effect the old way must keep loading, and must
    /// land on a value the picker can actually show.
    #[test]
    fn legacy_slideshow_transition_migrates_to_the_wallpaper() {
        let mut cfg: Config = toml::from_str(
            "[wallpaper]\nkind = \"slideshow\"\n[wallpaper.slideshow]\nfolder = \"/pics\"\ntransition = \"kenburns\"",
        )
        .unwrap();
        cfg.migrate();
        assert_eq!(cfg.wallpaper.transition, Some(Transition::KenBurns));
        // The slideshow's copy stays in step so an older daemon still reads it.
        assert_eq!(
            cfg.wallpaper.slideshow.as_ref().unwrap().transition,
            Transition::KenBurns
        );

        // An explicit wallpaper-level value wins over the legacy one.
        let mut explicit: Config = toml::from_str(
            "[wallpaper]\ntransition = \"zoom\"\n[wallpaper.slideshow]\nfolder = \"/pics\"\ntransition = \"kenburns\"",
        )
        .unwrap();
        explicit.migrate();
        assert_eq!(explicit.wallpaper.transition, Some(Transition::Zoom));
    }

    /// Before config version 2 the stored `"none"` meant "inherit", at every
    /// place a Wallpaper lives. An upgrade must turn each one into unset, or
    /// the per-wallpaper "Default" would start silently overriding the global
    /// transition for everyone.
    #[test]
    fn version_one_none_becomes_default_everywhere() {
        let mut cfg: Config = toml::from_str(
            "[wallpaper]\ntransition = \"none\"\n\
             [monitors.\"HDMI-1\"]\ntransition = \"none\"\n\
             [browser_wallpaper]\ntransition = \"none\"\n\
             [schedule.day]\ntransition = \"none\"\n\
             [schedule.night]\ntransition = \"zoom\"\n\
             [lockscreen]\n[lockscreen.wallpaper]\ntransition = \"none\"\n",
        )
        .unwrap();
        assert_eq!(cfg.version, 1, "a file with no version key is version 1");
        cfg.migrate();
        assert_eq!(cfg.version, 2);
        assert_eq!(cfg.wallpaper.transition, None);
        assert_eq!(cfg.monitors["HDMI-1"].transition, None);
        assert_eq!(cfg.browser_wallpaper.as_ref().unwrap().transition, None);
        let sched = cfg.schedule.as_ref().unwrap();
        assert_eq!(sched.day.as_ref().unwrap().transition, None);
        assert_eq!(
            sched.night.as_ref().unwrap().transition,
            Some(Transition::Zoom)
        );
        let ls = cfg.lockscreen.as_ref().unwrap().wallpaper.as_ref().unwrap();
        assert_eq!(ls.transition, None);
        assert_eq!(cfg.effective_transition(&cfg.wallpaper), Transition::None);
    }

    /// The old "inherit" also fell through to a slideshow's own legacy
    /// transition; that must keep working after the "none" -> unset change.
    #[test]
    fn version_one_none_still_lifts_the_slideshow_transition() {
        let mut cfg: Config = toml::from_str(
            "[wallpaper]\ntransition = \"none\"\n[wallpaper.slideshow]\nfolder = \"/pics\"\ntransition = \"zoom\"",
        )
        .unwrap();
        cfg.migrate();
        assert_eq!(cfg.wallpaper.transition, Some(Transition::Zoom));
    }

    /// From version 2 on, "none" is a real choice and survives a load, and the
    /// unset value is not written at all.
    #[test]
    fn version_two_explicit_none_is_kept() {
        let mut cfg: Config =
            toml::from_str("version = 2\n[wallpaper]\ntransition = \"none\"\n").unwrap();
        cfg.migrate();
        assert_eq!(cfg.wallpaper.transition, Some(Transition::None));
        let text = toml::to_string_pretty(&cfg).unwrap();
        let back: Config = toml::from_str(&text).unwrap();
        assert_eq!(back.wallpaper.transition, Some(Transition::None), "{text}");

        let fresh = Config::default();
        assert_eq!(fresh.version, 2);
        let text = toml::to_string_pretty(&fresh).unwrap();
        assert!(!text.contains("transition"), "{text}");
    }

    /// `recursive` is new: configs written before it must stay flat, and a flat
    /// slideshow must not write the key (an older daemon ignores unknown keys,
    /// but there is no reason to litter every config with a `false`).
    #[test]
    fn slideshow_recursive_defaults_off_and_round_trips() {
        let old: Config = toml::from_str(
            "[wallpaper]\nkind = \"slideshow\"\n[wallpaper.slideshow]\nfolder = \"/pics\"",
        )
        .unwrap();
        assert!(!old.wallpaper.slideshow.as_ref().unwrap().recursive);
        assert!(!toml::to_string(&old).unwrap().contains("recursive"));

        let deep: Config = toml::from_str(
            "[wallpaper]\nkind = \"slideshow\"\n[wallpaper.slideshow]\nfolder = \"/pics\"\nrecursive = true",
        )
        .unwrap();
        assert!(deep.wallpaper.slideshow.as_ref().unwrap().recursive);
        let back: Config = toml::from_str(&toml::to_string(&deep).unwrap()).unwrap();
        assert!(back.wallpaper.slideshow.unwrap().recursive);
    }

    /// `transition = "crossfade"` is on disk for real users. It must still
    /// parse — and then become the fade it always was, because it never
    /// dissolved anything and the picker no longer offers the name.
    #[test]
    fn crossfade_still_parses_and_folds_onto_fade() {
        let raw: Config = toml::from_str("[wallpaper]\ntransition = \"crossfade\"").unwrap();
        assert_eq!(
            raw.wallpaper.transition,
            Some(Transition::Crossfade),
            "the key must keep deserialising, migration is a separate step"
        );

        let mut cfg = raw;
        cfg.migrate();
        assert_eq!(cfg.wallpaper.transition, Some(Transition::Fade));

        // Everywhere a Wallpaper can hide, not just the default one.
        let mut nested: Config = toml::from_str(
            "[monitors.\"HDMI-1\"]\ntransition = \"crossfade\"\n[browser_wallpaper]\ntransition = \"crossfade\"\n[schedule.day]\ntransition = \"crossfade\"\n[schedule.night]\ntransition = \"crossfade\"",
        )
        .unwrap();
        nested.migrate();
        assert_eq!(nested.monitors["HDMI-1"].transition, Some(Transition::Fade));
        assert_eq!(
            nested.browser_wallpaper.as_ref().unwrap().transition,
            Some(Transition::Fade)
        );
        let sched = nested.schedule.as_ref().unwrap();
        assert_eq!(
            sched.day.as_ref().unwrap().transition,
            Some(Transition::Fade)
        );
        assert_eq!(
            sched.night.as_ref().unwrap().transition,
            Some(Transition::Fade)
        );
    }

    /// Every variant must survive a TOML round trip — the picker writes them,
    /// and a value that cannot be read back would silently reset on next load.
    #[test]
    fn every_transition_round_trips_through_toml() {
        for t in [
            Transition::None,
            Transition::Crossfade,
            Transition::Fade,
            Transition::Slide,
            Transition::KenBurns,
            Transition::Zoom,
            Transition::Blur,
            Transition::Wipe,
            Transition::Grow,
            Transition::Outer,
            Transition::Dissolve,
        ] {
            let mut cfg = Config::default();
            cfg.wallpaper.transition = Some(t);
            let text = toml::to_string_pretty(&cfg).unwrap();
            let back: Config = toml::from_str(&text).unwrap();
            assert_eq!(
                back.wallpaper.transition,
                Some(t),
                "{t:?} did not round trip"
            );
        }
    }

    #[test]
    fn legacy_per_wallpaper_framerate_migrates() {
        let mut cfg: Config = toml::from_str("[wallpaper]\nframerate = 24").unwrap();
        cfg.migrate();
        assert_eq!(cfg.wallpaper.power_saving, Some(PowerSaving::Reduced));
        assert_eq!(cfg.wallpaper.framerate, None);
    }

    #[test]
    fn effective_power_saving_prefers_override_then_global() {
        let mut w = Wallpaper::default();
        // No override → inherit the global default.
        assert_eq!(
            w.effective_power_saving(PowerSaving::Full),
            PowerSaving::Full
        );
        assert_eq!(
            w.effective_power_saving(PowerSaving::Reduced),
            PowerSaving::Reduced
        );
        // Override wins, including forcing Full back on under a saving default.
        w.power_saving = Some(PowerSaving::Minimum);
        assert_eq!(
            w.effective_power_saving(PowerSaving::Full),
            PowerSaving::Minimum
        );
        w.power_saving = Some(PowerSaving::Full);
        assert_eq!(
            w.effective_power_saving(PowerSaving::Minimum),
            PowerSaving::Full
        );
    }

    #[test]
    fn power_saving_roundtrips_through_toml() {
        let cfg = Config {
            power_saving: PowerSaving::Reduced,
            ..Config::default()
        };
        let s = toml::to_string(&cfg).unwrap();
        let back: Config = toml::from_str(&s).unwrap();
        assert_eq!(back.power_saving, PowerSaving::Reduced);
    }

    #[test]
    fn performance_mode_defaults_off_and_changes_nothing() {
        let cfg: Config = toml::from_str("").unwrap();
        assert!(!cfg.performance_mode);
        let w = Wallpaper {
            power_saving: Some(PowerSaving::Full),
            ..Wallpaper::default()
        };
        let cfg = Config {
            power_saving: PowerSaving::Reduced,
            low_memory: false,
            pause_on_covered: false,
            pause_other_monitors: false,
            widgets: Some(Widgets::default()),
            ..Config::default()
        };
        assert!(cfg.effective_widgets().is_some());
        assert_eq!(cfg.effective_power_saving(&w), PowerSaving::Full);
        assert_eq!(
            cfg.effective_power_saving(&Wallpaper::default()),
            PowerSaving::Reduced
        );
        assert!(!cfg.effective_low_memory());
        assert!(!cfg.effective_pause_on_covered());
        assert!(cfg.effective_hover_previews());
    }

    /// The lock screen alone keeps the daemon wanted when the desktop wallpaper
    /// is off, and a stopped desktop runs no widgets.
    #[test]
    fn the_lock_screen_alone_keeps_the_daemon_wanted() {
        let lock = |enabled| {
            Some(LockScreen {
                enabled,
                ..LockScreen::default()
            })
        };
        let cfg = |enabled, lockscreen| Config {
            enabled,
            lockscreen,
            widgets: Some(Widgets::default()),
            ..Config::default()
        };
        assert!(cfg(true, None).daemon_wanted());
        assert!(cfg(true, lock(false)).daemon_wanted());
        assert!(cfg(false, lock(true)).daemon_wanted());
        assert!(!cfg(false, lock(false)).daemon_wanted());
        assert!(!cfg(false, None).daemon_wanted());
        assert!(cfg(true, None).effective_widgets().is_some());
        assert!(cfg(false, lock(true)).effective_widgets().is_none());
    }

    #[test]
    fn stopping_the_desktop_keeps_the_wallpaper_only_for_the_lock_screen() {
        let playing = |lockscreen| {
            let mut c = Config {
                lockscreen,
                ..Config::default()
            };
            c.wallpaper.path = Some(PathBuf::from("/w/a.mp4"));
            c.monitors.insert("DP-1".into(), c.wallpaper.clone());
            c
        };
        let lock_on = Some(LockScreen {
            enabled: true,
            ..LockScreen::default()
        });

        let mut with_lock = playing(lock_on);
        assert!(with_lock.stop_desktop(), "the daemon stays for the lock");
        assert!(!with_lock.enabled);
        assert!(with_lock.wallpaper.path.is_some() && !with_lock.monitors.is_empty());

        let mut without = playing(None);
        assert!(!without.stop_desktop(), "nothing left to run");
        assert!(!without.enabled);
        assert!(without.wallpaper.path.is_none() && without.monitors.is_empty());
    }

    #[test]
    fn performance_mode_overrides_at_runtime_and_keeps_the_users_values() {
        let w = Wallpaper {
            power_saving: Some(PowerSaving::Full),
            ..Wallpaper::default()
        };
        let widgets = Widgets {
            visualizer: Visualizer {
                enabled: true,
                ..Visualizer::default()
            },
            ..Widgets::default()
        };
        let cfg = Config {
            performance_mode: true,
            power_saving: PowerSaving::Full,
            hover_previews: true,
            widgets: Some(widgets.clone()),
            wallpaper: w.clone(),
            ..Config::default()
        };
        // Everything is forced down, even past a wallpaper's own Full override.
        assert!(cfg.effective_widgets().is_none());
        assert_eq!(cfg.effective_power_saving(&w), PowerSaving::Minimum);
        assert!(cfg.effective_low_memory());
        assert!(cfg.effective_pause_on_covered());
        assert!(!cfg.effective_hover_previews());
        // ...without touching what the user chose.
        assert_eq!(cfg.power_saving, PowerSaving::Full);
        assert!(!cfg.low_memory && !cfg.pause_on_covered && cfg.hover_previews);
        assert_eq!(cfg.widgets.as_ref(), Some(&widgets));
        assert_eq!(cfg.wallpaper.power_saving, Some(PowerSaving::Full));
        // Saved and reloaded, then switched off: all of it comes straight back.
        let mut back: Config = toml::from_str(&toml::to_string(&cfg).unwrap()).unwrap();
        assert!(back.performance_mode);
        back.performance_mode = false;
        assert_eq!(back.effective_widgets(), Some(&widgets));
        assert_eq!(back.effective_power_saving(&w), PowerSaving::Full);
        assert!(!back.effective_low_memory());
        assert!(!back.effective_pause_on_covered());
        assert!(back.effective_hover_previews());
    }

    #[test]
    fn roundtrip() {
        let mut cfg = Config::default();
        cfg.wallpaper.kind = Kind::Playlist;
        cfg.wallpaper.paths = vec!["/a.mp4".into(), "/b.webm".into()];
        cfg.wallpaper.crop = Some(Crop {
            x: 0.1,
            y: 0.2,
            w: 0.5,
            h: 0.5,
        });
        cfg.pause_on_battery = true;
        cfg.pause_on_covered = true;
        cfg.pause_other_monitors = true;
        cfg.monitors.insert(
            "HDMI-1".into(),
            Wallpaper {
                kind: Kind::Image,
                path: Some("/p.png".into()),
                ..Default::default()
            },
        );
        let text = toml::to_string_pretty(&cfg).unwrap();
        let back: Config = toml::from_str(&text).unwrap();
        assert_eq!(cfg, back);
    }

    #[test]
    fn save_load_file() {
        let dir = std::env::temp_dir().join(format!("fresco-test-{}", std::process::id()));
        let path = dir.join("config.toml");
        let cfg = Config {
            enabled: false,
            ..Default::default()
        };
        cfg.save_to(&path).unwrap();
        let back = Config::load_from(&path).unwrap();
        assert_eq!(cfg, back);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn crop_to_mpv_zoom_pan() {
        // Full frame: no zoom, no pan.
        let (z, px, py) = (Crop {
            x: 0.0,
            y: 0.0,
            w: 1.0,
            h: 1.0,
        })
        .to_mpv_zoom_pan();
        assert!(z.abs() < 1e-9 && px.abs() < 1e-9 && py.abs() < 1e-9);
        // Center 50%: zoom 1 stop, no pan.
        let (z, px, py) = (Crop {
            x: 0.25,
            y: 0.25,
            w: 0.5,
            h: 0.5,
        })
        .to_mpv_zoom_pan();
        assert!((z - 1.0).abs() < 1e-9 && px.abs() < 1e-9 && py.abs() < 1e-9);
        // Top-left quarter: zoom 1 stop, pan right+down by 0.5.
        let (z, px, py) = (Crop {
            x: 0.0,
            y: 0.0,
            w: 0.5,
            h: 0.5,
        })
        .to_mpv_zoom_pan();
        assert!((z - 1.0).abs() < 1e-9 && (px - 0.5).abs() < 1e-9 && (py - 0.5).abs() < 1e-9);
    }

    #[test]
    fn crop_sanitize() {
        // Out-of-bounds rect gets clamped.
        let c = Crop {
            x: 0.9,
            y: -0.5,
            w: 0.5,
            h: 0.5,
        }
        .sanitized()
        .unwrap();
        assert!((c.x + c.w) <= 1.0 + f64::EPSILON);
        assert!(c.y >= 0.0);
        // Full-frame crop collapses to None.
        assert!(Crop {
            x: 0.0,
            y: 0.0,
            w: 1.0,
            h: 1.0
        }
        .sanitized()
        .is_none());
    }

    #[test]
    fn per_monitor_override() {
        let mut cfg = Config::default();
        cfg.wallpaper.path = Some("/default.mp4".into());
        cfg.monitors.insert(
            "DP-2".into(),
            Wallpaper {
                path: Some("/other.mp4".into()),
                ..Default::default()
            },
        );
        assert_eq!(
            cfg.wallpaper_for("DP-2").path.as_deref().unwrap().to_str(),
            Some("/other.mp4")
        );
        assert_eq!(
            cfg.wallpaper_for("eDP-1").path.as_deref().unwrap().to_str(),
            Some("/default.mp4")
        );
    }

    #[test]
    fn widgets_absent_unless_configured() {
        // Every config.toml written before widgets existed must keep working
        // and must not acquire a widget layer by accident.
        let cfg: Config = toml::from_str("").unwrap();
        assert_eq!(cfg.widgets, None);

        let legacy: Config = toml::from_str(
            "version = 1\nenabled = true\n\n[wallpaper]\nkind = \"video\"\npath = \"/a.mp4\"\n",
        )
        .unwrap();
        assert_eq!(legacy.widgets, None);
    }

    #[test]
    fn empty_widgets_table_leaves_lyrics_disabled() {
        // Product guarantee, not an implementation detail: asking for the
        // widgets block never by itself puts text on someone's desktop.
        let cfg: Config = toml::from_str("[widgets]\n").unwrap();
        let w = cfg.widgets.expect("[widgets] table must deserialize");
        assert!(!w.lyrics.enabled, "lyrics must default to OFF");
        assert_eq!(w, Widgets::default());
        assert_eq!(w.monitor, None, "None = primary output only");
        // The rest of the defaults come along even though the table was empty.
        assert_eq!(w.lyrics.style, LyricStylePreset::Minimal);
        assert_eq!(w.lyrics.anchor, LyricAnchor::BottomCenter);
        assert_eq!(w.lyrics.margin_px, 48);
        assert_eq!(w.lyrics.font_size_pt, 28);
        assert!(w.lyrics.accent_follow);
        assert!(!w.lyrics.show_next_line);
        assert!(
            !w.lyrics.show_track_info,
            "the now-playing readout is opt-in, not a second widget by default"
        );
        assert_eq!(w.lyrics.offset_ms, 0);
        assert_eq!(w.lyrics.folder, None);
    }

    #[test]
    fn widgets_roundtrip_through_toml() {
        let cfg = Config {
            widgets: Some(Widgets {
                theme: WidgetTheme::Light,
                lyrics: Lyrics {
                    enabled: true,
                    style: LyricStylePreset::Card,
                    anchor: LyricAnchor::TopRight,
                    margin_px: 96,
                    font_size_pt: 42,
                    accent_follow: false,
                    colour: Some("#FF00AA".into()),
                    show_next_line: true,
                    show_track_info: true,
                    // Negative offsets matter: a .lrc timed against a version
                    // with a longer intro needs the lines pulled earlier.
                    offset_ms: -350,
                    folder: Some("/home/u/Music/lyrics".into()),
                },
                clock: Clock {
                    enabled: true,
                    theme: ClockThemeCfg::Segment,
                    anchor: LyricAnchor::TopLeft,
                    font_size_pt: 96,
                    margin_px: 24,
                    show_seconds: true,
                    show_date: true,
                    use_24h: false,
                    accent_follow: false,
                    ..Clock::default()
                },
                visualizer: Visualizer {
                    enabled: true,
                    style: VisualizerStyleCfg::Ring,
                    anchor: LyricAnchor::MidRight,
                    width_pct: 35,
                    height_px: 300,
                    margin_px: 12,
                    bands: 64,
                    accent_follow: false,
                    colour: "#FF0000".into(),
                    gradient: GradientMode::Spectrum,
                    colour_end: "#00FF00".into(),
                    opacity: 140,
                    rounded: false,
                },
                disc: Disc {
                    enabled: true,
                    anchor: LyricAnchor::BottomLeft,
                    size_px: 400,
                    margin_px: 8,
                    spin: false,
                    opacity: 90,
                },
                world_clock: WorldClock {
                    enabled: true,
                    zones: vec![
                        WorldZone {
                            tz: "Asia/Tokyo".into(),
                            label: "Home".into(),
                        },
                        WorldZone {
                            tz: "America/New_York".into(),
                            label: String::new(),
                        },
                    ],
                    float_on_top: true,
                    anchor: LyricAnchor::BottomLeft,
                    font_size_pt: 30,
                    margin_px: 12,
                },
                monitor: Some("DP-1".into()),
            }),
            ..Config::default()
        };
        let s = toml::to_string(&cfg).unwrap();
        let back: Config = toml::from_str(&s).unwrap();
        assert_eq!(back, cfg, "every widgets field must survive a round trip");
        assert_eq!(back.widgets, cfg.widgets);
    }

    #[test]
    fn fully_populated_lyrics_parses() {
        let cfg: Config = toml::from_str(
            r#"
[widgets]
monitor = "DP-1"

[widgets.lyrics]
enabled = true
style = "karaoke"
anchor = "midleft"
margin_px = 24
font_size_pt = 36
accent_follow = false
show_next_line = true
show_track_info = true
offset_ms = 250
folder = "/srv/lyrics"
"#,
        )
        .unwrap();
        let w = cfg.widgets.unwrap();
        assert_eq!(w.monitor.as_deref(), Some("DP-1"));
        assert!(w.lyrics.enabled);
        assert_eq!(w.lyrics.style, LyricStylePreset::Karaoke);
        assert_eq!(w.lyrics.anchor, LyricAnchor::MidLeft);
        assert_eq!(w.lyrics.margin_px, 24);
        assert_eq!(w.lyrics.font_size_pt, 36);
        assert!(!w.lyrics.accent_follow);
        assert!(w.lyrics.show_next_line);
        assert!(w.lyrics.show_track_info);
        assert_eq!(w.lyrics.offset_ms, 250);
        assert_eq!(
            w.lyrics.folder.as_deref(),
            Some(std::path::Path::new("/srv/lyrics"))
        );
    }

    #[test]
    fn lyric_enum_spellings_are_stable() {
        // These strings are the config file's public surface; renaming a
        // variant must not silently invalidate everyone's config.toml.
        for (text, want) in [
            ("minimal", LyricStylePreset::Minimal),
            ("karaoke", LyricStylePreset::Karaoke),
            ("subtitle", LyricStylePreset::Subtitle),
            ("card", LyricStylePreset::Card),
        ] {
            let cfg: Config =
                toml::from_str(&format!("[widgets.lyrics]\nstyle = \"{text}\"")).unwrap();
            assert_eq!(cfg.widgets.unwrap().lyrics.style, want, "style {text}");
        }
        // Nine-point grid: multi-word variants lowercase with no separator,
        // exactly as Transition::KenBurns serialises as "kenburns".
        for (text, want) in [
            ("topleft", LyricAnchor::TopLeft),
            ("topcenter", LyricAnchor::TopCenter),
            ("topright", LyricAnchor::TopRight),
            ("midleft", LyricAnchor::MidLeft),
            ("midcenter", LyricAnchor::MidCenter),
            ("midright", LyricAnchor::MidRight),
            ("bottomleft", LyricAnchor::BottomLeft),
            ("bottomcenter", LyricAnchor::BottomCenter),
            ("bottomright", LyricAnchor::BottomRight),
        ] {
            let cfg: Config =
                toml::from_str(&format!("[widgets.lyrics]\nanchor = \"{text}\"")).unwrap();
            assert_eq!(cfg.widgets.unwrap().lyrics.anchor, want, "anchor {text}");
            // ...and we write back what we read. Serialised from the lyric
            // block alone: [widgets.clock] carries an `anchor` key of its own,
            // so a whole-Widgets dump could satisfy this from the wrong table.
            let l = Lyrics {
                anchor: want,
                ..Lyrics::default()
            };
            assert!(
                toml::to_string(&l)
                    .unwrap()
                    .contains(&format!("anchor = \"{text}\"")),
                "anchor {text} must serialize back to the same spelling"
            );
        }
    }

    #[test]
    fn track_info_is_opt_in_and_survives_a_round_trip() {
        // A config written before this key existed — and every config written
        // by someone who does not want a now-playing block — must keep the
        // lyric line alone.
        let old: Config = toml::from_str("[widgets.lyrics]\nenabled = true\n").unwrap();
        assert!(!old.widgets.unwrap().lyrics.show_track_info);

        // ...and setting it is remembered, on its own, without dragging any
        // other lyric field off its default.
        let l = Lyrics {
            show_track_info: true,
            ..Lyrics::default()
        };
        let text = toml::to_string(&l).unwrap();
        assert!(text.contains("show_track_info = true"), "got:\n{text}");
        let back: Lyrics = toml::from_str(&text).unwrap();
        assert_eq!(back, l);
        assert!(!back.show_next_line, "an unrelated switch must stay off");
    }

    #[test]
    fn empty_widgets_table_leaves_clock_disabled() {
        // Same product guarantee as the lyric case: naming the block, or
        // configuring the *other* widget, never puts a clock on the desktop.
        let cfg: Config = toml::from_str("[widgets]\n").unwrap();
        let w = cfg.widgets.expect("[widgets] table must deserialize");
        assert!(!w.clock.enabled, "clock must default to OFF");
        assert_eq!(w.clock, Clock::default());

        let lyrics_only: Config = toml::from_str("[widgets.lyrics]\nenabled = true\n").unwrap();
        let w = lyrics_only.widgets.unwrap();
        assert!(w.lyrics.enabled);
        assert!(!w.clock.enabled, "absent [widgets.clock] must stay off");
        assert_eq!(w.clock, Clock::default(), "and take every other default");
    }

    #[test]
    fn clock_defaults_are_the_cheap_ones() {
        // The defaults are the power contract, so they are pinned by value and
        // not merely "whatever Default says".
        let c = Clock::default();
        assert!(!c.enabled);
        // NOS, not Digital: it is the only theme the picker offers while the
        // others are reworked. It draws more per repaint than Digital did (a
        // ring of discrete dots and a dot-matrix face, against plain text), but
        // the power contract is the *cadence* the rest of this test pins — no
        // seconds, no date — and that is unchanged.
        assert_eq!(c.theme, ClockThemeCfg::Nos);
        assert_eq!(c.anchor, LyricAnchor::TopRight, "clear of icons and docks");
        assert_eq!(c.font_size_pt, 64);
        assert_eq!(c.margin_px, 56);
        assert!(
            !c.show_seconds,
            "seconds redraw 60x more often; never a default"
        );
        assert!(!c.show_date);
        assert!(
            c.use_24h,
            "fixed-width HH:MM, and the rest of the config agrees"
        );
        assert!(c.accent_follow, "matches Lyrics::accent_follow");
        // NOS customisation is opt-in: unset means the theme's own look.
        assert!(c.number_colour.is_none() && c.dot_colour.is_none());
        assert_eq!(c.opacity, 255);
        assert!(c.show_day_left);
        // A [widgets.clock] table with nothing in it must produce exactly that.
        let cfg: Config = toml::from_str("[widgets.clock]\n").unwrap();
        assert_eq!(cfg.widgets.unwrap().clock, c);
        // And an unset colour is not written out, so the file stays as it was.
        let written = toml::to_string(&c).unwrap();
        assert!(!written.contains("colour"), "{written}");
    }

    #[test]
    fn a_clock_table_from_before_the_customisation_keys_renders_the_same() {
        let cfg: Config =
            toml::from_str("[widgets.clock]\nenabled = true\ntheme = \"nos\"\nuse_24h = false\n")
                .unwrap();
        let c = cfg.widgets.unwrap().clock;
        assert!(c.enabled && !c.use_24h);
        assert_eq!(c.theme, ClockThemeCfg::Nos);
        assert_eq!(
            (c.number_colour, c.dot_colour, c.opacity, c.show_day_left),
            (None, None, 255, true)
        );
    }

    #[test]
    fn fully_populated_clock_parses() {
        let cfg: Config = toml::from_str(
            r##"
[widgets.clock]
enabled = true
theme = "stacked"
anchor = "bottomright"
font_size_pt = 120
margin_px = 12
show_seconds = true
show_date = true
use_24h = false
accent_follow = false
number_colour = "#abc"
dot_colour = "1c1c1e"
opacity = 128
show_day_left = false
"##,
        )
        .unwrap();
        let c = cfg.widgets.unwrap().clock;
        assert_eq!(c.number_colour.as_deref(), Some("#AABBCC"));
        assert_eq!(c.dot_colour.as_deref(), Some("#1C1C1E"));
        assert_eq!(c.opacity, 128);
        assert!(!c.show_day_left);
        assert!(c.enabled);
        assert_eq!(c.theme, ClockThemeCfg::Stacked);
        assert_eq!(c.anchor, LyricAnchor::BottomRight);
        assert_eq!(c.font_size_pt, 120);
        assert_eq!(c.margin_px, 12);
        assert!(c.show_seconds);
        assert!(c.show_date);
        assert!(!c.use_24h);
        assert!(!c.accent_follow);
    }

    #[test]
    fn clock_roundtrip_through_toml() {
        // Every field set away from its default, so a dropped #[serde] attribute
        // shows up as a mismatch rather than as a coincidence.
        let c = Clock {
            enabled: true,
            theme: ClockThemeCfg::Wordy,
            anchor: LyricAnchor::MidCenter,
            font_size_pt: 33,
            margin_px: 7,
            show_seconds: true,
            show_date: true,
            use_24h: false,
            accent_follow: false,
            number_colour: Some("#AABBCC".into()),
            dot_colour: Some("#1C1C1E".into()),
            opacity: 128,
            show_day_left: false,
        };
        let cfg = Config {
            widgets: Some(Widgets {
                clock: c.clone(),
                ..Widgets::default()
            }),
            ..Config::default()
        };
        let s = toml::to_string(&cfg).unwrap();
        let back: Config = toml::from_str(&s).unwrap();
        assert_eq!(back, cfg, "every clock field must survive a round trip");
        assert_eq!(back.widgets.unwrap().clock, c);
    }

    #[test]
    fn clock_enum_spellings_are_stable() {
        // These strings are the config file's public surface; renaming a
        // variant must not silently invalidate everyone's config.toml.
        for (text, want) in [
            ("digital", ClockThemeCfg::Digital),
            ("minimal", ClockThemeCfg::Minimal),
            ("segment", ClockThemeCfg::Segment),
            ("stacked", ClockThemeCfg::Stacked),
            ("wordy", ClockThemeCfg::Wordy),
        ] {
            let cfg: Config =
                toml::from_str(&format!("[widgets.clock]\ntheme = \"{text}\"")).unwrap();
            assert_eq!(cfg.widgets.unwrap().clock.theme, want, "theme {text}");
            let c = Clock {
                theme: want,
                ..Clock::default()
            };
            assert!(
                toml::to_string(&c)
                    .unwrap()
                    .contains(&format!("theme = \"{text}\"")),
                "theme {text} must serialize back to the same spelling"
            );
        }
        // The clock shares the lyric anchor enum, so it must also share every
        // spelling — one placement vocabulary, not two that can drift apart.
        for (text, want) in [
            ("topleft", LyricAnchor::TopLeft),
            ("topcenter", LyricAnchor::TopCenter),
            ("topright", LyricAnchor::TopRight),
            ("midleft", LyricAnchor::MidLeft),
            ("midcenter", LyricAnchor::MidCenter),
            ("midright", LyricAnchor::MidRight),
            ("bottomleft", LyricAnchor::BottomLeft),
            ("bottomcenter", LyricAnchor::BottomCenter),
            ("bottomright", LyricAnchor::BottomRight),
        ] {
            let cfg: Config =
                toml::from_str(&format!("[widgets.clock]\nanchor = \"{text}\"")).unwrap();
            assert_eq!(cfg.widgets.unwrap().clock.anchor, want, "anchor {text}");
            let c = Clock {
                anchor: want,
                ..Clock::default()
            };
            assert!(
                toml::to_string(&c)
                    .unwrap()
                    .contains(&format!("anchor = \"{text}\"")),
                "anchor {text} must serialize back to the same spelling"
            );
        }
    }

    #[test]
    fn empty_widgets_table_leaves_visualizer_and_disc_disabled() {
        // The same product guarantee the lyric and clock cases make, and for
        // the visualiser it is stronger than cosmetic: `enabled = false` is
        // what keeps Fresco from ever opening an audio capture stream.
        let cfg: Config = toml::from_str("[widgets]\n").unwrap();
        let w = cfg.widgets.expect("[widgets] table must deserialize");
        assert!(
            !w.visualizer.enabled,
            "the visualiser listens to system audio; it must default to OFF"
        );
        assert!(!w.disc.enabled, "album art must default to OFF");
        assert_eq!(w, Widgets::default());

        // Configuring one widget must not switch on another.
        let others: Config =
            toml::from_str("[widgets.lyrics]\nenabled = true\n[widgets.clock]\nenabled = true\n")
                .unwrap();
        let w = others.widgets.unwrap();
        assert!(w.lyrics.enabled && w.clock.enabled);
        assert!(!w.visualizer.enabled, "absent table must stay off");
        assert!(!w.disc.enabled, "absent table must stay off");
        assert_eq!(w.visualizer, Visualizer::default());
        assert_eq!(w.disc, Disc::default());
    }

    #[test]
    fn visualizer_defaults_are_pinned() {
        // Pinned by value, not by "whatever Default says": `enabled` is a
        // privacy promise and the rest is the shape people first see.
        let v = Visualizer::default();
        assert!(!v.enabled, "no audio capture without an explicit opt-in");
        assert_eq!(v.style, VisualizerStyleCfg::Bars);
        assert_eq!(v.anchor, LyricAnchor::BottomCenter, "a spectrum is a floor");
        assert_eq!(v.width_pct, 60);
        assert_eq!(v.height_px, 120);
        assert_eq!(v.margin_px, 48);
        assert_eq!(v.bands, 32);
        assert!(v.accent_follow, "matches Lyrics and Clock");
        assert_eq!(v.colour, "#FFFFFF", "white is what the renderer draws");
        assert_eq!(v.gradient, GradientMode::None, "a ramp is asked for");
        assert_eq!(v.colour_end, "#FFFFFF", "equal ends, i.e. no ramp at all");
        assert_eq!(v.opacity, 220, "motion at full strength pulls the eye");
        assert!(v.rounded);
        // An empty [widgets.visualizer] table must produce exactly that.
        let cfg: Config = toml::from_str("[widgets.visualizer]\n").unwrap();
        assert_eq!(cfg.widgets.unwrap().visualizer, v);
    }

    #[test]
    fn disc_defaults_are_pinned() {
        let d = Disc::default();
        assert!(!d.enabled);
        assert_eq!(
            d.anchor,
            LyricAnchor::BottomRight,
            "the one corner no other widget defaults to"
        );
        assert_eq!(d.size_px, 220);
        assert_eq!(d.margin_px, 48);
        assert!(d.spin, "a record that does not turn is a circle");
        assert_eq!(d.opacity, 255, "a faded cover reads as a rendering fault");
        let cfg: Config = toml::from_str("[widgets.disc]\n").unwrap();
        assert_eq!(cfg.widgets.unwrap().disc, d);

        // Every widget's default anchor is distinct, so switching all four on
        // without touching anything else cannot stack two in one corner.
        let w = Widgets::default();
        let corners = [w.clock.anchor, w.disc.anchor];
        assert_ne!(corners[0], corners[1]);
        assert_ne!(w.disc.anchor, w.lyrics.anchor);
        assert_ne!(w.disc.anchor, w.visualizer.anchor);
    }

    #[test]
    fn fully_populated_visualizer_and_disc_parse() {
        let cfg: Config = toml::from_str(
            r#"
[widgets.visualizer]
enabled = true
style = "mirror"
anchor = "topcenter"
width_pct = 80
height_px = 200
margin_px = 16
bands = 96
accent_follow = false
opacity = 128
rounded = false

[widgets.disc]
enabled = true
anchor = "midleft"
size_px = 512
margin_px = 4
spin = false
opacity = 200
"#,
        )
        .unwrap();
        let w = cfg.widgets.unwrap();
        let v = w.visualizer;
        assert!(v.enabled);
        assert_eq!(v.style, VisualizerStyleCfg::Mirror);
        assert_eq!(v.anchor, LyricAnchor::TopCenter);
        assert_eq!(v.width_pct, 80);
        assert_eq!(v.height_px, 200);
        assert_eq!(v.margin_px, 16);
        assert_eq!(v.bands, 96);
        assert!(!v.accent_follow);
        assert_eq!(v.opacity, 128);
        assert!(!v.rounded);

        let d = w.disc;
        assert!(d.enabled);
        assert_eq!(d.anchor, LyricAnchor::MidLeft);
        assert_eq!(d.size_px, 512);
        assert_eq!(d.margin_px, 4);
        assert!(!d.spin);
        assert_eq!(d.opacity, 200);
    }

    #[test]
    fn visualizer_and_disc_roundtrip_through_toml() {
        // Every field set away from its default, so a dropped #[serde]
        // attribute shows up as a mismatch rather than as a coincidence.
        let v = Visualizer {
            enabled: true,
            style: VisualizerStyleCfg::Dots,
            anchor: LyricAnchor::TopLeft,
            width_pct: 25,
            height_px: 66,
            margin_px: 3,
            bands: 7,
            accent_follow: false,
            colour: "#123456".into(),
            gradient: GradientMode::Linear,
            colour_end: "#ABCDEF".into(),
            opacity: 11,
            rounded: false,
        };
        let d = Disc {
            enabled: true,
            anchor: LyricAnchor::MidCenter,
            size_px: 999,
            margin_px: 1,
            spin: false,
            opacity: 2,
        };
        let cfg = Config {
            widgets: Some(Widgets {
                visualizer: v.clone(),
                disc: d.clone(),
                ..Widgets::default()
            }),
            ..Config::default()
        };
        let s = toml::to_string(&cfg).unwrap();
        let back: Config = toml::from_str(&s).unwrap();
        assert_eq!(back, cfg, "every field must survive a round trip");
        let w = back.widgets.unwrap();
        assert_eq!(w.visualizer, v);
        assert_eq!(w.disc, d);
    }

    #[test]
    fn world_clock_defaults_and_old_configs() {
        let w = WorldClock::default();
        assert!(
            !w.enabled && !w.float_on_top,
            "off, and on the wallpaper layer"
        );
        assert!(w.zones.is_empty());
        assert_eq!(w.anchor, LyricAnchor::TopRight);
        assert_eq!((w.font_size_pt, w.margin_px), (22, 48));
        // An old config has no key at all; an empty table must give the same.
        let old: Config = toml::from_str("[widgets]\nmonitor = \"DP-1\"\n").unwrap();
        assert_eq!(old.widgets.unwrap().world_clock, w);
        let empty: Config = toml::from_str("[widgets.world_clock]\n").unwrap();
        assert_eq!(empty.widgets.unwrap().world_clock, w);
    }

    #[test]
    fn world_clock_zones_parse_and_round_trip() {
        let cfg: Config = toml::from_str(
            r#"
[widgets.world_clock]
enabled = true
float_on_top = true

[[widgets.world_clock.zones]]
tz = "Asia/Tokyo"
label = "Home"

[[widgets.world_clock.zones]]
tz = "Europe/London"
"#,
        )
        .unwrap();
        let w = cfg.widgets.clone().unwrap().world_clock;
        assert_eq!(w.zones.len(), 2);
        assert_eq!(w.zones[0].label, "Home");
        assert_eq!(w.zones[1].label, "", "label is optional");
        let back: Config = toml::from_str(&toml::to_string(&cfg).unwrap()).unwrap();
        assert_eq!(back, cfg);
    }

    #[test]
    fn visualizer_enum_spellings_are_stable() {
        // These strings are the config file's public surface; renaming a
        // variant must not silently invalidate everyone's config.toml.
        for (text, want) in [
            ("bars", VisualizerStyleCfg::Bars),
            ("mirror", VisualizerStyleCfg::Mirror),
            ("wave", VisualizerStyleCfg::Wave),
            ("dots", VisualizerStyleCfg::Dots),
            ("ring", VisualizerStyleCfg::Ring),
        ] {
            let cfg: Config =
                toml::from_str(&format!("[widgets.visualizer]\nstyle = \"{text}\"")).unwrap();
            assert_eq!(cfg.widgets.unwrap().visualizer.style, want, "style {text}");
            let v = Visualizer {
                style: want,
                ..Visualizer::default()
            };
            assert!(
                toml::to_string(&v)
                    .unwrap()
                    .contains(&format!("style = \"{text}\"")),
                "style {text} must serialize back to the same spelling"
            );
        }
    }

    #[test]
    fn gradient_spellings_are_stable() {
        // As with every other enum here: these strings are the config file's
        // public surface, and a rename would invalidate configs in the field.
        for (text, want) in [
            ("none", GradientMode::None),
            ("linear", GradientMode::Linear),
            ("spectrum", GradientMode::Spectrum),
        ] {
            let cfg: Config =
                toml::from_str(&format!("[widgets.visualizer]\ngradient = \"{text}\"")).unwrap();
            assert_eq!(
                cfg.widgets.unwrap().visualizer.gradient,
                want,
                "gradient {text}"
            );
            let v = Visualizer {
                gradient: want,
                ..Visualizer::default()
            };
            assert!(
                toml::to_string(&v)
                    .unwrap()
                    .contains(&format!("gradient = \"{text}\"")),
                "gradient {text} must serialize back to the same spelling"
            );
        }
        assert_eq!(GradientMode::default(), GradientMode::None);
    }

    #[test]
    fn widget_colours_are_normalised_and_bad_ones_fall_back() {
        // config.toml is hand-editable and the value ends up inside an ASS
        // payload, where a malformed colour costs the whole overlay and not
        // just the tint. So it is caught here, at the edge, once.
        for (raw, want) in [
            ("#3584e4", "#3584E4"),
            ("3584E4", "#3584E4"),
            ("#abc", "#AABBCC"),
            ("  #FFF  ", "#FFFFFF"),
            // Everything unusable becomes plain white rather than a parse error
            // that would cost the user every other setting in the file.
            ("", "#FFFFFF"),
            ("#12345", "#FFFFFF"),
            ("rgb(1,2,3)", "#FFFFFF"),
            ("#GGGGGG", "#FFFFFF"),
            ("cornflowerblue", "#FFFFFF"),
        ] {
            let cfg: Config = toml::from_str(&format!(
                "[widgets.visualizer]\ncolour = \"{raw}\"\ncolour_end = \"{raw}\""
            ))
            .expect("a bad colour must never fail the whole parse");
            let v = cfg.widgets.expect("widgets").visualizer;
            assert_eq!(v.colour, want, "colour {raw:?}");
            assert_eq!(v.colour_end, want, "colour_end {raw:?}");
        }
    }

    #[test]
    fn a_lyric_colour_is_absent_until_it_is_chosen() {
        // Absent means "the preset picks", which is what every existing config
        // already gets: adding this key must not repaint anybody's lyrics.
        assert_eq!(Lyrics::default().colour, None);
        let cfg: Config = toml::from_str("[widgets.lyrics]\n").unwrap();
        assert_eq!(cfg.widgets.unwrap().lyrics.colour, None);
        // Unusable input lands in the same place, for the same reason: a typo
        // should leave the preset alone rather than force the lyric white.
        for raw in ["", "#12345", "not a colour"] {
            let cfg: Config =
                toml::from_str(&format!("[widgets.lyrics]\ncolour = \"{raw}\"")).unwrap();
            assert_eq!(cfg.widgets.unwrap().lyrics.colour, None, "colour {raw:?}");
        }
        let cfg: Config = toml::from_str("[widgets.lyrics]\ncolour = \"#ff8800\"").unwrap();
        assert_eq!(
            cfg.widgets.unwrap().lyrics.colour.as_deref(),
            Some("#FF8800")
        );
        // And an unset colour writes no key at all, so a config file stays as
        // small as the choices actually made in it.
        let text = toml::to_string(&Lyrics::default()).unwrap();
        assert!(!text.contains("colour"), "{text}");
    }

    #[test]
    fn audio_capture_needs_consent_before_the_visualiser_can_run() {
        // The one feature in Fresco that opens a capture stream on everything
        // the machine plays. Consent-first, exactly like telemetry, and
        // enforced where every process reads its config rather than only in the
        // dialog that asks the question.
        assert!(
            !Config::default().audio_capture_consented,
            "nobody has agreed to anything yet"
        );

        // Same throwaway-directory idiom as `save_load_file`, so this test
        // needs no dependency the crate does not already have.
        let dir = std::env::temp_dir().join(format!("fresco-consent-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.toml");

        // A hand-edited config that switches the visualiser on without the
        // flag must come back off. Otherwise the dialog is decoration.
        std::fs::write(
            &path,
            "[widgets.visualizer]\nenabled = true\nstyle = \"ring\"\n",
        )
        .unwrap();
        let cfg = Config::load_from(&path).unwrap();
        let v = cfg.widgets.expect("widgets").visualizer;
        assert!(!v.enabled, "capture started without consent");
        assert_eq!(v.style, VisualizerStyleCfg::Ring, "only `enabled` is reset");

        // With the flag set it stays on, and the flag itself round-trips.
        std::fs::write(
            &path,
            "audio_capture_consented = true\n\n[widgets.visualizer]\nenabled = true\n",
        )
        .unwrap();
        let cfg = Config::load_from(&path).unwrap();
        assert!(cfg.audio_capture_consented);
        assert!(cfg.widgets.as_ref().unwrap().visualizer.enabled);

        // Consent persists across a save/load cycle: it is asked once.
        let saved = dir.join("saved.toml");
        cfg.save_to(&saved).unwrap();
        let back = Config::load_from(&saved).unwrap();
        assert!(back.audio_capture_consented);
        assert!(back.widgets.as_ref().unwrap().visualizer.enabled);
        assert_eq!(back.widgets, cfg.widgets);

        // Withdrawing consent by hand switches the widget off again on the next
        // load, so the file remains the source of truth.
        let text = std::fs::read_to_string(&saved).unwrap().replace(
            "audio_capture_consented = true",
            "audio_capture_consented = false",
        );
        std::fs::write(&saved, text).unwrap();
        let back = Config::load_from(&saved).unwrap();
        assert!(!back.widgets.unwrap().visualizer.enabled);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn unknown_language_falls_back_to_system_instead_of_failing_the_whole_file() {
        // Same throwaway-directory idiom as `save_load_file`, so this test
        // needs no dependency the crate does not already have.
        let dir = std::env::temp_dir().join(format!("fresco-lang-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.toml");

        // A language code this build has never heard of (a newer Fresco's
        // language, or a hand-edited typo) must not take the rest of the file
        // down with it — that is the whole point of `de_language`.
        std::fs::write(&path, "language = \"xx\"\nlast_seen_version = \"1.2.3\"\n").unwrap();
        let cfg = Config::load_from(&path).unwrap();
        assert_eq!(cfg.language, crate::i18n::Language::System);
        assert_eq!(cfg.last_seen_version, "1.2.3", "other fields still parse");

        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn visualizer_and_disc_share_the_anchor_spellings() {
        // Four widgets, one placement vocabulary. Serialised from each widget's
        // own struct, not from a whole-Widgets dump: three other tables carry an
        // `anchor` key, so a dump could satisfy the assertion from the wrong one.
        for (text, want) in [
            ("topleft", LyricAnchor::TopLeft),
            ("topcenter", LyricAnchor::TopCenter),
            ("topright", LyricAnchor::TopRight),
            ("midleft", LyricAnchor::MidLeft),
            ("midcenter", LyricAnchor::MidCenter),
            ("midright", LyricAnchor::MidRight),
            ("bottomleft", LyricAnchor::BottomLeft),
            ("bottomcenter", LyricAnchor::BottomCenter),
            ("bottomright", LyricAnchor::BottomRight),
        ] {
            let cfg: Config =
                toml::from_str(&format!("[widgets.visualizer]\nanchor = \"{text}\"")).unwrap();
            assert_eq!(cfg.widgets.unwrap().visualizer.anchor, want, "vis {text}");
            let v = Visualizer {
                anchor: want,
                ..Visualizer::default()
            };
            assert!(
                toml::to_string(&v)
                    .unwrap()
                    .contains(&format!("anchor = \"{text}\"")),
                "visualizer anchor {text} must serialize back the same"
            );

            let cfg: Config =
                toml::from_str(&format!("[widgets.disc]\nanchor = \"{text}\"")).unwrap();
            assert_eq!(cfg.widgets.unwrap().disc.anchor, want, "disc {text}");
            let d = Disc {
                anchor: want,
                ..Disc::default()
            };
            assert!(
                toml::to_string(&d)
                    .unwrap()
                    .contains(&format!("anchor = \"{text}\"")),
                "disc anchor {text} must serialize back the same"
            );
        }
    }

    #[test]
    fn no_widgets_key_when_unset() {
        // What skip_serializing_if buys: a user who never touches widgets
        // never gets the key written into their config.toml.
        let text = toml::to_string_pretty(&Config::default()).unwrap();
        assert!(
            !text.contains("widgets"),
            "widgets: None must emit no key, got:\n{text}"
        );
        // ...and it does appear once configured.
        let cfg = Config {
            widgets: Some(Widgets::default()),
            ..Config::default()
        };
        let text = toml::to_string_pretty(&cfg).unwrap();
        assert!(text.contains("[widgets"), "got:\n{text}");
        assert_eq!(toml::from_str::<Config>(&text).unwrap(), cfg);
    }

    // -- lockscreen ----------------------------------------------------------

    #[test]
    fn lockscreen_absent_unless_configured() {
        // Every config.toml written before the lock screen existed must keep
        // working and must not acquire a lock-screen takeover by accident.
        let cfg: Config = toml::from_str("").unwrap();
        assert_eq!(cfg.lockscreen, None);

        let legacy: Config = toml::from_str(
            "version = 1\nenabled = true\n\n[wallpaper]\nkind = \"video\"\npath = \"/a.mp4\"\n",
        )
        .unwrap();
        assert_eq!(legacy.lockscreen, None);
    }

    #[test]
    fn empty_lockscreen_table_uses_every_default() {
        // Naming the block never by itself takes over the system lock screen,
        // and every field the table leaves out takes its pinned default.
        let mut cfg: Config = toml::from_str("[lockscreen]\n").unwrap();
        // The load path, not bare serde: a table with no `blur_curve` is a
        // pre-curve config, and loading is what stamps it as current. (Its
        // blur is 0, so nothing else about it changes.)
        cfg.migrate();
        let l = cfg.lockscreen.expect("[lockscreen] table must deserialize");
        assert_eq!(l, LockScreen::default());
        assert!(!l.enabled, "lockscreen must default to OFF");
        assert_eq!(l.preset, LockPreset::Classic);
        assert_eq!(l.live_video, LiveVideo::Ac);
        assert_eq!(l.dim, 0.2);
        assert_eq!(l.blur, 0.0);
        assert_eq!(l.clock_theme, None, "None = the preset's own theme");
        assert_eq!(l.greeting, None, "None = the generated greeting");
        assert_eq!(l.wallpaper, None, "None = follow the desktop wallpaper");
        assert_eq!(l.widgets, LockWidgets::default());
    }

    #[test]
    fn lock_source_prefers_the_lock_wallpaper_else_the_desktop() {
        let video = |p: &str| Wallpaper {
            kind: Kind::Video,
            path: Some(PathBuf::from(p)),
            ..Wallpaper::default()
        };
        let mut cfg = Config {
            wallpaper: video("/desktop.mp4"),
            ..Config::default()
        };
        cfg.monitors.insert("HDMI-1".into(), video("/hdmi.mp4"));
        // No `[lockscreen]` at all, and a `[lockscreen]` with no own wallpaper:
        // both follow the desktop, honouring a per-monitor override.
        for lockscreen in [None, Some(LockScreen::default())] {
            cfg.lockscreen = lockscreen;
            assert_eq!(cfg.lock_source(None), &cfg.wallpaper);
            assert_eq!(cfg.lock_source(Some("eDP-1")), &cfg.wallpaper);
            assert_eq!(cfg.lock_source(Some("HDMI-1")), &cfg.monitors["HDMI-1"]);
        }
        // An own wallpaper wins everywhere, per-monitor overrides included.
        let own = video("/lock.mp4");
        cfg.lockscreen = Some(LockScreen {
            wallpaper: Some(own.clone()),
            ..LockScreen::default()
        });
        for c in [None, Some("eDP-1"), Some("HDMI-1")] {
            assert_eq!(cfg.lock_source(c), &own);
        }
    }

    #[test]
    fn lockscreen_wallpaper_is_backward_compatible_and_migrates() {
        // A [lockscreen] written before the key existed loads as "follow the
        // desktop"; and a wallpaper table under it is migrated like any other
        // (the old `crossfade` folds onto `fade`).
        let old: Config = toml::from_str("[lockscreen]\nenabled = true\n").unwrap();
        assert_eq!(old.lockscreen.unwrap().wallpaper, None);
        let mut cfg: Config = toml::from_str(
            "[lockscreen]\n[lockscreen.wallpaper]\nkind = \"image\"\npath = \"/a.png\"\ntransition = \"crossfade\"\n",
        )
        .unwrap();
        cfg.migrate();
        let w = cfg.lockscreen.unwrap().wallpaper.unwrap();
        assert_eq!(w.path.as_deref(), Some(std::path::Path::new("/a.png")));
        assert_eq!(w.transition, Some(Transition::Fade));
    }

    #[test]
    fn lockscreen_widget_defaults_match_the_privacy_contract() {
        // Pinned by value, not merely "whatever Default says": these defaults
        // are the product's privacy contract (lyrics and the avatar are opt-in
        // because a lock screen is semi-public) as much as they are a look.
        let w = LockWidgets::default();
        assert!(w.clock);
        assert!(w.date);
        assert!(w.greeting);
        assert!(!w.avatar, "a photo is more identifying than a first name");
        assert!(w.now_playing);
        assert!(w.album_art);
        assert!(w.battery);
        assert!(!w.lyrics, "never on unless the user turns it on");
        assert!(!w.visualizer, "never on without the audio-capture consent");
    }

    #[test]
    fn fully_populated_lockscreen_parses() {
        let cfg: Config = toml::from_str(
            r#"
[lockscreen]
enabled = true
preset = "glass"
live_video = "never"
dim = 0.5
blur = 0.3
clock_theme = "card"
greeting = "Welcome back"

[lockscreen.widgets]
clock = true
date = false
greeting = false
avatar = true
now_playing = false
album_art = false
battery = false
lyrics = true
visualizer = true
"#,
        )
        .unwrap();
        let l = cfg.lockscreen.unwrap();
        assert!(l.enabled);
        assert_eq!(l.preset, LockPreset::Glass);
        assert_eq!(l.live_video, LiveVideo::Never);
        assert_eq!(l.dim, 0.5);
        assert_eq!(l.blur, 0.3);
        assert_eq!(l.clock_theme, Some(crate::clock::ClockTheme::Card));
        assert_eq!(l.greeting.as_deref(), Some("Welcome back"));
        assert_eq!(
            l.widgets,
            LockWidgets {
                clock: true,
                date: false,
                greeting: false,
                avatar: true,
                now_playing: false,
                album_art: false,
                battery: false,
                lyrics: true,
                visualizer: true,
            }
        );
    }

    #[test]
    fn lockscreen_roundtrip_through_toml() {
        // Every field set away from its default, so a dropped #[serde]
        // attribute shows up as a mismatch rather than as a coincidence.
        let l = LockScreen {
            enabled: true,
            preset: LockPreset::Terminal,
            live_video: LiveVideo::Always,
            dim: 0.65,
            blur: 0.9,
            blur_curve: LOCK_BLUR_CURVE,
            clock_theme: Some(crate::clock::ClockTheme::Lock),
            greeting: Some(String::new()),
            wallpaper: Some(Wallpaper {
                kind: Kind::Image,
                path: Some(PathBuf::from("/walls/lock.png")),
                ..Wallpaper::default()
            }),
            widgets: LockWidgets {
                clock: false,
                date: true,
                greeting: false,
                avatar: true,
                now_playing: true,
                album_art: false,
                battery: true,
                lyrics: true,
                visualizer: false,
            },
        };
        let cfg = Config {
            lockscreen: Some(l.clone()),
            ..Config::default()
        };
        let s = toml::to_string(&cfg).unwrap();
        let back: Config = toml::from_str(&s).unwrap();
        assert_eq!(
            back, cfg,
            "every lockscreen field must survive a round trip"
        );
        assert_eq!(back.lockscreen.unwrap(), l);
    }

    /// Load `toml` the way every process does: through `load_from`, so the
    /// migrations run.
    fn load_lockscreen_toml(tag: &str, toml: &str) -> (Config, std::path::PathBuf) {
        let dir =
            std::env::temp_dir().join(format!("fresco-lockblur-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.toml");
        std::fs::write(&path, toml).unwrap();
        (Config::load_from(&path).unwrap(), path)
    }

    #[test]
    fn lockscreen_blur_from_before_the_curve_keeps_its_radius_and_migrates_once() {
        use crate::lockscreen::{blur_radius_for, resolve};
        // 1.1.46 wrote `blur` only: a linear radius.
        for old in [0.0_f32, 0.02, 0.1, 0.2, 0.3] {
            let (cfg, path) = load_lockscreen_toml(
                &format!("legacy{old}"),
                &format!("[lockscreen]\nenabled = true\nblur = {old}\n"),
            );
            let l = cfg.lockscreen.clone().unwrap();
            assert_eq!(l.blur_curve, LOCK_BLUR_CURVE, "stamped as migrated");
            // The picture does not change: same radius before and after.
            assert!(
                (resolve(&l).blur - old).abs() < 1e-5,
                "{old} -> {}",
                resolve(&l).blur
            );
            // And the slider now sits where that radius lives on the curve.
            assert!((blur_radius_for(l.blur * 100.0) - old).abs() < 1e-5);

            // Persist, reload: the stored number is now final, not migrated
            // again (which would compound the conversion).
            cfg.save_to(&path).unwrap();
            let text = std::fs::read_to_string(&path).unwrap();
            assert!(text.contains("blur_curve = 1"), "{text}");
            let again = Config::load_from(&path).unwrap().lockscreen.unwrap();
            assert_eq!(again, l, "second load must be a no-op");
            std::fs::remove_dir_all(path.parent().unwrap()).ok();
        }
    }

    #[test]
    fn lockscreen_blur_already_on_the_curve_is_left_alone() {
        let (cfg, path) =
            load_lockscreen_toml("current", "[lockscreen]\nblur = 0.25\nblur_curve = 1\n");
        assert_eq!(cfg.lockscreen.unwrap().blur, 0.25);
        std::fs::remove_dir_all(path.parent().unwrap()).ok();
    }

    #[test]
    fn lockscreen_blur_past_the_new_maximum_saturates_when_migrated() {
        // Old 0.6 asked for a blur no slider position reaches any more.
        let (cfg, path) = load_lockscreen_toml("over", "[lockscreen]\nblur = 0.6\n");
        assert_eq!(cfg.lockscreen.unwrap().blur, 1.0);
        std::fs::remove_dir_all(path.parent().unwrap()).ok();
        // And junk stays harmless.
        let (cfg, path) = load_lockscreen_toml("nan", "[lockscreen]\nblur = nan\n");
        assert_eq!(cfg.lockscreen.unwrap().blur, 0.0);
        std::fs::remove_dir_all(path.parent().unwrap()).ok();
    }

    #[test]
    fn lockscreen_greeting_distinguishes_absent_from_empty() {
        // `None` (the generated greeting) and `Some("")` (no text at all) are
        // different settings and must not collapse into each other.
        let absent: Config = toml::from_str("[lockscreen]\n").unwrap();
        assert_eq!(absent.lockscreen.unwrap().greeting, None);

        let empty: Config = toml::from_str("[lockscreen]\ngreeting = \"\"\n").unwrap();
        assert_eq!(empty.lockscreen.unwrap().greeting.as_deref(), Some(""));

        let cfg = Config {
            lockscreen: Some(LockScreen {
                greeting: Some(String::new()),
                ..LockScreen::default()
            }),
            ..Config::default()
        };
        let text = toml::to_string(&cfg).unwrap();
        assert!(
            text.contains("greeting = \"\""),
            "an explicit empty greeting must still be written, got:\n{text}"
        );
        let back: Config = toml::from_str(&text).unwrap();
        assert_eq!(back.lockscreen.unwrap().greeting.as_deref(), Some(""));
    }

    #[test]
    fn lockscreen_preset_spellings_are_stable() {
        // These strings are the config file's public surface; renaming a
        // variant must not silently invalidate everyone's config.toml.
        for (text, want) in [
            ("classic", LockPreset::Classic),
            ("minimal", LockPreset::Minimal),
            ("glass", LockPreset::Glass),
            ("bigtype", LockPreset::BigType),
            ("terminal", LockPreset::Terminal),
        ] {
            let cfg: Config =
                toml::from_str(&format!("[lockscreen]\npreset = \"{text}\"")).unwrap();
            assert_eq!(cfg.lockscreen.unwrap().preset, want, "preset {text}");
            let l = LockScreen {
                preset: want,
                ..LockScreen::default()
            };
            assert!(
                toml::to_string(&l)
                    .unwrap()
                    .contains(&format!("preset = \"{text}\"")),
                "preset {text} must serialize back the same"
            );
        }
    }

    #[test]
    fn lockscreen_live_video_spellings_are_stable() {
        for (text, want) in [
            ("ac", LiveVideo::Ac),
            ("always", LiveVideo::Always),
            ("never", LiveVideo::Never),
        ] {
            let cfg: Config =
                toml::from_str(&format!("[lockscreen]\nlive_video = \"{text}\"")).unwrap();
            assert_eq!(
                cfg.lockscreen.unwrap().live_video,
                want,
                "live_video {text}"
            );
            let l = LockScreen {
                live_video: want,
                ..LockScreen::default()
            };
            assert!(
                toml::to_string(&l)
                    .unwrap()
                    .contains(&format!("live_video = \"{text}\"")),
                "live_video {text} must serialize back the same"
            );
        }
    }

    #[test]
    fn lockscreen_clock_theme_shares_the_desktop_clocks_spellings() {
        // `LockScreen::clock_theme` embeds `crate::clock::ClockTheme` directly
        // rather than a second config-file mirror, so its TOML spelling must be
        // exactly `ClockTheme`'s own — "lockscreen" for `ClockTheme::Lock`
        // included.
        let cfg: Config = toml::from_str("[lockscreen]\nclock_theme = \"lockscreen\"\n").unwrap();
        assert_eq!(
            cfg.lockscreen.unwrap().clock_theme,
            Some(crate::clock::ClockTheme::Lock)
        );
    }

    #[test]
    fn audio_capture_needs_consent_before_the_lockscreen_visualiser_can_run() {
        // The lock screen opened a second place to flip a visualiser flag, but
        // not a second consent: the same enforcement in `enforce_audio_consent`
        // must cover it.
        //
        // Same throwaway-directory idiom as `save_load_file`, so this test
        // needs no dependency the crate does not already have.
        let dir =
            std::env::temp_dir().join(format!("fresco-lockscreen-consent-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.toml");

        std::fs::write(
            &path,
            "[lockscreen]\nenabled = true\n[lockscreen.widgets]\nvisualizer = true\n",
        )
        .unwrap();
        let cfg = Config::load_from(&path).unwrap();
        assert!(
            !cfg.lockscreen.unwrap().widgets.visualizer,
            "no consent recorded yet, so the capture must be forced off"
        );

        std::fs::write(
            &path,
            "audio_capture_consented = true\n\n[lockscreen]\nenabled = true\n[lockscreen.widgets]\nvisualizer = true\n",
        )
        .unwrap();
        let cfg = Config::load_from(&path).unwrap();
        assert!(cfg.lockscreen.unwrap().widgets.visualizer);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn no_lockscreen_key_when_unset() {
        // What skip_serializing_if buys: a user who never touches the lock
        // screen never gets the key written into their config.toml.
        let text = toml::to_string_pretty(&Config::default()).unwrap();
        assert!(
            !text.contains("lockscreen"),
            "lockscreen: None must emit no key, got:\n{text}"
        );
        // ...and it does appear once configured.
        let cfg = Config {
            lockscreen: Some(LockScreen::default()),
            ..Config::default()
        };
        let text = toml::to_string_pretty(&cfg).unwrap();
        assert!(text.contains("[lockscreen"), "got:\n{text}");
        assert_eq!(toml::from_str::<Config>(&text).unwrap(), cfg);
    }

    #[test]
    fn low_memory_round_trips_and_defaults_off() {
        let cfg = Config {
            low_memory: true,
            ..Config::default()
        };
        let back: Config = toml::from_str(&toml::to_string(&cfg).unwrap()).unwrap();
        assert!(back.low_memory);
        let old: Config = toml::from_str("").unwrap();
        assert!(!old.low_memory);
    }
}
