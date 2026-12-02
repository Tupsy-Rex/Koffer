import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import org.kde.kirigami as Kirigami

// "Diagnostic messages" and general notices
DialogWindow {
    id: dlg
    property string summary: ""
    property var lines: []
    property bool quitAfter: false
    property bool isError: true
    signal closedForQuit
    width: 560
    height: lines.length > 0 ? 380 : 200

    function showList(t, msg, list, quit) {
        title = t
        summary = msg
        lines = list || []
        isError = t === "Diagnostic messages"
        quitAfter = !!quit
        open()
    }
    function showText(t, msg, quit) {
        showList(t, msg, [], quit)
        isError = false
    }
    onVisibleChanged: if (!visible && quitAfter) closedForQuit()

    RowLayout {
        spacing: 12
        Layout.fillWidth: true
        Kirigami.Icon {
            source: dlg.isError ? "dialog-error" : "dialog-information"
            implicitWidth: 40
            implicitHeight: 40
            Layout.alignment: Qt.AlignTop
        }
        ScrollView {
            Layout.fillWidth: true
            Layout.preferredHeight: Math.min(260, summaryText.implicitHeight + 8)
            TextArea {
                id: summaryText
                readOnly: true
                text: dlg.summary
                wrapMode: Text.Wrap
                background: null
                font.family: dlg.summary.indexOf("\t") >= 0 || dlg.title === "Benchmark" ? "monospace" : Qt.application.font.family
            }
        }
    }
    Frame {
        visible: dlg.lines.length > 0
        Layout.fillWidth: true
        Layout.fillHeight: true
        padding: 1
        ListView {
            id: list
            anchors.fill: parent
            clip: true
            model: dlg.lines
            ScrollBar.vertical: ScrollBar {}
            delegate: Label {
                required property string modelData
                width: list.width
                padding: 4
                text: modelData
                wrapMode: Text.Wrap
            }
        }
    }

    buttons: [
        Button {
            text: qsTr("&Copy")
            visible: dlg.lines.length > 0
            onClicked: { copier.text = dlg.summary + "\n" + dlg.lines.join("\n"); copier.selectAll(); copier.copy() }
        },
        Button { text: qsTr("Close"); highlighted: true; onClicked: dlg.close() }
    ]
    TextEdit { id: copier; visible: false }
}
