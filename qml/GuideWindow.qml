import QtQuick
import QtQuick.Controls
import QtQuick.Layouts

// User guide (F1): docs/user-guide.md, built into the binary.
Window {
    id: win
    property var backendRef
    title: qsTr("Koffer user guide")
    width: 760
    height: 680
    minimumWidth: 420
    minimumHeight: 300
    color: sys.window
    flags: Qt.Dialog

    SystemPalette { id: sys; colorGroup: SystemPalette.Active }

    function open() {
        if (guide.text.length === 0) guide.text = backendRef.userGuide()
        visible = true
        raise()
        requestActivate()
    }

    Shortcut { sequences: [StandardKey.Cancel]; enabled: win.active; onActivated: win.close() }

    ScrollView {
        anchors.fill: parent
        anchors.margins: 4
        contentWidth: availableWidth
        TextArea {
            id: guide
            readOnly: true
            textFormat: TextEdit.MarkdownText
            wrapMode: TextEdit.Wrap
            selectByMouse: true
            leftPadding: 16
            rightPadding: 16
            topPadding: 12
            background: null
            onLinkActivated: (link) => Qt.openUrlExternally(link)
        }
    }
}
