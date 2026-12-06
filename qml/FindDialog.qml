import QtQuick
import QtQuick.Controls
import QtQuick.Layouts

// "Find files" with results in the same window
Window {
    id: win
    property var backendRef
    property var results: []
    property bool searching: false
    title: qsTr("Find files")
    width: 640
    height: 520
    minimumWidth: 420
    minimumHeight: 360
    color: sys.window
    flags: Qt.Dialog

    SystemPalette { id: sys; colorGroup: SystemPalette.Active }

    function open() {
        visible = true
        raise()
        requestActivate()
        mask.forceActiveFocus()
        mask.selectAll()
    }
    function setResults(r) {
        results = r
        searching = false
        status.text = r.length >= 5000 ? "Search stopped after 5,000 results" : (r.length + (r.length === 1 ? " file found" : " files found"))
    }
    function find() {
        results = []
        searching = true
        status.text = "Searching..."
        backendRef.startFind(JSON.stringify({ mask: mask.editText || "*", text: text.text, matchCase: matchCase.checked, regex: regex.checked, subfolders: subfolders.checked, inArchives: inArchives.checked }))
    }

    Shortcut { sequences: [StandardKey.Cancel]; enabled: win.active; onActivated: win.close() }

    ColumnLayout {
        anchors.fill: parent
        anchors.margins: 12
        spacing: 8
        GridLayout {
            columns: 2
            Layout.fillWidth: true
            MnemonicLabel { label: qsTr("File &names to find"); buddy: mask }
            ComboBox { id: mask; Layout.fillWidth: true; editable: true; model: ["*", "*.txt", "*.jpg; *.png", "*.pdf"]; onAccepted: win.find() }
            MnemonicLabel { label: qsTr("&String to find"); buddy: text }
            TextField { id: text; Layout.fillWidth: true; placeholderText: qsTr("Text inside files (optional)"); onAccepted: win.find() }
            Label { text: qsTr("Search in") }
            Label { text: win.backendRef.location; elide: Text.ElideMiddle; Layout.fillWidth: true; opacity: 0.8 }
        }
        RowLayout {
            CheckBox { id: matchCase; text: qsTr("&Match case") }
            CheckBox { id: regex; text: qsTr("Regular e&xpression") }
            CheckBox { id: subfolders; text: qsTr("Find in sub&folders"); checked: true }
            CheckBox { id: inArchives; text: qsTr("Find in &archives"); enabled: !win.backendRef.inArchive }
        }
        RowLayout {
            Button { text: qsTr("&Find"); highlighted: true; icon.name: "edit-find"; enabled: !win.backendRef.busy; onClicked: win.find() }
            Button { text: qsTr("S&top"); enabled: win.searching && win.backendRef.busy; onClicked: win.backendRef.cancelJob() }
            Label { id: status; Layout.fillWidth: true; elide: Text.ElideRight }
        }
        Frame {
            Layout.fillWidth: true
            Layout.fillHeight: true
            padding: 1
            ListView {
                id: list
                anchors.fill: parent
                clip: true
                model: win.results
                ScrollBar.vertical: ScrollBar {}
                delegate: ItemDelegate {
                    required property var modelData
                    required property int index
                    width: list.width
                    highlighted: ListView.isCurrentItem
                    contentItem: ColumnLayout {
                        spacing: 0
                        Label { text: modelData.name; font.bold: true; elide: Text.ElideRight; Layout.fillWidth: true }
                        Label { text: modelData.location; opacity: 0.7; elide: Text.ElideMiddle; Layout.fillWidth: true }
                    }
                    onClicked: list.currentIndex = index
                    onDoubleClicked: { win.backendRef.reveal(JSON.stringify(modelData)); win.close() }
                }
            }
        }
        Label { text: qsTr("Double-click a result to go to it."); opacity: 0.7 }
    }
}
