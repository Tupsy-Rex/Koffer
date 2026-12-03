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
    title: qsTr("Enter password")
    width: 420

    property bool walletOk: false
    function ask(a, w) {
        walletOk = backendRef.walletOk()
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
        backendRef.answerPassword(pw.text, true, walletOk && remember.checked, dlg.archive)
    }
    onRejected: if (!answered) backendRef.answerPassword("", false, false, "")

    RowLayout {
        spacing: 12
        Kirigami.Icon { source: "dialog-password"; implicitWidth: 48; implicitHeight: 48; Layout.alignment: Qt.AlignTop }
        ColumnLayout {
            Layout.fillWidth: true
            Label {
                visible: dlg.wrong
                text: qsTr("Wrong password. Please try again.")
                color: Kirigami.Theme.negativeTextColor
                font.bold: true
            }
            Label { Layout.fillWidth: true; wrapMode: Text.Wrap; text: "Enter password for the encrypted archive\n" + dlg.archive }
            TextField { id: pw; Layout.fillWidth: true; echoMode: show.checked ? TextInput.Normal : TextInput.Password; onAccepted: dlg.submit() }
            CheckBox { id: show; text: qsTr("&Show password") }
            CheckBox { id: useForAll; text: qsTr("&Use for all archives") }
            CheckBox { id: remember; visible: dlg.walletOk; text: qsTr("&Remember in KWallet for this archive") }
        }
    }

    buttons: [
        Button { text: qsTr("OK"); highlighted: true; onClicked: dlg.submit() },
        Button { text: qsTr("Cancel"); onClicked: dlg.close() }
    ]
}
