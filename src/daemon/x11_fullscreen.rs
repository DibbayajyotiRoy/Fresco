//! Poll-based X11 fullscreen/covered detection (ROADMAP 1.3 — parity with the
//! Wayland `fullscreen.rs` auto-pause).
//!
//! Reads the WM-maintained EWMH state: `_NET_CLIENT_LIST_STACKING` on the root
//! plus each client's `_NET_WM_STATE` and `_NET_WM_WINDOW_TYPE`, and reports
//! which monitors are covered by a viewable fullscreen or maximized window
//! (always), or — when `pause_on_covered` is enabled — by any other large
//! window — or several windows together — overlapping at least 90% of the
//! monitor. Deliberately POLLED on the
//! daemon's 2s cadence, never event-driven
//! — reacting to X events is how the historical ConfigureNotify storm froze
//! laptops (see the note in `Daemon::run`).
//!
//! On a WM-less X server (or a non-EWMH WM) the root property is absent and
//! this returns an empty set — the feature degrades to "never pauses", which
//! is exactly the pre-existing behavior.

use std::collections::HashMap;

use x11rb::connection::Connection;
use x11rb::protocol::xproto::{AtomEnum, ConnectionExt, MapState, Window};

use super::monitors::Monitor;
use super::x11win::Atoms;

