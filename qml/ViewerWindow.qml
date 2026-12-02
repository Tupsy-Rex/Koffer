import QtQuick
import QtQuick.Controls
import QtQuick.Layouts

// Internal file viewer (text / hex / image)
ApplicationWindow {
    id: win
    property var backendRef
    property string path: ""
    property string name: ""
    property var content: ({ kind: "text", text: "" })
    title: name + " - View"
    width: 820
    height: 600

    function openFile(info) {
        path = info.path
        name = info.name
        mode.currentIndex = 0
        load()
        visible = true
        raise()
        requestActivate()
    }
    function load() {
        content = JSON.parse(backendRef.readView(path, ["auto", "text", "hex", "image"][mode.currentIndex]))
    }

    Shortcut { sequences: [StandardKey.Cancel]; enabled: win.active; onActivated: win.close() }

    header: ToolBar {
        RowLayout {
            anchors.fill: parent
            Label { text: qsTr("View as"); leftPadding: 6 }
            ComboBox { id: mode; model: ["Automatic", "Text", "Hex", "Image"]; onActivated: win.load() }
            ToolButton { text: qsTr("Open with default application"); icon.name: "document-open"; onClicked: Qt.openUrlExternally("file://" + win.path) }
            Item { Layout.fillWidth: true }
            Label {
                rightPadding: 8
                opacity: 0.7
                text: (win.content.size ? win.content.size + " bytes" : "") + (win.content.truncated ? " (showing the beginning)" : "")
            }
        }
    }

    ScrollView {
        anchors.fill: parent
        visible: win.content.kind !== "image"
        TextArea {
            readOnly: true
            text: win.content.text || ""
            font.family: "monospace"
            wrapMode: win.content.kind === "hex" ? Text.NoWrap : Text.Wrap
            selectByMouse: true
        }
    }
    Flickable {
        anchors.fill: parent
        visible: win.content.kind === "image"
        contentWidth: Math.max(width, img.width)
        contentHeight: Math.max(height, img.height)
        clip: true
        Image {
            id: img
            source: win.content.kind === "image" ? win.content.url : ""
            anchors.centerIn: parent
            fillMode: Image.PreserveAspectFit
            width: Math.min(implicitWidth, win.width - 20)
            height: Math.min(implicitHeight, win.height - 80)
            asynchronous: true
        }
    }
}
