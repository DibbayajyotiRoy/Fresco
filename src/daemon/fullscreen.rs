//! Per-output fullscreen/covered detection via `wlr-foreign-toplevel-management`,
//! with a COSMIC-native fallback (`zcosmic-toplevel-info-v1`).
//!
//! The daemon pauses the wallpaper on any output that currently has a fullscreen
//! window (always) or, when `pause_on_covered` is enabled, a maximized and
//! non-minimized toplevel, reclaiming the residual hardware-decode cost while
//! the wallpaper is fully hidden. (Rendering already idles when occluded — the
//! compositor stops sending frame callbacks — but mpv keeps *decoding* until we
//! pause it.)
//!
//! The wlr-foreign-toplevel and cosmic-toplevel protocols expose state
//! (fullscreen, maximized, minimized, activated) but **not geometry** to ordinary
//! clients. Geometry is available through separate, privileged protocols
//! (wlr-foreign-toplevel-management v3's `done`/`rectangle` is not reliably
//! exposed to unprivileged clients, and ext-foreign-toplevel-list has none). So
//! this module does the best it can: it treats a maximized+non-minimized
//! toplevel as "covered" when the setting is on. A large non-maximized window
//! that happens to cover most of an output will not be detected here; on X11
//! the daemon has exact geometry and can use the 90% overlap rule instead.
//!
//! The wlr protocol is implemented by wlroots compositors (Sway/Hyprland). KWin
//! does NOT expose it to ordinary clients (its own toplevel management is
//! restricted to privileged clients), so KDE Wayland has no daemon-side
//! fullscreen pause. COSMIC's compositor ships its own `zcosmic_toplevel_info_v1` instead,
//! which carries the same per-toplevel state array (fullscreen included) and
//! output enter/leave events, so we mirror the wlr plumbing onto it when the wlr
//! manager is absent. GNOME Mutter implements neither, so there
//! [`FullscreenWatch::new`] finds no manager and returns `None` — the feature is
//! simply absent (and GNOME uses the static-frame path, not this layer-shell
//! path, anyway).
//!
//! Single-threaded by design: the watch owns its own Wayland connection and is
//! pumped from the supervisor loop with a bounded roundtrip. It never spawns a
//! thread and never touches the players — the supervisor reads
//! [`FullscreenWatch::fullscreen_connectors`] and folds it into its one pause
//! decision, so Fresco stays the single authority over each player's pause state.
//!
//! The activated state also tells the daemon which output has focus, for the "pause other monitors" option ([`FullscreenWatch::focused_connectors`]).

use std::collections::{HashMap, HashSet};

use cosmic_protocols::toplevel_info::v1::client::{
    zcosmic_toplevel_handle_v1 as cosmic_handle, zcosmic_toplevel_info_v1 as cosmic_info,
};
use wayland_client::protocol::{wl_output, wl_registry};
use wayland_client::{event_created_child, Connection, Dispatch, EventQueue, Proxy, QueueHandle};
use wayland_protocols_wlr::foreign_toplevel::v1::client::{
    zwlr_foreign_toplevel_handle_v1 as handle, zwlr_foreign_toplevel_manager_v1 as manager,
};

/// Wire values of the handle's `state` enum entries we use. Stable ABI in both
/// protocols, and (deliberately, on COSMIC's side) the same values: wlr
/// `zwlr_foreign_toplevel_handle_v1.state` and COSMIC
/// `zcosmic_toplevel_handle_v1.state` both define maximized = 0,
/// minimized = 1, activated = 2, fullscreen = 3.
const STATE_MAXIMIZED: u32 = 0;
const STATE_MINIMIZED: u32 = 1;
const STATE_ACTIVATED: u32 = 2;
const STATE_FULLSCREEN: u32 = 3;

/// Which protocol the watch bound — surfaced for the startup log line.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Backend {
    Wlr,
    Cosmic,
}

/// `state` arrives as a packed wl_array of native-endian u32 enum values;
/// true iff `wanted` is present. Trailing partial chunks (malformed arrays)
/// are ignored.
fn state_array_has(bytes: &[u8], wanted: u32) -> bool {
    bytes
        .chunks_exact(4)
        .any(|c| u32::from_ne_bytes([c[0], c[1], c[2], c[3]]) == wanted)
}