/// Connectors whose monitor is covered by a viewable window, mapped to a short
/// description of that window (kind + title, for the pause log — so a misfiring
/// compositor surface is identifiable from the log alone).
///
/// Fullscreen and maximized windows always count. When `pause_on_covered` is
/// `true`, any other viewable, non-minimized, non-skip-taskbar window whose
/// geometry overlaps at least 90% of a monitor also counts, and so do several
/// such windows together when their union covers at least 90% of it. Desktop,
/// dock and skip-pager windows are ignored so the desktop background itself
/// never triggers a pause.
pub fn covered_connectors<C: Connection>(
    conn: &C,
    root: Window,
    atoms: &Atoms,
    monitors: &[Monitor],
    pause_on_covered: bool,
) -> HashMap<String, String> {
    let mut covered = HashMap::new();
    // Absolute rects (x0, y0, x1, y1) of counted windows, for the union check.
    let mut others: Vec<(Rect, String)> = Vec::new();
    let Ok(list) = conn
        .get_property(
            false,
            root,
            atoms._NET_CLIENT_LIST_STACKING,
            AtomEnum::WINDOW,
            0,
            u32::MAX,
        )
        .map(|c| c.reply())
    else {
        return covered;
    };
    let Ok(list) = list else { return covered };
    let Some(windows) = list.value32() else {
        return covered;
    };

    for win in windows {
        // Only mapped windows can cover anything.
        let viewable = conn
            .get_window_attributes(win)
            .ok()
            .and_then(|c| c.reply().ok())
            .map(|a| a.map_state == MapState::VIEWABLE)
            .unwrap_or(false);
        if !viewable {
            continue;
        }

        // Ignore Fresco's own wallpaper windows; they are below apps but can
        // appear in the client list on some WMs.
        if wm_class_is_fresco(conn, win, atoms) {
            continue;
        }

        let Some(states) = window_states(conn, win, atoms) else {
            continue;
        };
        let has = |a| states.contains(&a);
        if has(atoms._NET_WM_STATE_HIDDEN)
            || has(atoms._NET_WM_STATE_SKIP_TASKBAR)
            || has(atoms._NET_WM_STATE_SKIP_PAGER)
        {
            continue; // minimized, or a panel/desktop-icon window
        }

        let types = window_type(conn, win, atoms).unwrap_or_default();
        if types.contains(&atoms._NET_WM_WINDOW_TYPE_DESKTOP)
            || types.contains(&atoms._NET_WM_WINDOW_TYPE_DOCK)
        {
            continue; // desktop background or panel
        }

        let is_fullscreen = has(atoms._NET_WM_STATE_FULLSCREEN);
        let is_maximized =
            has(atoms._NET_WM_STATE_MAXIMIZED_VERT) && has(atoms._NET_WM_STATE_MAXIMIZED_HORZ);
        // Without the covered switch, only fullscreen or maximized windows can pause.
        if !is_fullscreen && !is_maximized && !pause_on_covered {
            continue;
        }

        // Absolute geometry: the WM reparents clients, so translate to root.
        let Some((x, y, w, h)) = absolute_geometry(conn, root, win) else {
            continue;
        };
        let title = window_title(conn, win, atoms);
        if pause_on_covered {
            let (x0, y0) = (i64::from(x), i64::from(y));
            let rect = (x0, y0, x0 + i64::from(w), y0 + i64::from(h));
            others.push((rect, title.clone()));
        }

        // Overlap threshold: 0.9 when covered mode is enabled, 0.5 otherwise.
        // Fullscreen windows match the monitor exactly, so 0.9 is still met.
        let fullscreen_threshold = if pause_on_covered { 0.9 } else { 0.5 };

        for m in monitors {
            if is_fullscreen && overlap_at_least(x, y, w, h, m, fullscreen_threshold) {
                covered
                    .entry(m.connector.clone())
                    .or_insert_with(|| format!("fullscreen window ({:?})", title));
            }
            if (pause_on_covered || is_maximized) && overlap_at_least(x, y, w, h, m, 0.9) {
                let kind = if is_maximized {
                    "maximized window"
                } else {
                    "covered window"
                };
                covered
                    .entry(m.connector.clone())
                    .or_insert_with(|| format!("{} ({:?})", kind, title));
            }
        }
    }

    // Several windows together (two halves, or a 50/50 split with a panel strip).
    // Monitors already covered by one window are skipped.
    if pause_on_covered {
        for m in monitors {
            if covered.contains_key(&m.connector) {
                continue;
            }
            let hits: Vec<(Rect, &String)> = others
                .iter()
                .filter_map(|(r, t)| clip_rect(*r, m).map(|c| (c, t)))
                .collect();
            let rects: Vec<Rect> = hits.iter().map(|(c, _)| *c).collect();
            let marea = i64::from(m.width) * i64::from(m.height);
            // Integer 90% check, same style as `overlap_at_least`.
            if !hits.is_empty() && union_area(&rects) * 10 >= marea * 9 {
                let titles: Vec<&String> = hits.iter().take(3).map(|(_, t)| *t).collect();
                covered.insert(
                    m.connector.clone(),
                    format!("{} windows together ({titles:?})", hits.len()),
                );
            }
        }
    }
    covered
}

/// The connector of the monitor the user is working on: the monitor holding
/// the focused window (`_NET_ACTIVE_WINDOW`), falling back to the monitor under
/// the pointer when no usable window is focused (desktop focused, or no WM).
///
/// The focused window beats the pointer: the movie being watched is focused
/// even when the mouse is parked on another screen. `None` if neither resolves,
/// so callers never pause everything on an unknown focus.
pub fn active_connector<C: Connection>(
    conn: &C,
    root: Window,
    atoms: &Atoms,
    monitors: &[Monitor],
) -> Option<String> {
    if let Some(win) = active_window(conn, root, atoms) {
        let types = window_type(conn, win, atoms).unwrap_or_default();
        let is_desktop_or_dock = types.contains(&atoms._NET_WM_WINDOW_TYPE_DESKTOP)
            || types.contains(&atoms._NET_WM_WINDOW_TYPE_DOCK);
        let viewable = conn
            .get_window_attributes(win)
            .ok()
            .and_then(|c| c.reply().ok())
            .map(|a| a.map_state == MapState::VIEWABLE)
            .unwrap_or(false);
        if viewable && !is_desktop_or_dock && !wm_class_is_fresco(conn, win, atoms) {
            if let Some((x, y, w, h)) = absolute_geometry(conn, root, win) {
                if let Some(c) = largest_overlap(x, y, w, h, monitors) {
                    return Some(c);
                }
            }
        }
    }
    let p = conn.query_pointer(root).ok()?.reply().ok()?;
    let (px, py) = (i32::from(p.root_x), i32::from(p.root_y));
    monitors
        .iter()
        .find(|m| {
            let (mx, my) = (i32::from(m.x), i32::from(m.y));
            px >= mx && px < mx + i32::from(m.width) && py >= my && py < my + i32::from(m.height)
        })
        .map(|m| m.connector.clone())
}

