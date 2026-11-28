//! Desktop-level X11 window: spans one monitor, accepts no input, and hosts an
//! embedded mpv.
//!
//! Two stacking flavours, picked per session — see [`WindowKind`]. Everything
//! else (geometry, input shape, hints, mpv embedding) is identical.

use anyhow::{Context, Result};
use x11rb::connection::Connection;
use x11rb::protocol::shape::ConnectionExt as _;
use x11rb::protocol::xproto::*;
use x11rb::wrapper::ConnectionExt as _;
use x11rb::COPY_DEPTH_FROM_PARENT;

use super::monitors::Monitor;
use crate::WALLPAPER_WM_CLASS;

x11rb::atom_manager! {
    pub Atoms: AtomsCookie {
        _NET_WM_WINDOW_TYPE,
        _NET_WM_WINDOW_TYPE_DESKTOP,
        _NET_WM_WINDOW_TYPE_NORMAL,
        _NET_WM_WINDOW_TYPE_DOCK,
        _NET_WM_STATE,
        _NET_WM_STATE_BELOW,
        _NET_WM_STATE_STICKY,
        _NET_WM_STATE_SKIP_TASKBAR,
        _NET_WM_STATE_SKIP_PAGER,
        _NET_WM_STATE_FULLSCREEN,
        _NET_WM_STATE_HIDDEN,
        _NET_WM_STATE_MAXIMIZED_VERT,
        _NET_WM_STATE_MAXIMIZED_HORZ,
        _NET_CLIENT_LIST_STACKING,
        _NET_ACTIVE_WINDOW,
        _NET_CURRENT_DESKTOP,
        _NET_RESTACK_WINDOW,
        _NET_WM_NAME,
        UTF8_STRING,
        _MOTIF_WM_HINTS,
        WM_HINTS,
        WM_CLASS,
    }
}

/// How a wallpaper window declares itself to the window manager.
///
/// `Desktop` is what Fresco has always used and stays the default on every
/// desktop environment. `DdeRaised` exists only for Deepin DDE, so no other WM
/// ever sees a different set of properties.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WindowKind {
    /// `_NET_WM_WINDOW_TYPE_DESKTOP` + `_NET_WM_STATE_BELOW`, lowered to the
    /// bottom of the stack: below the desktop-icon window, below everything.
    #[default]
    Desktop,
    /// Deepin DDE only. Measured on Deepin 25 (dde-shell, X11, KWin): a
    /// DESKTOP-only window is pinned to KWin's bottom desktop layer,
    /// permanently under dde-shell's own desktop window, so the video is never
    /// visible. Declaring `[DESKTOP, NORMAL]` — the exact list dde-shell's
    /// desktop window itself declares — and raising (no `BELOW`, which would
    /// fight the raise) puts our window above DDE's desktop while real app
    /// windows and the dock still stack above us. DDE's desktop icons end up
    /// hidden; that is the accepted trade-off of this mode.
    DdeRaised,
    /// GNOME on X11 only (issue #116). A DESKTOP-type window without
    /// `_NET_WM_STATE_BELOW` stays at the layer GNOME assigns to desktop
    /// windows, which keeps desktop-icon windows above it. No explicit restack
    /// is needed: GNOME places DESKTOP windows correctly at map time.
    GnomeX11,
}

/// `_NET_WM_WINDOW_TYPE` value for `kind`. Order is significant: DESKTOP first
/// (EWMH "most preferable first"), NORMAL second, mirroring dde-shell.
fn window_type_atoms(kind: WindowKind, atoms: &Atoms) -> Vec<Atom> {
    match kind {
        WindowKind::Desktop | WindowKind::GnomeX11 => vec![atoms._NET_WM_WINDOW_TYPE_DESKTOP],
        WindowKind::DdeRaised => vec![
            atoms._NET_WM_WINDOW_TYPE_DESKTOP,
            atoms._NET_WM_WINDOW_TYPE_NORMAL,
        ],
    }
}

/// `_NET_WM_STATE` value for `kind`. STICKY + SKIP_TASKBAR + SKIP_PAGER always;
/// BELOW only for `Desktop`, since on the DDE path it would undo the raise.
fn window_state_atoms(kind: WindowKind, atoms: &Atoms) -> Vec<Atom> {
    let mut states = Vec::with_capacity(4);
    if kind == WindowKind::Desktop {
        states.push(atoms._NET_WM_STATE_BELOW);
    }
    states.extend([
        atoms._NET_WM_STATE_STICKY,
        atoms._NET_WM_STATE_SKIP_TASKBAR,
        atoms._NET_WM_STATE_SKIP_PAGER,
    ]);
    states
}