/// Per-toplevel tracked state: fullscreen / maximized / minimized, and which
/// outputs it is on.
#[derive(Default)]
struct Toplevel {
    fullscreen: bool,
    maximized: bool,
    minimized: bool,
    activated: bool,
    outputs: HashSet<u32>, // wl_output protocol ids
}

impl Toplevel {
    /// Refresh the flags from a `state` event's packed array.
    fn set_states(&mut self, bytes: &[u8]) {
        self.fullscreen = state_array_has(bytes, STATE_FULLSCREEN);
        self.maximized = state_array_has(bytes, STATE_MAXIMIZED);
        self.minimized = state_array_has(bytes, STATE_MINIMIZED);
        self.activated = state_array_has(bytes, STATE_ACTIVATED);
    }

    /// Does this toplevel hide the wallpaper? Fullscreen always does; a
    /// maximized, non-minimized one only when `pause_on_covered` is enabled.
    ///
    /// Geometry is not available through these protocols for ordinary clients,
    /// so maximized is the best available proxy for "a large window covers the
    /// output". See the module-level note.
    fn covers(&self, pause_on_covered: bool) -> bool {
        self.fullscreen || (pause_on_covered && self.maximized && !self.minimized)
    }
}

#[derive(Default)]
struct State {
    /// wl_output protocol id → connector name (e.g. "DP-1"), matching the keys the
    /// supervisor uses for its per-output `WlOutput` map.
    output_names: HashMap<u32, String>,
    /// toplevel handle protocol id → tracked state (wlr and cosmic handles share
    /// this map; only one manager is ever bound, so ids never collide).
    toplevels: HashMap<u32, Toplevel>,
    /// Set once the wlr manager global is bound (i.e. the compositor supports it).
    has_manager: bool,
    /// COSMIC's `zcosmic_toplevel_info_v1` global, recorded (not bound) during the
    /// registry roundtrip; bound afterwards only if the wlr manager is absent.
    cosmic_global: Option<u32>, // registry `name`
}

impl State {
    /// Connectors that currently have a fullscreen (always) or covered
    /// (maximized+non-minimized when `pause_on_covered`) toplevel.
    fn fullscreen_connectors(&self, pause_on_covered: bool) -> HashSet<String> {
        let mut hidden = HashSet::new();
        for tl in self.toplevels.values() {
            if !tl.covers(pause_on_covered) {
                continue;
            }
            for oid in &tl.outputs {
                if let Some(name) = self.output_names.get(oid) {
                    hidden.insert(name.clone());
                }
            }
        }
        hidden
    }

    /// Connectors of the outputs that the activated, non-minimized toplevel(s) are on.
    fn focused_connectors(&self) -> HashSet<String> {
        let mut focused = HashSet::new();
        for tl in self
            .toplevels
            .values()
            .filter(|t| t.activated && !t.minimized)
        {
            for oid in &tl.outputs {
                if let Some(name) = self.output_names.get(oid) {
                    focused.insert(name.clone());
                }
            }
        }
        focused
    }
}

/// A live view of which outputs have a fullscreen/covered window.
pub struct FullscreenWatch {
    queue: EventQueue<State>,
    state: State,
    backend: Backend,
    // Kept alive for the life of the watch; dropping it closes the connection.
    _conn: Connection,
}

impl FullscreenWatch {
    /// Connect, bind a toplevel manager + outputs, and return a watch — or `None`
    /// if the compositor implements neither wlr-foreign-toplevel-management nor
    /// zcosmic-toplevel-info. The wlr protocol wins when both are advertised.
    pub fn new() -> Option<FullscreenWatch> {
        let conn = Connection::connect_to_env().ok()?;
        let mut queue = conn.new_event_queue();
        let qh = queue.handle();
        let registry = conn.display().get_registry(&qh, ());

        let mut state = State::default();
        // 1st roundtrip: registry globals → bind the wlr manager + wl_outputs
        // (COSMIC's global is only recorded, so wlr keeps priority regardless of
        // the order globals arrive in).
        queue.roundtrip(&mut state).ok()?;
        let backend = if state.has_manager {
            Backend::Wlr
        } else if let Some(name) = state.cosmic_global {
            // v1 already carries the state array and output enter/leave events we
            // need; bind the lowest sufficient version defensively.
            registry.bind::<cosmic_info::ZcosmicToplevelInfoV1, _, _>(name, 1, &qh, ());
            Backend::Cosmic
        } else {
            return None;
        };
        // 2nd roundtrip: initial toplevel/state/output + output name events.
        queue.roundtrip(&mut state).ok()?;
        Some(FullscreenWatch {
            queue,
            state,
            backend,
            _conn: conn,
        })
    }

