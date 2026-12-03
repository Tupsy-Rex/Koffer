import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import QtQuick.Dialogs

// Results of "Calculate checksums": CRC32, SHA-256 and BLAKE3 per file, copy or save as manifest.
Window {
    id: win
    property var backendRef
    property var rows: []
    property string base: ""
    property string saveAlgo: "sha256"
    title: qsTr("Checksums")
    width: 900
    height: 440
    minimumWidth: 520
    minimumHeight: 260
    color: sys.window
    flags: Qt.Dialog

    SystemPalette { id: sys; colorGroup: SystemPalette.Active }

    function show(data) {
        rows = data.rows || []
        base = data.base || ""
        visible = true
        raise()
        requestActivate()
    }
    function asText() {
        var out = []
        for (var i = 0; i < rows.length; i++) {
            var r = rows[i]
            out.push(r.name + "\n  " + qsTr("Size") + ": " + r.size + "\n  CRC32:   " + r.crc32 + "\n  SHA-256: " + r.sha256 + "\n  BLAKE3:  " + r.blake3)
        }
        return out.join("\n")
    }

    Shortcut { sequences: [StandardKey.Cancel]; enabled: win.active; onActivated: win.close() }

    ColumnLayout {
        anchors.fill: parent
        anchors.margins: 12
        spacing: 8
        Label { text: win.rows.length === 1 ? qsTr("1 file") : qsTr("%1 files").arg(win.rows.length); opacity: 0.8 }
        Frame {
            Layout.fillWidth: true
            Layout.fillHeight: true
            padding: 1
            ListView {
                id: list
                anchors.fill: parent
                clip: true
                model: win.rows
                ScrollBar.vertical: ScrollBar {}
                delegate: ItemDelegate {
                    required property var modelData
                    required property int index
                    width: list.width
                    highlighted: ListView.isCurrentItem
                    onClicked: list.currentIndex = index
                    contentItem: ColumnLayout {
                        spacing: 1
                        Label { text: modelData.name; font.bold: true; elide: Text.ElideMiddle; Layout.fillWidth: true }
                        Label { text: "CRC32 " + modelData.crc32 + "    " + qsTr("Size") + " " + modelData.size; font.family: "monospace"; opacity: 0.85 }
                        Label { text: "SHA-256 " + modelData.sha256; font.family: "monospace"; opacity: 0.85; elide: Text.ElideRight; Layout.fillWidth: true }
                        Label { text: "BLAKE3  " + modelData.blake3; font.family: "monospace"; opacity: 0.85; elide: Text.ElideRight; Layout.fillWidth: true }
                    }
                }
            }
        }
        RowLayout {
            Layout.fillWidth: true
            Button { text: qsTr("&Copy all"); icon.name: "edit-copy"; onClicked: { copier.text = win.asText(); copier.selectAll(); copier.copy() } }
            Button { text: qsTr("Save &SHA-256 manifest..."); icon.name: "document-save"; onClicked: { win.saveAlgo = "sha256"; saver.selectedFile = "file://" + win.base + "/SHA256SUMS"; saver.open() } }
            Button { text: qsTr("Save &BLAKE3 manifest..."); icon.name: "document-save"; onClicked: { win.saveAlgo = "blake3"; saver.selectedFile = "file://" + win.base + "/checksums.b3"; saver.open() } }
            Item { Layout.fillWidth: true }
            Button { text: qsTr("Close"); highlighted: true; onClicked: win.close() }
        }
    }
    TextEdit { id: copier; visible: false }
    FileDialog {
        id: saver
        title: qsTr("Save checksum manifest")
        fileMode: FileDialog.SaveFile
        currentFolder: "file://" + win.base
        onAccepted: {
            var p = JSON.parse(win.backendRef.urlPaths(JSON.stringify([selectedFile.toString()])))[0]
            win.backendRef.saveManifest(JSON.stringify(win.rows), p, win.saveAlgo)
        }
    }
}