/// `_NET_ACTIVE_WINDOW` on the root, or `None` when unset (0) or absent.
fn active_window<C: Connection>(conn: &C, root: Window, atoms: &Atoms) -> Option<Window> {
    let reply = conn
        .get_property(
            false,
            root,
            atoms._NET_ACTIVE_WINDOW,
            AtomEnum::WINDOW,
            0,
            1,
        )
        .ok()?
        .reply()
        .ok()?;
    let win = reply.value32()?.next();
    win.filter(|&w| w != 0)
}

/// Connector of the monitor with the largest overlap with the rect, if any overlap.
fn largest_overlap(x: i32, y: i32, w: u32, h: u32, monitors: &[Monitor]) -> Option<String> {
    let mut best: Option<(i64, &Monitor)> = None;
    for m in monitors {
        let a = overlap_area(x, y, w, h, m);
        if a > 0 && best.is_none_or(|(b, _)| a > b) {
            best = Some((a, m));
        }
    }
    best.map(|(_, m)| m.connector.clone())
}

/// True when the window's `WM_CLASS` names Fresco's own wallpaper windows.
fn wm_class_is_fresco<C: Connection>(conn: &C, win: Window, atoms: &Atoms) -> bool {
    conn.get_property(false, win, atoms.WM_CLASS, AtomEnum::STRING, 0, 64)
        .ok()
        .and_then(|c| c.reply().ok())
        .map(|r| r.value.split(|&b| b == 0).any(|s| s == b"fresco-wallpaper"))
        .unwrap_or(false)
}

/// Best-effort window title (`_NET_WM_NAME`), for the pause log.
fn window_title<C: Connection>(conn: &C, win: Window, atoms: &Atoms) -> String {
    conn.get_property(false, win, atoms._NET_WM_NAME, atoms.UTF8_STRING, 0, 64)
        .ok()
        .and_then(|c| c.reply().ok())
        .map(|r| String::from_utf8_lossy(&r.value).into_owned())
        .filter(|t| !t.is_empty())
        .unwrap_or_else(|| format!("window 0x{win:x}"))
}

fn window_states<C: Connection>(conn: &C, win: Window, atoms: &Atoms) -> Option<Vec<u32>> {
    let reply = conn
        .get_property(false, win, atoms._NET_WM_STATE, AtomEnum::ATOM, 0, 64)
        .ok()?
        .reply()
        .ok()?;
    let states: Vec<u32> = reply.value32()?.collect();
    Some(states)
}

fn window_type<C: Connection>(conn: &C, win: Window, atoms: &Atoms) -> Option<Vec<u32>> {
    let reply = conn
        .get_property(false, win, atoms._NET_WM_WINDOW_TYPE, AtomEnum::ATOM, 0, 8)
        .ok()?
        .reply()
        .ok()?;
    let types: Vec<u32> = reply.value32()?.collect();
    Some(types)
}

fn absolute_geometry<C: Connection>(
    conn: &C,
    root: Window,
    win: Window,
) -> Option<(i32, i32, u32, u32)> {
    let geo = conn.get_geometry(win).ok()?.reply().ok()?;
    let abs = conn
        .translate_coordinates(win, root, 0, 0)
        .ok()?
        .reply()
        .ok()?;
    Some((
        i32::from(abs.dst_x),
        i32::from(abs.dst_y),
        u32::from(geo.width),
        u32::from(geo.height),
    ))
}