    /// Which protocol this watch is using.
    pub fn backend(&self) -> Backend {
        self.backend
    }

    /// Drain pending toplevel events (one bounded roundtrip — fast on a local
    /// compositor, never an open-ended wait) and return the connectors that
    /// currently have a fullscreen window, or a covered (maximized) one when
    /// `pause_on_covered` is enabled. Returns empty on any protocol error.
    pub fn fullscreen_connectors(&mut self, pause_on_covered: bool) -> HashSet<String> {
        if self.queue.roundtrip(&mut self.state).is_err() {
            return HashSet::new();
        }
        self.state.fullscreen_connectors(pause_on_covered)
    }

    /// Connectors of the outputs the focused (activated, non-minimized) window is
    /// on, as of the last [`FullscreenWatch::fullscreen_connectors`] roundtrip.
    /// Empty when nothing is known to be focused.
    pub fn focused_connectors(&self) -> HashSet<String> {
        self.state.focused_connectors()
    }

    /// Whether any toplevel is fullscreen, as of the last
    /// [`FullscreenWatch::fullscreen_connectors`] roundtrip — tells that
    /// call's result apart as "fullscreen" vs "only covered".
    pub fn any_fullscreen(&self) -> bool {
        self.state.toplevels.values().any(|t| t.fullscreen)
    }
}

impl Dispatch<wl_registry::WlRegistry, ()> for State {
    fn event(
        state: &mut Self,
        registry: &wl_registry::WlRegistry,
        event: wl_registry::Event,
        _: &(),
        _: &Connection,
        qh: &QueueHandle<State>,
    ) {
        let wl_registry::Event::Global {
            name,
            interface,
            version,
        } = event
        else {
            return;
        };
        match interface.as_str() {
            "zwlr_foreign_toplevel_manager_v1" => {
                // v2+ carries the fullscreen state entry we rely on; v3 is current.
                registry.bind::<manager::ZwlrForeignToplevelManagerV1, _, _>(
                    name,
                    version.min(3),
                    qh,
                    (),
                );
                state.has_manager = true;
            }
            "zcosmic_toplevel_info_v1" => {
                // Deferred: bound in `new()` only if the wlr manager is absent.
                state.cosmic_global = Some(name);
            }
            "wl_output" => {
                // v4 for the `name` event (connector string).
                registry.bind::<wl_output::WlOutput, _, _>(name, version.min(4), qh, ());
            }
            _ => {}
        }
    }
}

impl Dispatch<wl_output::WlOutput, ()> for State {
    fn event(
        state: &mut Self,
        output: &wl_output::WlOutput,
        event: wl_output::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<State>,
    ) {
        if let wl_output::Event::Name { name } = event {
            state.output_names.insert(output.id().protocol_id(), name);
        }
    }
}

// ---------- wlr-foreign-toplevel-management ----------

impl Dispatch<manager::ZwlrForeignToplevelManagerV1, ()> for State {
    fn event(
        state: &mut Self,
        _: &manager::ZwlrForeignToplevelManagerV1,
        event: manager::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<State>,
    ) {
        if let manager::Event::Toplevel { toplevel } = event {
            state
                .toplevels
                .insert(toplevel.id().protocol_id(), Toplevel::default());
        }
    }

    // The `toplevel` event creates a new handle object; tell wayland-client to
    // give it `()` user-data so its events route to the Dispatch impl below.
    event_created_child!(State, manager::ZwlrForeignToplevelManagerV1, [
        manager::EVT_TOPLEVEL_OPCODE => (handle::ZwlrForeignToplevelHandleV1, ()),
    ]);
}

