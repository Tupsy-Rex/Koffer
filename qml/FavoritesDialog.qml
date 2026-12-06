import QtQuick
import QtQuick.Controls
import QtQuick.Layouts

// Add to favorites / Organize favorites
DialogWindow {
    id: dlg
    property var backendRef
    property var favs: []
    property bool adding: false
    signal changed
    title: adding ? "Add to favorites" : "Organize favorites"
    width: 520
    height: adding ? 200 : 380

    function load() { favs = JSON.parse(backendRef.settings()).favorites || [] }
    function save() {
        backendRef.saveSettings(JSON.stringify({ favorites: favs }))
        changed()
    }
    function addCurrent() {
        load()
        adding = true
        var loc = backendRef.location
        path.text = loc
        name.text = loc.substring(loc.lastIndexOf("/") + 1) || loc
        open()
        name.forceActiveFocus()
        name.selectAll()
    }
    function openList() {
        load()
        adding = false
        open()
    }
    function move(i, delta) {
        var j = i + delta
        if (j < 0 || j >= favs.length) return
        var copy = favs.slice()
        var t = copy[i]
        copy[i] = copy[j]
        copy[j] = t
        favs = copy
        list.currentIndex = j
        save()
    }

    GridLayout {
        visible: dlg.adding
        columns: 2
        Layout.fillWidth: true
        MnemonicLabel { label: qsTr("&Name"); buddy: name }
        TextField { id: name; Layout.fillWidth: true }
        Label { text: qsTr("Path") }
        TextField { id: path; Layout.fillWidth: true }
    }

    RowLayout {
        visible: !dlg.adding
        Layout.fillWidth: true
        Layout.fillHeight: true
        Frame {
            Layout.fillWidth: true
            Layout.fillHeight: true
            padding: 1
            ListView {
                id: list
                anchors.fill: parent
                clip: true
                model: dlg.favs
                delegate: ItemDelegate {
                    required property var modelData
                    required property int index
                    width: list.width
                    text: modelData.name + "   —   " + modelData.path
                    highlighted: ListView.isCurrentItem
                    onClicked: list.currentIndex = index
                    onDoubleClicked: { dlg.backendRef.navigate(modelData.path); dlg.close() }
                }
            }
        }
        ColumnLayout {
            Layout.alignment: Qt.AlignTop
            Button { text: qsTr("Move &up"); onClicked: dlg.move(list.currentIndex, -1) }
            Button { text: qsTr("Move &down"); onClicked: dlg.move(list.currentIndex, 1) }
            Button {
                text: qsTr("&Delete")
                onClicked: {
                    if (list.currentIndex < 0) return
                    var copy = dlg.favs.slice()
                    copy.splice(list.currentIndex, 1)
                    dlg.favs = copy
                    dlg.save()
                }
            }
        }
    }

    buttons: [
        Button {
            text: qsTr("OK")
            highlighted: true
            onClicked: {
                if (dlg.adding && path.text.length) {
                    var copy = dlg.favs.slice()
                    copy.push({ name: name.text || path.text, path: path.text })
                    dlg.favs = copy
                    dlg.save()
                }
                dlg.accept()
            }
        },
        Button { text: qsTr("Cancel"); visible: dlg.adding; onClicked: dlg.close() }
    ]
}