/// Area of the window rect inside the monitor, 0 when they do not overlap.
fn overlap_area(x: i32, y: i32, w: u32, h: u32, m: &Monitor) -> i64 {
    let (mx, my) = (i32::from(m.x), i32::from(m.y));
    let (mw, mh) = (i32::from(m.width), i32::from(m.height));
    let ix = (x + w as i32).min(mx + mw) - x.max(mx);
    let iy = (y + h as i32).min(my + mh) - y.max(my);
    if ix <= 0 || iy <= 0 {
        return 0;
    }
    i64::from(ix) * i64::from(iy)
}

/// True when the window rect covers at least `threshold` of the monitor's area.
/// `threshold` is a ratio in the range [0, 1] (e.g. 0.9 for 90%).
fn overlap_at_least(x: i32, y: i32, w: u32, h: u32, m: &Monitor, threshold: f64) -> bool {
    let inter = overlap_area(x, y, w, h, m);
    let marea = i64::from(m.width) * i64::from(m.height);
    // Integer-scaled comparison avoids floating-point drift.
    let scale = 1000i64;
    let num = (threshold * scale as f64).round() as i64;
    inter * scale >= marea * num
}

/// Half-open `(x0, y0, x1, y1)` in root coordinates.
type Rect = (i64, i64, i64, i64);

/// `r` clipped to the monitor, or `None` when nothing is left.
fn clip_rect(r: Rect, m: &Monitor) -> Option<Rect> {
    let (mx0, my0) = (i64::from(m.x), i64::from(m.y));
    let c = (
        r.0.max(mx0),
        r.1.max(my0),
        r.2.min(mx0 + i64::from(m.width)),
        r.3.min(my0 + i64::from(m.height)),
    );
    (c.0 < c.2 && c.1 < c.3).then_some(c)
}

/// Area of the union of half-open (x0, y0, x1, y1) rects, by coordinate
/// compression: every grid cell between sorted unique xs and ys counts once if
/// any rect contains it. O(n^3) in the rect count; n is the visible window
/// count (tens), so that is fine on the 2s poll.
fn union_area(rects: &[Rect]) -> i64 {
    let mut xs: Vec<i64> = rects.iter().flat_map(|r| [r.0, r.2]).collect();
    let mut ys: Vec<i64> = rects.iter().flat_map(|r| [r.1, r.3]).collect();
    xs.sort_unstable();
    xs.dedup();
    ys.sort_unstable();
    ys.dedup();
    let mut area = 0;
    for xw in xs.windows(2) {
        for yw in ys.windows(2) {
            let (cx0, cx1, cy0, cy1) = (xw[0], xw[1], yw[0], yw[1]);
            if rects
                .iter()
                .any(|r| r.0 <= cx0 && cx1 <= r.2 && r.1 <= cy0 && cy1 <= r.3)
            {
                area += (cx1 - cx0) * (cy1 - cy0);
            }
        }
    }
    area
}

#[cfg(test)]
mod tests {
    use super::*;
    use x11rb::protocol::xproto::{CreateWindowAux, PropMode, WindowClass};
    use x11rb::wrapper::ConnectionExt as _;
    use x11rb::COPY_DEPTH_FROM_PARENT;

    fn mon(connector: &str, x: i16, y: i16, w: u16, h: u16) -> Monitor {
        Monitor {
            connector: connector.into(),
            x,
            y,
            width: w,
            height: h,
            scale_milli: 1000,
        }
    }