/// EWMH `_NET_WM_PID` plus ICCCM `WM_CLIENT_MACHINE` on a top-level window
/// Fresco creates with raw XCB. A toolkit would set these; nothing does for us,
/// and tools that walk `_NET_CLIENT_LIST_STACKING` (eSearch, xdotool) need them
/// (issue #163). Interns the atom itself so every `Atoms` table can call it.
pub fn set_pid_props<C: Connection>(conn: &C, window: Window) -> Result<()> {
    let pid_atom = conn.intern_atom(false, b"_NET_WM_PID")?.reply()?.atom;
    conn.change_property32(
        PropMode::REPLACE,
        window,
        pid_atom,
        AtomEnum::CARDINAL,
        &[std::process::id()],
    )?;
    // Skip the machine name if the kernel won't say it; the PID is still set.
    if let Ok(host) = std::fs::read_to_string("/proc/sys/kernel/hostname") {
        let host = host.trim();
        if !host.is_empty() {
            conn.change_property8(
                PropMode::REPLACE,
                window,
                AtomEnum::WM_CLIENT_MACHINE,
                AtomEnum::STRING,
                host.as_bytes(),
            )?;
        }
    }
    Ok(())
}

pub struct WallpaperWindow {
    pub window: Window,
    pub connector: String,
}

impl WallpaperWindow {
    /// Create, configure, map, and stack a wallpaper window for `monitor`.
    /// `kind` decides the EWMH declaration and whether the window is lowered
    /// (everywhere) or raised (Deepin DDE) once mapped.
    pub fn create<C: Connection>(
        conn: &C,
        screen: &Screen,
        atoms: &Atoms,
        monitor: &Monitor,
        kind: WindowKind,
    ) -> Result<WallpaperWindow> {
        let window = conn.generate_id()?;
        let aux = CreateWindowAux::new()
            .background_pixel(screen.black_pixel)
            .event_mask(EventMask::STRUCTURE_NOTIFY)
            .override_redirect(0); // let the WM manage it as a desktop window

        conn.create_window(
            COPY_DEPTH_FROM_PARENT,
            window,
            screen.root,
            monitor.x,
            monitor.y,
            monitor.width,
            monitor.height,
            0,
            WindowClass::INPUT_OUTPUT,
            0, // copy visual from parent
            &aux,
        )?
        .check()
        .context("create_window")?;

        // _NET_WM_WINDOW_TYPE / _NET_WM_STATE — the only per-kind difference.
        conn.change_property32(
            PropMode::REPLACE,
            window,
            atoms._NET_WM_WINDOW_TYPE,
            AtomEnum::ATOM,
            &window_type_atoms(kind, atoms),
        )?;

        conn.change_property32(
            PropMode::REPLACE,
            window,
            atoms._NET_WM_STATE,
            AtomEnum::ATOM,
            &window_state_atoms(kind, atoms),
        )?;

        // WM_CLASS = "fresco-wallpaper\0fresco-wallpaper\0"
        let mut wm_class = Vec::new();
        wm_class.extend_from_slice(WALLPAPER_WM_CLASS.as_bytes());
        wm_class.push(0);
        wm_class.extend_from_slice(WALLPAPER_WM_CLASS.as_bytes());
        wm_class.push(0);
        conn.change_property8(
            PropMode::REPLACE,
            window,
            AtomEnum::WM_CLASS,
            AtomEnum::STRING,
            &wm_class,
        )?;

        // WM_NAME
        let name = format!("Fresco Wallpaper ({})", monitor.connector);
        conn.change_property8(
            PropMode::REPLACE,
            window,
            AtomEnum::WM_NAME,
            AtomEnum::STRING,
            name.as_bytes(),
        )?;

        // ICCCM WM_HINTS with InputHint=1, input=False → no keyboard focus.
        // flags, input, initial_state, icon_pixmap, icon_window, icon_x,
        // icon_y, icon_mask, window_group
        let wm_hints: [u32; 9] = [1, 0, 0, 0, 0, 0, 0, 0, 0];
        conn.change_property32(
            PropMode::REPLACE,
            window,
            atoms.WM_HINTS,
            atoms.WM_HINTS,
            &wm_hints,
        )?;

        // _MOTIF_WM_HINTS: remove decorations (flags=2 -> decorations field, 0).
        let motif: [u32; 5] = [2, 0, 0, 0, 0];
        conn.change_property32(
            PropMode::REPLACE,
            window,
            atoms._MOTIF_WM_HINTS,
            atoms._MOTIF_WM_HINTS,
            &motif,
        )?;

        set_pid_props(conn, window)?;

        pass_clicks_through(conn, window)?;

        conn.map_window(window)?;
        restack(conn, atoms, screen.root, window, kind)?;
        conn.flush()?;

        // Wait until the window is actually viewable before the caller embeds mpv
        // in it. On a cold boot the X server + WM are slow to process the map; if
        // mpv brings up its display-synced video output (vo=gpu, display-timed
        // presentation) on a not-yet-viewable window, it stalls on the first
        // frame and stays frozen until the next rebuild — the "wallpaper is static
        // after reboot until I reselect it" bug. Bounded poll: returns immediately
        // once mapped (the warm / reselect case) and never blocks startup for long.
        wait_until_viewable(conn, window);

        // Issue #74: say it again now that the window manager has framed the
        // window. xfwm4 reparents every client, desktop windows included, into
        // a frame of its own, and the frame only learns the client's input
        // shape from a ShapeNotify (`handleShape` -> `frameSetShapeInput`) --
        // one it never got for the shape set above, which predates its
        // `XShapeSelectInput`. Without it the frame, which fills the monitor,
        // takes every click and xfdesktop below never sees one. The shape is
        // unchanged, so this does nothing to a window manager that has
        // already picked it up.
        // ponytail: once, not on a timer; an xfwm4 restart (re-framing) or a
        // window manager slower than the 3 s above needs a re-send on
        // ReparentNotify, which the daemon's event loop does not watch.
        pass_clicks_through(conn, window)?;
        conn.flush()?;

        Ok(WallpaperWindow {
            window,
            connector: monitor.connector.clone(),
        })
    }

