import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import org.kde.kirigami as Kirigami

// "Confirm file replace"
DialogWindow {
    id: dlg
    property var backendRef
    property var info: ({})
    property bool answered: false
    title: qsTr("Confirm file replace")
    width: 520

    function ask(i) {
        info = i
        answered = false
        renameRow.visible = false
        open()
        yes.forceActiveFocus()
    }
    function answer(choice, name) {
        answered = true
        dlg.accept()
        backendRef.answerConflict(choice, name || "")
    }
    onRejected: if (!answered) backendRef.answerConflict("cancel", "")

    Label {
        Layout.fillWidth: true
        wrapMode: Text.Wrap
        text: "The following file already exists:\n" + (dlg.info.path || "")
    }
    Label { text: qsTr("Would you like to replace the existing file"); Layout.topMargin: 6 }
    RowLayout {
        spacing: 10
        Kirigami.Icon { source: "text-x-generic"; implicitWidth: 32; implicitHeight: 32 }
        Label { text: (dlg.info.existingSize || "") + "\nmodified on " + (dlg.info.existingTime || "") }
    }
    Label { text: qsTr("with this one?") }
    RowLayout {
        spacing: 10
        Kirigami.Icon { source: "text-x-generic"; implicitWidth: 32; implicitHeight: 32 }
        Label { text: (dlg.info.newSize || "") + "\nmodified on " + (dlg.info.newTime || "") }
    }
    RowLayout {
        id: renameRow
        visible: false
        Layout.fillWidth: true
        Label { text: qsTr("Rename to:") }
        TextField { id: newName; Layout.fillWidth: true; onAccepted: dlg.answer("rename", text) }
        Button { text: qsTr("OK"); onClicked: dlg.answer("rename", newName.text) }
    }

    buttons: [
        Button { id: yes; text: qsTr("&Yes"); highlighted: true; onClicked: dlg.answer("yes") },
        Button { text: qsTr("Yes to &All"); onClicked: dlg.answer("yesall") },
        Button {
            text: qsTr("&Rename")
            onClicked: {
                renameRow.visible = true
                var n = dlg.info.name || ""
                var dot = n.lastIndexOf(".")
                newName.text = dot > 0 ? n.substring(0, dot) + "(1)" + n.substring(dot) : n + "(1)"
                newName.forceActiveFocus()
                newName.selectAll()
            }
        },
        Button { text: qsTr("&No"); onClicked: dlg.answer("no") },
        Button { text: qsTr("N&o to All"); onClicked: dlg.answer("noall") },
        Button { text: qsTr("Cancel"); onClicked: dlg.answer("cancel") }
    ]
}