    #[test]
    fn overlap_math() {
        let m = mon("A", 0, 0, 1920, 1080);
        // Exact and overshoot still count at 0.5 and 0.9.
        assert!(overlap_at_least(0, 0, 1920, 1080, &m, 0.9));
        assert!(overlap_at_least(-10, -10, 1940, 1100, &m, 0.9));
        // Small window does not count even at 0.5.
        assert!(!overlap_at_least(0, 0, 800, 600, &m, 0.5));
        // Adjacent monitor does not count.
        assert!(!overlap_at_least(1920, 0, 1920, 1080, &m, 0.5));

        // 90% threshold boundary.
        assert!(overlap_at_least(0, 0, 1920, 1080, &m, 0.9)); // 100%
        assert!(overlap_at_least(0, 0, 1728, 1080, &m, 0.9)); // 90% width
        assert!(!overlap_at_least(0, 0, 1727, 1080, &m, 0.9)); // just under 90%
        assert!(overlap_at_least(0, 0, 1920, 972, &m, 0.9)); // 90% height
        assert!(!overlap_at_least(0, 0, 1920, 971, &m, 0.9)); // just under 90%

        let b = mon("B", 1920, 0, 1920, 1080);
        assert!(overlap_at_least(1920, 0, 1920, 1080, &b, 0.5));
        assert!(!overlap_at_least(0, 0, 1920, 1080, &b, 0.5));
    }

    #[test]
    fn fresco_wallpaper_windows_are_ignored() {
        use crate::WALLPAPER_WM_CLASS;

        // Needs a real X server to read WM_CLASS back.
        if std::env::var("FRESCO_EWMH_TEST").ok().as_deref() != Some("1") {
            eprintln!("skip fresco_wallpaper_windows_are_ignored: set FRESCO_EWMH_TEST=1 inside a scratch X server");
            return;
        }
        if std::env::var("DISPLAY").is_err() {
            eprintln!("skip fresco_wallpaper_windows_are_ignored: no DISPLAY");
            return;
        }
        let (conn, screen_num) = match x11rb::connect(None) {
            Ok(c) => c,
            Err(e) => {
                eprintln!("skip: cannot connect to X: {e}");
                return;
            }
        };
        let screen = conn.setup().roots[screen_num].clone();
        let atoms = Atoms::new(&conn).unwrap().reply().unwrap();

        let win = conn.generate_id().unwrap();
        conn.create_window(
            COPY_DEPTH_FROM_PARENT,
            win,
            screen.root,
            0,
            0,
            screen.width_in_pixels,
            screen.height_in_pixels,
            0,
            WindowClass::INPUT_OUTPUT,
            0,
            &CreateWindowAux::new(),
        )
        .unwrap();
        conn.map_window(win).unwrap();

        // Set WM_CLASS to Fresco's wallpaper class and make it fullscreen-sized.
        let mut wm_class = Vec::new();
        wm_class.extend_from_slice(WALLPAPER_WM_CLASS.as_bytes());
        wm_class.push(0);
        wm_class.extend_from_slice(WALLPAPER_WM_CLASS.as_bytes());
        wm_class.push(0);
        conn.change_property8(
            PropMode::REPLACE,
            win,
            AtomEnum::WM_CLASS,
            AtomEnum::STRING,
            &wm_class,
        )
        .unwrap();
        conn.change_property32(
            PropMode::REPLACE,
            screen.root,
            atoms._NET_CLIENT_LIST_STACKING,
            AtomEnum::WINDOW,
            &[win],
        )
        .unwrap();
        conn.sync().unwrap();

        let monitors = [mon(
            "TEST-1",
            0,
            0,
            screen.width_in_pixels,
            screen.height_in_pixels,
        )];
        let covered = covered_connectors(&conn, screen.root, &atoms, &monitors, false);
        assert!(
            !covered.contains_key("TEST-1"),
            "fresco-wallpaper window should not count as a cover: {covered:?}"
        );

        // Leave the root property empty so nothing lingers for other tests.
        conn.change_property32(
            PropMode::REPLACE,
            screen.root,
            atoms._NET_CLIENT_LIST_STACKING,
            AtomEnum::WINDOW,
            &[],
        )
        .unwrap();
        conn.sync().unwrap();
    }

