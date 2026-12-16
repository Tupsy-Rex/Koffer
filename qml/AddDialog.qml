import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import QtQuick.Dialogs

// "Archive name and parameters"
DialogWindow {
    id: dlg
    property var backendRef
    property var d: ({})
    property var formats: []
    property string password: ""
    property bool encryptNames: false
    property bool zipLegacy: false
    readonly property var fmt: {
        for (var i = 0; i < formats.length; i++) if (formats[i].id === formatId) return formats[i]
        return { password: false, encryptNames: false, solid: false, volumes: false, dict: false, recovery: false, lock: false }
    }
    property string formatId: "7z"
    readonly property bool fixedArchive: d.intoArchive === true || d.existing === true

    title: qsTr("Archive name and parameters")
    width: 620
    height: 540

    // ---- compression profiles: built-in presets + user presets stored in settings.profiles ----
    property var profiles: []
    readonly property var builtinProfiles: [
        { name: qsTr("Backup"), format: "7z", level: 5, dict: "", solid: true, testAfter: true, update: 1, storeCompressed: true },
        { name: qsTr("Send by mail"), format: "zip", level: 3, dict: "", solid: false, testAfter: false, update: 0, storeCompressed: true },
        { name: qsTr("Fast"), format: "tar.zst", level: 2, dict: "", solid: false, testAfter: false, update: 0 },
        { name: qsTr("Auto (balanced)"), format: "7z", level: 3, dict: "", solid: false, testAfter: false, update: 0, auto: "Balanced" },
        { name: qsTr("Maximum compression"), format: "7z", level: 5, dict: "64 MB", solid: true, testAfter: true, update: 0, storeCompressed: false }
    ]
    function loadProfiles() {
        var s = JSON.parse(backendRef.settings())
        var list = [{ name: qsTr("Default"), format: s.defaultFormat || "7z", level: s.defaultLevel !== undefined ? s.defaultLevel : 3, dict: "", solid: false, testAfter: false, update: 0 }]
        list = list.concat(builtinProfiles)
        var user = s.profiles || []
        for (var i = 0; i < user.length; i++) list.push(Object.assign({ user: true }, user[i]))
        profiles = list
    }
    function formatAvailable(id) {
        for (var i = 0; i < formats.length; i++) if (formats[i].id === id) return formats[i].available
        return false
    }
    function applyProfile(p) {
        if (!p) return
        if (!fixedArchive && formatAvailable(p.format)) setFormat(p.format)
        method.currentIndex = p.level
        var di = p.dict ? dict.find(p.dict) : 0
        dict.currentIndex = di >= 0 ? di : 0
        solid.checked = !!p.solid
        testAfter.checked = !!p.testAfter
        update.currentIndex = p.update || 0
        storeCompressed.checked = p.storeCompressed !== false
        goalBox.currentIndex = p.auto ? ["Manual", "Fastest", "Balanced", "Smallest"].indexOf(p.auto) : 0
        autoApply()
    }
    // Auto: scan + sample the files, then set method, dictionary, solid and "store media" for the goal
    function autoPlan(goal, fmtId, items) {
        return JSON.parse(backendRef.autoPlan(JSON.stringify({ goal: goal, format: fmtId, baseDir: d.baseDir || "", items: items, excludes: excludes.text })) || "{}")
    }
    function autoApply() {
        autoReason.text = ""
        if (goalBox.currentIndex === 0 || !d.baseDir) return
        var items = filesArea.text.split("\n").map(function (s) { return s.trim() }).filter(function (s) { return s.length > 0 })
        var p = autoPlan(goalBox.currentText2, formatId, items)
        if (p.level === undefined) return
        method.currentIndex = p.level
        var di = p.dict ? dict.find(p.dict) : 0
        dict.currentIndex = di >= 0 ? di : 0
        solid.checked = p.solid
        storeCompressed.checked = p.storeCompressed
        autoReason.text = p.reason
    }
    function applyProfileByName(name) {
        for (var i = 0; i < profiles.length; i++) if (profiles[i].name === name) { profileBox.currentIndex = i; applyProfile(profiles[i]); return true }
        return false
    }
    function saveProfile(name) {
        var s = JSON.parse(backendRef.settings())
        var user = (s.profiles || []).filter(function (p) { return p.name !== name })
        user.push({ name: name, format: formatId, level: method.currentIndex, dict: dict.currentIndex > 0 ? dict.currentText : "", solid: solid.checked, testAfter: testAfter.checked, update: update.currentIndex, storeCompressed: storeCompressed.checked })
        backendRef.saveSettings(JSON.stringify({ profiles: user }))
        loadProfiles()
        applyProfileByName(name)
    }
    function deleteProfile(name) {
        var s = JSON.parse(backendRef.settings())
        backendRef.saveSettings(JSON.stringify({ profiles: (s.profiles || []).filter(function (p) { return p.name !== name }) }))
        loadProfiles()
        profileBox.currentIndex = 0
    }

    // The add spec for files dropped on the window with a drop profile: {name, profile (a
    // compression profile's name), dest (folder; "" = `here`)}. Archive named like in the dialog.
    function dropSpec(dp, paths, here) {
        formats = JSON.parse(backendRef.formats())
        loadProfiles()
        var p = profiles[0]
        for (var i = 0; i < profiles.length; i++) if (profiles[i].name === dp.profile) p = profiles[i]
        var d = JSON.parse(backendRef.addDefaults("[]", JSON.stringify(paths)))
        var f = formatAvailable(p.format) ? p.format : "7z"
        var info = {}
        for (i = 0; i < formats.length; i++) if (formats[i].id === f) info = formats[i]
        if (p.auto) {
            var ap = autoPlan(p.auto, f, d.items)
            if (ap.level !== undefined) p = { level: ap.level, dict: ap.dict, solid: ap.solid && !!info.solid, update: p.update, testAfter: p.testAfter, storeCompressed: ap.storeCompressed }
        }
        var name = d.archive.substring(d.archive.lastIndexOf("/") + 1)
        var dest = (dp.dest || "").trim() || here
        if (dest === "~" || dest.startsWith("~/")) dest = backendRef.homeDir() + dest.substring(1)
        while (dest.length > 1 && dest.endsWith("/")) dest = dest.substring(0, dest.length - 1)
        return {
            archive: (dest === "/" ? "" : dest) + "/" + stripKnownExt(name) + info.ext, format: f, level: p.level,
            dict: p.dict || "", update: p.update || 0, solid: !!p.solid && !!info.solid, testAfter: !!p.testAfter,
            storeCompressed: p.storeCompressed !== false, baseDir: d.baseDir, items: d.items, prefix: ""
        }
    }

    function extFor(id) {
        for (var i = 0; i < formats.length; i++) if (formats[i].id === id) return formats[i].ext
        return ""
    }
    function stripKnownExt(name) {
        var lower = name.toLowerCase()
        var exts = formats.map(function (f) { return f.ext }).sort(function (a, b) { return b.length - a.length })
        for (var i = 0; i < exts.length; i++) if (lower.endsWith(exts[i])) return name.substring(0, name.length - exts[i].length)
        return name
    }
    function setFormat(id) {
        formatId = id
        autoApply()
        if (!fixedArchive) archiveName.text = stripKnownExt(archiveName.text) + extFor(id)
    }

    function openWith(data) {
        d = data
        formats = JSON.parse(backendRef.formats())
        formatId = data.format || "7z"
        archiveName.text = data.archive || ""
        method.currentIndex = data.level !== undefined ? data.level : 3
        update.currentIndex = 0
        dict.currentIndex = 0
        goalBox.currentIndex = 0
        autoReason.text = ""
        volume.editText = ""
        password = data.password || ""
        encryptNames = false
        zipLegacy = false
        delAfter.checked = false
        solid.checked = false
        testAfter.checked = false
        storeCompressed.checked = true
        lock.checked = false
        recovery.checked = false
        filesArea.text = (data.items || []).join("\n")
        excludes.text = ""
        archTime.currentIndex = 0
        tabs.currentIndex = 0
        loadProfiles()
        profileBox.currentIndex = 0
        open()
        archiveName.forceActiveFocus()
    }

    function spec() {
        var items = filesArea.text.split("\n").map(function (s) { return s.trim() }).filter(function (s) { return s.length > 0 })
        return {
            archive: archiveName.text, format: formatId, level: method.currentIndex,
            dict: dict.currentIndex > 0 ? dict.currentText : "", update: update.currentIndex,
            deleteAfter: delAfter.checked, solid: solid.checked && fmt.solid, testAfter: testAfter.checked,
            lock: lock.checked && fmt.lock, recovery: recovery.checked && fmt.recovery,
            password: fmt.password ? password : "", encryptNames: encryptNames && fmt.encryptNames, zipLegacy: zipLegacy,
            volume: fmt.volumes ? volume.editText : "", excludes: excludes.text,
            baseDir: d.baseDir || "", items: items, prefix: d.prefix || "", archiveTime: archTime.currentIndex,
            storeCompressed: storeCompressed.checked && storeCompressed.enabled
        }
    }

    TabBar {
        id: tabs
        Layout.fillWidth: true
        TabButton { text: qsTr("General") }
        TabButton { text: qsTr("Advanced") }
        TabButton { text: qsTr("Files") }
    }

    StackLayout {
        currentIndex: tabs.currentIndex
        Layout.fillWidth: true
        Layout.fillHeight: true

        // ---- General ----
        ColumnLayout {
            spacing: 8
            RowLayout {
                Layout.fillWidth: true
                MnemonicLabel { label: qsTr("Pro&file"); buddy: profileBox }
                ComboBox {
                    id: profileBox
                    Layout.fillWidth: true
                    model: dlg.profiles
                    textRole: "name"
                    onActivated: (i) => dlg.applyProfile(dlg.profiles[i])
                }
                Button { text: qsTr("Save &as..."); onClicked: profileName.ask(qsTr("Save profile"), qsTr("Profile name:"), "", function (n) { if (n.trim().length) dlg.saveProfile(n.trim()) }) }
                Button {
                    text: qsTr("De&lete")
                    enabled: !!(dlg.profiles[profileBox.currentIndex] && dlg.profiles[profileBox.currentIndex].user)
                    onClicked: dlg.deleteProfile(dlg.profiles[profileBox.currentIndex].name)
                }
            }
            RowLayout {
                Layout.fillWidth: true
                MnemonicLabel { label: qsTr("&Goal"); buddy: goalBox }
                ComboBox {
                    id: goalBox
                    Layout.fillWidth: true
                    model: [qsTr("Manual"), qsTr("Fastest"), qsTr("Balanced"), qsTr("Smallest")]
                    // the goal names go to the backend untranslated
                    property string currentText2: ["Manual", "Fastest", "Balanced", "Smallest"][currentIndex]
                    onActivated: dlg.autoApply()
                }
            }
            Label {
                id: autoReason
                visible: text.length > 0 && goalBox.currentIndex > 0
                Layout.fillWidth: true
                wrapMode: Text.Wrap
                opacity: 0.8
            }
            Label { text: dlg.d.intoArchive ? "Add to archive" : "Archive name" }
            RowLayout {
                Layout.fillWidth: true
                TextField { id: archiveName; Layout.fillWidth: true; readOnly: dlg.d.intoArchive === true }
                Button { text: qsTr("B&rowse..."); enabled: !dlg.d.intoArchive; onClicked: saveAs.open() }
            }
            Label {
                visible: !!dlg.d.prefix
                text: "Inside the archive: " + (dlg.d.prefix || "") + "/"
                opacity: 0.7
            }
            RowLayout {
                Layout.fillWidth: true
                spacing: 16
                ColumnLayout {
                    Layout.alignment: Qt.AlignTop
                    Layout.fillWidth: true
                    GroupBox {
                        title: qsTr("Archive format")
                        Layout.fillWidth: true
                        enabled: !dlg.fixedArchive
                        GridLayout {
                            columns: 4
                            Repeater {
                                model: dlg.formats
                                delegate: RadioButton {
                                    required property var modelData
                                    text: modelData.label
                                    checked: dlg.formatId === modelData.id
                                    enabled: modelData.available
                                    onClicked: dlg.setFormat(modelData.id)
                                    ToolTip.visible: hovered && !modelData.available
                                    ToolTip.text: qsTr("This format is not available")
                                }
                            }
                        }
                    }
                    GridLayout {
                        columns: 2
                        Layout.fillWidth: true
                        MnemonicLabel { label: qsTr("Compression &method"); buddy: method }
                        ComboBox { id: method; Layout.fillWidth: true; onActivated: goalBox.currentIndex = 0; model: ["Store", "Fastest", "Fast", "Normal", "Good", "Best"] }
                        MnemonicLabel { label: qsTr("&Dictionary size"); buddy: dict }
                        ComboBox {
                            id: dict
                            onActivated: goalBox.currentIndex = 0
                            Layout.fillWidth: true
                            enabled: dlg.fmt.dict
                            model: ["Default", "256 KB", "1 MB", "4 MB", "16 MB", "32 MB", "64 MB", "128 MB", "256 MB", "512 MB", "1024 MB"]
                        }
                        MnemonicLabel { label: qsTr("Split to &volumes, size"); buddy: volume }
                        ComboBox {
                            id: volume
                            Layout.fillWidth: true
                            editable: true
                            enabled: dlg.fmt.volumes
                            model: ["", "1,457,664 - 3.5\"", "98,078k - ZIP-100", "650M - CD", "700M - CD", "4092M - FAT32", "4481M - DVD+R", "8128M - DVD+R DL", "23841M - BD-R"]
                        }
                        MnemonicLabel { label: qsTr("&Update mode"); buddy: update }
                        ComboBox {
                            id: update
                            Layout.fillWidth: true
                            model: ["Add and replace files", "Add and update files", "Fresh existing files only", "Synchronize archive contents"]
                        }
                    }
                }
                GroupBox {
                    title: qsTr("Archiving options")
                    Layout.alignment: Qt.AlignTop
                    ColumnLayout {
                        CheckBox { id: delAfter; text: qsTr("D&elete files after archiving") }
                        CheckBox { id: solid; onToggled: goalBox.currentIndex = 0; text: qsTr("Create so&lid archive"); enabled: dlg.fmt.solid }
                        CheckBox { id: recovery; text: qsTr("Add re&covery record"); enabled: dlg.fmt.recovery }
                        CheckBox { id: testAfter; text: qsTr("&Test archived files") }
                        CheckBox {
                            id: storeCompressed
                            text: qsTr("Store media and archives &without recompressing")
                            enabled: (dlg.formatId === "7z" || dlg.formatId === "zip") && method.currentIndex > 0 && volume.editText.trim() === ""
                            ToolTip.visible: hovered
                            ToolTip.delay: 600
                            ToolTip.text: qsTr("Photos, videos, music and archives hardly get smaller: storing them as they are saves a lot of time")
                        }
                        CheckBox { id: lock; text: qsTr("Loc&k archive"); enabled: dlg.fmt.lock }
                    }
                }
            }
            Item { Layout.fillHeight: true }
            RowLayout {
                Button {
                    text: qsTr("Set &password...")
                    icon.name: dlg.password.length ? "document-encrypt" : "document-decrypt"
                    enabled: dlg.fmt.password
                    onClicked: pwDialog.ask(dlg.password, dlg.encryptNames, dlg.zipLegacy, dlg.fmt.encryptNames, dlg.formatId === "zip")
                }
                Label {
                    text: dlg.password.length && dlg.fmt.password ? "Password set" + (dlg.encryptNames && dlg.fmt.encryptNames ? ", file names encrypted" : "") : ""
                    opacity: 0.7
                }
            }
        }

        // ---- Advanced ----
        ColumnLayout {
            spacing: 8
            GroupBox {
                title: qsTr("System")
                Layout.fillWidth: true
                ColumnLayout {
                    CheckBox { id: background; text: qsTr("&Background archiving (lower priority)") }
                }
            }
            GroupBox {
                title: qsTr("Archive time")
                Layout.fillWidth: true
                ColumnLayout {
                    id: archTime
                    property int currentIndex: 0
                    ButtonGroup { id: timeGroup }
                    RadioButton { text: qsTr("&Current time"); ButtonGroup.group: timeGroup; checked: archTime.currentIndex === 0; onClicked: archTime.currentIndex = 0 }
                    RadioButton { text: qsTr("&Newest file's time"); ButtonGroup.group: timeGroup; checked: archTime.currentIndex === 1; onClicked: archTime.currentIndex = 1 }
                    RadioButton { text: qsTr("&Keep the original time (adding to an existing archive)"); ButtonGroup.group: timeGroup; checked: archTime.currentIndex === 2; onClicked: archTime.currentIndex = 2 }
                }
            }
            GroupBox {
                title: qsTr("Default settings")
                Layout.fillWidth: true
                ColumnLayout {
                    Label { text: qsTr("Use the current archive format and compression method for new archives."); wrapMode: Text.Wrap; Layout.fillWidth: true }
                    Button {
                        text: qsTr("&Save as default")
                        onClicked: dlg.backendRef.saveSettings(JSON.stringify({ defaultFormat: dlg.formatId, defaultLevel: method.currentIndex }))
                    }
                }
            }
            Item { Layout.fillHeight: true }
        }

        // ---- Files ----
        ColumnLayout {
            spacing: 6
            Label { text: "Files to add (relative to " + (dlg.d.baseDir || "") + ")" }
            ScrollView {
                Layout.fillWidth: true
                Layout.fillHeight: true
                // the list can hold thousands of lines: do not let it set the window's minimum height
                Layout.preferredHeight: 120
                TextArea { id: filesArea; font.family: "monospace"; wrapMode: Text.NoWrap }
            }
            RowLayout {
                Button { text: qsTr("&Append files..."); onClicked: appendFiles.open() }
                Button { text: qsTr("Append &folder..."); onClicked: appendFolder.open() }
            }
            MnemonicLabel { label: qsTr("Files to e&xclude (masks separated by ;)"); buddy: excludes }
            TextField { id: excludes; Layout.fillWidth: true; placeholderText: qsTr("*.tmp; *.bak; .git") }
        }
    }

    buttons: [
        Button {
            text: qsTr("OK")
            highlighted: true
            onClicked: {
                var s = dlg.spec()
                if (!s.archive || s.items.length === 0) { tabs.currentIndex = s.archive ? 2 : 0; return }
                dlg.accept()
                dlg.backendRef.startAdd(JSON.stringify(s))
                if (background.checked) dlg.backendRef.setBackground(true)
            }
        },
        Button { text: qsTr("Cancel"); onClicked: dlg.close() }
    ]

    function relative(path) {
        var base = d.baseDir || ""
        if (base && path.indexOf(base + "/") === 0) return path.substring(base.length + 1)
        return path
    }
    function appendPaths(urls) {
        var paths = JSON.parse(backendRef.urlPaths(JSON.stringify(urls)))
        if (!d.baseDir && paths.length) {
            var p = paths[0]
            var copy = Object.assign({}, d)
            copy.baseDir = p.substring(0, p.lastIndexOf("/")) || "/"
            d = copy
        }
        var lines = filesArea.text.length ? filesArea.text.split("\n") : []
        for (var i = 0; i < paths.length; i++) lines.push(relative(paths[i]))
        filesArea.text = lines.join("\n")
    }

    FileDialog {
        id: appendFiles
        title: qsTr("Select files to add")
        fileMode: FileDialog.OpenFiles
        currentFolder: dlg.d.baseDir ? "file://" + dlg.d.baseDir : ""
        onAccepted: {
            var u = []
            for (var i = 0; i < selectedFiles.length; i++) u.push(selectedFiles[i].toString())
            dlg.appendPaths(u)
        }
    }
    FolderDialog {
        id: appendFolder
        title: qsTr("Select a folder to add")
        currentFolder: dlg.d.baseDir ? "file://" + dlg.d.baseDir : ""
        onAccepted: dlg.appendPaths([selectedFolder.toString()])
    }
    FileDialog {
        id: saveAs
        title: qsTr("Archive name")
        fileMode: FileDialog.SaveFile
        currentFolder: dlg.d.baseDir ? "file://" + dlg.d.baseDir : ""
        options: FileDialog.DontConfirmOverwrite
        onAccepted: {
            var p = JSON.parse(dlg.backendRef.urlPaths(JSON.stringify([selectedFile.toString()])))[0]
            archiveName.text = p
            var lower = p.toLowerCase()
            for (var i = 0; i < dlg.formats.length; i++) if (lower.endsWith(dlg.formats[i].ext) && dlg.formats[i].available) dlg.formatId = dlg.formats[i].id
        }
    }
    TextPrompt { id: profileName; transientParent: dlg }
    PasswordSetDialog {
        id: pwDialog
        transientParent: dlg
        onDone: (pw, names, legacy) => { dlg.password = pw; dlg.encryptNames = names; dlg.zipLegacy = legacy }
    }
}
