import QtQuick
import QtQuick.Controls
import QtQuick.Layouts

// Progress of the running operation: Background / Pause / Cancel.
Window {
    id: win
    property var backendRef
    property var mainWindow
    property int elapsed: 0
    property bool background: false

    flags: Qt.Dialog
    modality: Qt.WindowModal
    width: 460
    height: layout.implicitHeight + 24
    minimumWidth: 380
    color: sys.window
    title: backendRef ? backendRef.jobTitle : ""

    SystemPalette { id: sys; colorGroup: SystemPalette.Active }

    function fmt(s) {
        var h = Math.floor(s / 3600), m = Math.floor(s / 60) % 60, sec = s % 60
        function two(n) { return n < 10 ? "0" + n : "" + n }
        return two(h) + ":" + two(m) + ":" + two(sec)
    }
    function open() {
        elapsed = 0
        background = false
        visible = true
        raise()
    }
    onClosing: (close) => {
        if (backendRef.busy) {
            close.accepted = false
            backendRef.cancelJob()
        }
    }

    Timer {
        running: win.visible && !win.backendRef.paused
        interval: 1000
        repeat: true
        onTriggered: win.elapsed++
    }

    ColumnLayout {
        id: layout
        anchors.fill: parent
        anchors.margins: 12
        spacing: 6
        Label { text: win.backendRef.jobHeading; font.bold: true; Layout.fillWidth: true; elide: Text.ElideMiddle }
        Label { text: win.backendRef.jobFile; Layout.fillWidth: true; elide: Text.ElideMiddle; opacity: 0.85 }
        GridLayout {
            columns: 2
            Layout.fillWidth: true
            columnSpacing: 16
            Label { text: qsTr("Elapsed time") }
            Label { text: win.fmt(win.elapsed); Layout.alignment: Qt.AlignRight }
            Label { text: qsTr("Remaining time") }
            Label {
                Layout.alignment: Qt.AlignRight
                // measured speed when there is one, else extrapolated from the percentage so far
                text: win.backendRef.paused || win.backendRef.progress >= 100 ? "--:--:--"
                    : win.backendRef.jobEta >= 0 ? win.fmt(win.backendRef.jobEta)
                    : win.backendRef.progress > 0 ? win.fmt(Math.round(win.elapsed * (100 - win.backendRef.progress) / win.backendRef.progress))
                    : "--:--:--"
            }
            Label { text: qsTr("Speed") }
            Label { text: win.backendRef.jobSpeed !== "" ? win.backendRef.jobSpeed : "--"; Layout.alignment: Qt.AlignRight }
            Label { text: qsTr("Processed") }
            Label { text: win.backendRef.progress + "%"; Layout.alignment: Qt.AlignRight }
        }
        ProgressBar {
            Layout.fillWidth: true
            from: 0
            to: 100
            value: win.backendRef.progress
            indeterminate: win.backendRef.progress === 0 && win.elapsed > 1
        }
        Label { visible: win.backendRef.paused; text: qsTr("Paused"); font.bold: true; color: "#c27d0e" }
        RowLayout {
            Layout.alignment: Qt.AlignRight
            Layout.topMargin: 6
            Button {
                text: win.background ? "&Foreground" : "&Background"
                onClicked: {
                    win.background = !win.background
                    win.backendRef.setBackground(win.background)
                    if (win.background && win.mainWindow && win.mainWindow.visible) win.mainWindow.showMinimized()
                    if (win.background) win.showMinimized()
                }
            }
            Button {
                text: win.backendRef.paused ? "&Continue" : "&Pause"
                onClicked: win.backendRef.setJobPaused(!win.backendRef.paused)
            }
            Button { text: qsTr("Cancel"); onClicked: win.backendRef.cancelJob() }
        }
    }
}