    /// End-to-end against a real X server: this test PLAYS THE WM — it creates
    /// a client window, marks it fullscreen via `_NET_WM_STATE`, and publishes
    /// `_NET_CLIENT_LIST_STACKING` on the root, then asserts detection.
    /// Skips when there is no DISPLAY (plain `cargo test` in CI).
    #[test]
    fn detects_fullscreen_window_on_real_x() {
        // Writes root window properties — must NEVER run against a live
        // desktop session. Opt in explicitly from a scratch X server:
        //   tests/ci/with-compositor.sh x11 -- \
        //     env FRESCO_EWMH_TEST=1 cargo test --features daemon x11_fullscreen
        if std::env::var("FRESCO_EWMH_TEST").ok().as_deref() != Some("1") {
            eprintln!("skip detects_fullscreen_window_on_real_x: set FRESCO_EWMH_TEST=1 inside a scratch X server");
            return;
        }
        if std::env::var("DISPLAY").is_err() {
            eprintln!("skip detects_fullscreen_window_on_real_x: no DISPLAY");
            return;
        }
        let (conn, screen_num) = match x11rb::connect(None) {
            Ok(c) => c,
            Err(e) => {
                eprintln!("skip: cannot connect to X: {e}");
                return;
            }
        };
        let screen = conn.setup().roots[screen_num].clone();
        let atoms = Atoms::new(&conn).unwrap().reply().unwrap();
        let monitors = [mon(
            "TEST-1",
            0,
            0,
            screen.width_in_pixels,
            screen.height_in_pixels,
        )];

        let win = conn.generate_id().unwrap();
        conn.create_window(
            COPY_DEPTH_FROM_PARENT,
            win,
            screen.root,
            0,
            0,
            screen.width_in_pixels,
            screen.height_in_pixels,
            0,
            WindowClass::INPUT_OUTPUT,
            0,
            &CreateWindowAux::new(),
        )
        .unwrap();
        conn.map_window(win).unwrap();
        conn.change_property32(
            PropMode::REPLACE,
            win,
            atoms._NET_WM_STATE,
            AtomEnum::ATOM,
            &[atoms._NET_WM_STATE_FULLSCREEN],
        )
        .unwrap();
        conn.change_property32(
            PropMode::REPLACE,
            screen.root,
            atoms._NET_CLIENT_LIST_STACKING,
            AtomEnum::WINDOW,
            &[win],
        )
        .unwrap();
        conn.sync().unwrap();

        let covered = covered_connectors(&conn, screen.root, &atoms, &monitors, false);
        assert!(
            covered.contains_key("TEST-1"),
            "fullscreen window not detected: {covered:?}"
        );

        // Clearing the state clears the detection.
        conn.change_property32(
            PropMode::REPLACE,
            win,
            atoms._NET_WM_STATE,
            AtomEnum::ATOM,
            &[],
        )
        .unwrap();
        conn.sync().unwrap();
        let covered = covered_connectors(&conn, screen.root, &atoms, &monitors, false);
        assert!(
            covered.is_empty(),
            "state cleared but still covered: {covered:?}"
        );

        // Unmapped fullscreen window must not pause either.
        conn.change_property32(
            PropMode::REPLACE,
            win,
            atoms._NET_WM_STATE,
            AtomEnum::ATOM,
            &[atoms._NET_WM_STATE_FULLSCREEN],
        )
        .unwrap();
        conn.unmap_window(win).unwrap();
        conn.sync().unwrap();
        let covered = covered_connectors(&conn, screen.root, &atoms, &monitors, false);
        assert!(covered.is_empty(), "unmapped window counted: {covered:?}");

        // Leave the root property empty so nothing lingers for other tests.
        conn.change_property32(
            PropMode::REPLACE,
            screen.root,
            atoms._NET_CLIENT_LIST_STACKING,
            AtomEnum::WINDOW,
            &[],
        )
        .unwrap();
        conn.sync().unwrap();
    }

