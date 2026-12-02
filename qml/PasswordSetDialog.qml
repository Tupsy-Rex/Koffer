import QtQuick
import QtQuick.Controls
import QtQuick.Layouts

// "Enter password" for new archives
DialogWindow {
    id: dlg
    signal done(string password, bool encryptNames, bool zipLegacy)
    title: "Enter password"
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

    Label { text: "&Enter password" }
    TextField { id: p1; Layout.fillWidth: true; echoMode: show.checked ? TextInput.Normal : TextInput.Password }
    Label { text: "&Reenter password for verification"; visible: !show.checked }
    TextField { id: p2; Layout.fillWidth: true; visible: !show.checked; echoMode: TextInput.Password; onAccepted: ok.clicked() }
    Label {
        visible: !show.checked && p2.text.length > 0 && p1.text !== p2.text
        text: "Passwords do not match"
        color: "#c0392b"
    }
    CheckBox { id: show; text: "&Show password" }
    CheckBox { id: encNames; text: "Encrypt file &names" }
    CheckBox { id: zipLegacy; text: "&ZIP legacy encryption (less secure, more compatible)" }

    buttons: [
        Button {
            id: ok
            text: "OK"
            highlighted: true
            enabled: show.checked || p1.text === p2.text
            onClicked: { dlg.done(p1.text, encNames.checked, zipLegacy.checked); dlg.accept() }
        },
        Button { text: "Cancel"; onClicked: dlg.close() }
    ]
}
