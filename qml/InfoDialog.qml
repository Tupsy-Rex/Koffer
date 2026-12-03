import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import org.kde.kirigami as Kirigami

// "Archive information" / selection information
DialogWindow {
    id: dlg
    property var info: ({})
    title: info.kind === "archive" ? "Archive information" : "Information"
    width: 480

    function show(i) {
        info = i
        open()
    }
    function yn(b) { return b ? "Present" : "Absent" }

    RowLayout {
        spacing: 12
        Kirigami.Icon { source: dlg.info.kind === "archive" ? "package-x-generic" : "folder"; implicitWidth: 48; implicitHeight: 48 }
        ColumnLayout {
            Label { text: dlg.info.name || ""; font.bold: true; elide: Text.ElideMiddle; Layout.fillWidth: true }
            Label { text: dlg.info.location || ""; opacity: 0.7; elide: Text.ElideMiddle; Layout.fillWidth: true; Layout.maximumWidth: 380 }
        }
    }

    GroupBox {
        Layout.fillWidth: true
        title: dlg.info.kind === "archive" ? "Archive" : "Contents"
        GridLayout {
            anchors.fill: parent
            columns: 2
            columnSpacing: 20
            Label { text: qsTr("Type"); visible: dlg.info.kind === "archive" }
            Label { text: dlg.info.type || ""; visible: dlg.info.kind === "archive" }
            Label { text: qsTr("Method"); visible: !!dlg.info.method }
            Label { text: dlg.info.method || ""; visible: !!dlg.info.method }
            Label { text: qsTr("Folders") }
            Label { text: dlg.info.folders || "0" }
            Label { text: qsTr("Files") }
            Label { text: dlg.info.files || "0" }
            Label { text: qsTr("Total size") }
            Label { text: dlg.info.totalSize || "" }
            Label { text: qsTr("Packed size"); visible: dlg.info.kind === "archive" }
            Label { text: dlg.info.packedSize || ""; visible: dlg.info.kind === "archive" }
            Label { text: qsTr("Ratio"); visible: dlg.info.kind === "archive" }
            RowLayout {
                visible: dlg.info.kind === "archive"
                ProgressBar { from: 0; to: 100; value: Math.min(100, dlg.info.ratio || 0); Layout.preferredWidth: 160 }
                Label { text: (dlg.info.ratio || 0) + "%" }
            }
        }
    }

    GroupBox {
        Layout.fillWidth: true
        title: qsTr("Properties")
        visible: dlg.info.kind === "archive"
        GridLayout {
            anchors.fill: parent
            columns: 2
            columnSpacing: 20
            Label { text: qsTr("Solid") }
            Label { text: dlg.info.solid ? "Yes" : "No" }
            Label { text: qsTr("Volumes") }
            Label { text: dlg.info.parts > 1 ? qsTr("%1 parts").arg(dlg.info.parts) : (dlg.info.multivolume ? qsTr("Yes") : qsTr("No")) }
            Label { text: qsTr("Password protected") }
            Label { text: dlg.info.headersEncrypted ? "Yes, file names encrypted" : (dlg.info.encryptedFiles ? "Yes" : "No") }
            Label { text: qsTr("Recovery record") }
            Label { text: dlg.yn(dlg.info.recovery) }
            Label { text: qsTr("Lock") }
            Label { text: dlg.info.locked ? "Yes" : "No" }
            Label { text: qsTr("Can be modified") }
            Label { text: dlg.info.writable ? "Yes" : "No" }
        }
    }

    Label { visible: !!dlg.info.partial; text: qsTr("Very large folder: totals are partial."); opacity: 0.7 }

    GroupBox {
        Layout.fillWidth: true
        title: qsTr("Comment")
        visible: !!dlg.info.comment
        Label { width: parent.width; wrapMode: Text.Wrap; text: dlg.info.comment || ""; font.family: "monospace" }
    }

    buttons: [Button { text: qsTr("OK"); highlighted: true; onClicked: dlg.close() }]
}
