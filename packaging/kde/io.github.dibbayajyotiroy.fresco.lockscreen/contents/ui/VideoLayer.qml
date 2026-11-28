/*
 * Fresco lock-screen wallpaper -- video layer.
 * Copyright (C) 2026 Dibbayajyoti Roy
 * SPDX-License-Identifier: GPL-3.0-or-later
 *
 * This is the ONLY file in this package that imports QtMultimedia, and that
 * is deliberate. QML resolves a document's imports when that document is
 * compiled/loaded; if "import QtMultimedia" lived in main.qml itself, a
 * system without the Qt6 Multimedia QML module installed would fail to load
 * the *entire* wallpaper -- still image and widget layer included, not just
 * the video. main.qml instead loads this file by URL through a Loader
 * (contents/ui/main.qml, the videoLoader item), which is Qt's documented
 * mechanism for isolating exactly this kind of failure: if this file's
 * imports can't resolve, the Loader's `status` becomes Loader.Error and
 * `item` stays null, and main.qml falls back to StillPath. See
 * packaging/kde/README.md for the confirmed package names
 * (qml6-module-qtmultimedia on Debian/Ubuntu, qt6-multimedia on Arch,
 * qt6-qtmultimedia on Fedora) and why this is a *recommended*, not hard,
 * dependency of the overall package.
 */
import QtQuick
import QtMultimedia

Item {
    id: videoLayer

    // Set from main.qml via a Binding -- Loader.source (as opposed to
    // Loader.sourceComponent) has no syntax for passing initial/live
    // property values into the loaded item, so the caller binds this
    // property from the outside once the Loader reports Ready.
    property url videoSource

    // Set from main.qml (same Binding mechanism): Qt's fillMode enum value
    // (0 Stretch, 1 PreserveAspectFit, 2 PreserveAspectCrop) from Fresco's fit.
    property int fillMode: VideoOutput.PreserveAspectCrop

    // Set from main.qml (same Binding mechanism) while a fullscreen/maximized
    // window hides the wallpaper; frees the GPU on iGPUs.
    property bool paused: false
    onPausedChanged: paused ? player.pause() : player.play()

    // Surfaced to main.qml so it can fall back to StillPath on a playback
    // error (bad codec, corrupt file, etc). This is a *different* failure
    // mode from "QtMultimedia isn't installed" -- that one never gets this
    // far, since this whole file fails to load first; main.qml tells the
    // two apart via Loader.status vs. this property.
    readonly property bool hasError: player.error !== MediaPlayer.NoError

    // Latches true once this player has media ready, so main.qml can keep the
    // still image up until then (no black frame while a fresh player starts).
    // It stays true after pausing, so a paused video is not covered again.
    property bool started: false
    readonly property bool mediaReady: player.mediaStatus === MediaPlayer.LoadedMedia
        || player.mediaStatus === MediaPlayer.BufferingMedia
        || player.mediaStatus === MediaPlayer.StalledMedia
        || player.mediaStatus === MediaPlayer.BufferedMedia
    onMediaReadyChanged: if (mediaReady) started = true

    // Called by main.qml before it unloads this layer. Unloading destroys the
    // item later, so the stop has to happen explicitly, first.
    function stopPlayback() {
        player.stop();
    }
    Component.onDestruction: player.stop()

    VideoOutput {
        id: videoOutput
        anchors.fill: parent
        fillMode: videoLayer.fillMode
    }

    AudioOutput {
        id: audioOutput
        // Belt-and-braces: a lock screen must never make sound, regardless
        // of what the source video contains.
        muted: true
        volume: 0
    }

    MediaPlayer {
        id: player
        source: videoLayer.videoSource
        videoOutput: videoOutput
        audioOutput: audioOutput
        // Also keeps a source change from restarting playback mid-pause.
        autoPlay: !videoLayer.paused
        loops: MediaPlayer.Infinite
        // autoPlay only covers the first load: setSource() on a live player
        // stops it, and the next video stayed black (#63). Start it again.
        // The source is set once per player now (main.qml makes a fresh layer
        // for each new VideoPath), so this only covers that first set.
        onSourceChanged: if (!videoLayer.paused) play()
    }
}
