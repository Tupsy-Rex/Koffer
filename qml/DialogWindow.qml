import QtQuick
import QtQuick.Controls
import QtQuick.Layouts

// A real top-level dialog window (not an in-window popup), so it works in headless mode
// (launched from Dolphin) and behaves like a classic desktop dialog.
Window {
    id: win
    default property alias contentData: body.data
    property alias buttons: buttonRow.data
    property bool accepted: false
    signal rejected
    signal acceptedSignal

    flags: Qt.Dialog
    modality: Qt.ApplicationModal
    color: sys.window
    minimumWidth: Math.max(260, layout.implicitWidth + 24)
    minimumHeight: layout.implicitHeight + 24

    SystemPalette { id: sys; colorGroup: SystemPalette.Active }

    function open() {
        accepted = false
        visible = true
        raise()
        requestActivate()
    }
    function accept() {
        accepted = true
        close()
        acceptedSignal()
    }
    onClosing: if (!accepted) rejected()

    Shortcut {
        sequences: [StandardKey.Cancel]
        enabled: win.active
        onActivated: win.close()
    }

    ColumnLayout {
        id: layout
        anchors.fill: parent
        anchors.margins: 12
        spacing: 10
        ColumnLayout {
            id: body
            Layout.fillWidth: true
            Layout.fillHeight: true
            spacing: 8
        }
        RowLayout {
            id: buttonRow
            Layout.alignment: Qt.AlignRight
            spacing: 6
        }
    }
}
