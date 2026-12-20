import QtQuick
import Quickshell
import Quickshell.Io
import qs.Commons
import qs.Commons as Commons
import qs.Ui
import "Model.js" as Model

BarWidget {
  id: root
  moduleName: "senbon.omamusic"
  implicitWidth: button.implicitWidth
  implicitHeight: button.implicitHeight

  // Last state from the daemon; null while it is not running.
  property var player: null
  property bool opened: false
  readonly property var track: player && player.status !== "stopped" ? player.track : null
  readonly property string socketPath: Quickshell.env("OMAMUSIC_SOCK") || Quickshell.env("XDG_RUNTIME_DIR") + "/omamusic.sock"

  function open() { opened = true }
  function close() { opened = false }

  function send(command) {
    if (!commands.connected) return
    commands.write(JSON.stringify(command) + "\n")
    commands.flush()
  }

  // ~/.local/bin is not always on the shell's PATH.
  function launch() {
    Quickshell.execDetached(["sh", "-c", "command -v omamusic >/dev/null && exec omamusic; exec \"$HOME/.local/bin/omamusic\""])
    close()
  }

  Commons.Translations { id: strings; directory: Qt.resolvedUrl("i18n") }

  // A subscribed connection no longer reads requests, so commands get their own.
  Socket {
    id: events
    path: root.socketPath
    parser: SplitParser {
      onRead: line => {
        var update = Model.parse(line)
        if (update) root.player = update.quit ? null : update
      }
    }
    onConnectionStateChanged: {
      if (connected) {
        write("{\"cmd\":\"subscribe\"}\n")
        flush()
      } else {
        root.player = null
      }
    }
  }

  Socket {
    id: commands
    path: root.socketPath
    // Replies are read so they never pile up; state arrives on `events`.
    parser: SplitParser { onRead: line => {} }
  }

  Timer {
    interval: 2000
    repeat: true
    running: !events.connected || !commands.connected
    triggeredOnStart: true
    onTriggered: {
      for (var socket of [events, commands]) {
        if (socket.connected) continue
        socket.connected = false
        socket.connected = true
      }
    }
  }

  WidgetButton {
    id: button
    anchors.fill: parent
    bar: root.bar
    text: root.player && root.player.status === "playing" ? "\u{F075A}" : "\u{F0386}"
    dimmed: !root.track
    tooltipText: !root.player ? strings.t("tooltip.offline")
      : root.track ? Model.plain(root.track.title + (root.track.artist ? " — " + root.track.artist : ""))
      : strings.t("tooltip.idle")
    onPressed: function(mouseButton) {
      if (mouseButton === Qt.RightButton) root.send({ cmd: "toggle" })
      else if (mouseButton === Qt.MiddleButton) root.send({ cmd: "next" })
      else root.opened = !root.opened
    }
  }

  // Built only while open, so no video decodes behind a closed dropdown. Loaded
  // by URL: the bare name `Panel` would resolve to the shell kit's component.
  Loader { id: panel }

  // Kept alive briefly after closing, for the fade.
  Timer { id: unload; interval: 300; onTriggered: panel.source = "" }

  onOpenedChanged: {
    if (opened) {
      unload.stop()
      if (panel.status === Loader.Null)
        panel.setSource(Qt.resolvedUrl("Panel.qml"), { widget: root, anchorItem: root, strings: strings })
    } else {
      unload.restart()
    }
  }
}