    /// End-to-end on a real X server: a window whose `_NET_WM_WINDOW_TYPE` is
    /// `DESKTOP` or `DOCK` must not count as covering, even when it fills the
    /// whole screen and `pause_on_covered` is enabled. This is the bug that made
    /// dde-shell's desktop window pause the wallpaper unconditionally on Deepin
    /// (issue #117).
    #[test]
    fn desktop_and_dock_windows_are_ignored() {
        if std::env::var("FRESCO_EWMH_TEST").ok().as_deref() != Some("1") {
            eprintln!("skip desktop_and_dock_windows_are_ignored: set FRESCO_EWMH_TEST=1 inside a scratch X server");
            return;
        }
        if std::env::var("DISPLAY").is_err() {
            eprintln!("skip desktop_and_dock_windows_are_ignored: no DISPLAY");
            return;
        }
        let (conn, screen_num) = match x11rb::connect(None) {
            Ok(c) => c,
            Err(e) => {
                eprintln!("skip: cannot connect to X: {e}");
                return;
            }
        };
        let screen = conn.setup().roots[screen_num].clone();
        let atoms = Atoms::new(&conn).unwrap().reply().unwrap();
        let monitors = [mon(
            "TEST-1",
            0,
            0,
            screen.width_in_pixels,
            screen.height_in_pixels,
        )];

        let win = conn.generate_id().unwrap();
        conn.create_window(
            COPY_DEPTH_FROM_PARENT,
            win,
            screen.root,
            0,
            0,
            screen.width_in_pixels,
            screen.height_in_pixels,
            0,
            WindowClass::INPUT_OUTPUT,
            0,
            &CreateWindowAux::new(),
        )
        .unwrap();
        conn.map_window(win).unwrap();
        conn.change_property32(
            PropMode::REPLACE,
            screen.root,
            atoms._NET_CLIENT_LIST_STACKING,
            AtomEnum::WINDOW,
            &[win],
        )
        .unwrap();

        for kind in [
            atoms._NET_WM_WINDOW_TYPE_DESKTOP,
            atoms._NET_WM_WINDOW_TYPE_DOCK,
        ] {
            conn.change_property32(
                PropMode::REPLACE,
                win,
                atoms._NET_WM_WINDOW_TYPE,
                AtomEnum::ATOM,
                &[kind],
            )
            .unwrap();
            conn.sync().unwrap();
            let covered = covered_connectors(&conn, screen.root, &atoms, &monitors, true);
            assert!(
                covered.is_empty(),
                "{kind:?} window should not count as a cover: {covered:?}"
            );
        }

        conn.change_property32(
            PropMode::REPLACE,
            screen.root,
            atoms._NET_CLIENT_LIST_STACKING,
            AtomEnum::WINDOW,
            &[],
        )
        .unwrap();
        conn.sync().unwrap();
    }

