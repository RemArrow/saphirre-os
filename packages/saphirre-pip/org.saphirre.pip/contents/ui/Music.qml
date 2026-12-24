import QtQuick
import org.kde.plasma.private.mpris as Mpris

Item {
    readonly property var player: model.currentPlayer
    readonly property bool playing: !!player && player.playbackStatus === Mpris.PlaybackStatus.Playing
    readonly property string label: !player || !player.track ? ""
                                    : player.artist ? player.track + " – " + player.artist : player.track
    Mpris.Mpris2Model { id: model }
}
