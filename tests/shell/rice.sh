cat > /tmp/r.qml <<'Q'
import QtQuick
import QtQuick.Window
import Saphirre.Desktop
Window { visible: true; width: 200; height: 200
  Timer { running: true; interval: 700; onTriggered: { console.log("alone", Rice.corner, Rice.size, Rice.accent, Rice.turn); Qt.quit() } } }
Q
sleep 3; qml6 /tmp/r.qml
