import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import org.kde.kirigami as Kirigami

// "Enter password" when opening/extracting/testing an encrypted archive
DialogWindow {
    id: dlg
    property var backendRef
    property string archive: ""
    property bool wrong: false
    property bool answered: false
    title: "Enter password"
    width: 420

    function ask(a, w) {
        archive = a
        wrong = w
        answered = false
        pw.text = ""
        open()
        pw.forceActiveFocus()
    }
    function submit() {
        answered = true
        dlg.accept()
        if (useForAll.checked) backendRef.setDefaultPassword(pw.text)
        backendRef.answerPassword(pw.text, true)
    }
    onRejected: if (!answered) backendRef.answerPassword("", false)

    RowLayout {
        spacing: 12
        Kirigami.Icon { source: "dialog-password"; implicitWidth: 48; implicitHeight: 48; Layout.alignment: Qt.AlignTop }
        ColumnLayout {
            Layout.fillWidth: true
            Label {
                visible: dlg.wrong
                text: "Wrong password. Please try again."
                color: Kirigami.Theme.negativeTextColor
                font.bold: true
            }
            Label { Layout.fillWidth: true; wrapMode: Text.Wrap; text: "Enter password for the encrypted archive\n" + dlg.archive }
            TextField { id: pw; Layout.fillWidth: true; echoMode: show.checked ? TextInput.Normal : TextInput.Password; onAccepted: dlg.submit() }
            CheckBox { id: show; text: "&Show password" }
            CheckBox { id: useForAll; text: "&Use for all archives" }
        }
    }

    buttons: [
        Button { text: "OK"; highlighted: true; onClicked: dlg.submit() },
        Button { text: "Cancel"; onClicked: dlg.close() }
    ]
}
