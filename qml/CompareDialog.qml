import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import org.kde.kirigami as Kirigami

// Results of Compare: files only on one side, changed, or identical.
Window {
    id: win
    property var result: ({ rows: [] })
    property bool showSame: false
    readonly property var rows: (result.rows || []).filter(function (r) { return win.showSame || r.status !== "same" })
    function count(st) { return (result.rows || []).filter(function (r) { return r.status === st }).length }
    title: qsTr("Compare")
    width: 820
    height: 480
    minimumWidth: 520
    minimumHeight: 300
    color: sys.window
    flags: Qt.Dialog

    SystemPalette { id: sys; colorGroup: SystemPalette.Active }

    function show(r) {
        result = r
        showSame = false
        visible = true
        raise()
        requestActivate()
    }
    function statusText(s) {
        return s === "onlyLeft" ? qsTr("Only in left") : s === "onlyRight" ? qsTr("Only in right") : s === "changed" ? qsTr("Changed") : qsTr("Identical")
    }
    function report() {
        var out = [qsTr("Left: ") + result.left, qsTr("Right: ") + result.right, ""]
        var all = result.rows || []
        for (var i = 0; i < all.length; i++) {
            var r = all[i]
            out.push(statusText(r.status) + "\t" + r.name + (r.reason ? "\t(" + r.reason + ")" : ""))
        }
        return out.join("\n")
    }

    Shortcut { sequences: [StandardKey.Cancel]; enabled: win.active; onActivated: win.close() }

    ColumnLayout {
        anchors.fill: parent
        anchors.margins: 12
        spacing: 8
        GridLayout {
            columns: 2
            Layout.fillWidth: true
            Label { text: qsTr("Left"); font.bold: true }
            Label { text: win.result.left || ""; elide: Text.ElideMiddle; Layout.fillWidth: true }
            Label { text: qsTr("Right"); font.bold: true }
            Label { text: win.result.right || ""; elide: Text.ElideMiddle; Layout.fillWidth: true }
        }
        Label {
            text: qsTr("%1 changed, %2 only in left, %3 only in right, %4 identical")
                .arg(win.count("changed")).arg(win.count("onlyLeft")).arg(win.count("onlyRight")).arg(win.count("same"))
            font.bold: true
        }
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
                    width: list.width
                    contentItem: RowLayout {
                        spacing: 8
                        Kirigami.Icon {
                            implicitWidth: 16
                            implicitHeight: 16
                            source: modelData.status === "onlyLeft" ? "list-remove" : modelData.status === "onlyRight" ? "list-add" : modelData.status === "changed" ? "document-edit" : "checkmark"
                        }
                        Label { text: win.statusText(modelData.status); Layout.preferredWidth: 110; opacity: 0.85 }
                        Label { text: modelData.name; Layout.fillWidth: true; elide: Text.ElideMiddle }
                        Label { text: modelData.reason || ""; opacity: 0.7 }
                    }
                }
            }
        }
        Label {
            visible: win.rows.length === 0
            text: (win.result.rows || []).length === 0 ? qsTr("Both sides are empty.") : qsTr("No differences.")
            font.bold: true
        }
        RowLayout {
            Layout.fillWidth: true
            CheckBox { text: qsTr("Show &identical files"); checked: win.showSame; onToggled: win.showSame = checked }
            Item { Layout.fillWidth: true }
            Button { text: qsTr("&Copy report"); icon.name: "edit-copy"; onClicked: { copier.text = win.report(); copier.selectAll(); copier.copy() } }
            Button { text: qsTr("Close"); highlighted: true; onClicked: win.close() }
        }
    }
    TextEdit { id: copier; visible: false }
}