    pub fn destroy<C: Connection>(&self, conn: &C) {
        let _ = conn.destroy_window(self.window);
        let _ = conn.flush();
    }
}

/// Give `window` an empty input shape, so every click falls through it to the
/// window below.
fn pass_clicks_through<C: Connection>(conn: &C, window: Window) -> Result<()> {
    conn.shape_rectangles(
        x11rb::protocol::shape::SO::SET,
        x11rb::protocol::shape::SK::INPUT,
        ClipOrdering::UNSORTED,
        window,
        0,
        0,
        &[],
    )?;
    Ok(())
}

/// Poll until `window` is viewable, up to ~3s. Best-effort: any error or a
/// timeout just proceeds — we never block the daemon's startup indefinitely.
fn wait_until_viewable<C: Connection>(conn: &C, window: Window) {
    for _ in 0..60 {
        match conn.get_window_attributes(window) {
            Ok(cookie) => match cookie.reply() {
                Ok(attrs) if attrs.map_state == MapState::VIEWABLE => return,
                Ok(_) => {}
                Err(_) => return,
            },
            Err(_) => return,
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
}

/// Lower a window to the bottom of the stack.
pub fn lower<C: Connection>(conn: &C, window: Window) -> Result<()> {
    conn.configure_window(
        window,
        &ConfigureWindowAux::new().stack_mode(StackMode::BELOW),
    )?;
    Ok(())
}

/// Raise a window to the top of the stack. Deliberately sibling-less: a
/// sibling-relative `ConfigureWindow` against dde-shell's desktop window fails
/// with BadMatch, because KWin reparents both windows into its own frames and
/// they are no longer siblings.
pub fn raise<C: Connection>(conn: &C, window: Window) -> Result<()> {
    conn.configure_window(
        window,
        &ConfigureWindowAux::new().stack_mode(StackMode::ABOVE),
    )?;
    Ok(())
}

/// Lower one of OUR wallpaper windows: the plain [`lower`], plus the EWMH
/// `_NET_RESTACK_WINDOW` form of the same request.
///
/// Muffin (Cinnamon, X11) drops a plain ConfigureWindow stacking request from
/// any client that isn't the active application once the active window has a
/// newer user time than ours (`meta_window_x11_configure_request`'s
/// focus-stealing guard) — and our window never gets a newer one. The
/// pager-flagged message goes through `handle_net_restack_window`, which has no
/// such guard. Either way this only fixes muffin's LOGICAL stack; what the
/// compositor paints is a separate matter, see [`force_compositor_restack`].
pub fn lower_wallpaper<C: Connection>(
    conn: &C,
    atoms: &Atoms,
    root: Window,
    window: Window,
) -> Result<()> {
    lower(conn, window)?;
    conn.send_event(
        false,
        root,
        EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY,
        restack_below_event(atoms, window),
    )?;
    Ok(())
}

/// `_NET_RESTACK_WINDOW` asking for `window` at the bottom: source indication
/// 2 ("pager" — muffin ignores anything else), no sibling, detail `Below`.
fn restack_below_event(atoms: &Atoms, window: Window) -> ClientMessageEvent {
    let detail = u32::from(StackMode::BELOW);
    ClientMessageEvent::new(32, window, atoms._NET_RESTACK_WINDOW, [2, 0, detail, 0, 0])
}

/// How long [`force_compositor_restack`]'s helper window stays mapped. Muffin
/// re-sorts its actors in a "later" that runs before the next frame, so this
/// only has to outlast a frame (or a slow one at login) — not the restack.
const COMPOSITOR_RESYNC_LINGER: std::time::Duration = std::time::Duration::from_millis(300);

/// Make Muffin's compositor paint our (already lowered) wallpaper windows
/// BELOW `nemo-desktop` (issue #39).
///
/// Muffin keeps `_NET_WM_WINDOW_TYPE_DESKTOP` windows in the compositor's
/// `bottom_window_group`, appending each new actor on top, and
/// `sync_actor_stacking` only re-sorts anything once some non-desktop window
/// actor exists. At login nothing else exists, so a wallpaper mapped after
/// `nemo-desktop` keeps painting over the icons even though
/// [`lower_wallpaper`] has already fixed the logical stack
/// (`_NET_CLIENT_LIST_STACKING` says we are at the bottom) — until the user
/// opens an app, which adds such an actor and triggers the re-sort.
///
/// So trigger it ourselves: map a 1x1 DOCK window (a plain `window_group`
/// actor; DOCK never takes focus and, with no struts, leaves the work area
/// alone), give muffin a moment to re-sort, and destroy it. Call after the
/// wallpaper windows are mapped and lowered.
pub fn force_compositor_restack<C: Connection>(
    conn: &C,
    screen: &Screen,
    atoms: &Atoms,
) -> Result<()> {
    let window = conn.generate_id()?;
    conn.create_window(
        COPY_DEPTH_FROM_PARENT,
        window,
        screen.root,
        0,
        0,
        1,
        1,
        0,
        WindowClass::INPUT_OUTPUT,
        0,
        &CreateWindowAux::new()
            .background_pixel(screen.black_pixel)
            .override_redirect(0),
    )?
    .check()
    .context("create_window (restack helper)")?;
    conn.change_property32(
        PropMode::REPLACE,
        window,
        atoms._NET_WM_WINDOW_TYPE,
        AtomEnum::ATOM,
        &[atoms._NET_WM_WINDOW_TYPE_DOCK],
    )?;
    conn.change_property32(
        PropMode::REPLACE,
        window,
        atoms._NET_WM_STATE,
        AtomEnum::ATOM,
        &[
            atoms._NET_WM_STATE_SKIP_TASKBAR,
            atoms._NET_WM_STATE_SKIP_PAGER,
        ],
    )?;
    conn.change_property8(
        PropMode::REPLACE,
        window,
        AtomEnum::WM_NAME,
        AtomEnum::STRING,
        b"Fresco restack helper",
    )?;
    set_pid_props(conn, window)?;
    conn.map_window(window)?;
    conn.flush()?;
    wait_until_viewable(conn, window);
    std::thread::sleep(COMPOSITOR_RESYNC_LINGER);
    conn.destroy_window(window)?;
    conn.flush()?;
    Ok(())
}

/// Put `window` where its `kind` belongs in the stack. Called at creation and
/// again on the daemon's periodic stacking pass.
pub fn restack<C: Connection>(
    conn: &C,
    atoms: &Atoms,
    root: Window,
    window: Window,
    kind: WindowKind,
) -> Result<()> {
    match kind {
        WindowKind::Desktop => lower_wallpaper(conn, atoms, root, window),
        WindowKind::DdeRaised => raise(conn, window),
        WindowKind::GnomeX11 => Ok(()),
    }
}

/// `_NET_CLIENT_LIST_STACKING` on `root`, bottom-most window first. Empty
/// whenever the property can't be read or doesn't say what we expect — this
/// runs on the daemon's 2s stacking pass, so it never logs.
pub fn stacking_order<C: Connection>(conn: &C, atoms: &Atoms, root: Window) -> Vec<Window> {
    // long_length is in 4-byte units and must stay well clear of the server's
    // overflow guard — u32::MAX makes Xorg reject the request outright, which
    // silently defeated the whole scan. 4096 windows is far past any real
    // desktop.
    let Ok(reply) = conn
        .get_property(
            false,
            root,
            atoms._NET_CLIENT_LIST_STACKING,
            AtomEnum::WINDOW,
            0,
            4096,
        )
        .map_err(|_| ())
        .and_then(|c| c.reply().map_err(|_| ()))
    else {
        return Vec::new();
    };
    let Some(values) = reply.value32() else {
        return Vec::new();
    };
    values.collect()
}

/// Whether our windows already sit at the very bottom of `stack` — the
/// bottom-most `ours.len()` slots, in any order. `None` when that can't be
/// told: `ours` is empty, or any of our windows is missing from `stack`
/// (unreadable property, or a window not yet mapped).
///
/// `stack` is the window manager's LOGICAL order. Muffin can paint a different
/// one (see [`force_compositor_restack`]), so `true` does not prove the
/// wallpaper is visually below the desktop icons.
pub fn at_bottom(stack: &[Window], ours: &[Window]) -> Option<bool> {
    if ours.is_empty() {
        return None;
    }
    let mut positions = Vec::with_capacity(ours.len());
    for w in ours {
        positions.push(stack.iter().position(|s| s == w)?);
    }
    Some(positions.iter().all(|&p| p < ours.len()))
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    /// Distinct sentinel atoms, so the assertions below pin down both the
    /// contents and the ORDER of the property values.
    pub(in crate::daemon) fn atoms() -> Atoms {
        Atoms {
            _NET_WM_WINDOW_TYPE: 1,
            _NET_WM_WINDOW_TYPE_DESKTOP: 2,
            _NET_WM_WINDOW_TYPE_NORMAL: 3,
            _NET_WM_WINDOW_TYPE_DOCK: 17,
            _NET_WM_STATE: 4,
            _NET_WM_STATE_BELOW: 5,
            _NET_WM_STATE_STICKY: 6,
            _NET_WM_STATE_SKIP_TASKBAR: 7,
            _NET_WM_STATE_SKIP_PAGER: 8,
            _NET_WM_STATE_FULLSCREEN: 9,
            _NET_WM_STATE_HIDDEN: 10,
            _NET_WM_STATE_MAXIMIZED_VERT: 17,
            _NET_WM_STATE_MAXIMIZED_HORZ: 18,
            _NET_CLIENT_LIST_STACKING: 11,
            _NET_CURRENT_DESKTOP: 20,
            _NET_ACTIVE_WINDOW: 21,
            _NET_RESTACK_WINDOW: 16,
            _NET_WM_NAME: 12,
            UTF8_STRING: 13,
            _MOTIF_WM_HINTS: 14,
            WM_HINTS: 15,
            WM_CLASS: 19,
        }
    }

    #[test]
    fn default_kind_is_the_historic_desktop_window() {
        assert_eq!(WindowKind::default(), WindowKind::Desktop);
    }

    /// Off Deepin nothing changed: type DESKTOP only, state BELOW + STICKY +
    /// SKIP_TASKBAR + SKIP_PAGER, in that order.
    #[test]
    fn desktop_kind_properties_are_unchanged() {
        let a = atoms();
        assert_eq!(
            window_type_atoms(WindowKind::Desktop, &a),
            vec![a._NET_WM_WINDOW_TYPE_DESKTOP]
        );
        assert_eq!(
            window_state_atoms(WindowKind::Desktop, &a),
            vec![
                a._NET_WM_STATE_BELOW,
                a._NET_WM_STATE_STICKY,
                a._NET_WM_STATE_SKIP_TASKBAR,
                a._NET_WM_STATE_SKIP_PAGER,
            ]
        );
    }

    /// DDE: [DESKTOP, NORMAL] in that order, and no BELOW (it would fight the
    /// raise) while the other three states stay.
    #[test]
    fn dde_kind_declares_desktop_then_normal_without_below() {
        let a = atoms();
        assert_eq!(
            window_type_atoms(WindowKind::DdeRaised, &a),
            vec![a._NET_WM_WINDOW_TYPE_DESKTOP, a._NET_WM_WINDOW_TYPE_NORMAL]
        );
        let states = window_state_atoms(WindowKind::DdeRaised, &a);
        assert!(!states.contains(&a._NET_WM_STATE_BELOW));
        assert_eq!(
            states,
            vec![
                a._NET_WM_STATE_STICKY,
                a._NET_WM_STATE_SKIP_TASKBAR,
                a._NET_WM_STATE_SKIP_PAGER,
            ]
        );
    }

    /// GNOME X11 (issue #116): DESKTOP type only and no BELOW state.
    #[test]
    fn gnome_x11_kind_declares_desktop_without_below() {
        let a = atoms();
        assert_eq!(
            window_type_atoms(WindowKind::GnomeX11, &a),
            vec![a._NET_WM_WINDOW_TYPE_DESKTOP]
        );
        let states = window_state_atoms(WindowKind::GnomeX11, &a);
        assert!(!states.contains(&a._NET_WM_STATE_BELOW));
        assert_eq!(
            states,
            vec![
                a._NET_WM_STATE_STICKY,
                a._NET_WM_STATE_SKIP_TASKBAR,
                a._NET_WM_STATE_SKIP_PAGER,
            ]
        );
    }

    /// GNOME X11 (issue #116): restack is a no-op. Needs an X server.
    #[test]
    #[ignore]
    fn gnome_x11_restack_noops() {
        use x11rb::rust_connection::RustConnection;
        let (conn, _num) = RustConnection::connect(None).unwrap();
        let atoms = Atoms::new(&conn).unwrap().reply().unwrap();
        assert!(restack(&conn, &atoms, 0, 0, WindowKind::GnomeX11).is_ok());
    }

    /// Muffin only honours `_NET_RESTACK_WINDOW` from a "pager" (source 2), and
    /// the stack detail must be the X `Below` value with no sibling.
    #[test]
    fn restack_below_event_is_a_pager_request_for_the_bottom() {
        let ev = restack_below_event(&atoms(), 77);
        assert_eq!(ev.format, 32);
        assert_eq!(ev.window, 77);
        assert_eq!(ev.type_, 16);
        assert_eq!(
            ev.data.as_data32(),
            [2, 0, u32::from(StackMode::BELOW), 0, 0]
        );
    }

    #[test]
    fn at_bottom_true_when_ours_occupy_the_lowest_slots() {
        assert_eq!(at_bottom(&[10, 11, 50, 60], &[11, 10]), Some(true));
    }

    #[test]
    fn at_bottom_false_when_ours_is_not_lowest() {
        assert_eq!(at_bottom(&[50, 10, 60], &[10]), Some(false));
    }

    #[test]
    fn at_bottom_none_when_ours_is_empty() {
        assert_eq!(at_bottom(&[], &[10]), None);
        assert_eq!(at_bottom(&[10], &[]), None);
    }

    #[test]
    fn at_bottom_none_when_a_window_is_missing_from_the_stack() {
        assert_eq!(at_bottom(&[10, 50], &[10, 11]), None);
    }

    /// The restack helper against a real (WM-less) X server: while it lingers
    /// it is a new root child declared `_NET_WM_WINDOW_TYPE_DOCK`, and once the
    /// call returns it is gone again without raising any X error. Needs an X
    /// server, so it is `#[ignore]`d:
    /// `xvfb-run -a cargo test --lib x11win -- --ignored`.
    #[test]
    #[ignore]
    fn restack_helper_is_a_dock_window_that_goes_away() {
        use x11rb::rust_connection::RustConnection;
        let (conn, num) = RustConnection::connect(None).unwrap();
        let screen = conn.setup().roots[num].clone();
        let atoms = Atoms::new(&conn).unwrap().reply().unwrap();
        let children =
            |c: &RustConnection| c.query_tree(screen.root).unwrap().reply().unwrap().children;
        let before = children(&conn);

        let mut seen_dock = false;
        std::thread::scope(|s| {
            let call = s.spawn(|| {
                let (c, n) = RustConnection::connect(None).unwrap();
                let screen = c.setup().roots[n].clone();
                let atoms = Atoms::new(&c).unwrap().reply().unwrap();
                force_compositor_restack(&c, &screen, &atoms).unwrap();
                assert!(c.poll_for_event().unwrap().is_none(), "X error");
            });
            while !call.is_finished() {
                for w in children(&conn).into_iter().filter(|w| !before.contains(w)) {
                    let ty = conn
                        .get_property(false, w, atoms._NET_WM_WINDOW_TYPE, AtomEnum::ATOM, 0, 8)
                        .unwrap()
                        .reply()
                        .unwrap();
                    seen_dock |= ty
                        .value32()
                        .is_some_and(|mut v| v.next() == Some(atoms._NET_WM_WINDOW_TYPE_DOCK));
                }
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
        });
        assert!(seen_dock, "helper never appeared as a DOCK window");
        assert_eq!(children(&conn), before, "helper window leaked");
    }

    /// A window manager that frames its clients the way xfwm4 does (issue
    /// #74): every managed window is reparented into a frame of its own, and
    /// the frame gets the client's INPUT shape only from a later ShapeNotify of
    /// that kind (xfwm4's `handleShape` -> `frameSetShapeInput`), never when it
    /// first takes the window over.
    struct FramingWm {
        stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
        thread: Option<std::thread::JoinHandle<()>>,
    }

    impl FramingWm {
        fn start() -> FramingWm {
            use std::sync::atomic::{AtomicBool, Ordering};
            use std::sync::{mpsc, Arc};
            use x11rb::protocol::{shape, Event};

            let stop = Arc::new(AtomicBool::new(false));
            let (ready_tx, ready_rx) = mpsc::channel();
            let thread = {
                let stop = stop.clone();
                std::thread::spawn(move || {
                    let (conn, num) = x11rb::connect(None).unwrap();
                    let root = conn.setup().roots[num].root;
                    conn.change_window_attributes(
                        root,
                        &ChangeWindowAttributesAux::new().event_mask(
                            EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY,
                        ),
                    )
                    .unwrap()
                    .check()
                    .expect("no other window manager is running");
                    ready_tx.send(()).unwrap();
                    let mut frames = std::collections::HashMap::new();
                    while !stop.load(Ordering::SeqCst) {
                        match conn.poll_for_event().unwrap() {
                            Some(Event::MapRequest(e)) => {
                                let g = conn.get_geometry(e.window).unwrap().reply().unwrap();
                                let frame = conn.generate_id().unwrap();
                                conn.create_window(
                                    COPY_DEPTH_FROM_PARENT,
                                    frame,
                                    root,
                                    g.x,
                                    g.y,
                                    g.width,
                                    g.height,
                                    0,
                                    WindowClass::INPUT_OUTPUT,
                                    0,
                                    &CreateWindowAux::new(),
                                )
                                .unwrap();
                                conn.reparent_window(e.window, frame, 0, 0).unwrap();
                                conn.shape_select_input(e.window, true).unwrap();
                                conn.map_window(e.window).unwrap();
                                conn.map_window(frame).unwrap();
                                conn.flush().unwrap();
                                frames.insert(e.window, frame);
                            }
                            Some(Event::ShapeNotify(e))
                                if e.shape_kind == shape::SK::INPUT
                                    && frames.contains_key(&e.affected_window) =>
                            {
                                // `frameSetShapeInput`: the frame accepts input
                                // where the client's frame decoration is, plus
                                // wherever the client itself does. This frame
                                // has no decoration, so that is the client's
                                // own input shape.
                                let (client, frame) =
                                    (e.affected_window, frames[&e.affected_window]);
                                let g = conn.get_geometry(frame).unwrap().reply().unwrap();
                                let tmp = conn.generate_id().unwrap();
                                conn.create_window(
                                    COPY_DEPTH_FROM_PARENT,
                                    tmp,
                                    root,
                                    0,
                                    0,
                                    g.width,
                                    g.height,
                                    0,
                                    WindowClass::INPUT_OUTPUT,
                                    0,
                                    &CreateWindowAux::new(),
                                )
                                .unwrap();
                                let (bounding, input) = (shape::SK::BOUNDING, shape::SK::INPUT);
                                for (op, from, src) in [
                                    (shape::SO::SET, bounding, frame),
                                    (shape::SO::SUBTRACT, bounding, client),
                                    (shape::SO::UNION, input, client),
                                ] {
                                    conn.shape_combine(op, input, from, tmp, 0, 0, src).unwrap();
                                }
                                conn.shape_combine(shape::SO::SET, input, input, frame, 0, 0, tmp)
                                    .unwrap();
                                conn.destroy_window(tmp).unwrap();
                                conn.flush().unwrap();
                            }
                            Some(_) => {}
                            None => std::thread::sleep(std::time::Duration::from_millis(2)),
                        }
                    }
                })
            };
            ready_rx.recv().unwrap();
            FramingWm {
                stop,
                thread: Some(thread),
            }
        }
    }

    impl Drop for FramingWm {
        fn drop(&mut self) {
            self.stop.store(true, std::sync::atomic::Ordering::SeqCst);
            if let Some(t) = self.thread.take() {
                let _ = t.join();
            }
        }
    }

    /// Issue #74: with the wallpaper window up and the pointer over it, the
    /// window under the pointer must be the desktop window below -- on a bare X
    /// server, and under a window manager that frames its clients like xfwm4.
    /// Needs an X server, so it is `#[ignore]`d:
    /// `xvfb-run -a cargo test --lib x11win -- --ignored --test-threads=1`.
    #[test]
    #[ignore]
    fn wallpaper_window_lets_clicks_through_to_the_desktop_below() {
        use x11rb::rust_connection::RustConnection;
        let (conn, num) = RustConnection::connect(None).unwrap();
        let screen = conn.setup().roots[num].clone();
        let root = screen.root;
        let atoms = Atoms::new(&conn).unwrap().reply().unwrap();

        // xfdesktop, as far as the pointer is concerned: a mapped window under
        // where the wallpaper goes.
        let desktop = conn.generate_id().unwrap();
        conn.create_window(
            COPY_DEPTH_FROM_PARENT,
            desktop,
            root,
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
        conn.map_window(desktop).unwrap();
        conn.flush().unwrap();

        let monitor = Monitor {
            connector: "TEST-1".into(),
            x: 0,
            y: 0,
            width: 640,
            height: 400,
            scale_milli: 1000,
        };
        let under_pointer = || {
            conn.warp_pointer(x11rb::NONE, root, 0, 0, 0, 0, 320, 200)
                .unwrap();
            conn.query_pointer(root).unwrap().reply().unwrap().child
        };
        let check = |wm: &str| {
            let w = WallpaperWindow::create(&conn, &screen, &atoms, &monitor, WindowKind::Desktop)
                .unwrap();
            // The window manager hears of the shape asynchronously.
            let t0 = std::time::Instant::now();
            let mut got = under_pointer();
            while got != desktop && t0.elapsed() < std::time::Duration::from_secs(2) {
                std::thread::sleep(std::time::Duration::from_millis(20));
                got = under_pointer();
            }
            w.destroy(&conn);
            conn.flush().unwrap();
            assert_eq!(
                got, desktop,
                "{wm}: the pointer is over {got:#x}, not the desktop window {desktop:#x}"
            );
        };

        check("no window manager");
        let _wm = FramingWm::start();
        check("a window manager that frames its clients");
    }

    /// Issue #163: the real wallpaper creation path must leave `_NET_WM_PID`
    /// (our PID) and a non-empty `WM_CLIENT_MACHINE` on the window, or
    /// `_NET_CLIENT_LIST_STACKING` walkers like eSearch fail.
    /// Needs an X server: `xvfb-run -a cargo test --lib x11win -- --ignored`
    #[test]
    #[ignore = "needs an X server (xvfb-run)"]
    fn wallpaper_window_carries_pid_and_client_machine_on_xvfb() {
        use x11rb::rust_connection::RustConnection;
        let (conn, num) = RustConnection::connect(None).unwrap();
        let screen = conn.setup().roots[num].clone();
        let atoms = Atoms::new(&conn).unwrap().reply().unwrap();
        let monitor = Monitor {
            connector: "TEST-1".into(),
            x: 0,
            y: 0,
            width: 320,
            height: 200,
            scale_milli: 1000,
        };
        let w =
            WallpaperWindow::create(&conn, &screen, &atoms, &monitor, WindowKind::Desktop).unwrap();

        let pid_atom = conn
            .intern_atom(false, b"_NET_WM_PID")
            .unwrap()
            .reply()
            .unwrap()
            .atom;
        let pid = conn
            .get_property(false, w.window, pid_atom, AtomEnum::CARDINAL, 0, 1)
            .unwrap()
            .reply()
            .unwrap();
        assert_eq!(
            pid.value32().and_then(|mut v| v.next()),
            Some(std::process::id())
        );

        let machine = conn
            .get_property(
                false,
                w.window,
                AtomEnum::WM_CLIENT_MACHINE,
                AtomEnum::STRING,
                0,
                256,
            )
            .unwrap()
            .reply()
            .unwrap();
        assert!(!machine.value.is_empty(), "WM_CLIENT_MACHINE is missing");

        w.destroy(&conn);
        conn.flush().unwrap();
    }
}
