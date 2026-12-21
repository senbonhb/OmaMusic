import QtQuick
import QtMultimedia
import qs.Commons
import qs.Commons as Commons
import qs.Ui
import "Model.js" as Model

PopupCard {
  id: popup

  required property var widget
  required property var strings

  readonly property var player: widget.player
  readonly property var track: widget.track
  readonly property color ink: Commons.Color.popups.text
  readonly property color faint: Util.alpha(Commons.Color.popups.text, 0.6)

  bar: widget.bar
  owner: widget
  open: widget.opened && shownOnce
  contentWidth: fittedContentWidth(Style.space(300))
  contentHeight: fittedContentHeight(column.implicitHeight)

  // Opening a frame after creation lets the card animate in.
  property bool shownOnce: false
  Component.onCompleted: Qt.callLater(function() { popup.shownOnce = true })

  component Label: Text {
    textFormat: Text.PlainText
    color: popup.ink
    font.family: Style.font.family
    font.pixelSize: Style.font.body
    elide: Text.ElideRight
  }

  Column {
    id: column
    width: parent.width
    spacing: Style.space(8)

    Rectangle {
      width: parent.width
      height: width
      visible: popup.track !== null
      color: Util.alpha(popup.ink, 0.06)

      Image {
        anchors.fill: parent
        source: popup.track ? popup.track.artUrl : ""
        fillMode: Image.PreserveAspectCrop
        sourceSize.width: 640
        asynchronous: true
      }

      Label {
        anchors.centerIn: parent
        visible: !popup.track || !popup.track.artUrl
        text: "\u{F075A}"
        color: popup.faint
        font.pixelSize: Style.space(64)
      }

      // Muted picture slaved to the daemon's clock; the daemon makes all sound.
      Loader {
        anchors.fill: parent
        active: popup.widget.opened && popup.track !== null && popup.track.videoUrl !== ""
        sourceComponent: Component {
          Item {
            id: movie
            readonly property string url: popup.track ? popup.track.videoUrl : ""
            readonly property int position: popup.player ? popup.player.positionMs : 0
            readonly property bool playing: popup.player !== null && popup.player.status === "playing"

            function sync() {
              var over = media.duration > 0 && position >= media.duration
              if (!over && Math.abs(media.position - position) > 150) media.position = position
              if (playing && !over) media.play()
              else media.pause()
            }
            onPositionChanged: sync()
            onPlayingChanged: {
              sync()
              if (!playing) settle.restart()
            }

            // A seek still in flight when the pause lands can leave the old frame
            // showing, so ask for the right one again. (Nudged: a repeat of the
            // same position is ignored.)
            Timer {
              id: settle
              interval: 200
              onTriggered: media.position = Math.max(0, movie.position - 1)
            }

            MediaPlayer {
              id: media
              source: movie.url
              activeAudioTrack: -1
              videoOutput: picture
              onMediaStatusChanged: if (mediaStatus === MediaPlayer.LoadedMedia) movie.sync()
            }

            Rectangle {
              anchors.fill: parent
              color: "black"
              visible: media.hasVideo && media.error === MediaPlayer.NoError

              VideoOutput {
                id: picture
                anchors.fill: parent
                fillMode: VideoOutput.PreserveAspectFit
              }
            }
          }
        }
      }
    }

    Label {
      width: parent.width
      text: popup.track ? popup.track.title
        : popup.player ? popup.strings.t("idle") : popup.strings.t("offline")
      font.pixelSize: Style.font.subtitle
      font.bold: true
    }

    Label {
      width: parent.width
      visible: popup.track !== null
      text: popup.track ? popup.track.artist : ""
      color: popup.faint
    }

    Rectangle {
      readonly property bool lossless: popup.track !== null && popup.track.quality === "LOSSLESS"
      visible: popup.track !== null && popup.track.quality !== ""
      width: badge.implicitWidth + Style.space(16)
      height: badge.implicitHeight + Style.space(4)
      color: lossless ? popup.ink : "transparent"
      border.color: popup.ink
      border.width: 1

      Label {
        id: badge
        anchors.centerIn: parent
        text: popup.track ? popup.track.quality : ""
        color: parent.lossless ? Commons.Color.popups.background : popup.ink
        font.bold: true
        font.letterSpacing: 2
        font.pixelSize: Style.font.caption
      }
    }

    Column {
      width: parent.width
      visible: popup.track !== null

      PanelSlider {
        id: seek
        width: parent.width
        bar: popup.bar
        maximum: popup.track && popup.track.durationMs ? popup.track.durationMs : 1
        value: popup.player ? popup.player.positionMs : 0
        onReleased: value => popup.widget.send({ cmd: "seek", position_ms: Math.round(value) })
      }

      Item {
        width: parent.width
        height: elapsed.implicitHeight

        Label {
          id: elapsed
          anchors.left: parent.left
          text: Model.time(seek.dragging ? seek.liveValue : popup.player ? popup.player.positionMs : 0)
          color: popup.faint
        }
        Label {
          anchors.right: parent.right
          text: Model.time(popup.track ? popup.track.durationMs : 0)
          color: popup.faint
        }
      }
    }

    Row {
      anchors.horizontalCenter: parent.horizontalCenter
      spacing: Style.space(12)
      visible: popup.player !== null

      Button {
        iconText: "\u{F04AE}"
        tooltipText: popup.strings.t("previous")
        foreground: popup.ink
        onClicked: popup.widget.send({ cmd: "prev" })
      }
      Button {
        iconText: popup.player && popup.player.status === "playing" ? "\u{F03E4}" : "\u{F040A}"
        tooltipText: popup.strings.t(popup.player && popup.player.status === "playing" ? "pause" : "play")
        foreground: popup.ink
        bordered: true
        onClicked: popup.widget.send({ cmd: "toggle" })
      }
      Button {
        iconText: "\u{F04AD}"
        tooltipText: popup.strings.t("next")
        foreground: popup.ink
        onClicked: popup.widget.send({ cmd: "next" })
      }
    }

    Row {
      width: parent.width
      spacing: Style.space(8)
      visible: popup.player !== null && !popup.player.bitPerfect

      Label {
        id: volumeLabel
        anchors.verticalCenter: parent.verticalCenter
        text: popup.strings.t("volume")
        color: popup.faint
        font.pixelSize: Style.font.caption
      }
      PanelSlider {
        width: parent.width - volumeLabel.width - parent.spacing
        bar: popup.bar
        value: popup.player ? popup.player.volume : 1
        onMoved: value => popup.widget.send({ cmd: "set_volume", volume: value })
        onReleased: value => popup.widget.send({ cmd: "set_volume", volume: value })
      }
    }

    Label {
      width: parent.width
      visible: popup.player !== null && popup.player.bitPerfect
      text: popup.strings.t("bitPerfect")
      color: popup.faint
      font.pixelSize: Style.font.caption
    }

    Row {
      anchors.horizontalCenter: parent.horizontalCenter
      spacing: Style.space(8)

      Button {
        text: popup.strings.t("open")
        foreground: popup.ink
        bordered: true
        onClicked: popup.widget.launch()
      }
      // Stops the daemon too, so nothing is left running in the background.
      Button {
        visible: popup.player !== null
        text: popup.strings.t("quit")
        foreground: popup.ink
        bordered: true
        onClicked: {
          popup.widget.send({ cmd: "quit" })
          popup.widget.close()
        }
      }
    }
  }
}