    /// End-to-end on a real X server: a maximized window should pause the
    /// wallpaper even when `pause_on_covered` is disabled, because maximized
    /// windows are treated as covering (issue #117).
    #[test]
    fn maximized_window_counts_without_covered_toggle() {
        if std::env::var("FRESCO_EWMH_TEST").ok().as_deref() != Some("1") {
            eprintln!("skip maximized_window_counts_without_covered_toggle: set FRESCO_EWMH_TEST=1 inside a scratch X server");
            return;
        }
        if std::env::var("DISPLAY").is_err() {
            eprintln!("skip maximized_window_counts_without_covered_toggle: no DISPLAY");
            return;
        }
        let (conn, screen_num) = match x11rb::connect(None) {
            Ok(c) => c,
            Err(e) => {
                eprintln!("skip: cannot connect to X: {e}");
                return;
            }
        };
        let screen = conn.setup().roots[screen_num].clone();
        let atoms = Atoms::new(&conn).unwrap().reply().unwrap();
        let monitors = [mon(
            "TEST-1",
            0,
            0,
            screen.width_in_pixels,
            screen.height_in_pixels,
        )];

        let win = conn.generate_id().unwrap();
        conn.create_window(
            COPY_DEPTH_FROM_PARENT,
            win,
            screen.root,
            0,
            0,
            screen.width_in_pixels,
            screen.height_in_pixels,
            0,
            WindowClass::INPUT_OUTPUT,
            0,
            &CreateWindowAux::new(),
        )
        .unwrap();
        conn.map_window(win).unwrap();
        conn.change_property32(
            PropMode::REPLACE,
            win,
            atoms._NET_WM_STATE,
            AtomEnum::ATOM,
            &[
                atoms._NET_WM_STATE_MAXIMIZED_VERT,
                atoms._NET_WM_STATE_MAXIMIZED_HORZ,
            ],
        )
        .unwrap();
        conn.change_property32(
            PropMode::REPLACE,
            screen.root,
            atoms._NET_CLIENT_LIST_STACKING,
            AtomEnum::WINDOW,
            &[win],
        )
        .unwrap();
        conn.sync().unwrap();

        let covered = covered_connectors(&conn, screen.root, &atoms, &monitors, false);
        assert!(
            covered.contains_key("TEST-1"),
            "maximized window not detected without covered toggle: {covered:?}"
        );

        conn.change_property32(
            PropMode::REPLACE,
            win,
            atoms._NET_WM_STATE,
            AtomEnum::ATOM,
            &[],
        )
        .unwrap();
        conn.sync().unwrap();
        let covered = covered_connectors(&conn, screen.root, &atoms, &monitors, false);
        assert!(
            covered.is_empty(),
            "state cleared but still covered: {covered:?}"
        );

        conn.change_property32(
            PropMode::REPLACE,
            screen.root,
            atoms._NET_CLIENT_LIST_STACKING,
            AtomEnum::WINDOW,
            &[],
        )
        .unwrap();
        conn.sync().unwrap();
    }

    /// Same 90% rule the covered check applies to a set of absolute rects.
    fn union_covers(rects: &[Rect], m: &Monitor) -> bool {
        let clipped: Vec<_> = rects.iter().filter_map(|r| clip_rect(*r, m)).collect();
        let marea = i64::from(m.width) * i64::from(m.height);
        union_area(&clipped) * 10 >= marea * 9
    }

    #[test]
    fn union_of_several_windows() {
        let m = mon("A", 0, 0, 1920, 1080);
        // Two side-by-side halves cover the whole monitor.
        let halves = [(0, 0, 960, 1080), (960, 0, 1920, 1080)];
        assert_eq!(union_area(&halves), 1920 * 1080);
        assert!(union_covers(&halves, &m));

        // 50/50 split with a 30px panel strip at the top: 97%, still covered.
        let split_gap = [(0, 30, 960, 1080), (960, 30, 1920, 1080)];
        assert_eq!(union_area(&split_gap), 1920 * 1050);
        assert!(union_covers(&split_gap, &m));

        // Two quarter windows (diagonal) only cover 50%.
        let quarters = [(0, 0, 960, 540), (960, 540, 1920, 1080)];
        assert!(!union_covers(&quarters, &m));

        // Overlapping rects are not double-counted.
        let overlap = [(0, 0, 1000, 1080), (500, 0, 1920, 1080)];
        assert_eq!(union_area(&overlap), 1920 * 1080);
        assert_eq!(union_area(&[(0, 0, 10, 10), (0, 0, 10, 10)]), 100);

        assert_eq!(union_area(&[]), 0);
    }

    #[test]
    fn clip_keeps_only_the_monitor_part() {
        let b = mon("B", 1920, 0, 1920, 1080);
        // A window straddling the boundary counts only its half on B.
        assert_eq!(
            clip_rect((1000, 0, 2500, 500), &b),
            Some((1920, 0, 2500, 500))
        );
        assert_eq!(clip_rect((0, 0, 1920, 1080), &b), None);
    }
}
