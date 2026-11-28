# Changelog

All notable changes to Fresco are documented here. The format is based on
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project
adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [1.1.56] — 2026-11-28

### Added
- **Change wallpaper automatically.** Pick how often the wallpaper changes
  (1 minute to 1 day), whether to shuffle, and which collection or linked
  folder to draw from, in Advanced. Turn it on or off from Behavior. Each video
  stays up for the whole interval, however short the clip is.
- **A wallpaper per workspace** on X11 desktops, sway and Hyprland (#124). Set
  one for each virtual desktop in Advanced; switching workspaces switches the
  wallpaper, with its transition.
- **Day/night schedule with folders** (#130). Each part of the day can pick a
  random wallpaper from a collection or folder instead of one fixed wallpaper,
  and keeps it until the next part of the day.
- **Smooth loop** (#10). An optional fade through black at the loop point for
  videos that don't loop seamlessly. Turn it on per wallpaper in the editor.
- **Make seamless loop** (#10). A card-menu action that re-encodes a copy of a
  video with a crossfade at the loop point, sound included, so it loops without
  a jump. Needs ffmpeg; the original is kept and "Revert to original" undoes it.
- **Per-wallpaper transition "Default"** (#129). A wallpaper can follow the
  global transition, or set "None" to override it.
- **Deepin V20 and UOS 20 support.** A new `fresco-legacy` `.deb` built on
  Debian 10 (glibc 2.28) with its own GTK 4 and libadwaita, for systems that
  ship neither. The in-app updater keeps it on the legacy package.
- **Discord community.** A "Join the Discord community" link in Help &
  feedback, About, the website and the README.
- **Four new transitions: Dissolve, Wipe, Grow and Shrink.** The first
  effects that show the old and new wallpaper at the same time; Dissolve is a
  real cross-dissolve. If an effect can't run, the wallpaper switches plainly
  instead of going black.
- **"Animate only the active screen."** With several monitors, every screen
  except the one with the focused window pauses. Off by default; works on X11,
  wlroots compositors and COSMIC.

### Changed
- **Switching between an image and a video uses the transition on Wayland**
  (#129), instead of cutting straight to the new wallpaper.

### Fixed
- **KDE Plasma: switching wallpapers no longer freezes the desktop.** Each
  video gets a fresh player instead of swapping the file on one that is still
  playing.
- **Split windows pause the wallpaper (X11).** With "Pause when an app covers
  the screen" on, a 50/50 split or several windows that together cover the
  screen now count as covered, not only one big window.
- **Tray "Open Fresco" works under Flatpak.**
- **Smooth playback on high-refresh monitors (144–300 Hz)** (#132). Muted video
  wallpapers (the default) forced mpv's `display-resample` sync, which gives an
  uneven frame cadence on 144 Hz+ panels and looked like stop-motion at 30/60
  fps. The override is gone, and the decoder thread count is back to auto.
- **Settings windows and dialogs can be resized on sway** and other tiling
  compositors (#147).
- **XFCE: the desktop selection box stays see-through** over the video
  wallpaper instead of turning into an opaque dark rectangle (#123).
- **The in-app updater works on Linux Mint.**
  - "Update now" from a notification now opens Fresco's update dialog. It used
    to run the installer from the background daemon, where the password prompt
    could not appear on some desktops, and the failure only reached the log.
  - "Check for updates" works again after you clicked "Later" on that version.
  - Installs wait up to two minutes for a busy package manager instead of
    failing, since Mint's update manager often holds the lock.
  - An offline start no longer hides updates for 24 hours, and a rate-limited
    check now says so instead of blaming your connection.
- **X11 window tools see Fresco's PID** (#163). The wallpaper window now sets `_NET_WM_PID` and `WM_CLIENT_MACHINE`, so screenshot and window tools such as eSearch work while Fresco runs.

## [1.1.55] — 2026-11-11

### Added
- **A package for every distro family on each release.** Besides the `.deb`,
  releases now carry a Fedora/RHEL-family `.rpm`
  (`fresco-<ver>-1.x86_64.rpm`) and an Arch-family `.pkg.tar.zst`
  (`fresco-bin-<ver>-1-x86_64.pkg.tar.zst`).
- **The in-app updater now covers Arch-family and Fedora/RHEL-family
  systems.** It installs the matching release package with `pacman -U` or
  `dnf`/`yum` instead of only `apt`. Manual-update prompts show the right
  command for your distro (`yay -Syu fresco-bin` or `sudo dnf install ./fresco-*.x86_64.rpm`)
  rather than the Debian-only installer. The installer script explains the
  right route on Arch and Fedora instead of stopping at a dead end.
- **`fresco pick`: a quick wallpaper picker you can bind to a key.** It opens a
  small search-and-choose window listing the same wallpapers as
  `fresco next`/`prev`/`random`; type to filter, Enter applies, Esc closes.
  Apps cannot grab global shortcuts on Wayland, so bind the command in your
  desktop or compositor settings (examples for Sway, Hyprland, GNOME, KDE and
  COSMIC are in `fresco --help`).
- **Low memory mode switch** on the Behavior page. It shrinks the video
  buffers for machines with little RAM (the setting already existed in
  `config.toml`; it was not reachable from the app). The saving is modest:
  most of Fresco's memory is the video decoder, not the buffers.
- **A default transition for all wallpapers** (issue #129). Pick one under
  Advanced > Default transition; a wallpaper that sets its own transition keeps
  it.
- **Tray menu: Previous wallpaper and Settings entries**, and a **Support
  Fresco (Ko-fi)** entry. The main window menu has the same optional Ko-fi
  entry, opening the Ko-fi page in your browser. Nothing is sent or shown
  otherwise.
- The README and the website now link a Romanian video tutorial by 78_Maty.

### Changed
- **The wallpaper resumes faster after a fullscreen or maximized window
  closes on X11.** The check ran every two seconds and now runs every quarter
  of a second. In a headless test the median wait fell from about 1.1 s to
  about 0.2 s.
- **Telemetry counts real installs only.** Debug builds and CI runs (or any run
  with `CI`, `GITHUB_ACTIONS` or `FRESCO_NO_TELEMETRY` set) no longer send the
  install heartbeat, feature events, error reports, or the catalog install
  count. The `channel` field now reports the packaging a release build was
  tagged with (`deb`, `rpm`, `arch`, `aur-source`, `aur-bin`, `flatpak`,
  `tarball`), falling back to runtime detection for untagged builds.

### Fixed
- **The tray icon works in swaybar** (issue #128). A left click now opens the
  main window (swaybar does not show the menu), and the icon is embedded so it
  no longer depends on the host finding it in an icon theme.
- **"Updater script not found" no longer appears** on installs without the
  bundled updater (cargo, tarball). Update now falls back to the manual
  instructions instead of failing.
- **On Deepin V20 / Debian 10, `fresco` now explains what is missing** instead
  of failing with a raw `libadwaita-1.so.0: cannot open shared object file`
  error. The app needs GTK 4 and libadwaita, which those systems do not
  provide; the message names the library and the releases page. The real
  binary moved to `/usr/bin/fresco-bin`.

## [1.1.54] — 2026-11-01

### Fixed
- **GNOME X11 wallpaper windows no longer declare `_NET_WM_STATE_BELOW`**,
  which fixes desktop icons disappearing on Zorin/GNOME X11 (issue #116).
- Relaxed the `.deb` dependencies for the Deepin store: `libgtk-4-1`,
  `libadwaita-1-0` and `libgtk-4-media-gstreamer` are now `Recommends` instead
  of `Depends`, so the package installs on Deepin V20 where those packages are
  unavailable.
- **The remaining modal dialogs no longer stretch or jump when you click
  outside them** (issue #100). The first fix covered the glass-style modals and
  the Lock Screen windows; the Advanced settings window and the audio-visualiser
  consent dialog were still resizable and are now fixed.

## [1.1.53] — 2026-10-28

### Added
- **One "Performance mode" switch for gaming and older PCs** (PR #104). It is
  in the menu's behaviour list in the app and in the tray icon's menu (and is
  `performance_mode = true` in `config.toml`). While it is on, Fresco turns
  off the widgets (lyrics, clocks, world clock, audio visualiser, album art)
  and stops listening to the sound output, uses the lightest video scaling and
  the small low-memory buffers, pauses whenever any large window covers the
  screen (not only a fullscreen one), stops playing and preparing video
  previews when you hover a card, and holds the automatic wallpaper change. It
  only overrides your settings while it is on: none of them is rewritten, so
  turning it off brings every widget and setting back exactly as you left it.
  Switching it from the tray moves the switch in an open Fresco window and
  turns the hover previews off or back on with it.
- **A switch to hide the tray icon** (PR #103). Menu, Behavior, "Show icon in
  the system tray" does what `tray_icon = false` in `config.toml` did, and the
  icon now appears or disappears at once, without restarting the background
  process, while the wallpaper keeps playing.
- **The tray menu is translated** (PR #103, issue #98). Its words were English
  in every language; they are now in all 13 translations. Simplified Chinese
  follows the wording suggested in the issue.

### Changed
- **Tray "Quit" now means "until next login", like Wallpaper Engine's** (PRs
  #103, #106; issue #98). The item is called "Quit Fresco (until next login)":
  it stops the wallpaper and puts your desktop's own background back right
  away, but leaves the wallpaper switched on, so "Restore on login" starts it
  again at the next login. "Stop wallpaper" is still the permanent stop. Before,
  Quit left the app showing the wallpaper as playing when nothing was running.
  Now a card in the library is shown as playing only while the background
  process is really running, and the status pill reads "Not running" under a
  small "RESUMES AT NEXT LOGIN" label, with a Start button. If "Restore on
  login" is off the label is left out, because logging in would not bring the
  wallpaper back, and a wallpaper you stopped with Stop is just "Not running".
  A fresh install with no wallpaper chosen yet shows the idle pill, not that
  label.

- **The lock screen no longer needs the desktop wallpaper.** Fresco's lock
  screen (wallpaper and widgets) used to work only while the desktop wallpaper
  was running: stopping the wallpaper, from the app or from the tray icon,
  ended the background process and the lock screen went with it. With the
  lock screen switched on, Stop now takes only the desktop wallpaper off and
  gives you back your own desktop background, while the process keeps running
  for the lock screen with no wallpaper window, no widgets and next to no CPU.
  Switching the lock screen on while nothing is running starts it, switching
  it off while the desktop wallpaper is off ends it, the tray's "Quit" still
  quits, and the app's status pill reads "LOCK SCREEN ONLY" in that state.
  Stopping the wallpaper no longer forgets the wallpaper the lock screen
  follows. On GNOME, Cinnamon, MATE and COSMIC without live lock-screen
  support the lock screen *is* the desktop background, so with the desktop
  wallpaper off it keeps showing your own background. On COSMIC with live
  lock-screen support the lock-screen video is started when the screen locks
  and stopped when it unlocks. With the desktop wallpaper off, the lock
  screen's Lyrics and Visualizer widgets do nothing (they are desktop
  overlays); its other widgets work as usual.

- **The tray icon is now a monochrome symbolic icon** that follows the panel's
  colours, like the other tray icons, instead of the full-colour app icon.

### Fixed
- **Closing Fresco no longer drops the live wallpaper back to a still image**
  (PR #102). The background process was started as a child of the app, so
  anything that ended the app ended the wallpaper too: Ctrl+C, closing the
  terminal Fresco was started from, or a desktop that launches apps as systemd
  units and kills the whole unit when the app goes. It now starts in a session
  and, where a systemd user manager is running, a systemd scope of its own, so
  it outlives the app. If that scope cannot be created, or the process does not
  come up within the startup timeout, Fresco retries once with a plain start
  (PR #109). Stop in the app, and the update relaunch, still end it as before.
- **Fresco no longer burns a CPU core while your screen is locked** (PR #107).
  On a locked session the background process woke up about a thousand times a
  second, and with the lock-screen live-video setting on COSMIC each of those
  wake-ups also re-read the battery's files, which came to roughly 29,000 file
  reads a second. A laptop left locked for hours used about a fifth of a core
  for nothing. The widgets are frozen on a lock, and the process now waits the
  normal tenth of a second instead of waiting for a clock that cannot move.
  The same busy-wait happened whenever the widgets were set to a monitor that
  is not plugged in. The battery state is also looked up at most once every
  two seconds. In a test setup with a stand-in COSMIC compositor, the locked
  case went from about 22% of a core to about 0.2%.
- **Widgets are no longer drawn while a window covers the screen** (PR #107).
  With "pause when an app covers the screen" on, the wallpaper video paused
  but the clock, lyrics and audio visualiser kept being rendered to pictures
  nobody could see. They now stop while every screen is covered and catch up
  the moment one is uncovered. An idle desktop with a maximised window drops
  from about 1% of a core to about 0.1%.
- **Deepin 25: black desktop after logging out and back in** (PR #103, issue
  #98). When the wallpaper started before Deepin's desktop window existed,
  Fresco picked a way of drawing that Deepin composites onto black, and never
  looked again. It now rebuilds the stacking once the desktop window appears.
  Not yet confirmed on a real Deepin session.
- **The status pill shows the name you gave the wallpaper** (PR #101, issue
  #99). It used to show the stored file name (`动画2-42054c1530dc`) while the
  library card showed your name ("自在"). Renaming a card now updates the pill
  in about half a second, and the full file name is in its tooltip.
  `fresco status` and `fresco doctor` still print the file name, and a playlist
  or slideshow still shows its own label.
- **Dialogs no longer stretch and jump when you click the main window**
  (PRs #105, #108, issue #100). Fresco's dialogs carried a large soft shadow
  that GTK counts as part of the window, so around each dialog there was an
  invisible band, over the main window, in which a click was treated as the
  start of a resize. On Deepin's window manager that stretched the dialog
  toward the click. The shadow is now small (the Lock Screen, Browse and
  Advanced windows too), which removes the band; the dialogs lose their wide
  soft halo and keep a tight shadow. Not yet confirmed on a real Deepin
  session.
- **The Browse window no longer grows to about 1750 pixels wide** when the
  wallpaper catalog cannot be loaded; the error message now wraps (PR #108).
- **A slow answer from the background process no longer flips the status pill
  to "Not running"** and rebuilds the library grid; only a missing process
  counts as not running (PR #108).
- **Tray fixes** (PR #109). Pause/Resume now changes at once and a second click
  sends Resume, not Pause again. Open main window, Next and Random start the
  `fresco` that sits next to the running background process, so a development
  or staged build no longer opens a different version from `/usr/bin`.
- **Low-memory mode decodes with two threads again** (PR #109). The video
  player's "low-latency" profile was resetting it to one. In low-memory or
  Performance mode a 4K video also no longer raises the read-ahead cache to
  64 MiB.
- **X11 auto-pause no longer confuses the desktop background with a covering
  app** (issue #117). On Deepin and other desktops, dde-shell's desktop window
  (and any `_NET_WM_WINDOW_TYPE_DESKTOP` or `_NET_WM_WINDOW_TYPE_DOCK` window)
  was counted as covering the screen, so "Pause when an app covers the screen"
  and Performance mode paused the wallpaper even when no app was open. The
  daemon now ignores those window types and also skips
  `_NET_WM_STATE_SKIP_PAGER` windows. Maximised windows are still treated as
  covering, so a maximised browser now pauses the wallpaper without requiring
  true fullscreen.

### Notes for testers
Not yet confirmed on real hardware, and the most useful things to check:
- **Deepin 25 (X11).** Log out and back in with the wallpaper on: the desktop
  should show the wallpaper, not black. Click the main window while a dialog is
  open: the dialog should stay where it is. Both fixes are based on reading
  the code and GTK's behaviour, not on a Deepin session.
- **Closing the app.** Close Fresco from its window, with Ctrl+C in a terminal,
  and by closing that terminal, on GNOME, KDE and Deepin with the `.deb`: the
  wallpaper should keep playing every time.
- **The tray.** On a desktop with a tray, check Quit (the desktop's own
  background comes back, and the wallpaper returns at the next login), Stop
  (stays stopped), the new tray-icon switch, and Performance mode from the
  tray. The pill and library after a real Quit have only been tested in code.
- **Performance mode and the CPU numbers.** Measured in a test setup with a
  stand-in compositor, not on a live desktop; a long lock on a real laptop is
  the check that matters.
- **Windows and dialogs.** The Browse, Advanced and status-pill changes were not
  hand-checked in a live GTK session.

## [1.1.52] — 2026-10-25

### Added
- **Change the wallpaper by itself every few minutes.** Fresco's background
  process can now step to the next wallpaper on a timer, so a set of
  wallpapers rotates without you touching anything (PR #91). It is off by
  default, and there is no switch for it in the app yet: add an `[auto_cycle]`
  block to `~/.config/fresco/config.toml` with `enabled = true`,
  `interval_min` (minutes between changes; 30 if left out, 0 turns it off),
  `shuffle = true` to pick a random wallpaper instead of the next one (it
  never picks the one already showing), and `source`: the whole library
  (`source = { kind = "library" }`, in the order the grid shows it, linked
  folders included), one collection (`source = { kind = "collection", value
  = "<collection id>" }`, in its manual order) or a plain folder (`source = {
  kind = "folder", value = "/path/to/folder" }`: the images, GIFs and videos
  directly inside it, by file name, without subfolders). Wallpapers taken from
  the library or a collection keep the settings you saved for them; a file
  from a plain folder plays with the defaults. Files that are missing are
  skipped, and a monitor that has a wallpaper of its own keeps it. The timer
  does not run while you have paused the wallpaper, while it is paused on
  battery, or while the screen is locked, and setting a wallpaper yourself
  restarts the countdown. The countdown also starts when Fresco starts, when
  you resume a paused wallpaper and when the screen is unlocked, so the first
  change in each case comes a full interval later, never at once. The timer
  keeps running while a fullscreen or covering
  window pauses playback, so the picture behind that window still changes. It
  works on X11, on Wayland compositors with live wallpapers, and on GNOME on
  Wayland, where it changes the still frame. The wallpaper the timer picks is
  not written to `config.toml`, so after Fresco restarts it is the one you set
  yourself that comes back.
- **A low-memory mode for machines with little RAM.** Set `low_memory = true`
  in `config.toml` and the video player reads ahead 8 MiB instead of 16 MiB,
  keeps no already-played data (the X11 player kept 4 MiB) and decodes with
  two threads. On Wayland the bundled mpvpaper now gets the same limits; until
  now Fresco passed it none. The lock-screen video that Fresco draws itself
  gets them too. It takes effect the next time the wallpaper is
  applied or restarted. There is no switch in the app yet, and how much memory
  it saves has not been measured.
- **Pause when any large window covers the screen, not only a maximized
  one** (PR #91). The switch in Menu, Behavior, formerly "Pause when an app is
  maximized", is now "Pause when an app covers the screen", and a config that
  had the old switch on keeps it on. On X11, with the switch on, a window that
  covers at least 90% of a monitor pauses the wallpaper on that monitor,
  maximized or not, so a window dragged to nearly full size or a windowed game
  now counts. Minimized windows, panels, desktop-icon windows and Fresco's own
  windows never count. Fullscreen windows always pause it, switch or no
  switch. On Wayland (Sway, Hyprland and other wlroots compositors, and
  COSMIC) the compositor does not tell Fresco how big a window is, so only
  maximized windows count and a large window that is not maximized does not.
  KDE Plasma still pauses for fullscreen windows, and for maximized ones with
  the switch on.
- **A system-tray icon with a small menu.** When Fresco's background process
  starts with the wallpaper switched on, it shows an icon in the system tray
  with Pause (or Resume), Next, Random, Open Fresco, Stop and Quit (PR #91).
  Next and Random do what `fresco next` and `fresco random` do, and Open Fresco
  opens the app. Stop turns the wallpaper off and keeps it off at the next
  login, like Stop in the app; Quit ends the background process without
  switching the wallpaper off, so "Restore on login" brings it back. The
  Pause/Resume label follows whether you have paused the wallpaper and is
  refreshed every two seconds. The icon is on by default; set
  `tray_icon = false` in `config.toml` to remove it, which takes effect the
  next time the background process starts. On a desktop with no tray, such as
  stock GNOME, nothing is shown and Fresco works as before. The menu words are
  in English in every language for now.
- **Fresco is available in Arabic (العربية), with a right-to-left layout**
  (PRs #84, #88, #90). Choose it in Settings, or leave the language on System
  and an `ar_*` locale such as `ar_SA` or `ar_EG` picks it. When the language
  is Arabic the whole window is mirrored: the close button moves to the left,
  text is right-aligned, toolbars and menus run right to left, the update
  progress bar runs right to left, and Alt+Right replaces Alt+Left as "back" in
  the menu. A computer set to an Arabic locale but running Fresco in another
  language gets the normal layout. Changing the language still needs a
  restart. The crop editor and the transition preview are not mirrored on
  purpose, because they draw the wallpaper itself. Arabic text on the
  wallpaper (the clock, lyrics and other widgets) is joined and read right to
  left, and drawn without letter spacing, which would open a gap in every
  join. The 12-hour clock with the Arabic suffix (ص or م) kept losing its
  digits, because the text library (cosmic-text 0.19.0) drops a number at the
  start of a right-to-left line; Fresco now works around that. The `.deb` now
  recommends `fonts-noto-core` for the Arabic fonts. The translation has not
  been reviewed by a native Arabic speaker yet.
- **`fresco status` and the app now say why the wallpaper is paused** (PRs
  #86, #91). The `Paused` row reads, for example, `yes (on battery — turn off
  Pause on battery to keep playing)`, `yes (you paused it)`, `yes (screen is
  locked)`, `yes (a fullscreen app is open)` or `yes (a window covers most of
  the screen)`, and the PAUSED pill in the app shows a short reason beside it:
  "Paused by you", "On battery", "Screen locked", "Fullscreen app open" or
  "Window covers screen". Before, the row said `no` and the pill said PLAYING
  while a fullscreen app or the lock screen was holding the wallpaper. Scripts
  get a new `paused_reason` field in `fresco status` JSON (`user`, `battery`,
  `locked`, `fullscreen`, `covered`, or `null`); `paused` keeps meaning only
  "you paused it, or it is paused on battery". If several things hold the
  pause, only the first in that order is shown. On KDE Plasma the reason is
  only ever yours or the battery, because the Plasma plugin handles fullscreen
  by itself, and on GNOME on Wayland no reason is reported.

### Docs and website
- **The README is now available in 14 languages**, with Arabic (العربية) added
  to the language switcher of every README (PR #85). The Arabic page uses the
  app's own button names and the words Arabic speakers search for
  ("خلفية حية لينكس", "خلفيات متحركة"). No native speaker has reviewed it yet.
- **The website is now in Arabic and Turkish**, 9 languages in all (PR #87).
  The Arabic site is laid out right to left, with Arabic search titles and
  keywords, and the Turkish site follows the app's own Turkish wording.
  Neither translation has been reviewed by a native speaker yet.

### Packaging
- **`fonts-noto-core` is now a Recommends of the `.deb`**, so Arabic text on
  the wallpaper is drawn with a real Arabic face. Nothing else is required.

### Notes for testers
Not yet confirmed on real hardware, and the most useful things to check:
- **The tray icon.** It has not been tried on a real desktop. Stock GNOME shows
  nothing unless the AppIndicator (KStatusNotifierItem) extension is
  installed. On a desktop that has a tray, check that the icon appears, that
  each menu item does what it says, and that Stop stays stopped after logging
  out and back in.
- **Arabic and right-to-left.** The layout was checked on an isolated X
  server, never on a real right-to-left desktop session. Look for a mirrored
  layout that reads wrongly, text that is cut off or misplaced, and Arabic
  wording a native speaker would change. The lyrics widget (libass) was not
  tested with Arabic, and the world clock still writes AM/PM and the weekday
  and month names in English.
- **Auto-cycle with pauses.** Set `interval_min = 1` and watch it. It should
  not change while you have paused the wallpaper, while it is paused on
  battery or while the screen is locked, and after Fresco starts, a resume or
  an unlock the first change should come a full minute later, not at once.
  Also check that a monitor with its own wallpaper stays put, and that an
  emptied collection or folder just stops changing.
- **Covering windows.** On X11, switch it on and try a window dragged to about
  95% of the screen, a windowed game and a maximized window: each should pause
  that monitor only, and closing or minimizing it should resume. On Sway,
  Hyprland and COSMIC only maximized windows should pause it.
- **Low-memory mode.** Compare the memory shown by `fresco status` with
  `low_memory` off and on, with a large video, on X11 and on Wayland.
- **Known gaps.** Auto-cycle, low-memory mode and the tray icon can only be set
  in `config.toml` for now, and the tooltip of "Pause when an app covers the
  screen" says 90%, which is exact only on X11.

## [1.1.51] — 2026-10-23

### Added
- **Link a folder to use the wallpapers already in it, without importing
  them.** Choose "Link folder…" in the menu (or "Add folder", then "Link this
  folder"), pick a folder, and tick "Include subfolders" if you want them
  (off by default). The folder becomes its own section in the library, named
  after the folder, and its images, GIFs and videos appear where they are;
  nothing is copied. Files you add, delete or rename in the folder show up
  while Fresco runs, and hidden files and folders are skipped. The section's
  menu has "Rescan" and "Unlink folder", and unlinking never deletes a file.
  What you change on a linked file (favourite, name, rotation, sound, power
  saving, transition) is remembered for that file alone. Set as wallpaper, the
  per-monitor, schedule and lock-screen pickers, the editor, search, sorting
  and `fresco next`, `fresco prev` and `fresco random` all work with linked
  files. A folder that is missing or unmounted stays in the library marked
  "(unavailable)" and comes back by itself within about ten seconds. A linked
  section mirrors the disk, so it can't be reordered by hand, and a file in it
  can't be filed elsewhere or removed one by one. Linked files show their size
  but not their resolution or frame rate, and Fresco watches up to 64
  folders inside a linked folder for changes; "Rescan" covers the rest.

### Fixed
- **A very large library no longer hangs the window or eats gigabytes of
  memory.** A user who imported a folder of about 4,000 wallpapers found
  the whole PC hanging. The library built a full card for every wallpaper up
  front, and every card it had ever built stayed in memory for good. Cards are
  now built only when they are on or near the screen, and the leak is gone. On
  a 4,000-item test library (a development build with software rendering, so
  read the absolute times loosely), the time from start to the first drawn
  window fell from 9–13 s to about 2 s, and memory after startup from 1.65 GB
  to about 325 MB; scrolling the whole library used to push it to 2.4 GB and
  now stays near 390 MB. Importing a 4,000-file folder no longer freezes the
  window for long stretches (the longest freeze fell from 19 s to about 1 s,
  and the import itself from 189 s to about 113 s): only the first 24 videos
  get a hover preview made up front (the rest are made the first time you
  hover them), the import's helper programs run at lower priority, and
  progress is saved less often. The trade-off is that scrolling now builds
  cards as they appear; on a fast scroll that costs a few tens of milliseconds
  more per step in a development build, and a release build should be cheaper.
- **On KDE Plasma, the wallpaper's Fit option now works** (issue #71). Since
  1.1.49 Plasma's desktop is drawn by Fresco's own Plasma wallpaper plugin,
  which always filled the screen and cropped, so the Fit option in Edit/Crop
  did nothing: Cover, Contain and Stretch all looked like Cover, and a 4:3
  video on a 16:9 screen was always zoomed and cut off. The plugin now
  follows the setting: Contain shows the whole picture with bars at the sides,
  Cover fills the screen and crops, and Stretch fills the screen and distorts
  the picture. After updating, restart plasmashell or log out and back in
  once, because a running plasmashell keeps the old plugin loaded. The Plasma
  lock screen still always uses Cover, and crop, rotation and scaling quality
  still don't apply on Plasma.
- **On Xfce, the desktop icons can be clicked again while a wallpaper
  plays** (issue #74). The icons were visible over the video, but clicks never
  reached them, so selecting, double-clicking, dragging and right-clicking
  did nothing until you pressed Stop. xfwm4 wraps the wallpaper window in a
  frame of its own and kept that frame accepting the clicks. Fresco now tells
  xfwm4, once the window is up, that the frame must let clicks through. If
  xfwm4 is restarted while Fresco runs, clicks stop passing through until the
  wallpaper is restarted.
- **`fresco next`, `fresco prev` and `fresco random` are no longer undone by
  the open app** (issue #45). The window read its settings once at startup,
  so after a keybinding changed the wallpaper, the next setting you changed in
  the open window (a clock option, say) saved the old copy and brought the
  previous wallpaper back. The window now notices when `config.toml` changes,
  whether from the command line or by hand, moves the highlight in the library
  to the new wallpaper and keeps it.
- **On COSMIC, the widgets on the wallpaper no longer vanish after the
  computer sleeps.** The clock, world clock, lyrics and album art disappeared
  after the first suspend and did not come back until Fresco restarted.
  Fresco believed the screen was still locked after waking: a daemon started
  at login by systemd has no login-session id, so on COSMIC it never saw the
  lock screen's unlock signal. Waking now returns to the state the session had
  before it slept, after a short grace so that a lock raised on wake is seen
  first. A real lock stays locked until it is unlocked, and COSMIC's lock is
  now found without needing the session id. The same missing id made Fresco
  look up its login session on every pass of its loop, about 70 short-lived
  `gdbus` processes in six seconds; the lookup now also tries the user's
  display session and retries every 30 seconds. Lock changes, covered-output
  changes and renderer restarts are now logged in `frescod.log`.
- **Fresco no longer retries the notice server every few seconds after it
  answers "Too Many Requests".** The background connection that delivers
  update prompts and notices was retried on the ordinary 5 seconds to 5 minutes
  schedule after every drop, which produced a burst of rejected requests after
  each start across thousands of installs. A "Too Many Requests" answer now
  backs off from 60 seconds up to 30 minutes and honours the server's
  `Retry-After`, and every wait gets a little random extra time so installs
  that dropped together don't return together. The schedule starts over only
  after a connection has stayed up for 5 minutes, and the daemon waits 15 to
  22 seconds after starting before its first connection, so a second copy or a
  start that exits straight away never reaches the server.

### Docs and website
- **The README is now available in 13 languages:** English, বাংলা, Deutsch,
  Español, Français, हिन्दी, Bahasa Indonesia, Português (Brasil), Română,
  Русский, Türkçe, Tiếng Việt and 简体中文, each with the same language
  switcher. Every translation uses the app's own button and setting names, and
  the words people search for "live wallpaper" in that language. No native
  speaker has reviewed the translations yet.
- **The README and the website cover 1.1.51:** linking a folder, big
  libraries, the Plasma Fit option, clickable Xfce icons and widgets coming
  back after suspend, with two new FAQ answers (using an existing folder, and
  thousands of wallpapers). Troubleshooting now links to the bug and feature
  issue templates, and the user count is now 3,000+ people in 128 countries.
- **The slideshow transitions are listed correctly:** fade through black, Ken
  Burns, zoom and blur. The old list said crossfade, fade and slide.
- **The website has a "Report a problem" section** with "Report a bug" and
  "Request a feature" buttons that open the repo's issue templates, plus a
  "Report an issue" link in the footer. It is in all seven site languages.
- **The website now shows five widgets and an eight-theme clock**, with a
  world clock card in the widget showcase, and "Link a folder" and "Big
  libraries" in the feature grid.

### Notes for testers
Not yet confirmed on real hardware, and the most useful things to check:
- **Plasma Fit (#71).** After restarting plasmashell, set the Fit option in
  Edit/Crop to Contain, Cover and Stretch in turn and press Apply, with a 4:3
  video on a 16:9 screen.
- **Xfce clicks (#74).** With a wallpaper running, click and Ctrl-click
  icons, double-click one to open it, rubber-band select on empty desktop,
  drag an icon, and right-click both the desktop and an icon.
- **Widgets after suspend on COSMIC.** Suspend and resume with the widgets on;
  they should still be there. If they vanish, the `lock: session is now ...`
  and `covered outputs ...` lines in `frescod.log` show which condition was
  holding them back. The report that turning on "Float above windows" brought
  them back is not explained by this fix.
- **Large libraries.** Import and scroll a folder of thousands of wallpapers
  and tell us if the window ever stalls. The numbers above come from a
  development build; a release build with the GPU renderer has not been
  measured.
- **Linked folders.** Link a folder of mixed images, GIFs and videos, with
  and without "Include subfolders". Add, delete and rename files in it while
  Fresco runs and check the section follows. Move or unmount the folder and
  check it shows "(unavailable)" and recovers when it is back. Real external
  drives, COSMIC and deepin have not been tried.

### Packaging
- **The deepin App Store listing targets deepin V23 and V25 only.** deepin
  V20 doesn't ship GTK4 or libadwaita, which Fresco needs, so the package
  can't run there. No package change in this release.

## [1.1.50] — 2026-10-16

### Added
- **The clock widget can be customised further** (issue #54). The clock
  settings now have separate colours for the numbers and for the dots (the
  ring of dots on the NOS style), an opacity slider, and a switch to hide the
  "time left today" line, which now works on every clock style rather than
  only NOS. On the 12-hour clock, AM and PM are written the local way (for
  example "上午" or "a. m."), including on the lock-screen clock. A number
  colour you pick now wins over "follow accent colour"; before, on the card
  styles it had no effect while that switch was on.
- **A World clock widget** (Advanced settings, off by default). It shows the
  time in several cities at once, picked from the full list of time zones, as
  plain 12-hour text with no card behind it (for example `Tokyo  9:41 PM`),
  with an optional label per city, a position, a text size and a margin. It
  repaints once a minute. By default it sits on the wallpaper like the other
  widgets. "Float above windows" lifts it above every app, with clicks passing
  through to whatever is underneath; that works on X11 with a compositor and
  on Wayland compositors with layer-shell (KDE Plasma, COSMIC, Sway, Hyprland).
  Where a session can't float it, such as GNOME on Wayland, the clock stays on
  the wallpaper instead of disappearing.

### Fixed
- **On KDE Plasma, the Pause/Play button now pauses and resumes the
  wallpaper** (issue #62). Plasma's video is played by Fresco's wallpaper
  plugin, which the button never reached, so the button changed but the video
  kept playing and Play did nothing. The plugin now has its own Paused state,
  separate from the fullscreen and maximized auto-pause. Pause on battery
  reaches Plasma the same way, and the button shows what is really on screen.
- **On KDE Plasma, picking a different video while Fresco's wallpaper is
  showing no longer turns the desktop black** (issue #63). Loading a new
  video stopped playback, and the plugin only started it the first time, so
  the desktop stayed black until you reselected the plugin. It now restarts
  playback on every change (unless a fullscreen or maximized app is pausing
  it).

### Notes for testers
Not yet confirmed on real hardware, and the most useful things to check:
the KDE Plasma Pause/Play button and switching videos (#62, #63), and the
world clock's "Float above windows" with click-through on X11, KDE Plasma,
Sway and Hyprland, including at fractional scaling.

## [1.1.49] — 2026-10-10

### Added
- **`fresco next`, `fresco prev` and `fresco random` switch the wallpaper
  from a keybinding, without opening the app** (issue #45). They step through
  your library in the order the gallery shows it (the folder you have open is
  respected, and under the Recently used sort they follow your manual order),
  and `random` never picks the wallpaper that is already playing. If the
  service isn't running they start it. `docs/SCRIPTING.md` has a Sway
  `bindsym` example.
- **`fresco --version`, `-V`, `-v` and `version` (and the same for `frescod`)
  print the version and exit** (issue #46).
- **The lock screen can have its own wallpaper, separate from the desktop**
  (issue #37). On the Lock Screen page, "Lock screen wallpaper" is either
  "Same as desktop wallpaper" (the default, so nothing changes until you pick)
  or any image or video from your library. It applies to Sway, Hyprland and
  the other wlroots compositors, KDE Plasma and deepin.
- **A "Pause when an app is maximized" switch** (off by default). Fullscreen
  apps always pause the wallpaper; with this on, a maximized window that
  covers a display pauses it too, which saves CPU and GPU on integrated
  graphics. It works on X11, wlroots compositors and COSMIC, and a covered
  display also stops redrawing its widgets. Flipping it applies within about
  two seconds, without restarting the video.
- **On KDE Plasma the desktop video now pauses while an app is fullscreen on
  that screen**, and while one is maximized when the new switch is on. The
  pausing is done by the Plasma wallpaper plugin itself.
- **`fresco doctor` now has rows for the GTK media backend and ffmpeg**, the
  two things hover previews need.

### Changed
- **On KDE Plasma (X11 and Wayland) the wallpaper is now shown through
  Fresco's own Plasma wallpaper plugin** (issue #44). Plasma paints the
  desktop and its icons into one opaque window that covered Fresco's, so the
  video never showed. Fresco now selects the plugin on every screen through
  plasmashell, and puts your previous Plasma wallpaper back when you press
  Stop. The plugin is now named "Fresco" in Plasma's wallpaper picker, and
  `qml6-module-qtmultimedia` is a Recommends of the `.deb`. This path plays
  video with Qt rather than mpv, so on Plasma there is no hardware-decode
  tuning, crop, rotation or transitions, a playlist plays its first file, and
  every screen shows the same wallpaper. `FRESCO_KDE_DESKTOP=0` keeps the old
  backend.
- **On deepin, the lock-screen picture now carries only your dim.** Deepin
  applies its own blur and tint on top, so Fresco no longer bakes the blur in
  as well.
- **The `.deb` now depends on `libgtk-4-media-gstreamer`** (issue #42).
- **`--check` install hints use your distro's package manager** (apt, dnf,
  pacman or zypper) instead of assuming apt (issue #41). The AUR packages no
  longer list the obsolete `libva-intel-driver` as an optional dependency.
- **The app now prints warnings to the terminal by default**, where it used
  to print only errors.

### Fixed
- **Video previews on hover never played on deepin** (issue #42). GTK's media
  backend is a separate package that deepin's installer skips (it ignores
  Recommends), and GTK failed without saying so, so every card stayed on its
  still frame. The package is now a dependency, and a preview that can't play
  logs why.
- **The deepin 25 lock screen still showed deepin's own background** (issue
  #37). Deepin's sandboxed blur service couldn't read the frame Fresco wrote,
  so the lock screen quietly fell back to its default picture even though
  Fresco reported success. The frame is now copied into deepin's own
  wallpaper store (one copy, removed on Stop), and the log says if the blur
  service still can't read it.
- **The deepin Lock Screen preview now shows your own desktop wallpaper when
  you haven't chosen a Fresco wallpaper**, instead of Fresco's own lock frame.
- **Desktop icons were hidden at login on Cinnamon (X11)** — still broken in
  1.1.48 (issue #39). At login Cinnamon's compositor doesn't re-sort the
  desktop windows until a normal window appears, so the wallpaper kept
  painting over the icons. Fresco now briefly shows an invisible helper
  window to force the re-sort.
- **On Xfce the desktop icons are now visible over the live wallpaper.**
  xfdesktop's icons are mirrored onto the video on each monitor; while the
  wallpaper plays, the Xfce backdrop is set to a key colour, and your own
  backdrop is restored on Stop.
- **On KDE Plasma, the "Fresco-lockscreen" entry in the wallpaper picker
  turned the desktop black.** It is now a working wallpaper named "Fresco".
- **`frescod --check` no longer reports VA-API as missing just because the
  `vainfo` tool isn't installed** (issue #41). It also reports NVDEC on
  NVIDIA, and its decode line shows the decoder mpv is really using, or
  "software".
- **The docs no longer claim that KWin supports the wlr fullscreen protocol.**
  It doesn't expose it to ordinary apps, which is why Plasma pauses through
  its plugin instead.
- **The Pause on battery switch now takes effect while a wallpaper is
  playing.** It used to wait for the next wallpaper change; both pause
  switches now apply within about two seconds.

### Notes for testers
Not yet confirmed on real hardware, and the most useful things to check:
Cinnamon desktop icons at login (#39), Plasma 6 video and the fullscreen
auto-pause (#44), the deepin 25 lock screen (#37), and Xfce 4.20 desktop
icons.

## [1.1.48] — 2026-10-05

### Changed
- **On deepin, the real lock screen now gets your dim and blur** (issue #37).
  The still frame Fresco sets as deepin's lock-screen picture has your Lock
  Screen dim and blur settings applied, and is redrawn when you change them.
  Widgets stay preview-only, since a frozen clock would be wrong a minute
  later, and the Lock Screen page now says so.

### Fixed
- **The daemon starts again after updating from 1.1.45 or older.** The
  control-socket hardening (new in 1.1.46) refused a socket directory with
  group/other permission bits — but every older release created exactly
  such a directory (`0755` via `create_dir_all`), so the daemon exited on
  startup and the diagnostics page reported "Daemon: not running". A
  directory the user owns whose only fault is wide mode bits is now
  tightened to `0700` in place; anything else untrustworthy (a symlink, a
  non-directory, another user's directory) is still refused.
- **Desktop icons stay hidden behind the wallpaper after login on Cinnamon
  (X11)** (issue #39). If another app had focus when the wallpaper started,
  Cinnamon's window manager silently ignored Fresco's request to sit below
  the desktop-icon window, so the icons stayed covered until you opened and
  closed an app. Fresco now also sends the standard pager restack request,
  which Cinnamon honours, so the icons come back within two seconds.
- **Stop Wallpaper now reliably stops the wallpaper** (issue #33). The
  daemon answered Stop before it had torn anything down, so a shutdown that
  hung read as a successful stop while the video kept playing. The window now
  waits up to 5 seconds for the daemon to actually exit and reports a
  failure instead of silently doing nothing. A change that was still queued
  behind the Stop no longer starts the wallpaper you just stopped, and the
  icon mirror's shutdown is now bounded to 3 seconds so it can't hold
  the daemon open.
- **Switching "Show desktop icons" on or off with no wallpaper playing no
  longer shows "Couldn't start the wallpaper"** (issue #33). The setting is
  saved and a short message says it takes effect once a wallpaper is
  playing.
- **One unreadable icon band no longer stops the rest of the desktop icon
  mirror from repainting** (issue #33). It used to give up on every later
  icon window as well, so on a multi-monitor desktop only some icons
  refreshed. Fresco now skips just that one and catches up on the next
  redraw.

## [1.1.47] — 2026-10-01

### Added
- **A "Video previews on hover" switch in the main menu.** Turn it off and
  hover previews stop completely: nothing plays and no preview clips are
  made. Fresco also turns it off by itself, with a notice, if it finds it
  closed unexpectedly while a preview was showing.
- **Adding a folder of videos now offers "As a playlist"** (issue #36). The
  Add folder dialog looks inside the folder first and offers a playlist for
  videos, a timed slideshow for images, or both for a mixed folder, next to
  "As individual wallpapers".
- **`fresco doctor` now reports your GNOME Shell version and whether an Xorg
  GNOME/Ubuntu session is installed** on GNOME Wayland, and gives advice
  that fits what your system actually has.
- **The deepin lock screen now shows a still frame of your wallpaper**
  (issue #37). It used to keep deepin's default picture. Fresco renders a
  still of the current wallpaper and sets it as the lock screen's
  background, so deepin's own blur applies to it. Your original lock screen
  picture is saved first and put back when Fresco stops, quits or restarts
  after a crash, unless you picked a different picture yourself in the
  meantime.
- **The Lock Screen page now says what actually reaches the lock screen on
  your desktop** (issue #37): live video and widgets, a still frame only, or
  nothing yet. The same summary sits on the app menu's "Lock Screen…" row,
  and turning the switch on where nothing can be shown tells you so instead
  of looking as if it worked.

### Changed
- **Hover previews play a small stand-in clip instead of the original
  video.** The first time you hover a large video, Fresco builds a 480 px,
  15 fps, 4-second clip of it in the background with ffmpeg and plays that
  from then on. Previews start after a short pause (about 0.3 s) over the
  card rather than the instant the pointer touches it. Small videos and GIFs
  play directly; without ffmpeg, a large video keeps its thumbnail on hover.
- **GNOME on Wayland now says plainly that it shows a still frame.** The
  status pill reads STILL FRAME (without a pause button) instead of PLAYING,
  and the banner no longer tells you to log into an Xorg session that your
  system doesn't have. GNOME 50, Ubuntu 25.10 and newer (including 26.04
  LTS) and Fedora 43 and newer ship no Xorg session; there the banner says
  live video isn't possible yet and that a Fresco GNOME extension is
  planned. Where an Xorg session is installed, the banner still points to
  it. A still-frame session that isn't GNOME (an older Cinnamon, or another
  compositor without layer-shell) gets a plain "no layer-shell support"
  message instead of GNOME's advice. The README, install guide and website say
  the same.
- **The Add folder dialog now looks inside the folder before offering
  choices** (issue #36), and "Include subfolders" applies to all of them. A
  folder whose media is only in subfolders gets the box ticked for you
  instead of being reported as empty.
- **The experimental deepin icon mirror has cleaner icon edges** (issue
  #33). Icons were cut out with a rough one-bit mask, which dropped dark
  detail and left dark fringes; the mask now keeps enclosed dark areas of an
  icon and trims the fringe around it.
- **The lock screen's Blur slider now uses a curve so its low range is
  usable** (issue #37). It used to be linear, so only the first quarter of
  the slider was usable and the rest was an unrecognisable smear; now the low
  range gets most of the travel, and 100% is the old 30%. Settings you
  already saved are converted once and keep their current look.

### Fixed
- **On COSMIC, an external monitor no longer shows a still frame while the
  video plays underneath** (a 1.1.46 regression). 1.1.46 rewrote
  `cosmic-bg`'s config with a new timestamped picture on every sync, and
  `cosmic-bg` rebuilds its background surfaces on every output whenever its
  config changes, which stacked them above the video. Fresco now uses fixed
  file names, rewrites the config only when it actually changes, syncs
  `cosmic-bg` before the video starts, and restarts the video once if a
  reload can't be avoided. The lock screen's frame is refreshed when you lock.
- **Turning the day/night schedule off no longer leaves the screen and the
  library out of sync** (issue #32). The schedule swaps wallpapers in the
  background service only, so after a switch the window still marked the
  other slot's card as active, and turning the schedule off left the screen
  and the library disagreeing about what was playing. The card of the
  wallpaper that is actually playing is now marked active while a schedule
  runs, turning the schedule off or pausing it keeps that wallpaper, and
  resuming picks up the schedule again. A wallpaper you have just set also
  shows as active straight away, instead of the previous card for a few
  seconds.
- **A folder of videos no longer becomes an empty slideshow** (issue #36).
  It used to show "Slideshow (0 images)", a placeholder card and a black
  preview, and play nothing. A slideshow with no images is now flagged as
  broken and "Set" refuses it with a message that points you to a playlist.
  A slideshow also now follows the folder's subfolders when you ticked
  "Include subfolders"; before, that box only applied to adding files one by
  one.
- **Clicking the deepin desktop no longer flashes a coloured window over the
  video when the icon mirror is on** (issue #33). The mirror paints deepin's
  desktop window in a key colour, and a click made that window show for a
  moment. Fresco now hides it from the compositor while the mirror runs and
  puts it back when the mirror stops, or on the next start after a crash.
  Icon windows also repaint from an off-screen copy, so newly cut-out parts
  of an icon no longer wait for the next redraw.
- **Hovering over a 4K video in the library could crash Fresco.** Previews
  decoded the full-size video, making a new full-size picture for every
  frame, which used up GPU memory under GTK's Vulkan renderer. The small
  stand-in clips above fix this.
- **The Avatar widget on the lock screen now shows your real account
  picture** (issue #37). On deepin it showed a grey disc with a single
  letter, because Fresco asked the wrong accounts service for the picture.
  It now asks deepin's own accounts service first, then the standard one,
  and picks up a new picture when you change it. If you have no picture, it
  shows your initials.
- **The lock screen preview is no longer black for large wallpapers and
  always has a background** (issue #37). A wallpaper wider than 4096 px, such
  as a photo or a 5K video frame, was dropped, leaving only the widgets on a
  black window. The preview now shrinks it to fit, and when the wallpaper
  can't be read it falls back to the Library thumbnail and then to a plain
  gradient. If the preview image still can't be loaded, you get a message
  instead of an empty window.

## [1.1.46] — 2026-09-30

### Added
- **Experimental "Show desktop icons over the video" on deepin** (issue
  #33). Under Advanced → Deepin desktop (or `dde_mode = "mirror"`, or
  `FRESCO_DDE_MODE=mirror`), Fresco copies deepin's desktop icons and shows
  them above the live wallpaper. If anything in that setup fails it falls
  back to the current behaviour, and your own wallpaper is restored when
  you stop.
- **A Chinese store name and tagline** (Fresco 动态壁纸 / 一个好用、稳定的动态壁纸播放与管理软件),
  so Fresco turns up when you search for 动态壁纸 (issue #33).
- **The day/night section shows the next switch time** and highlights
  invalid times (issue #32).
- **Fresco can now show your wallpaper and widgets on the real lock screen**
  (opt-in, off by default; see [docs/LOCKSCREEN.md](docs/LOCKSCREEN.md)).
  COSMIC 1.9+ and KDE Plasma 6 get live video and the full widget layer;
  Sway, Hyprland, niri, river, labwc and Wayfire get it through the new
  `fresco lock` command wrapping swaylock-plugin, and X11 window managers
  through xsecurelock. MATE and Xfce can pick Fresco as their screensaver
  theme for the same wallpaper, but that pairing is still experimental — the
  widget layer doesn't reach every `mate-screensaver` version. GNOME,
  Cinnamon and Deepin show a still frame only, since none of them expose a
  way to draw widgets onto their lock screens yet.
- **A new `fresco lock` command locks your session through your desktop's
  own locker.** It's what the lock-screen feature above binds to a key or an
  idle daemon on Sway, Hyprland, and X11, but it works standalone too, and
  it always ends in a locked session — falling back through
  `swaylock`/`hyprlock`/`gtklock` or `xsecurelock`/`i3lock`, and finally
  `loginctl lock-session`, if Fresco's own daemon or host adapter can't lock
  it directly.

### Changed
- **The main menu is split into pages** (Appearance, Language, Behavior,
  Help & feedback), each with a back button, and the function rows have
  explanatory tooltips (issue #30).
- **The window reopens at the size, and maximized state, you left it in**,
  never larger than the screen (issue #30).
- **Errors from the day/night schedule are now shown** instead of failing
  silently (issue #32). The schedule only runs while Fresco's background
  service is running; when it is down, a notice with a Start button appears
  in the Day/Night section and in the main window. Stopping the wallpaper
  while a schedule is active now says the schedule is paused.
- **COSMIC's own lock screen now shows a still frame of your Fresco
  wallpaper instead of the stock image.** This applies whether or not the
  new lock-screen feature above is turned on: Fresco keeps `cosmic-bg`'s
  configuration pointed at a still frame of your current wallpaper, the same
  way it already does for GNOME and Cinnamon, and restores your original
  background when Fresco stops.

### Removed
- **Flatpak packaging is gone.** The Flatpak manifest and Flathub submission
  notes are removed from the repo; Fresco ships as a `.deb`, through the AUR,
  `install.sh` and the Spark Store. Existing Flatpak installs keep running.

### Fixed
- **Picking a slideshow transition (Ken Burns, Zoom, …) in the editor no
  longer makes the window grow** (issue #31). The window could grow past the
  screen until the desktop became unusable, on every desktop, not only
  deepin. The preview now has a fixed size and loads scaled-down images.
- **Adding a large folder as individual wallpapers no longer leaves thin,
  broken cards for minutes** (issue #31). Cards keep their full size while
  loading and can't be clicked until they are ready, so a click can no
  longer favourite a card instead of setting the wallpaper. They fill in one
  by one, with an "Importing N of M" progress row and a Cancel button.
  Still images are now thumbnailed inside Fresco, which is much faster and
  no longer starts ffmpeg for every image.
- **A wallpaper removed from the library no longer silently replaces your
  saved day/night pick** (issue #32).
- **"Pause on battery" no longer pauses desktops that have a wireless mouse
  or keyboard reporting its own battery.** The check read any power supply
  reporting "Discharging" as the machine running on battery, which included
  Bluetooth/USB peripherals exposing the same sysfs files a laptop battery
  does. The daemon now ignores peripheral batteries and only looks at the
  system's own.

## [1.1.45] — 2026-09-28

### Added
- **Search now matches folder names too** (issue #26). Typing a folder's
  name shows every wallpaper in it, in any script (e.g. 自然).
- **A "Back to top" button** appears once the library is scrolled past half
  a page (issue #26).
- **Live video wallpapers on Cinnamon Wayland, from Cinnamon 6.8** (issue
  #28). Cinnamon's compositor gained the `wlr-layer-shell` protocol
  (linuxmint/muffin #803), which Fresco already detects and plays through.
  Cinnamon draws its own wallpaper first and stacks newer background
  surfaces underneath older ones, so once the video is on screen Fresco
  restarts Cinnamon's background daemon, which puts Cinnamon's wallpaper
  back underneath the video. Cinnamon 6.6 and older have no layer-shell and
  keep the static frame.

### Changed
- **A newly added wallpaper joins the library only when you click "Set as
  wallpaper"** (issue #27). Picking, dropping, or downloading a file opens
  the editor on a draft; going Back discards it. Previously the file was
  saved and marked active before Set, so its card offered "Stop wallpaper"
  and "Remove" could stop the wallpaper that was actually playing.
- **"Set as wallpaper" in the editor applies the wallpaper being edited**,
  not the one currently playing with the edited crop and fit (issue #27).
- **Renderer failure reports now say how a running renderer died.** When
  the Wayland renderer started fine but then kept dying, the report carried
  no exit status, only `cause=spawn_ok`. It now gets the same content-free
  `exit=… sig=…` fingerprint that startup failures already had.

### Fixed
- **Live wallpapers now start on older GPUs that lack an OpenGL 3.0 core
  context.** The bundled Wayland renderer (mpvpaper) only ever tried desktop
  OpenGL *core* contexts down to 3.0. On older Intel, Radeon and NVIDIA
  hardware it exited immediately, leaving a black wallpaper and a "graphics
  driver problem" notice. A vendored patch (`packaging/mpvpaper/`) adds an
  OpenGL 2.1 fallback and then OpenGL ES 2.0, matching what mpv itself
  needs.
- **"Follow System" now follows deepin's dark mode** (issue #25). deepin
  signals dark mode through its GTK theme name (`deepin-dark`) rather than
  the `color-scheme` setting libadwaita reads, so Fresco stayed light. On
  deepin, and on desktops without `color-scheme` support, a dark GTK theme
  now paints Fresco dark, and switching themes updates it live.
- **The folder ▲/▼ buttons reorder folders again** (issue #26). The swap was
  immediately undone by a renumbering pass, so the list only flickered. The
  first row's ▲ and the last row's ▼ are now disabled.
- **Applying or moving a wallpaper no longer jumps the library back to the
  first folder** (issue #26); the scroll position is kept across the rebuild.
- **A freshly added video no longer shows a black preview in the editor**
  (issue #27, a 1.1.44 regression). The editor generates the thumbnail
  itself if it opens before the background batch has.
- **Stopping Fresco restores your wallpaper again on the latest Cinnamon**
  (issue #28). Cinnamon now keeps wallpapers in `picture-uri-list` and
  `background-mode`, and clears `picture-uri` after applying it, so Fresco
  backed up an empty value and never restored the original; writing
  `picture-uri` also collapsed per-monitor wallpapers into one. Fresco now
  backs up and restores those two keys exactly, and leaves `picture-uri`
  alone. Older Cinnamon, GNOME and MATE are unchanged.

## [1.1.44] — Unreleased

### Added
- **A Russian UI translation** (issue #20). Select it under Settings →
  Language, or follow a `ru`/`ru_RU`/`ru_UA` desktop locale automatically.

- **UI translations for Hindi, Portuguese (Brazil), Spanish, German,
  Indonesian, French, Vietnamese, Turkish, Romanian and Bengali**, chosen by
  where Fresco's users are. Select one under Settings → Language, or follow
  the matching desktop locale automatically.

### Fixed
- **Modal secondary windows are now non-resizable, preventing the
  stretch-and-jump bug when clicking outside them on Deepin/KWin** (issue #100).
- **A Wayland video/GIF wallpaper that keeps failing to start now says why,
  tells you instead of quietly holding a still frame, and tries again on its
  own.** mpvpaper prints every one of its own errors — and mpv's — to
  **stdout**, which Fresco discarded, so a failed renderer was always
  reported as cause "unknown" no matter what actually broke (a missing EGL
  context, a Wayland protocol error, mpv rejecting an option). Both streams
  are now read, matched against mpvpaper's real error text, and folded into
  a specific cause. Once an output gives up on live playback, Fresco now
  raises a desktop notification naming that cause instead of leaving the
  wallpaper looking merely frozen, and retries live playback again five
  minutes later rather than staying on the static frame for good.
- **The daily usage check-in now reaches long-running sessions too**, not
  just the moment each backend starts. It was sent once at daemon start and
  never again, so an install left running for days without a restart looked
  inactive in the numbers; each backend loop now re-offers it periodically,
  and it keeps its own roughly-once-a-day throttle either way.
- **Renaming a card from its context menu now shows a proper check mark,
  applies on Enter, and survives clicking an IME candidate** (issue #21).
  The rename box was a popover, and its autohide grabbed the pointer: a
  click on an fcitx5/ibus candidate window counted as "outside" and silently
  closed it, dropping whatever had been typed, and Enter tore the popover
  down without committing the name. Its confirm button also used an icon
  (`emblem-ok-symbolic`) that only ships in the Adwaita icon theme, so
  themes without it — deepin's, notably — showed a broken-image slash
  instead of a check mark. The rename box is now an inline editor added
  directly on the card, with no grab: Enter or the confirm button applies
  the rename, Esc cancels, and clicking an IME candidate no longer closes
  it.

- **Switching windows on other X11 desktops no longer stutters either**
  (issue #17). The same periodic pass lowers the wallpaper back to the bottom
  every two seconds even where nothing raised it, and on a WM-managed window
  each lower is a ConfigureRequest the window manager answers by restacking a
  full-screen window and re-announcing the order — the same pattern behind
  the Deepin fix above. The lower is now skipped whenever the wallpaper is
  already at the bottom of the stack.

- **An unknown language in `config.toml` no longer resets the whole config.**
  A code this build doesn't recognise — a newer Fresco's language, or a
  hand-edited typo — used to fail parsing the entire file, and both binaries
  load config with `unwrap_or_default()`, so every other setting was silently
  reset along with it. It now falls back to `System` for that one field.

- **The app icon no longer has black corners.** The rounded logo was exported
  onto an opaque black square, so every launcher that draws it on a light
  panel showed four dark notches around it. The corners are transparent now,
  in the SVG and in all five PNG sizes. Thanks to
  [@hualet](https://github.com/hualet) (#19).

- **Setting a wallpaper no longer freezes the window on slow machines**
  (issue #22). "Set as wallpaper" — from a card, the menu, per-monitor
  assignment, the editor, and quieter settings toggles — used to save,
  wait on the daemon over IPC, and rebuild the renderers all on the GTK main
  thread, so a slow apply (weak GPU decode, an N150-class CPU, a daemon
  cold-starting) froze the whole window, static images included. That work
  now runs on a background thread: the config is saved right away, an
  "Applying…" toast appears only if it's still running 150ms later, and the
  result — success, failure, or superseded by a faster click right behind
  it — comes back without ever blocking the UI. Rapid clicks coalesce into
  at most one apply in flight plus one queued behind it, so mashing "Set as
  wallpaper" can no longer pile up IPC calls. On the daemon side, `Apply`
  now replies before redecoding the (slow, full-size) overview frame GNOME
  and other desktops show behind icons, instead of making the caller wait
  on that too.

## [1.1.43] — 2026-09-16

### Added
- **`FRESCO_MPV_LOG=1` writes mpv's own log** to
  `~/.local/state/fresco/mpv-<output>.log`. The decode badge shows which
  decoder mpv settled on but not why it passed over the others — a missing
  CUDA library, a build without NVDEC, an unsupported interop — and only
  mpv's log says that.

### Fixed
- **The wallpaper now appears on MATE, with the desktop icons still on it**
  (issue #18). On MATE, Caja draws the desktop icons and its own copy of the
  background into one opaque window covering the whole screen, and Fresco
  stacked its wallpaper underneath it — so setting a wallpaper, GIF or video
  alike, visibly did nothing. While Fresco runs, it now sets MATE's desktop
  background to a solid near-black key colour (`#010101`), redirects Caja's
  window offscreen with X Composite, and copies everything that isn't the key
  colour — the icons — onto the wallpaper, redrawing when Caja does (X
  Damage). Caja stays full-size underneath and Fresco's windows ignore input,
  so every click still reaches it: double-clicking icons, the right-click
  menu, rubber-band selection, drag and drop. MATE's window manager raises
  Caja when the desktop is clicked; Fresco pushes it straight back under the
  wallpaper. Your own background is saved and put back when Fresco stops or
  is disabled; after a crash the desktop shows the key colour until Fresco
  next starts and restores it. On an X server without Composite or Damage,
  Fresco falls back to raising the wallpaper above Caja with the icons hidden,
  as on Deepin, and a click on the desktop shows them for
  `dde_icon_peek_secs` seconds.

- **Logging out or killing the daemon now puts your desktop back.** A
  logout, `pkill frescod` or Ctrl+C ends `frescod` with a signal, and it
  handled none, so it died on the spot and skipped the shutdown that restores
  the desktop — Fresco's still frame on GNOME and Cinnamon, the transparent
  wallpaper on Deepin, and the key colour on MATE. SIGTERM, SIGINT and SIGHUP
  now stop it the same way the app's Stop does; a second signal still ends it
  at once.

- **Switching windows on Deepin no longer stutters because of the wallpaper.**
  To stay above DDE's desktop, Fresco sent the window manager a raise request
  every two seconds whether or not anything had moved. Each one makes KWin
  restack a full-screen window and announce the new order to the dock and
  desktop, and landing in the middle of a window-switch animation it pushed
  CPU up and dropped frames. The raise is now sent only when DDE's desktop is
  actually above the wallpaper, or when the stacking order can't be read.

## [1.1.42] — 2026-09-13

### Fixed
- **Cropping to the edge of the frame no longer crashes the app.** Dragging a
  crop corner to or past the preview edge made the box wider than the frame,
  and the bounds check that followed aborted the app (`f64::clamp` with
  `min > max`) — reported on Deepin 25, but it happened on every desktop. The
  frame edge now clips the dragged side, a locked aspect ratio shrinks to fit,
  and an edge-to-edge crop is reachable. Dragging a top corner with the aspect
  locked also no longer lets the bottom edge drift, which could collapse the
  box into a sliver at the opposite corner.
- **Linux Mint (Cinnamon) restores the wallpaper after a reboot.** Cinnamon
  draws its own `org.cinnamon.desktop.background` and ignores the GNOME schema
  the still-frame fallback wrote, so on a Cinnamon Wayland session the
  wallpaper silently never appeared. The fallback now writes — and on Stop
  restores — Cinnamon's schema there, and a Cinnamon Wayland session is
  classified as static-frame rather than layer-shell when the registry probe
  gives no answer.
- **A daemon started too early at login recovers.** If the first renderer
  build failed at login — no monitors reported yet, or a renderer that could
  not start — `frescod` exited or sat with no wallpaper until the monitor
  layout changed. It now keeps running and rebuilds every 2 seconds for the
  first 30 seconds until every configured monitor has a renderer.
- **A vanishing compositor no longer counts as a renderer failure.** When the
  session was ending, or the compositor restarted on a new socket, `frescod`
  kept trying to start mpvpaper against a Wayland display that was no longer
  there, spent its five restarts within ten seconds, and gave up for good with
  `renderer failed 5×` — which telemetry then blamed on the renderer. Both the
  output-enumeration probe and a spawn that dies with "Unable to connect to
  the compositor" now park the output as a display-away, with a full budget
  waiting for the display's return.
- **Installing mpvpaper starts the wallpaper without a restart.** Source
  builds (Fedora, Arch, CachyOS, EndeavourOS) ship no bundled renderer, so
  `frescod` spent its five restarts on a binary that did not exist and gave up
  with `renderer failed 5×`. The lookup was also cached for the daemon's whole
  life: installing mpvpaper, as the error advised, changed nothing until a
  restart, and a package upgrade that renamed the bundled binary left a running
  daemon spawning a path that was gone. A missing renderer now spends no
  budget. The daemon names what to install, re-checks every 10 seconds, and
  starts playback once mpvpaper appears; a remembered path is dropped when its
  file vanishes. `docs/INSTALL.md` covers installing mpvpaper on those distros.
- **Chinese: library folders are called categories.** The zh-CN interface said
  "文件夹" (folder) for the library's own groupings, which read as file-system
  directories — "移动到文件夹" is now "移动到指定分类". Real folders on disk
  (slideshow, lyrics, "Add folder") still say 文件夹.
- **A renderer that dies at startup now says why.** mpvpaper's stderr is
  captured (it was inherited before, so nothing of it reached the log), the
  last lines are written to the daemon log when it exits, and the failure is
  classified into a content-free code — compositor unreachable, no
  layer-shell, EGL failure, mpv init, mpv GL context, load failure, dynamic
  linker, crash — for the status error the app shows and for the
  `renderer_giveup` report. Every such report used to read just
  `cause=exited_early`, which is not something anyone can act on.
- **A bundled renderer that cannot load is reported as such**, not as
  `mpvpaper_missing`: a `.deb` whose mpvpaper is linked against a libmpv this
  distro does not ship is a packaging problem, not a user who never installed
  the renderer, and the two now arrive under different codes.
- **Laptops with Intel and NVIDIA graphics no longer burn CPU and GPU on
  playback.** On such a machine Fresco forced Intel's VA-API driver, so video
  was decoded on the Intel GPU, copied back into system memory, and uploaded
  again to the NVIDIA GPU drawing the desktop — `vaapi-copy` in the status
  badge. A 1440p30 wallpaper cost a GeForce MX130 about a quarter of a CPU and
  half its GPU. The Intel driver is now pinned only when no NVIDIA GPU is
  present, and NVIDIA machines try NVDEC first (`nvdec,vaapi,auto-safe`;
  `nvdec-copy,auto-copy` for rotated video). A hybrid laptop whose desktop is
  drawn on the Intel GPU still decodes with VA-API, as before. Other machines
  are unchanged.
- **The app window no longer uses CPU in the background.** A hover preview kept
  decoding when the window lost focus or was minimised with the pointer still
  on a card; it now stops until the next hover. The transition preview's 30fps
  timer never stopped once hidden, and started even for video entries where
  the preview is not shown; it now runs only while visible.
- **Rotating a wallpaper a second time previews correctly.** The editor
  previews from the library thumbnail, which after a rotation already has that
  rotation in its pixels — and then turned it again by the saved angle. The
  second edit therefore started from a wrong picture, and what was set no
  longer matched what was shown. Each thumbnail now records the rotation baked
  into it, and the preview applies only the difference.
- **The decode badge tells the truth on Wayland.** It was read once, the moment
  the renderer's control socket came up — before the video was even open, when
  mpv always answers "no" — so every Wayland session showed "software" whatever
  decoder was really in use, and a rotation change never updated it. It is now
  read live on each status check.

### Added
- **`FRESCO_HWDEC` overrides the hardware decoder** (for example `nvdec`,
  `vaapi` or `no`), so a decoding problem can be narrowed down without a
  rebuild.

## [1.1.41] — 2026-08-21

### Changed
- **Feedback reminders are now a switch in the app, and arrive once a week.**
  The reminder is the only notification Fresco raises on its own schedule, and
  the only way to stop it was editing `feedback_reminders` in `config.toml` —
  which its own documentation told you to do. Being interrupted by an app
  should not require finding a TOML file to make it stop, so it is now a switch
  in the app menu beside the telemetry one. Turning it off takes effect within
  minutes rather than at the next daemon start.

  The interval was five hours. On a machine left running that is up to four
  prompts a day asking the same favour — often enough to read as nagging from
  software that is otherwise silent, and the surest way to have the reminder
  switched off before it is ever acted on. It is now weekly, and still stops
  for good the moment feedback is sent, so most people will see it once or
  twice in total.

  Event-driven notifications — a maintainer replying to your support thread, an
  available update, admin notices — are unaffected by this switch.

## [1.1.40] — 2026-08-21

### Added
- **Widgets are drawn as real graphics instead of subtitles.** The clock,
  lyrics, visualiser and album-art disc were previously drawn through the
  renderer's subtitle layer, which could only place text. They are now
  rasterised as images, which is what made cards, rounded corners, album art
  and the spectrum panel possible at all. Each display gets its own correctly
  sized card, so a laptop beside an external monitor no longer shares one
  layout between two very different screens.

- **A new clock face, NOS.** A rounded square with dot-matrix numerals and a
  ring of discrete dots carrying how much of the day has passed. The elapsed
  part of the ring is distinguished by dot *size* as well as colour, so it
  still reads in greyscale and for red-green colour blindness — a red arc among
  grey dots of identical brightness would have been invisible to roughly one
  man in twelve. It is the only face offered while the others are reworked.

### Fixed
- **Widgets landed in the wrong place on scaled displays.** On a display at
  125%, 150% or any other fractional scale, a widget set to "bottom centre"
  appeared adrift near the middle of the screen. Fresco positioned widgets
  against the display's resolution, but the renderer places them in a
  coordinate space of its own that is a different size again — on a 2560×1440
  panel at 150% it is 3414×1920, *larger* than the display, so no amount of
  dividing would have corrected it. Fresco now asks the renderer where things
  actually go instead of calculating it. Unscaled displays were never affected,
  which is why this only ever showed up on some machines.

- **The app menu would not open on some laptops.** The menu had grown taller
  than the screen it had to fit on, and a menu that does not fit does not get
  clipped on Wayland — it silently fails to appear, so the button looked dead.
  It now scrolls. This depended entirely on display size and scale, which is
  why the same build worked on an external monitor and not on the laptop panel.

- **The clock's date no longer gets cut off mid-word.** It read
  `THURSDAY · 2…`, which names neither the day nor the date. It now drops the
  weekday and shows the full date instead.

- **The clock's second line says something useful.** It read
  `Week 34 · GMT+05:30` — an ISO week number almost nobody can act on, and a
  fact about your machine's configuration rather than about the day. It now
  says how much of the day is left.

- **Untranslated Chinese strings.** Several pieces of the interface could never
  be translated at all because of how they were written in the source, so they
  stayed in English in an otherwise Chinese interface. Fresco's own tests now
  cover the Chinese text path, which previously skipped itself on the build
  machine.

## [1.1.39] — 2026-08-20

### Added
- **Folders for your wallpapers.** A library of a few dozen wallpapers is a
  list; a library of a few hundred is a problem. Wallpapers can now be filed
  into folders you name yourself — Sci-Fi, Nature, Space, Cityscapes — and
  reordered by hand inside each one. Right-click a wallpaper → **Move to
  folder…**, or select several and move them in one step. The app menu →
  **Manage folders…** creates, renames, reorders, and deletes them; deleting a
  folder never deletes what is in it, the wallpapers just become uncategorized
  again.

  A library with no folders looks and behaves exactly as it did before: the
  same Favorites row, the same Images / Videos / GIFs grouping. Nobody who
  never makes a folder sees this feature.

- **A sort control.** The grid can be ordered by your own manual order, by name
  (A–Z or Z–A), by when you last used a wallpaper, by when you added it, by
  file size, or by resolution. The choice is remembered between launches.

  Sorting by anything other than your own order collapses the grid to one flat
  list on purpose. "Largest file" split across three sections tells you the
  largest *image* and the largest *video*, but never the largest wallpaper —
  which is the question the sort was asked.

- **Add a batch of files as separate wallpapers.** Picking several files used
  to fuse them into a single playlist that cycled on a timer, which is the
  wrong answer if you download wallpapers in batches and keep one for days at
  a time. **Add** now creates one wallpaper per file. Building a playlist or a
  slideshow from a multi-file selection is still available — it is now a choice
  you make rather than the only behaviour. **Add folder** gained the same
  choice, with an option to include subfolders.

- **Duplicates are detected instead of silently added.** Re-adding a file you
  already have opens the wallpaper you already have and says so. A batch import
  reports what it skipped ("Added 7 · skipped 3 duplicates"). Files buried
  inside an existing playlist count too — that is exactly the duplicate you
  cannot spot by eye.

- **Playlists and slideshows can be edited after they are made.** Right-click →
  **Edit items…**, or the button in the editor pane. Add files, remove them,
  reorder them. Previously a playlist was final at the moment of creation.

### Fixed
- **A completely black wallpaper on the NVIDIA proprietary driver.** Fresco
  starts, detects the session, loads the wallpaper, reports no error — and
  draws nothing. The cause was not in Fresco: the `mpvpaper` renderer it
  bundles was pinned to 1.4, a version whose own release notes state that
  "some Nvidia GPU users are still finding that mpvpaper isn't working" with no
  known fix or workaround. Upstream fixed it in 1.6 ("fix support for the
  Nvidia proprietary drivers") and improved the compositor render-loop
  handshake for the same drivers in 1.7. The bundled renderer is now 1.9.

  This was invisible to Fresco's own checks. The renderer probe only rejected a
  binary that fails to load at all (a dynamic-linker failure, exit 127); one
  that starts cleanly and renders nothing passed every test. Reported on
  COSMIC / Wayland with a GeForce GTX 1650 SUPER, but it was never
  COSMIC-specific — it affected NVIDIA users on every Wayland compositor.

- **A newer mpvpaper you installed yourself now wins over an older bundled
  one.** Fresco preferred its own copy unconditionally, so a user who fixed
  this by installing a current mpvpaper still got the broken bundled one unless
  they also found the undocumented `FRESCO_MPVPAPER` environment variable. The
  same bug made `install.sh`'s local rebuild a no-op: the freshly built
  renderer was shadowed by the stale bundled binary sitting next to it.

- **`fresco doctor` explains the renderer.** It now reports which mpvpaper was
  chosen, where it came from (bundled, your own, or an override), roughly how
  old it is, and warns when that version predates the NVIDIA fix — with the
  `FRESCO_MPVPAPER` escape hatch spelled out. `FRESCO_MPVPAPER` is also
  documented in the README for the first time.

## [1.1.38] — 2026-08-07

### Fixed
- **The window stopped responding after opening the Language picker.** App menu
  → **Language** used a dropdown, and a dropdown's list is a popover nested
  inside the menu popover. On X11 that inner popup takes a real seat grab, and
  closing it by clicking the dropdown a second time — rather than clicking
  outside it — left the grab behind: the main window painted normally and the
  wallpaper kept playing, but nothing in the window could be clicked. The
  picker is now three plain rows in the menu, with a checkmark on the active
  language, so no second popup is ever opened. Reported on Deepin 25 / DDE /
  X11 (#5).
- **The app menu covered the pages it opened.** Picking **Advanced**, **Browse
  wallpapers**, **About** — anything in the menu that opens a window — left the
  menu itself sitting on top of that window. A menu is a popup surface, which
  on X11 means an override-redirect window the window manager will not stack
  below an ordinary one, so the new page opened underneath it. The menu now
  closes before it opens anything. Reported on Deepin 25 / DDE / X11 (#6).
- **Deepin: the desktop icons flashed and vanished again.** Clicking the desktop
  brought the icons up for about two seconds, then the wallpaper swallowed them.
  On Deepin 25, DDE paints its wallpaper *and* its icons into one opaque window,
  so a live wallpaper that is visible at all is one stacked above that window —
  there is no position that shows both, and Fresco's stacking pass (every ~2s)
  was taking the top back the instant KWin gave it to the icons. That pass now
  yields: when DDE's desktop comes up above the wallpaper — which is exactly
  what clicking the desktop does — the wallpaper stays under it for **10
  seconds** before returning, and clicking the desktop again buys another ten.
  Long enough to find a file and open it; short enough that an untouched desktop
  is still the live wallpaper. Set `dde_icon_peek_secs` in `config.toml` to tune
  it (`0` restores the old behaviour, and `FRESCO_DDE_ICON_PEEK` overrides it
  for one run). Reported on Deepin 25 / DDE / X11.

## [1.1.37] — 2026-08-04

### Added
- **Talk to the maintainer, from inside Fresco.** App menu → **Message the
  maintainer**. A private, two-way thread with no account, no email address, and
  no GitHub login, anonymous in **both** directions: you never learn who they
  are beyond "the maintainer", and they never learn who you are — only your
  messages and, if you leave the box ticked, the same setup summary a bug report
  would carry.

  This exists because the most useful feedback was the least actionable. A 👎
  reading "does not work, wallpaper is just black" carried no identifier and no
  environment, so there was nobody to ask what broke, and the only two-way
  channel was an issue tracker that needs an account.

  The thread is addressed by a random ticket kept in your state dir. It is
  **deliberately not** the telemetry install id: support has to work for people
  who declined the optional statistics, and a thread is the one place you write
  in your own words, so keying it by the telemetry id would make that writing
  joinable to an environment profile. The two ids are generated separately,
  stored in different files, and never sent in the same request. Nothing is
  created until you send a first message — if you never write, no thread exists.

  If the maintainer replies while Fresco is closed, a desktop notification says
  so and opens straight into the conversation.

- **Bad feedback can be replied to.** The feedback dialog now offers **"Let the
  maintainer reply (stays anonymous)"**, on by default. Ticked, submitting also
  opens a thread seeded with your comment, your rating, and your setup, so a
  problem can actually be worked through. Unticked, the rating is sent with no
  way to reach you, and the admin side shows no reply option on that row — the
  absence is honoured, not merely recorded.

- **Country, and optionally city, on usage statistics.** Which countries Fresco
  runs in decides where downloads need a mirror. The country is resolved from
  your IP **at the network edge** and only ever arrives as a two-letter code, so
  no IP is read, logged, or stored by Fresco or its database.

### Changed
- **Everyone is asked about statistics again, because the two answers now mean
  something different.** Previously, declining meant an identifier-free country
  tally that could never be counted as people. Both answers now record one
  anonymous install and its country once a day, so "how many people use Fresco"
  has a real answer in either case.

  What **accepting all** adds is the detail: your distro, desktop, session type,
  video backend, monitor count, install source, which features you use, error
  kinds, your city and region, and the exact time of each check-in. Declining
  sends none of that, and your check-in is stored as a **date rather than a
  time** — the server truncates it before writing, so the time of day is never
  stored at all.

  Your previous answer is not carried over, because it was given to a different
  question. The dialog records which revision of the terms you agreed to and
  re-asks only when that changes.

- **The full terms are now a document, not a paragraph.** [TERMS.md](TERMS.md)
  lists every field in a table with nothing omitted, including what cannot be
  done with the data and how to send nothing at all. Linked from the README and
  from the consent dialog itself.

- Coordinates are never collected at any consent level. The geolocation endpoint
  receives latitude and longitude from the edge and drops them rather than
  returning them, so there is nothing to store even by accident.

### Privacy
- Never collected, under any setting: your name or email (there are no
  accounts), your IP address, your coordinates, your wallpapers or their file
  names, any file path, screenshots, audio, keystrokes, or clipboard contents.
  Your city is not collected if you decline the optional statistics.
- To send nothing at all, set `telemetry = false` and
  `telemetry_prompted = false` in `~/.config/fresco/config.toml`.

## [1.1.36] — 2026-07-30

### Added
- **Widgets on your wallpaper: synced lyrics and a clock.** The thing people ask
  for when they ask for a Wallpaper Engine equivalent, and the thing nothing on
  Linux does well. Both are drawn *into* the wallpaper itself rather than into a
  new window, so there is no extra surface to stack, nothing to click through,
  and they behave the same on X11 and on every layer-shell compositor. **Both
  are off until you turn them on** — app menu (Ctrl+,) → **Advanced…** → the
  **Lyrics** and **Clock** groups — and when they are off nothing is created at
  all: no watcher, no overlay, no wakeups.

  **Lyrics** follow whatever is playing anywhere on the system (any player that
  publishes MPRIS: browsers, music apps, video players) and show the current
  line in time with the music, optionally with the next line dimmed underneath.
  Four looks (Minimal, Karaoke, Subtitle, Card), a nine-point placement grid, a
  margin and type size, tinting that follows your accent color, and a sync
  offset slider — because `.lrc` timing is contributed by strangers and a file
  can simply sit a second off no matter how exact Fresco's own clock is.
  Lyrics come from a local `.lrc` file first (next to the audio file, or in a
  lyrics folder you choose) and only then from the online database; see the
  privacy note below.

  **The clock** needs no music and no network. Five themes (Digital, Minimal,
  Segment, Stacked, Wordy), 12- or 24-hour, optional date, the same placement
  grid and accent-follow. Seconds are **off by default and that is a battery
  decision, not an oversight**: without seconds the clock repaints once a
  minute, with them sixty times — a permanent 60× increase in wakeups on an idle
  desktop, for a digit pair few people look at.

  Neither widget repaints unless what it says has actually changed: a lyric line
  held for eight seconds paints once, and a clock reading `14:32` paints nothing
  until `14:33`. Widgets appear on **every display** by default, matching the
  wallpaper itself; set `monitor` in the `[widgets]` block of `config.toml` to a
  connector name (`"DP-1"`) to keep them on one screen.

  **Where it does not work:** GNOME on Wayland, which has no live wallpaper
  surface to draw into and so has no widget layer either — the same limitation
  that makes it a static-frame fallback today.

- **Two more widgets: an audio visualiser and a spinning album-art disc.** The
  visualiser draws the music itself — five looks (bars, mirrored, wave, dots and
  a radial ring) with a colour you pick, a two-colour blend, or a rainbow sweep.
  The disc shows the current track's cover art on a turning record, and stops
  turning the moment playback pauses, because a disc spinning over a paused song
  is a lie about what your computer is doing.

  Both are off by default, and the visualiser asks before it listens — see the
  privacy note. Measured on a live desktop with music playing and all four
  widgets on: **0.8% of one CPU core**, essentially all of it the audio capture;
  the daemon's own share rounds to zero, because nothing repaints unless what it
  shows has actually changed.

- **A sixth clock theme: Card.** A rounded glass panel carrying the time,
  weekday and date with an analog face beneath them. The card is genuinely
  translucent — your wallpaper shows through it — with a lit edge and a soft
  scrim behind the text so the type survives a bright frame. (ASS has no
  backdrop blur, so this is translucency and edge lighting rather than true
  frosted glass; the scrim is what stands in for the blur that would otherwise
  protect contrast.)

- **Colours you choose, for lyrics and the visualiser.** A colour picker for
  each, plus a blend across the visualiser's bars. The blend interpolates around
  the colour wheel rather than straight through it, so a pink-to-cyan ramp stays
  vivid the whole way instead of passing through mud in the middle.

- **Optional track title and artist above the lyric line.** Off by default. With
  it on, a song with no lyrics available still shows what is playing, rather than
  showing nothing at all — which is exactly when you would want it.

- **A new app icon**, across every size, the scalable variant, Deepin's bloom
  theme, and the website.

- **The first-run tour now covers setting a wallpaper from a link, and where the
  widget settings live.** It is a two-step flow, and step one arrives with a
  working link already in the box so it can be finished in one click. Anyone who
  has already seen the old tour sees the new one once.

### Privacy
- **Lyrics lookups leave your machine on a cache miss.** Local `.lrc` files are
  tried first and cost nothing. When there is no local file, Fresco asks
  [LRCLIB](https://lrclib.net) — a free, community-run database — for that one
  track, which means **the track title, artist and album are sent to a third
  party**. The result is cached under `~/.cache/fresco/lyrics`, so replaying the
  same song never touches the network again. Nothing is sent unless you turn the
  lyrics widget on and something is playing that has no local lyrics file.
  Fresco does not host, own or license lyric content; LRCLIB's entries are
  user-contributed and LRCLIB states no license over them, so Fresco fetches on
  demand and caches per-user rather than bundling or redistributing anything.
- **The audio visualiser reads your system's audio output, and asks first.** It
  has to: bars that react to the music need the actual sound, which MPRIS never
  carries. So the first time you switch it on, Fresco asks — plainly, in a
  one-time dialog — and does nothing until you agree, exactly as the
  usage-statistics prompt does. The audio is analysed on your machine, is never
  recorded, stored or sent anywhere, and the capture stops the moment you turn
  the widget off. Declining leaves it off. The consent is enforced when the
  config is *loaded*, not in the settings window, so hand-editing `config.toml`
  cannot start a capture you never agreed to.

### Fixed
- **Lyrics now follow an automatic track change.** They did not: playing through
  a queue in Firefox left the previous song's words on screen until you toggled
  the widget off and on. Firefox publishes a **constant** MPRIS track id — its
  own object path, identical for every song it will ever play — and Fresco
  treated that id as authoritative, so every advance looked like the same track.
  Track identity now requires the metadata *and* the id to agree. Verified
  against a live capture of three automatic advances across four songs: four
  titles, one id.

- **Chromium-family browsers no longer block the lyrics widget.** Chrome, Brave
  and Edge claim an MPRIS name the first time anything plays and never release
  it, so a finished session lingers on the bus carrying artwork but no track
  title. Fresco would select that corpse and sit there. Sessions without a title
  are now skipped, with a log line naming the bus so the reason is visible
  rather than mysterious. Firefox remains the most reliable browser for this.

- **Widgets appear on every display**, matching the wallpaper itself. They were
  drawn on one, which read as half-broken on a two-monitor desk; naming a
  connector in `[widgets] monitor` is the way back to a single screen.

- **A healed renderer keeps its widgets.** When the supervisor restarts a wedged
  or dead mpvpaper the new player starts with no overlays, and nothing told the
  widget layer to redraw — so a recovered wallpaper came back bare until its
  content next changed. Every respawn is now counted, and the widgets are
  re-pushed once when the count moves.

- **"Follow accent colour" now does something when you turn it off.** The
  visualiser passed the accent colour unconditionally, so the switch had no
  effect in either position.

- **Image and slideshow wallpapers no longer reload themselves every 8 seconds
  on Wayland.** The supervisor restarts a renderer whose playback clock stops —
  a real symptom of a wedged mpvpaper. But Fresco starts every renderer with
  `image-display-duration=inf`, so a still image holds `time-pos` at 0 *by
  design*: measured against a live mpvpaper, an image reports the same position
  forever while claiming to be playing. Every image was therefore diagnosed as
  wedged after 6 seconds and killed, on repeat, for as long as it was on screen.
  **Slideshows were the worst hit: a respawn rebuilds the slideshow from image
  one, so a cycle that respawned faster than the interval — 8 seconds against
  the 30-second default — could never reach the second image at all.** The
  detector now asks the player whether the media is a still frame (mpv reports
  duration 0) before counting a strike, so a genuinely frozen *video* is still
  caught. The X11 backend has always skipped stills in its equivalent check;
  the Wayland supervisor was written without that guard.

- **A sleeping monitor no longer permanently disables its wallpaper.** When a
  display goes away — DisplayPort links commonly drop when a monitor powers
  off — mpvpaper for that connector dies and cannot be started again, because
  the compositor no longer advertises the output. Fresco counted those as
  renderer failures, burned all five restarts in ten seconds and gave up on the
  output *for good*: the display came back to a dead wallpaper until the user
  re-applied one or restarted the daemon. The supervisor now asks the
  compositor whether the connector is still there before spending a restart, and
  only when a renderer is already down, so a stale enumeration can never tear
  down a healthy one. A vanished display parks its output instead; when it
  returns, playback is restored from a clean slate.

- **`renderer_giveup` reports now say what actually broke.** The warning carried
  only "renderer failed 5×", which cannot distinguish a missing mpvpaper from a
  broken GL stack or a display that walked away. It now also carries the failure
  mode (dead or frozen), the wallpaper kind, and a spawn-failure code — all
  content-free, no paths or file names.

- **"Renderer failed 5×" no longer stands in for "that folder has no images in
  it".** Field reports showed the give-up warning landing 10–15 seconds after a
  slideshow was set, over and over — the shape of a wallpaper with nothing
  behind it. If the media cannot be resolved, every respawn bails before it
  starts anything, five ticks spend the whole anti-flap budget, and the output
  is given up on, reported as a renderer failure. That is not what went wrong,
  and it points you at the wrong thing. A wallpaper is now checked for a file
  that is actually *there* before a restart is spent, and an output with nothing
  to play says so — "the wallpaper's file or slideshow folder is empty, missing,
  or unreadable" — and waits, picking playback back up by itself once a readable
  file exists. Media that was deleted, or that lives on a drive which is
  currently away, is treated the same way, and a slideshow now starts on its
  first image that still exists rather than failing on a stale entry.
  `renderer_giveup` gained a `no_file` cause so this can no longer hide behind a
  generic spawn failure.

## [1.1.35] — 2026-07-25

### Added
- **Select several wallpapers and remove them in one go.** Requested by @175624
  for managing a large library: the counterpart to adding many at once with
  "Add folder". Enter select mode from the footer's **Select** button or a
  card's right-click **Select…** (which pre-ticks that card), tick any number of
  cards, then **Remove**. **Select all** honors the active search, so searching
  and then selecting all is the fast path for clearing a batch. Removal is
  confirmed first, states that the source files on disk are kept, and if one of
  the selected wallpapers is the one on screen the desktop reverts to its own
  background.

- **A Deepin-styled app icon on DDE.** Fresco's icon is redrawn to the bloom
  theme's conventions — full-bleed squircle, a single frame instead of the
  standard icon's nested rings, stronger interior contrast so it still reads in
  the launcher grid — while keeping the same framed-wallpaper identity. It ships
  inside Deepin's `bloom` theme under the same icon name, so **only a DDE
  session resolves it**; every other desktop is untouched.

### Changed
- **Power saving now defaults to Reduced instead of Full quality.** @175624
  measured actual package power with `turbostat` on an Intel N150 (Deepin 25,
  VA-API), two runs per level: at 1080p, Reduced halves GPU power (1.37 W →
  0.63 W, −54%) and cuts total package power by 33%, while Minimum adds nothing
  further; at 4K, Reduced saves 42% of GPU power and Minimum 65% (2.77 W →
  0.99 W), nearly 3 W off the package. Reduced captures most of the available
  saving at every resolution for a softening that is hard to notice on a
  wallpaper sitting behind windows, so it is the better default — Minimum is
  worth choosing for 4K sources, and Full remains available for the sharpest
  image. **Existing settings are untouched:** any config that already records a
  power-saving level keeps it, so this only changes fresh installs.

### Fixed
- **Light/Dark and the accent colors now actually apply while the app is
  running.** Choosing Light, Dark, or a different accent changed the setting but
  left the window painted in whatever theme it started with. Every rule in the
  stylesheet referenced a named `@define-color`, and GTK keeps an already-defined
  named color at its startup value — runtime redefinitions are silently ignored —
  so no theme change could ever take effect. The stylesheet is now built with
  literal colors and repaints live. The Add button also follows the accent
  instead of staying a fixed blue.
- **Deepin 25: another attempt at the launcher not showing Fresco until
  `killall dde-shell`.** Not an icon problem — @175624's 2026-07-26 test log
  rules out our whole side of it: the `.desktop` file validates, GAppInfo and
  `ApplicationManager1` both list Fresco, a `.dci` icon is generated, and
  `GtkIconTheme` resolves our icon in bloom, hicolor **and** Papirus. (The bloom
  icons 1.1.35 briefly shipped for this are reverted; they changed nothing.)
  What differs from a package that *does* appear (`xpad`) is dpkg's trigger
  order: `deepin-home-appstore-daemon`, the trigger that makes the launcher
  hot-refresh, runs **second** for Fresco — before `desktop-file-utils` rebuilds
  the desktop database and before the `.dci` is generated — but **last** for
  xpad. The launcher appears to refresh against an incomplete state and drop us.
  Fresco now re-announces its `.desktop` file a few seconds after install, on
  Deepin only, using the exact write pattern the log shows is picked up. If it
  still doesn't appear, `killall dde-shell` (or logging out) remains the
  workaround and the diagnosis continues in `docs/AUDIT.md`.

## [1.1.34] — 2026-07-24

### Changed
- **Power saving now targets the actual bottleneck (GPU scaling).** 1.1.33's
  Power saving used decoder-level frame skipping (`vd-lavc-skipframe`). Tested
  on real Deepin 25 hardware by @175624 with `intel_gpu_top`, that changed the
  visible frame rate but saved nothing: for a hardware-decoded video wallpaper
  the load is **Render/3D (~99%)**, not decode (~17%), and skipping decoded
  frames touches neither (the GPU still decodes the stream and presents at
  display refresh). Power saving now instead reduces the per-frame **scaler**
  cost — Reduced and Minimum drop from the quality scalers (spline36 / lanczos
  with linear-light downscaling and dithering) toward cheap bilinear, trading
  sharpness for GPU-render load. It can only reduce or match GPU work, never
  increase it, and hardware decoding is untouched. This is a quality/perf
  trade-off, not a promised number; the magnitude of the win is pending
  confirmation on the reporter's Intel box.

### Fixed
- **App icon now appears in the Deepin launcher without restarting it.** Since
  the icon landed (1.1.3), it only showed after `killall dde-shell`. Root cause,
  found by diffing our `.deb` against galculator's (which the reporter confirmed
  works): we shipped a custom postinst that ran `gtk-update-icon-cache` /
  `update-desktop-database` during package configure. That refresh is already
  the job of the standard `hicolor-icon-theme` and `desktop-file-utils` dpkg
  triggers (fired automatically when files land in their dirs), and running it
  early interfered with Deepin's launcher refresh. Fresco now ships no
  maintainer scripts — identical to a plain debhelper GUI package — and relies
  on those triggers. (Fix pending confirmation on real Deepin 25.)
- **Removing or stopping the active wallpaper now reverts the desktop.** A new
  "Stop wallpaper" item (right-click the active card) turns the wallpaper off
  and restores the desktop's own background without deleting the entry;
  removing the active card does the same. Previously the daemon kept playing a
  wallpaper you'd deleted until the app was force-closed.

## [1.1.33] — 2026-07-23

### Changed
- **The frame-rate cap is replaced by a Power saving control** (Full quality /
  Reduced / Minimum), in the same two places: a global default in Settings →
  Advanced → Video quality and a per-wallpaper override in the editor.

  1.1.32's frame-rate cap did the opposite of what it promised. Capping fps used
  an `fps` video filter, and a video filter is *software*: inserting one into a
  hardware-decoding (VA-API) pipeline forces every frame to be copied off the
  GPU. A user on Intel Alder Lake-N measured video-engine load roughly
  **doubling** — about 17% to 34% — when capping 60fps to 30. Thanks to
  @175624 for catching it with `intel_gpu_top`.

  Power saving instead uses decoder-level frame skipping
  (`--vd-lavc-skipframe`), which discards frames inside libavcodec *before*
  they are decoded, so the work is never done and hardware decoding stays
  active. (Superseded in 1.1.34: this changed the visible frame rate but did
  not reduce GPU load on hardware-decoded video.)

  Existing `framerate` settings migrate automatically — any cap becomes Reduced.

### Fixed
- **Light mode readability.** Several surfaces were unreadable or unstyled in
  the light scheme: the wallpaper right-click menu's "Remove from library" was
  invisible (a flat destructive button inherited Adwaita's white label, leaving
  white text on paper); glass modals let the content behind them bleed through
  and collide with their own text; error messages rendered as ordinary grey
  text; and the capability notice and crop/transition stage had no styling at
  all. Dark mode is unchanged.

## [1.1.32] — 2026-07-23

### Added
- **Frame-rate cap** for video wallpapers — limit to 24/30/48/60 fps (or keep
  the original rate). **Superseded in the next release: this made decode load
  worse on hardware-decoded video, not better — see 1.1.33 above.** Two
  levels: a global default in Settings → Advanced → Video quality, and a
  per-wallpaper override in the crop/rotate editor.

### Fixed
- **Consistent app icon.** The scalable icon still shipped the old v0.0.1
  artwork while the fixed-size PNGs were the current logo, so the launcher
  (which converts the SVG to DCI on Deepin) and the taskbar could disagree. The
  scalable SVG is now regenerated from the current logo — every surface matches.

## [1.1.31] — 2026-07-23

### Fixed
- **Live wallpaper now actually shows on Deepin 25 (DDE)** ([#2]). 1.1.3's DDE
  support never worked: two bugs made it silently do nothing, both found by
  running Fresco on a real Deepin 25 desktop.
  - The scan for DDE's desktop window asked the X server for the client list
    with `long_length = u32::MAX`, which Xorg rejects — so the window was
    never found and Fresco always chose the wrong strategy.
  - The WM_CLASS matcher expected `"dde-shell"` + `"desktop"` as two separate
    strings; Deepin 25 reports the single token `"dde-shell/desktop"` with
    class `"org.deepin.dde-shell"`, so it never matched.

  The strategy itself changed too. Making DDE's wallpaper transparent cannot
  work on Deepin 25, so Fresco now declares its wallpaper window as
  `_NET_WM_WINDOW_TYPE_DESKTOP` **and** `_NET_WM_WINDOW_TYPE_NORMAL` — the
  same pair dde-shell uses — and raises it with a sibling-less
  `ConfigureWindow(Above)`. A sibling-relative restack is impossible here:
  KWin reparents both windows, so they are not siblings and the request fails
  with BadMatch. Verified on Deepin 25: the wallpaper window sits above
  dde-shell's desktop, app windows and the dock still stack above it, and
  clicks pass through to the desktop (right-click menu still works).

  Trade-off: desktop icons are hidden while a live wallpaper is set, because
  DDE draws icons and wallpaper inside one window. Set `dde_mode` in
  config.toml (or `FRESCO_DDE_MODE`) to `transparent` for the old behaviour on
  Deepin 20/23, or `restack` to force the new one.
- Behaviour on every non-Deepin desktop is byte-identical to 1.1.3: the extra
  window type and the raise are only used when DDE is detected.

### Added
- Deepin 25 (crimson) added to the distro CI matrix (build + clean-install),
  plus an install-time check that all icon sizes and the `.desktop` entry
  land correctly on every distro.

### Fixed
- **App icon missing under Deepin's bloom icon theme** ([#1]). The icon was
  shipped only as `hicolor/scalable` SVG, which bloom (and other
  fixed-size-only themes) never look up. The packages now also install
  48/64/128/256/512 px PNGs into hicolor, and the .deb refreshes the icon
  cache in postinst/postrm.

[#1]: https://github.com/DibbayajyotiRoy/fresco/issues/1
[#2]: https://github.com/DibbayajyotiRoy/fresco/issues/2

## [1.1.2] — 2026-07-20

### Added
- **Add from a link.** Paste a Pinterest pin (pin.it short links and story
  pins included) or any direct video/image URL — Fresco resolves it, downloads
  it, and opens the crop/rotate editor so you can frame it before setting.
- **Your wallpaper on every new tab.** An optional local-only browser bridge
  (127.0.0.1, off by default) plus a companion extension in `extension/`
  (Chrome, Brave, Edge, Firefox) mirrors your wallpaper — or a
  browser-specific pick via right-click → "Set as browser wallpaper".
- **Command palette** (Ctrl+K): set any wallpaper by name, random wallpaper,
  and jump to any feature from the keyboard.
- Favorites with hover actions, drag-and-drop import, a first-run feature
  tour, and a quick day/night schedule pause switch in Settings.

### Privacy
- Fresco can send anonymous usage statistics — a daily ping (random install
  id, app version, distro name, desktop/compositor, session type, renderer
  backend, decode mode, monitor count), feature-usage counts, and error kinds.
- **Nothing is sent until you say yes**: a one-time consent dialog asks on
  first launch, and the answer can be changed anytime in Settings →
  "Share anonymous usage statistics".
- No personal data, no file names, no wallpaper content is ever sent.

### Fixed
- **Fullscreen auto-pause now works on COSMIC.** The wallpaper pauses while a
  window is fullscreen (no more decoding a hidden wallpaper under your video),
  via COSMIC's native toplevel-info protocol — previously this protection was
  silently unavailable there.
- Clicking the feedback reminder notification now opens the feedback dialog
  directly instead of just launching the app.

### Changed
- **Media-first redesign**: larger wallpaper grid, resolution/fps/size on
  every card with 4K badges, a cleaner now-playing pill, and a real
  drop-files-here empty state.

## [1.1.1] — 2026-07-17

### Fixed
- **Live wallpapers work on Ubuntu 24.04-based systems (COSMIC, Pop!_OS 24.04,
  Mint 22…).** The bundled renderer was built against an older libmpv and
  silently failed to start on newer distros, leaving the desktop's default
  wallpaper. Fresco now ships one renderer build per libmpv generation and
  picks the one that works on your system automatically.
- The install command detects a renderer that can't load and rebuilds it
  against your system's libmpv on the spot, so a fresh install always ends
  with a working live wallpaper.
- **Library cards no longer resize or jump around while hovering** — the
  hover-to-play preview could push the whole grid into a glitchy reflow loop
  on high-resolution videos.
- `fresco doctor` now catches a renderer that exists but can't load, instead
  of reporting a healthy system while nothing renders.

### Changed
- **In-app updates finish themselves.** Updating now shows a real progress
  bar with live download percentage, and the app restarts automatically a few
  seconds after the update completes (cancellable) — no more wondering whether
  a restart is needed. The wallpaper daemon restarts too, so fixes apply
  immediately.
- The "what's new" notes now always appear after an update.

## [1.1.0] — 2026-07-12

### Fixed
- **Multi-monitor video sync** — the same video on several displays now stays
  in step instead of slowly drifting apart.
- Scheduled wallpaper swaps no longer leak the previous entry's rotation and
  crop onto the next wallpaper.
- Smoother playback on Wayland: display-matched frame timing now applies there
  just like on X11.

### Added
- Occasional feedback reminders (can be turned off in Settings) so it's easy
  to tell us what to improve; reports now carry your timezone and locale for
  region-aware fixes.

## [1.0.1] — 2026-07-04

### Fixed
- **Editing a wallpaper's rotation now updates its card thumbnail** — the
  library card kept the old orientation before (thumbnails were only generated
  at import).
- Hover-to-play is skipped on rotated entries: GTK's inline player can't
  rotate, and motion in the wrong orientation read as a bug. The static
  (correctly rotated) thumbnail shows instead.

## [1.0.0] — 2026-07-03

The biggest Fresco release yet — sound that always works, pixel-true quality
on big screens, per-display control, schedules, and an in-app wallpaper catalog.

### Fixed
- **Per-wallpaper sound is reliable now.** If Fresco started before your audio
  system on login, mpv silently dropped the audio track forever; the daemon now
  detects it and restores audio automatically (both X11 and Wayland).
- **4K/8K quality on large displays.** Correct downscaling + dithering are on
  for every quality profile: sharper 8K→4K downscales (SSIM 0.54 → 0.74 on our
  fidelity harness), no gradient banding, pixel-exact rendering verified at
  HiDPI scale 1 and 2.
- Update failures now show the actual error output, not just an exit code.
- **Rotated wallpapers no longer distort colors.** A custom chroma scaler
  combined with rotation corrupted chroma into a green cast (affected the High
  quality profile before this release too); rotated video now keeps the
  default chroma path.
- **Workspace switcher / overview now shows the ROTATED wallpaper.** The still
  frame GNOME surfaces use is generated with your rotation applied (ffmpeg).
- **Hovering a video card no longer blanks it.** The live preview swaps in
  only once the first frame is decoded; with missing codecs the thumbnail
  simply stays.

### Added
- **Wallpaper catalog**: browse curated wallpapers in-app (menu → "Browse
  wallpapers…") and set one in two clicks; license + author shown on every card.
- **Per-display wallpapers from the GUI**: right-click a wallpaper → "Set on
  <display>"; "Show default on all displays" clears overrides.
- **Day & night schedules** (Advanced): switch between two wallpapers on a
  timer; times/solar modes available via config.toml (docs/SCRIPTING.md).
- **Add from URL**: paste a direct .mp4/.webm/image link to import it.
- **X11 fullscreen auto-pause** (parity with Wayland): per-monitor pause while
  a window is fullscreen.
- Wayland: newly plugged displays are picked up on the next apply — no daemon
  restart.
- Honest status: real CPU%, renderer memory included in RSS, source
  resolution/bit-depth/dropped frames, and a warning when a ≥4K file can't be
  hardware-decoded.
- Scripting docs (docs/SCRIPTING.md) with verified copy-paste recipes.

### Verification
- New machine-proof harnesses in-tree: audio (tests/audio), visual fidelity
  (tests/fidelity), plus schedule/download/catalog unit suites — 73 tests total.

## [0.0.91] — 2026-07-02

### Added
- **Update from inside the app.** Fresco now checks GitHub for new releases on
  its own (at most once a day) and shows an "Update available" banner — click
  **Update now**, authenticate once, and the new version installs with live
  progress and a one-click restart. No more trips to the releases page. A
  manual **Check for updates** lives in the menu, and Flatpak or non-apt
  installs get a copyable install command instead.
- **Live status in the header.** A status pill shows what's playing, whether
  hardware decoding is active, and current CPU use — with a pause/resume
  button right next to it.
- **Relink broken wallpapers.** If a wallpaper's source file was moved or
  deleted, the card menu now offers "Relink…" to point it at the file's new
  home instead of removing and re-adding it.
- **About dialog and keyboard shortcuts.** Ctrl+F focuses search, Ctrl+comma
  opens the menu, Ctrl+Q quits.

### Changed
- **The window now adapts to any size.** Wallpaper cards scale fluidly with
  the window, the grid reflows from a single narrow column up to wide layouts,
  and content stays centered and readable on ultrawide and 4K displays.
- **One-step install from the website.** The landing page now leads with the
  one-line installer instead of sending visitors to browse GitHub releases.

### Fixed
- Setting a wallpaper now confirms with a toast, and launching Fresco while
  it's already open brings the existing window forward instead of opening a
  duplicate.

## [0.0.9] — 2026-06-27

### Added
- **Rotate a video or image wallpaper.** A new "Rotate 90°" button in the editor
  turns the media — fixing sideways phone photos and videos — with hardware
  decoding intact. The orientation is remembered per wallpaper.

### Fixed
- **Video wallpaper sound now works.** Setting a video from the gallery always
  re-muted it, so audio never came out unless you went through the editor every
  time. Your mute/volume choice is now remembered per wallpaper, so turning sound
  on sticks.
- **Gallery hover no longer glitches.** Hovering a video card flickered between the
  thumbnail and the inline video preview as the pointer crossed the card's
  buttons; the preview now holds steady.

### Changed
- **More reliable Wayland detection.** Fresco now probes the compositor's
  protocols directly instead of shelling out to an external tool, so live-wallpaper
  support is detected correctly even on minimal sessions.

## [0.0.8] — 2026-06-26

### Fixed
- **The wallpaper now actually restores on login.** With `autostart` enabled,
  the login-restore entry was only written when you toggled the setting in the
  app — so a default/fresh install never got one and the daemon never started
  on boot (you'd see a static still-frame until you opened the app). The daemon
  now ensures the entry exists on startup, and the entry uses an **absolute
  path** to `frescod` so it launches even when `frescod` isn't on the login PATH.
- **Cold-boot video stall self-heal (X11).** If a video isn't advancing shortly
  after login, the daemon rebuilds it automatically — what re-selecting the
  wallpaper used to do by hand.

## [0.0.7] — 2026-06-24

### Fixed
- **X11: the live wallpaper no longer comes up frozen after a reboot.** On a
  cold boot the X server and window manager could leave the wallpaper window
  not-yet-viewable when mpv started, so its display-synced video output stalled
  on the first frame and stayed static until you re-selected the wallpaper. The
  daemon now waits for the window to become viewable before embedding mpv.

### Added
- **Wayland live wallpaper support** on layer-shell compositors (COSMIC,
  Hyprland, Sway, KDE Plasma 6) via the bundled `mpvpaper` backend. The backend
  is enabled by default and supervised over mpv's IPC socket.
- **Auto-pause on fullscreen** (wlroots / KDE Plasma 6 / COSMIC): the wallpaper
  on an output pauses while a window there is fullscreen and resumes when it
  leaves, reclaiming hardware-decode cost while hidden. GNOME doesn't expose the
  protocol, so it's inactive there.
- **Event-driven update notifications**: the daemon raises a desktop prompt when
  a newer version is published, with one-click update on `.deb` installs.
- **Wayland capability probe**: when `wayland-info`/`weston-info` is installed,
  Fresco checks the registry for `zwlr_layer_shell_v1` instead of guessing from
  the desktop name.
- **Build helper** `scripts/build-mpvpaper.sh` for source builds on Wayland.

### Changed
- **GNOME Wayland** now uses the existing static-frame fallback instead of
  blocking the app; the live limitation is explained in the UI and `doctor`.
- `fresco doctor` and `frescod --check` report the detected backend capability
  and mpvpaper availability.
- The installer no longer refuses to run on Wayland; it explains live vs static
  behavior and continues.

## [0.0.3] — Theming, polish & performance

### Added
- **Theme & accent colors** — light / dark / system, with six accent palettes.
- **Right-click context menu** on library cards: Set, Edit / Crop, Rename,
  and Remove from library (deletes the entry + thumbnail, not your media file).
- **Multi-image slideshows** — pick several images (or a folder) and loop them on
  an adjustable interval (default 30s).
- **In-app feedback** (anonymous, opt-in) and **update notifications**.
- **"What's new" modal** after an update; **glass (translucent) modals**.

### Changed
- **Big memory drop.** Hardware decode auto-enabled on Intel hybrid laptops
  (auto-pins the `iHD` VA-API driver), audio fully skipped when muted, and mpv
  read-ahead caches trimmed — typical RSS dropped from ~215 MB toward ~120–150 MB.
- **~20% smaller binaries** (fat LTO, single codegen unit, `panic=abort`).
- **Simpler controls** — removed the Pause/Stop buttons; setting a wallpaper just
  runs it and picking another switches it (no more "stuck/stopped" state).

## [0.0.2] — Bug fixes

### Fixed
- **Fixed a freeze/crash when changing the wallpaper.** Re-lowering the desktop
  window in response to X11 stacking events caused an infinite restack loop that
  flooded the compositor; stacking is now handled by a periodic pass instead.
  Also, each mpv instance is now terminated *before* its window is destroyed
  (the GPU context is bound to the window), so switching wallpapers no longer
  leaks stuck decoders.
- **Add / Add Folder now work.** The native file chooser is kept alive until it
  responds, so files you pick actually register and open the editor (previously
  the portal's reply was dropped because the chooser was freed too early).
- The file picker now defaults to an **"All supported"** filter showing both
  videos and images (it was videos-only before).
- **GNOME overview, workspace switcher, and lock screen** now show a still frame
  matching the live wallpaper instead of the old desktop background. Your
  original background is saved and restored when you press Stop.

### Changed
- CI toolchain pinned to Rust 1.91 for reproducible lint results; fixed a
  clippy lint and the release workflow's smoke-test step.

## [0.0.1] — Initial release

First public release. A GUI-first live-wallpaper setter for Debian-based Linux
(Pop!_OS, Ubuntu, Mint, Debian) on X11.

### Added
- **GUI wallpaper setter** (GTK4 / libadwaita) — pick media, click Set, close
  the app; the wallpaper keeps playing via a detached daemon.
- **Wallpaper types**: looping video (mp4/webm/mkv/avi/mov), animated GIF,
  static image, auto-rotating image **slideshow**, and multi-video **playlist**.
- **Hardware-accelerated playback** via libmpv (`hwdec=auto-safe` → VA-API /
  NVDEC / VDPAU) so CPU usage stays low without degrading quality.
- **Drag-to-crop editor** — frame the exact region of a video/image, applied
  through VO-side zoom/pan so hardware decode stays zero-copy.
- **Wallpaper library** — saved wallpapers as a thumbnail grid with a recently
  used row, search, and broken-entry (missing file) badges.
- **Pause / resume** and **pause-on-battery** (no extra daemons; reads
  `/sys/class/power_supply`).
- **Restore on login** via an XDG autostart entry (toggleable).
- **Multi-monitor** support with per-connector overrides and live monitor
  hotplug handling.
- **Scaling quality** toggle (Balanced / High-Lanczos) under Advanced settings.
- **`frescod --check`** diagnostics command: session type, libmpv version,
  GPUs, VA-API availability, config validity, and live daemon status.
- **Packaging**: `.deb` built in CI and attached to GitHub Releases, a
  `curl | bash` installer, and download-count tracking via a README badge.

### Known limitations
- X11 sessions only — Wayland support is planned for a future release.
- Web/HTML wallpapers are out of scope for this release.

[0.0.9]: https://github.com/DibbayajyotiRoy/fresco/compare/v0.0.8...v0.0.9
[0.0.8]: https://github.com/DibbayajyotiRoy/fresco/compare/v0.0.7...v0.0.8
[0.0.7]: https://github.com/DibbayajyotiRoy/fresco/compare/v0.0.3...v0.0.7
[0.0.3]: https://github.com/DibbayajyotiRoy/fresco/compare/v0.0.2...v0.0.3
[0.0.2]: https://github.com/DibbayajyotiRoy/fresco/compare/v0.0.1...v0.0.2
[0.0.1]: https://github.com/DibbayajyotiRoy/fresco/releases/tag/v0.0.1
