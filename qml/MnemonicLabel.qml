import QtQuick
import QtQuick.Controls
import org.kde.kirigami as Kirigami

// A field label with a keyboard mnemonic, like a Qt Widgets label with a buddy: "&Name" shows as
// "Name", underlines the N while Alt is held, and Alt+N focuses `buddy`. Kirigami picks another
// letter when the marked one is taken by another control in the same window.
Label {
    id: lbl
    // the label text, with "&" before the mnemonic letter
    property string label
    // the control that Alt+letter focuses
    property Item buddy

    Kirigami.MnemonicData.enabled: buddy !== null && buddy.enabled && buddy.visible
    Kirigami.MnemonicData.controlType: Kirigami.MnemonicData.FormLabel
    Kirigami.MnemonicData.label: label
    text: Kirigami.MnemonicData.richTextLabel
    textFormat: Text.StyledText

    Shortcut {
        sequence: lbl.Kirigami.MnemonicData.sequence
        enabled: lbl.Kirigami.MnemonicData.enabled
        onActivated: lbl.buddy.forceActiveFocus(Qt.ShortcutFocusReason)
    }
}