impl Dispatch<handle::ZwlrForeignToplevelHandleV1, ()> for State {
    fn event(
        state: &mut Self,
        hnd: &handle::ZwlrForeignToplevelHandleV1,
        event: handle::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<State>,
    ) {
        let id = hnd.id().protocol_id();
        match event {
            handle::Event::State { state: bytes } => {
                state.toplevels.entry(id).or_default().set_states(&bytes);
            }
            handle::Event::OutputEnter { output } => {
                state
                    .toplevels
                    .entry(id)
                    .or_default()
                    .outputs
                    .insert(output.id().protocol_id());
            }
            handle::Event::OutputLeave { output } => {
                if let Some(tl) = state.toplevels.get_mut(&id) {
                    tl.outputs.remove(&output.id().protocol_id());
                }
            }
            handle::Event::Closed => {
                state.toplevels.remove(&id);
            }
            _ => {} // title / app_id / done / parent — not needed here
        }
    }
}

// ---------- zcosmic-toplevel-info (COSMIC fallback) ----------

impl Dispatch<cosmic_info::ZcosmicToplevelInfoV1, ()> for State {
    fn event(
        state: &mut Self,
        _: &cosmic_info::ZcosmicToplevelInfoV1,
        event: cosmic_info::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<State>,
    ) {
        // `finished` (the only other event): the compositor will send no
        // further toplevel events. Existing state stays valid; nothing to
        // tear down eagerly.
        if let cosmic_info::Event::Toplevel { toplevel } = event {
            state
                .toplevels
                .insert(toplevel.id().protocol_id(), Toplevel::default());
        }
    }

    event_created_child!(State, cosmic_info::ZcosmicToplevelInfoV1, [
        cosmic_info::EVT_TOPLEVEL_OPCODE => (cosmic_handle::ZcosmicToplevelHandleV1, ()),
    ]);
}

