import QtQuick
import QtQuick.Controls
import QtQuick.Layouts

// "Enter password" for new archives
DialogWindow {
    id: dlg
    signal done(string password, bool encryptNames, bool zipLegacy)
    title: qsTr("Enter password")
    width: 400

    function ask(pw, names, legacy, namesAllowed, isZip) {
        p1.text = pw
        p2.text = pw
        encNames.checked = names
        encNames.enabled = namesAllowed
        zipLegacy.checked = legacy
        zipLegacy.visible = isZip
        open()
        p1.forceActiveFocus()
    }

    Label { text: qsTr("&Enter password") }
    TextField { id: p1; Layout.fillWidth: true; echoMode: show.checked ? TextInput.Normal : TextInput.Password }
    Label { text: qsTr("&Reenter password for verification"); visible: !show.checked }
    TextField { id: p2; Layout.fillWidth: true; visible: !show.checked; echoMode: TextInput.Password; onAccepted: ok.clicked() }
    Label {
        visible: !show.checked && p2.text.length > 0 && p1.text !== p2.text
        text: qsTr("Passwords do not match")
        color: "#c0392b"
    }
    CheckBox { id: show; text: qsTr("&Show password") }
    CheckBox { id: encNames; text: qsTr("Encrypt file &names") }
    CheckBox { id: zipLegacy; text: qsTr("&ZIP legacy encryption (less secure, more compatible)") }

    buttons: [
        Button {
            id: ok
            text: qsTr("OK")
            highlighted: true
            enabled: show.checked || p1.text === p2.text
            onClicked: { dlg.done(p1.text, encNames.checked, zipLegacy.checked); dlg.accept() }
        },
        Button { text: qsTr("Cancel"); onClicked: dlg.close() }
    ]
}
