import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import org.kde.kirigami as Kirigami

// Running and queued jobs, with progress and cancel/remove.
Window {
    id: win
    property var backendRef
    readonly property var jobs: { try { return JSON.parse(backendRef.jobs) } catch (e) { return [] } }
    title: qsTr("Jobs")
    width: 520
    height: 320
    minimumWidth: 380
    minimumHeight: 200
    color: sys.window
    flags: Qt.Dialog

    SystemPalette { id: sys; colorGroup: SystemPalette.Active }

    function open() {
        visible = true
        raise()
        requestActivate()
    }

    Shortcut { sequences: [StandardKey.Cancel]; enabled: win.active; onActivated: win.close() }

    ColumnLayout {
        anchors.fill: parent
        anchors.margins: 12
        spacing: 8
        Label {
            text: win.jobs.length === 0 ? qsTr("Nothing is running.") : qsTr("Jobs that read or write archives run one at a time; the others wait here.")
            wrapMode: Text.Wrap
            Layout.fillWidth: true
            opacity: 0.8
        }
        Frame {
            Layout.fillWidth: true
            Layout.fillHeight: true
            padding: 1
            ListView {
                id: list
                anchors.fill: parent
                clip: true
                model: win.jobs
                ScrollBar.vertical: ScrollBar {}
                delegate: ItemDelegate {
                    required property var modelData
                    width: list.width
                    contentItem: RowLayout {
                        spacing: 10
                        Kirigami.Icon {
                            implicitWidth: 22
                            implicitHeight: 22
                            source: modelData.state === "queued" ? "chronometer" : modelData.state === "paused" ? "media-playback-pause" : "run-build"
                        }
                        ColumnLayout {
                            Layout.fillWidth: true
                            spacing: 2
                            Label { text: modelData.title; font.bold: true; elide: Text.ElideRight; Layout.fillWidth: true }
                            Label {
                                text: modelData.state === "queued" ? qsTr("Waiting")
                                    : (modelData.speed ? modelData.speed + " · " : "") + (modelData.file || qsTr("Working..."))
                                opacity: 0.7
                                elide: Text.ElideMiddle
                                Layout.fillWidth: true
                            }
                            ProgressBar { visible: modelData.state !== "queued"; from: 0; to: 100; value: modelData.progress; Layout.fillWidth: true }
                        }
                        Button {
                            text: modelData.state === "queued" ? qsTr("Remove") : qsTr("Cancel")
                            onClicked: win.backendRef.cancelJobId(modelData.id)
                        }
                    }
                }
            }
        }
        RowLayout {
            Item { Layout.fillWidth: true }
            Button { text: qsTr("Close"); highlighted: true; onClicked: win.close() }
        }
    }
}