impl Dispatch<cosmic_handle::ZcosmicToplevelHandleV1, ()> for State {
    fn event(
        state: &mut Self,
        hnd: &cosmic_handle::ZcosmicToplevelHandleV1,
        event: cosmic_handle::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<State>,
    ) {
        let id = hnd.id().protocol_id();
        match event {
            // Same wire format as the wlr handle: packed u32 enum array.
            cosmic_handle::Event::State { state: bytes } => {
                state.toplevels.entry(id).or_default().set_states(&bytes);
            }
            cosmic_handle::Event::OutputEnter { output } => {
                state
                    .toplevels
                    .entry(id)
                    .or_default()
                    .outputs
                    .insert(output.id().protocol_id());
            }
            cosmic_handle::Event::OutputLeave { output } => {
                if let Some(tl) = state.toplevels.get_mut(&id) {
                    tl.outputs.remove(&output.id().protocol_id());
                }
            }
            cosmic_handle::Event::Closed => {
                state.toplevels.remove(&id);
            }
            _ => {} // title / app_id / done / workspace_enter/leave — not needed
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn packed(vals: &[u32]) -> Vec<u8> {
        vals.iter().flat_map(|v| v.to_ne_bytes()).collect()
    }

    #[test]
    fn state_array_detects_fullscreen() {
        // maximized=0, minimized=1, activated=2, fullscreen=3 (both protocols).
        assert!(state_array_has(&packed(&[3]), STATE_FULLSCREEN));
        assert!(state_array_has(&packed(&[2, 3]), STATE_FULLSCREEN));
        assert!(state_array_has(&packed(&[0, 2, 3, 4]), STATE_FULLSCREEN));
        assert!(!state_array_has(&packed(&[0, 1, 2]), STATE_FULLSCREEN));
        assert!(!state_array_has(&packed(&[]), STATE_FULLSCREEN));
        // Unknown future state values are ignored, not misread.
        assert!(!state_array_has(&packed(&[7, 42]), STATE_FULLSCREEN));
    }

    #[test]
    fn state_array_ignores_trailing_partial_chunk() {
        let mut bytes = packed(&[2]);
        bytes.extend_from_slice(&[3, 0]); // malformed tail, not a full u32
        assert!(!state_array_has(&bytes, STATE_FULLSCREEN));
    }

    #[test]
    fn connectors_resolve_only_named_outputs_of_fullscreen_toplevels() {
        let mut s = State::default();
        s.output_names.insert(10, "DP-1".into());
        s.output_names.insert(11, "HDMI-A-1".into());
        // Fullscreen on DP-1 and an unnamed output (12) → only DP-1 reported.
        s.toplevels.insert(
            1,
            Toplevel {
                fullscreen: true,
                outputs: [10, 12].into_iter().collect(),
                ..Default::default()
            },
        );
        // Non-fullscreen on HDMI-A-1 → not reported.
        s.toplevels.insert(
            2,
            Toplevel {
                fullscreen: false,
                outputs: [11].into_iter().collect(),
                ..Default::default()
            },
        );
        assert_eq!(
            s.fullscreen_connectors(false),
            HashSet::from(["DP-1".to_string()])
        );
        // Toplevel leaves DP-1 → set empties.
        s.toplevels.get_mut(&1).unwrap().outputs.remove(&10);
        assert!(s.fullscreen_connectors(false).is_empty());
    }

    #[test]
    fn set_states_parses_maximized_minimized_fullscreen() {
        let mut tl = Toplevel::default();
        tl.set_states(&packed(&[0, 2])); // maximized + activated
        assert!(tl.maximized && !tl.minimized && !tl.fullscreen);
        tl.set_states(&packed(&[0, 1])); // maximized + minimized
        assert!(tl.maximized && tl.minimized && !tl.fullscreen);
        tl.set_states(&packed(&[3])); // fullscreen only: earlier flags clear
        assert!(!tl.maximized && !tl.minimized && tl.fullscreen);
        tl.set_states(&packed(&[]));
        assert!(!tl.maximized && !tl.minimized && !tl.fullscreen);
    }

    #[test]
    fn maximized_toplevels_count_only_when_covered_enabled_and_not_minimized() {
        let mut s = State::default();
        s.output_names.insert(10, "DP-1".into());
        s.toplevels.insert(
            1,
            Toplevel {
                maximized: true,
                outputs: [10].into_iter().collect(),
                ..Default::default()
            },
        );
        assert!(s.fullscreen_connectors(false).is_empty());
        assert_eq!(
            s.fullscreen_connectors(true),
            HashSet::from(["DP-1".to_string()])
        );
        // Minimized maximized window is out of sight: no pause.
        s.toplevels.get_mut(&1).unwrap().minimized = true;
        assert!(s.fullscreen_connectors(true).is_empty());
        // Fullscreen is unconditional, as before: flag off, minimized or not.
        s.toplevels.get_mut(&1).unwrap().fullscreen = true;
        assert_eq!(
            s.fullscreen_connectors(false),
            HashSet::from(["DP-1".to_string()])
        );
    }

    #[test]
    fn set_states_parses_activated() {
        let mut tl = Toplevel::default();
        tl.set_states(&packed(&[2]));
        assert!(tl.activated);
        tl.set_states(&packed(&[0, 1, 3]));
        assert!(!tl.activated);
    }

    #[test]
    fn focused_connectors_resolve_only_activated_named_outputs() {
        let mut s = State::default();
        s.output_names.insert(10, "DP-1".into());
        s.output_names.insert(11, "HDMI-A-1".into());
        // Activated on DP-1 and an unnamed output (12) → only DP-1 reported.
        s.toplevels.insert(
            1,
            Toplevel {
                activated: true,
                outputs: [10, 12].into_iter().collect(),
                ..Default::default()
            },
        );
        // Not activated on HDMI-A-1 → not reported.
        s.toplevels.insert(
            2,
            Toplevel {
                activated: false,
                outputs: [11].into_iter().collect(),
                ..Default::default()
            },
        );
        assert_eq!(s.focused_connectors(), HashSet::from(["DP-1".to_string()]));
    }

    #[test]
    fn focused_connectors_skip_minimized_and_empty_when_none_activated() {
        let mut s = State::default();
        s.output_names.insert(10, "DP-1".into());
        s.toplevels.insert(
            1,
            Toplevel {
                activated: true,
                minimized: true,
                outputs: [10].into_iter().collect(),
                ..Default::default()
            },
        );
        // Activated but minimized → nothing focused.
        assert!(s.focused_connectors().is_empty());
        // Nothing activated at all → empty.
        s.toplevels.get_mut(&1).unwrap().minimized = false;
        s.toplevels.get_mut(&1).unwrap().activated = false;
        assert!(s.focused_connectors().is_empty());
    }
}
