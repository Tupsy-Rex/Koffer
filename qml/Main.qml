import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import QtQuick.Dialogs
import org.kde.kirigami as Kirigami
import org.kde.kquickcontrolsaddons as KQuickAddons
import org.koffer.app

ApplicationWindow {
    id: root
    property bool headless: false
    property var startup: ({ mode: "browse" })
    property var lastExtract: ({})
    property var favorites: []
    readonly property var ownerWindow: headless ? null : root

    visible: !headless
    width: 960
    height: 640
    minimumWidth: 560
    minimumHeight: 360
    title: backend.title
    objectName: "kofferMain"
    // Frosted mode: the window paints a see-through tint and KWin blurs what is behind it.
    color: backend.translucent ? Qt.rgba(sys.window.r, sys.window.g, sys.window.b, 0.6) : sys.window
    // the blur request needs a real (shown) window, so repeat it once the window is visible
    onVisibleChanged: if (visible) backend.applyWindowEffects(root)

    KQuickAddons.Clipboard { id: clipboard }

    // Local paths on the clipboard: copied files, or lines of text that are absolute paths.
    function pastePaths() {
        if (clipboard.formats.indexOf("text/uri-list") >= 0) {
            var urls = clipboard.contentFormat("text/uri-list") || []
            var list = []
            for (var i = 0; i < urls.length; i++) {
                var u = urls[i].toString()
                if (u.startsWith("file://"))
                    list.push(u)
            }
            return root.parseOr(backend.urlPaths(JSON.stringify(list)), [])
        }
        var text = clipboard.contentFormat("text/plain") || ""
        return text.toString().split("\n").map(function (l) { return l.trim() }).filter(function (l) { return l.startsWith("/") })
    }

    SystemPalette { id: sys; colorGroup: SystemPalette.Active }

    Backend {
        id: backend
        onTranslucentChanged: backend.applyWindowEffects(root)
        onSelectNames: (names) => table.focusNames(JSON.parse(names))
        onError: (message) => messages.showText("Koffer", message, root.headless)
        onPasswordNeeded: (archive, wrong) => passwordDialog.ask(archive, wrong)
        onConflict: (info) => replaceDialog.ask(JSON.parse(info))
        onConfirmNeeded: (info) => {
            var c = JSON.parse(info)
            confirm.ask(c.title, c.lines.join("\n\n") + "\n\n" + qsTr("Extract anyway?"),
                        function () { backend.answerConfirm(true) }, function () { backend.answerConfirm(false) })
        }
        onTempModified: (info) => tempPrompt.ask(JSON.parse(info))
        onBusyChanged: {
            if (backend.busy) {
                root.jobStart = Date.now()
                progressDelay.restart()
            } else {
                progressDelay.stop()
                progressWin.close()
            }
        }
        onJobFinished: (kind, ok, message, data) => root.jobFinished(kind, ok, message, data)
    }

    Timer {
        id: progressDelay
        interval: 350
        // Plasma's job notification shows progress, time and Pause/Cancel: no extra window then
        onTriggered: if (backend.busy && !backend.trayCoversFocus()) progressWin.open()
    }
    Timer {
        // keeps the job notifications' time current, and starts them for quiet jobs
        interval: 1000
        repeat: true
        running: backend.busy
        onTriggered: backend.trayRefresh()
    }

    // ---------- helpers ----------

    function sel() { return JSON.stringify(table.targetNames()) }
    function selectedList() { return table.targetNames() }
    function parseOr(s, d) { try { return JSON.parse(s) } catch (e) { return d } }
    function finishHeadless() { if (root.headless) Qt.quit() }

    function doAdd() {
        var names = table.selectedNames()
        if (backend.inArchive) {
            addFilesPicker.open()
            return
        }
        if (names.length === 0) {
            messages.showText("Koffer", "Select the files and folders you want to add to an archive.", false)
            return
        }
        addDialog.openWith(parseOr(backend.addDefaults(JSON.stringify(names), "[]"), {}))
    }
    // ---- drop profiles: files dropped on a folder are packed in one step ----
    property var dropProfiles: []
    function loadDropProfiles() { dropProfiles = parseOr(backend.settings(), {}).dropProfiles || [] }
    function dropFiles(paths) {
        if (paths.length === 0) return
        loadDropProfiles()
        var how = parseOr(backend.settings(), {}).dropDefault || ""
        for (var i = 0; i < dropProfiles.length; i++) if (dropProfiles[i].name === how) return runDropProfile(dropProfiles[i], paths)
        if (how === "menu" && dropProfiles.length > 0) {
            dropMenu.paths = paths
            dropMenu.popup(table)
        } else addExternal(paths)
    }
    function runDropProfile(dp, paths) {
        backend.startAdd(JSON.stringify(addDialog.dropSpec(dp, paths, backend.location)))
    }
    Menu {
        id: dropMenu
        property var paths: []
        Instantiator {
            model: root.dropProfiles
            delegate: MenuItem {
                required property var modelData
                text: modelData.name
                icon.name: "archive-insert"
                onTriggered: root.runDropProfile(modelData, dropMenu.paths)
            }
            onObjectAdded: (index, object) => dropMenu.insertItem(index, object)
            onObjectRemoved: (index, object) => dropMenu.removeItem(object)
        }
        MenuSeparator {}
        MenuItem { text: qsTr("Add to archive..."); icon.name: "archive-insert"; onTriggered: root.addExternal(dropMenu.paths) }
        MenuItem { text: qsTr("Cancel"); icon.name: "dialog-cancel" }
    }

    function addExternal(paths) {
        if (paths.length === 0) return
        addDialog.openWith(parseOr(backend.addDefaults("[]", JSON.stringify(paths)), {}))
    }
    // Selected archives in folder mode (null + message when there are none).
    function selectedArchives() {
        var names = table.targetNames(), archives = []
        for (var i = 0; i < names.length; i++) if (backend.canOpenInside(names[i])) archives.push(names[i])
        if (archives.length === 0) {
            messages.showText("Koffer", qsTr("Select one or more archives to extract."), false)
            return null
        }
        return archives
    }
    // Smart Extract Here: one top-level item goes next to the archive, several get their own folder.
    function doExtractSmart() {
        var names = []
        if (!backend.inArchive) {
            names = selectedArchives()
            if (names === null) return
        }
        var sets = parseOr(backend.settings(), {})
        root.lastExtract = { openAfter: !!sets.openAfterExtract, deleteArchive: 0 }
        backend.startExtract(JSON.stringify(names), JSON.stringify({ dest: "", smart: true, update: 0, overwrite: sets.overwrite || 0, paths: 0, keepBroken: false, subfolders: false }))
    }
    function doExtract(confirm) {
        var names = backend.inArchive ? table.selectedNames() : selectedArchives()
        if (names === null) return
        var d = parseOr(backend.extractDefaults(JSON.stringify(names)), {})
        if (confirm) extractDialog.openFor(names, d)
        else {
            root.lastExtract = { openAfter: d.openAfter, deleteArchive: 0 }
            backend.startExtract(JSON.stringify(names), JSON.stringify({ dest: d.dest, update: 0, overwrite: d.overwrite || 0, paths: 0, keepBroken: d.keepBroken, subfolders: d.multiple && d.subfolders }))
        }
    }
    function doConvert() {
        if (backend.inArchive) {
            convertDialog.openFor([], qsTr("Convert the open archive"))
            return
        }
        var names = selectedArchives()
        if (names === null) return
        convertDialog.openFor(names, names.length === 1 ? names[0] : qsTr("%1 archives").arg(names.length))
    }
    function doDelete() {
        var names = table.targetNames()
        if (names.length === 0) return
        var what = names.length === 1 ? "\"" + names[0] + "\"" : names.length + " selected items"
        if (backend.inArchive) {
            confirm.ask("Delete files", "Do you want to delete " + what + " from the archive?\nThis cannot be undone.", function () { backend.startDelete(JSON.stringify(names)) })
        } else {
            var s = parseOr(backend.settings(), {})
            if (s.confirmDelete === false) backend.startDelete(JSON.stringify(names))
            else confirm.ask("Delete files", "Do you want to move " + what + " to the trash?", function () { backend.startDelete(JSON.stringify(names)) })
        }
    }
    function doView() {
        var n = table.currentName()
        var i = table.currentIndex
        if (i >= table.count || backend.rowIsUp(i) || backend.rowIsDir(i)) return
        backend.startView(n)
    }
    function activate(name) {
        var res = parseOr(backend.activate(name), {})
        if (res.action === "external") Qt.openUrlExternally(res.url)
    }
    function selectGroup(kind) {
        if (kind === "invert") { table.invertSelection(); return }
        textPrompt.ask(kind === "select" ? "Select group" : "Deselect group", "Mask:", "*.*", function (mask) {
            var names = parseOr(backend.matchMask(mask), [])
            table.addToSelection(names, kind === "select")
        })
    }
    function refreshFavorites() { root.favorites = parseOr(backend.settings(), {}).favorites || [] }

    property double jobStart: 0
    // Desktop notification for jobs that took a while, or finished while Koffer was not in front.
    function maybeNotify(kind, ok, message, data) {
        if (message === "cancelled") return
        if (Date.now() - root.jobStart < 5000 && root.active && !root.headless) return
        var d = parseOr(data, {})
        if (kind === "extract") {
            if (ok) backend.sendNotification(qsTr("Extraction finished"), qsTr("Extracted to %1").arg(d.dest || ""), "archive-extract", d.dest || "")
            else backend.sendNotification(qsTr("Extraction failed"), message, "dialog-error", "")
        } else if (kind === "add") {
            if (ok) backend.sendNotification(qsTr("Archive ready"), d.archive ? d.archive : qsTr("Files were added to the archive."), "archive-insert", d.archive || "")
            else backend.sendNotification(qsTr("Archiving failed"), message, "dialog-error", "")
        } else if (kind === "test") {
            backend.sendNotification(ok ? qsTr("Test finished") : qsTr("Test found errors"), message, ok ? "checkmark" : "dialog-error", "")
        } else if (kind === "delete" || kind === "rename" || kind === "repair") {
            if (!ok) backend.sendNotification(qsTr("Operation failed"), message, "dialog-error", "")
        }
    }

    function jobFinished(kind, ok, message, data) {
        progressWin.close()
        refreshUndo()
        if (backend.busy) progressDelay.restart() // the next queued job is already running
        maybeNotify(kind, ok, message, data)
        var cancelled = message === "cancelled"
        if (kind === "view") {
            if (ok) viewer.openFile(parseOr(data, {}))
        } else if (kind === "external") {
            if (ok) Qt.openUrlExternally(parseOr(data, {}).url)
        } else if (kind === "info") {
            if (ok) { infoDialog.show(parseOr(data, {})); return }
        } else if (kind === "protect") {
            if (ok) { messages.showText(qsTr("Recovery files"), message, root.headless); return }
        } else if (kind === "join") {
            if (ok) {
                var jd = parseOr(data, {})
                if (jd.created && jd.created.length) table.focusNames(jd.created.map(function (p) { return p.substring(p.lastIndexOf("/") + 1) }))
            }
        } else if (kind === "convert") {
            if (ok) {
                var cd = parseOr(data, {})
                if (cd.created && cd.created.length) table.focusNames(cd.created.map(function (p) { return p.substring(p.lastIndexOf("/") + 1) }))
            }
        } else if (kind === "compare") {
            if (ok) { compareDialog.show(parseOr(data, {})); return }
        } else if (kind === "checksums") {
            if (ok) { checksumDialog.show(parseOr(data, {})); return }
        } else if (kind === "verify") {
            if (message !== "cancelled") {
                var checks = parseOr(data, [])
                var lines = Array.isArray(checks) ? checks.map(function (c) { return (c.status === "ok" ? "OK        " : c.status === "missing" ? "MISSING   " : "MISMATCH  ") + c.name }) : []
                messages.showList(ok ? qsTr("Checksums verified") : qsTr("Diagnostic messages"), message, lines, root.headless)
                return
            }
        } else if (kind === "find") {
            findDialog.setResults(parseOr(data, []))
            return
        } else if (kind === "test") {
            if (!cancelled) {
                messages.showList(ok ? "Test archive" : "Diagnostic messages", message, parseOr(data, []), root.headless)
                return
            }
        } else if (kind === "extract") {
            var d = parseOr(data, {})
            if (ok) {
                if (root.lastExtract.openAfter && d.dest) Qt.openUrlExternally("file://" + d.dest)
                if (root.lastExtract.deleteArchive === 1 && d.archives && d.archives.length && !backend.inArchive) {
                    confirm.ask("Delete archive", "Extraction finished. Do you want to move the extracted archive(s) to the trash?\n" + d.archives.join("\n"),
                                function () { backend.trashPaths(JSON.stringify(d.archives)); root.finishHeadless() },
                                function () { root.finishHeadless() })
                    return
                }
            }
        } else if (kind === "open" && !ok && root.startup.mode === "browse" && !cancelled) {
            messages.showList("Diagnostic messages", message, [], false)
            return
        }
        if (!ok && !cancelled && kind !== "view" && kind !== "external") {
            var list = parseOr(data, [])
            messages.showList("Diagnostic messages", message, Array.isArray(list) ? list : [], root.headless)
            return
        }
        finishHeadless()
    }

    // ---------- actions ----------

    Action { id: actAdd; text: qsTr("&Add"); icon.name: "archive-insert"; shortcut: "Alt+A"; onTriggered: root.doAdd() }
    Action { id: actExtract; text: qsTr("&Extract To"); icon.name: "archive-extract"; shortcut: "Alt+E"; onTriggered: root.doExtract(true) }
    Action { id: actExtractSmart; text: qsTr("Extract &here (smart)"); icon.name: "archive-extract"; shortcut: "Alt+H"; onTriggered: root.doExtractSmart() }
    Action { id: actExtractNow; text: qsTr("Extract &without confirmation"); icon.name: "archive-extract"; shortcut: "Alt+W"; onTriggered: root.doExtract(false) }
    Action { id: actTest; text: qsTr("&Test"); icon.name: "checkmark"; shortcut: "Alt+T"; onTriggered: backend.startTest(root.sel()) }
    Action { id: actView; text: qsTr("&View"); icon.name: "document-preview"; shortcut: "Alt+V"; onTriggered: root.doView() }
    Action { id: actDelete; text: qsTr("&Delete"); icon.name: "edit-delete"; shortcut: "Del"; onTriggered: root.doDelete() }
    Action { id: actRename; text: qsTr("&Rename"); icon.name: "edit-rename"; shortcut: "F2"; onTriggered: table.startRename() }
    Action { id: actFind; text: qsTr("&Find"); icon.name: "edit-find"; shortcut: "F3"; onTriggered: findDialog.open() }
    Action { id: actWizard; text: qsTr("&Wizard"); icon.name: "tools-wizard"; shortcut: "Alt+Z"; onTriggered: root.startWizard() }
    // the Wizard starts from the selected files (when browsing folders) and the current folder
    function startWizard() {
        var sel = backend.inArchive ? [] : backend.fullPaths(root.sel()).split("\n").filter(function (p) { return p.length > 0 })
        wizard.start(sel, backend.inArchive ? "" : backend.location, root.parseOr(backend.currentArchive(), {}))
    }
    Action { id: actInfo; text: qsTr("&Info"); icon.name: "documentinfo"; shortcut: "Alt+I"; onTriggered: backend.startInfo(root.sel()) }
    Action { id: actRepair; text: qsTr("&Repair"); icon.name: "tools-report-bug"; shortcut: "Alt+R"; onTriggered: backend.startRepair(root.sel()) }
    Action {
        id: actOpenInside
        text: qsTr("&Open inside")
        icon.name: "archive-extract"
        shortcut: "Ctrl+PgDown"
        onTriggered: if (table.currentName() !== "" && table.currentName() !== "..") backend.openInside(table.currentName())
    }
    Action { id: actUp; text: qsTr("Up one level"); icon.name: "go-up"; shortcut: "Alt+Up"; onTriggered: backend.goUp() }
    Action { id: actBack; text: qsTr("&Back"); icon.name: "go-previous"; shortcut: StandardKey.Back; enabled: backend.canGoBack; onTriggered: backend.goBack() }
    Action { id: actForward; text: qsTr("&Forward"); icon.name: "go-next"; shortcut: StandardKey.Forward; enabled: backend.canGoForward; onTriggered: backend.goForward() }
    // the mouse's side buttons, anywhere in the window (nothing else takes them)
    TapHandler {
        acceptedButtons: Qt.BackButton | Qt.ForwardButton
        onTapped: (point, button) => button === Qt.BackButton ? actBack.trigger() : actForward.trigger()
    }
    Action { id: actRefresh; text: qsTr("&Refresh"); icon.name: "view-refresh"; shortcut: "F5"; onTriggered: backend.refresh() }
    Action { id: actOpen; text: qsTr("&Open archive..."); icon.name: "document-open"; shortcut: "Ctrl+O"; onTriggered: openArchivePicker.open() }
    Action { id: actPassword; text: qsTr("Set default &password..."); icon.name: "document-encrypt"; shortcut: "Ctrl+P"; onTriggered: defaultPassword.ask() }
    Action { id: actCopy; text: qsTr("&Copy files to clipboard"); icon.name: "edit-copy"; shortcut: "Ctrl+C"; onTriggered: backend.copyFiles(root.sel()) }
    Action { id: actCopyNames; text: qsTr("Copy full &names to clipboard"); shortcut: "Ctrl+Shift+C"; onTriggered: clipboard.content = backend.fullPaths(root.sel()) }
    Action { id: actPaste; text: qsTr("&Paste files from clipboard"); icon.name: "edit-paste"; shortcut: "Ctrl+V"; onTriggered: root.addExternal(root.pastePaths()) }
    Action { id: actSelectAll; text: qsTr("Select &all"); icon.name: "edit-select-all"; shortcut: "Ctrl+A"; onTriggered: table.selectAll() }
    Action { id: actNewFolder; text: qsTr("Create a new &folder"); icon.name: "folder-new"; shortcut: "F7"; enabled: !backend.inArchive; onTriggered: textPrompt.ask("Create a new folder", "Folder name:", "New folder", function (n) { backend.makeDir(backend.location, n) }) }
    Action { id: actQuit; text: qsTr("E&xit"); icon.name: "application-exit"; shortcut: "Ctrl+Q"; onTriggered: Qt.quit() }
    Action { id: actSettings; text: qsTr("&Settings..."); icon.name: "configure"; shortcut: "Ctrl+S"; onTriggered: settingsDialog.openSettings() }
    Action { id: actAddFav; text: qsTr("&Add to favorites..."); icon.name: "bookmark-new"; shortcut: "Ctrl+F"; onTriggered: favoritesDialog.addCurrent() }
    Action { id: actChecksums; text: qsTr("Calculate &checksums"); icon.name: "document-edit-sign"; shortcut: "Alt+K"; onTriggered: backend.startChecksums(root.sel()) }
    Action { id: actVerify; text: qsTr("&Verify checksum file..."); icon.name: "document-edit-verify"; onTriggered: verifyPicker.open() }
    Action { id: actCompareFolder; text: qsTr("Compare with &folder..."); icon.name: "kompare"; onTriggered: compareFolderPicker.open() }
    Action { id: actCompareArchive; text: qsTr("Compare with &archive..."); icon.name: "kompare"; onTriggered: compareArchivePicker.open() }
    Action {
        id: actProtect
        text: qsTr("&Protect with recovery files (PAR2)...")
        icon.name: "security-high"
        onTriggered: textPrompt.ask(qsTr("Protect with recovery files"), qsTr("Redundancy in percent (how much damage can be repaired):"), "10", function (v) {
            var n = parseInt(v)
            if (n > 0) backend.startProtect(root.sel(), n)
        })
    }
    Action {
        id: actComment
        text: qsTr("Add archive co&mment...")
        icon.name: "document-edit"
        shortcut: "Alt+M"
        onTriggered: {
            if (!backend.inArchive) messages.showText("Koffer", qsTr("Open a ZIP or RAR archive first."), false)
            else if (!backend.commentSupported()) messages.showText("Koffer", qsTr("This archive format cannot store a comment. ZIP and RAR archives can (RAR needs the 'rar' tool)."), false)
            else commentDialog.edit(backend.comment)
        }
    }
    Action { id: actJoin; text: qsTr("&Join volumes..."); icon.name: "merge"; onTriggered: backend.startJoin(root.sel()) }
    // ---------- tabs ----------
    readonly property var tabList: { try { return JSON.parse(backend.tabs) } catch (e) { return [] } }
    readonly property int activeTab: {
        for (var i = 0; i < tabList.length; i++) if (tabList[i].active) return i
        return 0
    }
    property var tabSelection: ({})
    function switchTab(i) {
        if (i < 0 || i >= tabList.length || i === activeTab) return
        var sel = Object.assign({}, tabSelection)
        sel[tabList[activeTab].id] = table.selectedNames()
        tabSelection = sel
        backend.switchTab(i)
        table.focusNames(tabSelection[tabList[i].id] || [])
    }
    Action { id: actNewTab; text: qsTr("New &tab"); icon.name: "tab-new"; shortcut: "Ctrl+T"; onTriggered: backend.newTab() }
    Action { id: actCloseTab; text: qsTr("&Close tab"); icon.name: "tab-close"; shortcut: "Ctrl+W"; enabled: root.tabList.length > 1; onTriggered: backend.closeTab(root.activeTab) }
    Shortcut { sequences: ["Ctrl+Tab", "Ctrl+PgDown"]; onActivated: root.switchTab((root.activeTab + 1) % Math.max(1, root.tabList.length)) }
    Shortcut { sequences: ["Ctrl+Shift+Tab", "Ctrl+PgUp"]; onActivated: root.switchTab((root.activeTab + root.tabList.length - 1) % Math.max(1, root.tabList.length)) }
    Action { id: actJobs; text: qsTr("&Jobs..."); icon.name: "view-process-system"; shortcut: "Ctrl+J"; onTriggered: jobsWindow.open() }
    Action { id: actConvert; text: qsTr("Con&vert archives..."); icon.name: "document-export"; shortcut: "Alt+Q"; onTriggered: root.doConvert() }
    ActionGroup { id: viewGroup; exclusive: true }
    Action { id: actViewDetails; text: qsTr("&Details"); shortcut: "Ctrl+1"; checkable: true; checked: table.viewMode === "details"; ActionGroup.group: viewGroup; onTriggered: root.setViewMode("details") }
    Action { id: actViewList; text: qsTr("&List"); shortcut: "Ctrl+2"; checkable: true; checked: table.viewMode === "list"; ActionGroup.group: viewGroup; onTriggered: root.setViewMode("list") }
    Action { id: actViewIcons; text: qsTr("&Icons"); shortcut: "Ctrl+3"; checkable: true; checked: table.viewMode === "icons"; ActionGroup.group: viewGroup; onTriggered: root.setViewMode("icons") }
    function setViewMode(m) {
        if (m !== "details") backend.collapseAll() // only the Details view shows the tree
        table.viewMode = m
        backend.saveSettings(JSON.stringify({ viewMode: m }))
        table.view().positionViewAtIndex(table.currentIndex, ListView.Contain)
    }
    Shortcut { sequence: "F9"; onActivated: root.previewOn = !root.previewOn }

    // ---------- menus ----------

    // The menus, made twice: for the menu button (KDE style, the default) and for the classic
    // menu bar (Options > Settings, or Ctrl+M).
    Component {
        id: fileMenu
            Menu {
                title: qsTr("&File")
                MenuItem { action: actOpen }
                Menu {
                    id: recentMenu
                    title: qsTr("&Recent archives")
                    icon.name: "document-open-recent"
                    onAboutToShow: root.recentList = root.parseOr(backend.recentArchives(), [])
                    Instantiator {
                        model: root.recentList
                        delegate: MenuItem {
                            required property var modelData
                            text: modelData.substring(modelData.lastIndexOf("/") + 1) + "  —  " + modelData.substring(0, modelData.lastIndexOf("/"))
                            icon.name: "package-x-generic"
                            onTriggered: backend.navigate(modelData)
                        }
                        onObjectAdded: (index, object) => recentMenu.insertItem(index, object)
                        onObjectRemoved: (index, object) => recentMenu.removeItem(object)
                    }
                    MenuSeparator {}
                    MenuItem { text: qsTr("&Clear list"); enabled: root.recentList.length > 0; onTriggered: { backend.clearRecent(); root.recentList = [] } }
                }
                MenuItem { action: actNewTab }
                MenuItem { action: actCloseTab }
                MenuItem { action: actPassword }
                MenuSeparator {}
                MenuItem { action: actCopy }
                MenuItem { action: actPaste }
                MenuItem { action: actCopyNames }
                MenuSeparator {}
                MenuItem { action: actSelectAll }
                MenuItem { text: qsTr("Select group\tGray +"); onTriggered: root.selectGroup("select") }
                MenuItem { text: qsTr("Deselect group\tGray -"); onTriggered: root.selectGroup("deselect") }
                MenuItem { text: qsTr("Invert selection\tGray *"); onTriggered: root.selectGroup("invert") }
                MenuSeparator {}
                MenuItem { action: actNewFolder }
                MenuSeparator {}
                MenuItem { action: actQuit }
            }
    }
    Component {
        id: commandsMenu
            Menu {
                title: qsTr("&Commands")
                onAboutToShow: root.refreshUndo()
                MenuItem { action: actUndo }
                MenuSeparator {}
                MenuItem { action: actAdd; text: qsTr("Add files to archive") }
                MenuItem { action: actExtract; text: qsTr("Extract to the specified folder") }
                MenuItem { action: actTest; text: qsTr("Test archived files") }
                MenuItem { action: actView; text: qsTr("View file") }
                MenuItem { action: actOpenInside; text: qsTr("Open file as archive") }
                MenuItem { action: actDelete; text: qsTr("Delete files") }
                MenuItem { action: actRename; text: qsTr("Rename file") }
                MenuSeparator {}
                MenuItem { action: actExtractNow }
                MenuItem { action: actExtractSmart }
                MenuItem { action: actInfo; text: qsTr("Show information") }
                MenuItem { action: actComment }
            }
    }
    Component {
        id: toolsMenu
            Menu {
                title: qsTr("Tool&s")
                MenuItem { action: actWizard }
                MenuItem { action: actFind; text: qsTr("Find files") }
                MenuItem { action: actRepair; text: qsTr("Repair archive") }
                MenuItem { action: actProtect }
                MenuSeparator {}
                MenuItem { action: actChecksums }
                MenuItem { action: actVerify }
                MenuSeparator {}
                MenuItem { action: actCompareFolder }
                MenuItem { action: actCompareArchive }
                MenuSeparator {}
                MenuItem { action: actConvert }
                MenuItem { action: actJoin }
                MenuSeparator {}
                MenuItem { action: actJobs }
            }
    }
    Component {
        id: favoritesMenu
            Menu {
                id: favMenu
                title: qsTr("Fav&orites")
                onAboutToShow: root.refreshFavorites()
                MenuItem { action: actAddFav }
                MenuItem { text: qsTr("&Organize favorites..."); onTriggered: favoritesDialog.openList() }
                MenuSeparator {}
                Instantiator {
                    model: root.favorites
                    delegate: MenuItem {
                        required property var modelData
                        text: modelData.name
                        icon.name: modelData.path.indexOf(".") > 0 && backend.isArchiveName(modelData.path) ? "package-x-generic" : "folder"
                        onTriggered: backend.navigate(modelData.path)
                    }
                    onObjectAdded: (index, object) => favMenu.insertItem(index + 3, object)
                    onObjectRemoved: (index, object) => favMenu.removeItem(object)
                }
            }
    }
    Component {
        id: optionsMenu
            Menu {
                title: qsTr("O&ptions")
                MenuItem { action: actSettings }
                MenuItem { action: actMenuBar }
                MenuSeparator {}
                MenuItem { text: qsTr("Show &hidden files"); checkable: true; checked: backend.showHidden; onTriggered: backend.toggleHidden() }
                Menu {
                    title: qsTr("&View")
                    MenuItem { action: actViewDetails }
                    MenuItem { action: actViewList }
                    MenuItem { action: actViewIcons }
                }
                MenuItem { text: qsTr("&Preview pane") + "\tF9"; checkable: true; checked: root.previewOn; onTriggered: root.previewOn = !root.previewOn }
                MenuItem { text: qsTr("&Flat folders view"); checkable: true; checked: backend.flatView; onTriggered: backend.toggleFlat() }
                MenuSeparator {}
                MenuItem { action: actRefresh }
            }
    }
    Component {
        id: helpMenu
            Menu {
                title: qsTr("&Help")
                MenuItem { text: qsTr("&User guide") + "\tF1"; icon.name: "help-contents"; onTriggered: guideWindow.open() }
                MenuItem { text: qsTr("Show &log"); icon.name: "text-x-log"; onTriggered: viewer.openFile({ path: backend.logPath(), name: "koffer.log" }) }
                MenuItem { text: qsTr("&Keyboard shortcuts"); icon.name: "help-keybord-shortcuts"; onTriggered: messages.showText("Keyboard shortcuts", root.shortcutHelp, false) }
                MenuItem { text: qsTr("&About Koffer"); icon.name: "help-about"; onTriggered: messages.showText(qsTr("About Koffer"), "Koffer " + backend.version() + "\n\nArchive manager for KDE Plasma, written in Rust with Qt Quick.\n\n7z, ZIP, RAR (extract), TAR, TAR.GZ, TAR.BZ2, TAR.XZ, TAR.ZST and everything else 7-Zip can read.\nCreating RAR archives needs the 'rar' command line tool.", false) }
            }
    }
    readonly property var menuComponents: [fileMenu, commandsMenu, toolsMenu, favoritesMenu, optionsMenu, helpMenu]
    property bool classicMenu: false
    property real savedWidth: 0 // self-test
    function setClassicMenu(on) {
        root.classicMenu = on
        actMenuBar.checked = on
        backend.saveSettings(JSON.stringify({ classicMenu: on }))
    }
    Action { id: actMenuBar; text: qsTr("Show &menu bar"); icon.name: "show-menu"; shortcut: "Ctrl+M"; checkable: true; onTriggered: root.setClassicMenu(checked) }

    menuBar: MenuBar {
        id: classicBar
        visible: root.classicMenu
        background.opacity: backend.translucent ? 0 : 1
        Component.onCompleted: root.menuComponents.forEach(function (c) { classicBar.addMenu(c.createObject(classicBar)) })
    }
    Menu {
        id: hamburgerMenu
        Component.onCompleted: {
            root.menuComponents.forEach(function (c) { hamburgerMenu.addMenu(c.createObject(hamburgerMenu)) })
            hamburgerMenu.addItem(Qt.createQmlObject("import QtQuick.Controls; MenuSeparator {}", hamburgerMenu))
            hamburgerMenu.addAction(actMenuBar)
        }
    }

    property var recentList: []
    property var undoInfo: ({})
    function refreshUndo() { root.undoInfo = root.parseOr(backend.undoInfo(), {}) }
    Action {
        id: actUndo
        text: root.undoInfo.label ? qsTr("&Undo: %1").arg(root.undoInfo.label) : qsTr("&Undo")
        icon.name: "edit-undo"
        shortcut: "Ctrl+Z"
        enabled: !!root.undoInfo.label
        onTriggered: confirm.ask(qsTr("Undo"),
                                 qsTr("Undo \"%1\"?\n\n%2 is put back exactly as it was before that change.").arg(root.undoInfo.label).arg(root.undoInfo.archive),
                                 function () { backend.startUndo() })
    }
    Timer {
        id: exitTimer
        interval: root.startup.exitAfterMs || 0
        onTriggered: {
            if (root.startup.scrollEnd === "key") table.setCurrent(table.count - 1, 0)
            else if (root.startup.scrollEnd) { // as far down as the mouse wheel goes
                var v = table.view()
                v.contentY = v.originY + v.contentHeight + v.bottomMargin - v.height
            }
            var grabbing = root.startup.screenshot
                && mainSplit.grabToImage(function (r) { r.saveToFile(root.startup.screenshot); Qt.quit() })
            if (!grabbing) Qt.quit()
        }
    }
    Connections {
        target: Qt.application
        // remember open tabs for "restore session" (normal windowed use only)
        function onAboutToQuit() { if (root.startup.mode === "browse" && !root.headless) backend.saveSession() }
    }

    readonly property string shortcutHelp: "Alt+A\tAdd files to archive\nAlt+E\tExtract to the specified folder\nAlt+W\tExtract without confirmation\nAlt+T\tTest archived files\nAlt+V\tView file\nDel\tDelete files\nF2\tRename\nF3\tFind files\nAlt+I\tShow information\nAlt+R\tRepair archive\nAlt+Z\tWizard\nEnter\tOpen folder / archive / file\nBackspace\tUp one level\nAlt+Left / Alt+Right\tBack / forward (also the mouse's side buttons)\nInsert\tSelect and move down\nSpace\tToggle selection\nGray + / - / *\tSelect / deselect / invert group\nCtrl+A\tSelect all\nCtrl+C / Ctrl+V\tCopy / paste files\nCtrl+O\tOpen archive\nCtrl+P\tSet default password\nCtrl+F\tAdd to favorites\nCtrl+S\tSettings\nCtrl+M\tShow or hide the menu bar\nF5\tRefresh\nF7\tCreate a new folder"

    // ---------- toolbar + address bar ----------

    header: ColumnLayout {
        spacing: 0
        ToolBar {
            Layout.fillWidth: true
            background.opacity: backend.translucent ? 0 : 1
            RowLayout {
                width: parent.width
                spacing: 2
                Repeater {
                    model: [actAdd, actExtract, actTest, actView, actDelete, actFind, actWizard, actInfo, actRepair]
                    delegate: ToolButton {
                        required property var modelData
                        action: modelData
                        text: modelData.text.replace("&", "")
                        display: AbstractButton.TextUnderIcon
                        icon.width: 32
                        icon.height: 32
                        Layout.preferredWidth: Math.max(implicitWidth, 64)
                        focusPolicy: Qt.NoFocus
                        ToolTip.visible: hovered
                        ToolTip.delay: 700
                        ToolTip.text: modelData.text.replace("&", "") + "  (" + modelData.shortcut + ")"
                    }
                }
                Item { Layout.fillWidth: true }
                ToolButton {
                    id: hamburgerButton
                    objectName: "hamburger"
                    visible: !root.classicMenu
                    icon.name: "application-menu"
                    icon.width: 22
                    icon.height: 22
                    Layout.alignment: Qt.AlignVCenter
                    focusPolicy: Qt.NoFocus
                    down: hamburgerMenu.visible
                    onPressed: hamburgerMenu.visible ? hamburgerMenu.close() : hamburgerMenu.popup(hamburgerButton, hamburgerButton.width - hamburgerMenu.width, hamburgerButton.height)
                    ToolTip.visible: hovered && !hamburgerMenu.visible
                    ToolTip.text: qsTr("Menu")
                }
            }
        }
        // Tab strip (plain TabButtons; the style's TabBar dislikes being emptied while repopulating)
        Flickable {
            id: tabStrip
            Layout.fillWidth: true
            Layout.leftMargin: 4
            implicitHeight: tabRow.implicitHeight
            visible: root.tabList.length > 1
            contentWidth: tabRow.implicitWidth
            clip: true
            boundsBehavior: Flickable.StopAtBounds
            Row {
                id: tabRow
                Repeater {
                    model: root.tabList
                    delegate: TabButton {
                        required property var modelData
                        required property int index
                        width: Math.min(240, Math.max(120, implicitWidth))
                        checked: modelData.active
                        checkable: false
                        onClicked: root.switchTab(index)
                    contentItem: RowLayout {
                        spacing: 4
                        Label { text: modelData.title; elide: Text.ElideMiddle; Layout.fillWidth: true; horizontalAlignment: Text.AlignHCenter }
                        ToolButton {
                            icon.name: "tab-close"
                            icon.width: 12
                            icon.height: 12
                            implicitWidth: 20
                            implicitHeight: 20
                            focusPolicy: Qt.NoFocus
                            onClicked: backend.closeTab(index)
                        }
                    }
                }
            }
        }
        }
        RowLayout {
            Layout.fillWidth: true
            Layout.margins: 4
            spacing: 4
            ToolButton {
                action: actBack
                display: AbstractButton.IconOnly
                focusPolicy: Qt.NoFocus
                ToolTip.visible: hovered
                ToolTip.text: qsTr("Back (Alt+Left)")
            }
            ToolButton {
                action: actForward
                display: AbstractButton.IconOnly
                focusPolicy: Qt.NoFocus
                ToolTip.visible: hovered
                ToolTip.text: qsTr("Forward (Alt+Right)")
            }
            ToolButton {
                action: actUp
                display: AbstractButton.IconOnly
                focusPolicy: Qt.NoFocus
                ToolTip.visible: hovered
                ToolTip.text: qsTr("Up one level (Backspace)")
            }
            Kirigami.Icon {
                source: backend.inArchive ? "package-x-generic" : "folder"
                implicitWidth: 20
                implicitHeight: 20
            }
            ComboBox {
                id: address
                Layout.fillWidth: true
                editable: true
                textRole: "label"
                property var choices: []
                model: choices
                onPressedChanged: if (pressed) choices = root.parseOr(backend.pathChoices(), [])
                Component.onCompleted: editText = backend.location
                Connections {
                    target: backend
                    function onLocationChanged() { address.editText = backend.location }
                }
                onAccepted: backend.navigate(editText)
                onActivated: (i) => { if (choices[i]) backend.navigate(choices[i].path) }
                delegate: ItemDelegate {
                    required property var modelData
                    required property int index
                    width: address.width
                    text: modelData.label
                    icon.name: modelData.icon
                    leftPadding: 8 + (modelData.depth || 0) * 12
                    highlighted: address.highlightedIndex === index
                }
            }
            TextField {
                id: filterField
                Layout.preferredWidth: 200
                placeholderText: qsTr("Filter (/)")
                text: backend.filter
                selectByMouse: true
                onTextEdited: filterDelay.restart()
                onAccepted: { filterDelay.stop(); backend.applyFilter(text); table.forceActiveFocus() }
                Keys.onEscapePressed: { text = ""; backend.applyFilter(""); table.forceActiveFocus() }
                Keys.onDownPressed: table.forceActiveFocus()
                Timer { id: filterDelay; interval: 150; onTriggered: backend.applyFilter(filterField.text) }
                ToolTip.visible: hovered && !activeFocus
                ToolTip.delay: 700
                ToolTip.text: qsTr("Show only matching names. Plain text matches anywhere; * and ? are wildcards. Esc clears.")
            }
        }
    }

    // ---------- file list (+ comment panel) ----------

    SplitView {
        id: mainSplit
        anchors.fill: parent
        orientation: Qt.Horizontal
        FileTable {
            id: table
            SplitView.fillWidth: true
            bottomInset: statusBox.height + table.hBarHeight
            bgAlpha: backend.translucent ? 0.35 : 1
            model: backend
            count: backend.count
            inArchive: backend.inArchive
            sortColumn: backend.sortColumn
            sortAscending: backend.sortAscending
            focus: true
            onActivated: (name) => root.activate(name)
            onSortRequested: (c) => backend.setSort(c)
            onRenameRequested: (o, n) => backend.startRename(o, n)
            onGroupKey: (k) => root.selectGroup(k)
            onFilterKey: { filterField.forceActiveFocus(); filterField.selectAll() }
            onContextMenuRequested: (x, y) => contextMenu.popup(table, x, y)
            onExpandToggled: (name) => {
                // the model is rebuilt: keep the scroll position and the current row where they were
                var y = table.view().contentY
                var cur = table.currentIndex
                backend.toggleExpand(name)
                table.view().contentY = y
                table.currentIndex = Math.min(cur, table.count - 1) // the selection is kept by name
            }
            onDragOutRequested: table.beginDrag(root.parseOr(backend.dragData(JSON.stringify(table.targetNames())), {}), table.targetNames())
            onMoveRequested: (names, target) => backend.startMove(JSON.stringify(names), target)
            onFilesDropped: (urls) => {
                var paths = root.parseOr(backend.urlPaths(JSON.stringify(urls)), [])
                if (!backend.inArchive && paths.length === 1 && backend.isArchiveName(paths[0])) backend.navigate(paths[0])
                else if (backend.inArchive) root.addExternal(paths)
                else root.dropFiles(paths)
            }
        }
        // Preview pane (F9) and archive comment
        Pane {
            id: sidePane
            visible: root.previewOn || backend.comment.length > 0
            SplitView.preferredWidth: 300
            SplitView.minimumWidth: 180
            padding: 8
            ColumnLayout {
                anchors.fill: parent
                spacing: 8
                ColumnLayout {
                    visible: root.previewOn
                    Layout.fillWidth: true
                    Layout.fillHeight: true
                    spacing: 6
                    Label {
                        Layout.fillWidth: true
                        text: root.previewInfo.name || qsTr("No file selected")
                        font.bold: true
                        elide: Text.ElideMiddle
                    }
                    Item {
                        Layout.fillWidth: true
                        Layout.fillHeight: true
                        Image {
                            anchors.fill: parent
                            visible: root.previewInfo.kind === "image"
                            source: root.previewInfo.kind === "image" ? root.previewInfo.url : ""
                            fillMode: Image.PreserveAspectFit
                            asynchronous: true
                            sourceSize.width: 1024
                        }
                        ScrollView {
                            anchors.fill: parent
                            visible: root.previewInfo.kind === "text"
                            TextArea {
                                readOnly: true
                                wrapMode: Text.Wrap
                                text: root.previewInfo.kind === "text" ? root.previewInfo.text : ""
                                font.family: "monospace"
                            }
                        }
                        ColumnLayout {
                            anchors.centerIn: parent
                            width: parent.width
                            visible: root.previewInfo.kind === "info" || root.previewInfo.kind === undefined
                            spacing: 6
                            Kirigami.Icon {
                                Layout.alignment: Qt.AlignHCenter
                                source: root.previewInfo.icon || "unknown"
                                implicitWidth: 64
                                implicitHeight: 64
                                visible: !!root.previewInfo.name
                            }
                            Label { Layout.alignment: Qt.AlignHCenter; text: root.previewInfo.type || ""; opacity: 0.8 }
                            Label { Layout.alignment: Qt.AlignHCenter; text: root.previewInfo.note || ""; opacity: 0.7; wrapMode: Text.Wrap; Layout.fillWidth: true; horizontalAlignment: Text.AlignHCenter }
                        }
                    }
                    Label {
                        Layout.fillWidth: true
                        visible: !!root.previewInfo.name && !root.previewInfo.isDir
                        text: (root.previewInfo.size ? root.previewInfo.size + qsTr(" bytes") : "") + (root.previewInfo.modified ? "  ·  " + root.previewInfo.modified : "")
                        opacity: 0.7
                        elide: Text.ElideRight
                    }
                }
                GroupBox {
                    visible: backend.comment.length > 0
                    title: qsTr("Comment")
                    Layout.fillWidth: true
                    Layout.fillHeight: !root.previewOn
                    Layout.preferredHeight: root.previewOn ? 120 : -1
                    ScrollView {
                        anchors.fill: parent
                        TextArea {
                            readOnly: true
                            wrapMode: Text.Wrap
                            text: backend.comment
                            font.family: "monospace"
                        }
                    }
                }
            }
        }
    }

    // ---------- preview plumbing ----------
    property bool previewOn: false
    property var previewInfo: ({})
    function refreshPreview() {
        if (!root.previewOn) return
        var i = table.currentIndex
        if (i >= table.count || backend.rowIsUp(i)) { root.previewInfo = ({}); return }
        backend.requestPreview(backend.rowName(i))
    }
    Timer { id: previewDelay; interval: 150; onTriggered: root.refreshPreview() }
    Connections {
        target: table
        function onCurrentIndexChanged() { if (root.previewOn) previewDelay.restart() }
    }
    Connections {
        target: backend
        function onCountChanged() { if (root.previewOn) previewDelay.restart() }
        function onLocationChanged() { if (root.previewOn) previewDelay.restart() }
        function onPreviewReady(info) { root.previewInfo = root.parseOr(info, {}) }
    }
    onPreviewOnChanged: {
        backend.saveSettings(JSON.stringify({ previewPane: root.previewOn }))
        if (root.previewOn) refreshPreview()
    }

    // Status, like Dolphin: a small box in the bottom-left corner of the file list, as wide as its text.
    Rectangle {
        id: statusBox
        parent: table
        z: 10
        anchors.left: parent.left
        anchors.bottom: parent.bottom
        // above the horizontal scrollbar when the columns are wider than the window
        anchors.bottomMargin: table.hBarHeight
        width: statusRow.implicitWidth + 16
        height: statusRow.implicitHeight + 12
        color: Qt.rgba(sys.window.r, sys.window.g, sys.window.b, backend.translucent ? 0.85 : 1)
        border.color: Qt.rgba(sys.text.r, sys.text.g, sys.text.b, 0.2)
        radius: 3
        // square off the corners that touch the window edges
        Rectangle { anchors.left: parent.left; anchors.bottom: parent.bottom; width: parent.radius; height: parent.height; color: parent.color }
        Rectangle { anchors.left: parent.left; anchors.bottom: parent.bottom; width: parent.width; height: parent.radius; color: parent.color }
        RowLayout {
            id: statusRow
            anchors.centerIn: parent
            spacing: 4
            ToolButton {
                icon.name: backend.hasPassword ? "document-encrypt" : "document-decrypt"
                icon.width: 16
                icon.height: 16
                icon.color: backend.hasPassword ? Kirigami.Theme.negativeTextColor : sys.text
                padding: 0
                implicitWidth: 18
                implicitHeight: 18
                display: AbstractButton.IconOnly
                focusPolicy: Qt.NoFocus
                flat: true
                onClicked: defaultPassword.ask()
                ToolTip.visible: hovered
                ToolTip.text: backend.hasPassword ? "A password is set. Click to change it." : "Set default password (Ctrl+P)"
            }
            // the selection when there is one, otherwise the folder totals
            Label {
                id: statusText
                Layout.maximumWidth: table.width * 0.8
                elide: Text.ElideMiddle
                text: table.selCount > 0 ? backend.selectionText(JSON.stringify(table.selectedNames())) : backend.totalText
            }
            ToolButton {
                visible: root.jobCount > 1
                text: qsTr("%1 jobs").arg(root.jobCount)
                font.pointSize: statusText.font.pointSize
                padding: 0
                implicitHeight: 18
                flat: true
                focusPolicy: Qt.NoFocus
                onClicked: jobsWindow.open()
            }
        }
    }

    Menu {
        id: contextMenu
        MenuItem { action: actView; text: qsTr("View file") }
        MenuItem {
            // disk images, installers, packages and documents are archives inside
            action: actOpenInside
            visible: !table.dirAt(table.currentIndex) && backend.canOpenInside(table.currentName())
            height: visible ? implicitHeight : 0
        }
        MenuItem { action: actDelete; text: backend.inArchive ? "Delete files" : "Move to trash" }
        MenuItem { action: actRename; text: qsTr("Rename") }
        MenuSeparator {}
        MenuItem { action: actAdd; text: qsTr("Add files to archive...") }
        MenuItem { action: actExtract; text: qsTr("Extract to the specified folder...") }
        MenuItem { action: actExtractNow }
        MenuItem { action: actTest; text: qsTr("Test archived files") }
        MenuSeparator {}
        MenuItem { action: actCopy }
        MenuItem { action: actCopyNames }
        MenuItem { action: actNewFolder }
        MenuSeparator {}
        MenuItem { action: actInfo; text: qsTr("Show information") }
        MenuItem { action: actSelectAll }
    }

    // ---------- pickers ----------

    FileDialog {
        id: openArchivePicker
        title: qsTr("Open archive")
        nameFilters: ["Archives (*.7z *.zip *.rar *.tar *.gz *.tgz *.bz2 *.tbz2 *.xz *.txz *.zst *.tzst *.cab *.iso *.jar *.wim *.cpio *.arj *.lzh *.001)", "All files (*)"]
        onAccepted: backend.navigate(selectedFile.toString())
    }
    FolderDialog {
        id: compareFolderPicker
        title: qsTr("Compare with folder")
        onAccepted: backend.startCompare(root.sel(), selectedFolder.toString())
    }
    FileDialog {
        id: compareArchivePicker
        title: qsTr("Compare with archive")
        nameFilters: openArchivePicker.nameFilters
        onAccepted: backend.startCompare(root.sel(), selectedFile.toString())
    }
    FileDialog {
        id: verifyPicker
        title: qsTr("Verify checksum file")
        nameFilters: [qsTr("Checksum files") + " (*.sha256 *.b3 *.blake3 SHA256SUMS B3SUMS *SUMS)", qsTr("All files") + " (*)"]
        onAccepted: backend.startVerify(selectedFile.toString())
    }
    FileDialog {
        id: addFilesPicker
        title: qsTr("Select files to add")
        fileMode: FileDialog.OpenFiles
        currentFolder: "file://" + root.parseOr(backend.settings(), {}).lastDir
        onAccepted: {
            var u = []
            for (var i = 0; i < selectedFiles.length; i++) u.push(selectedFiles[i].toString())
            root.addExternal(root.parseOr(backend.urlPaths(JSON.stringify(u)), []))
        }
    }

    // ---------- dialogs ----------

    AddDialog { id: addDialog; transientParent: root.ownerWindow; backendRef: backend; onRejected: root.finishHeadless() }
    ExtractDialog {
        id: extractDialog
        transientParent: root.ownerWindow
        backendRef: backend
        onRejected: root.finishHeadless()
        onStartRequested: (names, opts) => {
            root.lastExtract = opts
            backend.startExtract(JSON.stringify(names), JSON.stringify(opts))
        }
    }
    ProgressWindow { id: progressWin; transientParent: root.ownerWindow; backendRef: backend; mainWindow: root }
    PasswordDialog { id: passwordDialog; transientParent: null; backendRef: backend }
    ReplaceDialog { id: replaceDialog; transientParent: null; backendRef: backend }
    InfoDialog { id: infoDialog; transientParent: root.ownerWindow; onRejected: root.finishHeadless() }
    ChecksumDialog { id: checksumDialog; backendRef: backend }
    CompareDialog { id: compareDialog }
    JobsWindow { id: jobsWindow; backendRef: backend }
    GuideWindow { id: guideWindow; backendRef: backend }
    Shortcut { sequence: "F1"; onActivated: guideWindow.open() }
    readonly property int jobCount: { try { return JSON.parse(backend.jobs).length } catch (e) { return 0 } }
    ConvertDialog {
        id: convertDialog
        transientParent: root.ownerWindow
        backendRef: backend
        onStartRequested: (names, spec) => backend.startConvert(JSON.stringify(names), JSON.stringify(spec))
    }
    FindDialog { id: findDialog; transientParent: root.ownerWindow; backendRef: backend }
    ViewerWindow { id: viewer; backendRef: backend }
    WizardDialog {
        id: wizard
        transientParent: root.ownerWindow
        backendRef: backend
        onExtractArchive: (path, dest) => {
            // path "": the archive Koffer has open, all of it
            var names = []
            if (path) {
                backend.navigate(path.substring(0, path.lastIndexOf("/")) || "/")
                names = [path.substring(path.lastIndexOf("/") + 1)]
            }
            // the saved choices for existing files and the like, into the folder picked in the wizard
            var d = root.parseOr(backend.extractDefaults(JSON.stringify(names)), {})
            var opts = { dest: dest, update: d.update || 0, overwrite: d.overwrite || 0, paths: 0, keepBroken: !!d.keepBroken, openAfter: !!d.openAfter, subfolders: false, whole: !path }
            root.lastExtract = opts
            backend.startExtract(JSON.stringify(names), JSON.stringify(opts))
        }
        onCreateArchive: (paths, archive) => {
            var d = root.parseOr(backend.addDefaults("[]", JSON.stringify(paths)), {})
            if (archive) { d.archive = archive; d.existing = true }
            addDialog.openWith(d)
        }
    }
    SettingsDialog {
        id: settingsDialog
        transientParent: root.ownerWindow
        backendRef: backend
        addDialogRef: addDialog
        onAcceptedSignal: {
            root.classicMenu = root.parseOr(backend.settings(), {}).classicMenu === true
            actMenuBar.checked = root.classicMenu
        }
    }
    MessagesDialog { id: messages; transientParent: root.ownerWindow; onClosedForQuit: root.finishHeadless() }
    FavoritesDialog { id: favoritesDialog; transientParent: root.ownerWindow; backendRef: backend; onChanged: root.refreshFavorites() }
    TextPrompt { id: textPrompt; transientParent: root.ownerWindow }

    TextPrompt {
        id: defaultPassword
        transientParent: root.ownerWindow
        function ask() {
            askPassword("Default password", "Password used for all archives in this session (leave empty to clear):", function (pw) { backend.setDefaultPassword(pw) })
        }
    }

    DialogWindow {
        id: confirm
        transientParent: root.ownerWindow
        title: qsTr("Koffer")
        width: 420
        property var onYes: null
        property var onNo: null
        function ask(t, text, yes, no) {
            title = t
            msg.text = text
            onYes = yes
            onNo = no || null
            open()
        }
        onRejected: if (onNo) onNo()
        RowLayout {
            spacing: 12
            Kirigami.Icon { source: "dialog-question"; implicitWidth: 48; implicitHeight: 48; Layout.alignment: Qt.AlignTop }
            Label { id: msg; Layout.fillWidth: true; wrapMode: Text.Wrap }
        }
        buttons: [
            Button { text: qsTr("&Yes"); highlighted: true; onClicked: { var f = confirm.onYes; confirm.accept(); if (f) f() } },
            Button { text: qsTr("&No"); onClicked: confirm.close() }
        ]
    }

    DialogWindow {
        id: commentDialog
        transientParent: root.ownerWindow
        title: qsTr("Archive comment")
        width: 520
        height: 360
        function edit(text) {
            commentArea.text = text
            open()
            commentArea.forceActiveFocus()
        }
        Label { text: qsTr("Comment (leave empty to remove it)") }
        ScrollView {
            Layout.fillWidth: true
            Layout.fillHeight: true
            TextArea { id: commentArea; font.family: "monospace"; wrapMode: Text.NoWrap }
        }
        buttons: [
            Button { text: qsTr("OK"); highlighted: true; onClicked: { commentDialog.accept(); backend.startSetComment(commentArea.text) } },
            Button { text: qsTr("Cancel"); onClicked: commentDialog.close() }
        ]
    }

    DialogWindow {
        id: tempPrompt
        transientParent: root.ownerWindow
        title: qsTr("File modified")
        width: 440
        property var info: ({})
        function ask(i) {
            info = i
            open()
        }
        Label {
            Layout.fillWidth: true
            wrapMode: Text.Wrap
            text: "\"" + tempPrompt.info.name + "\" was modified.\nDo you want to update it in the archive " + tempPrompt.info.archive + "?"
        }
        buttons: [
            Button { text: qsTr("&Update"); highlighted: true; onClicked: { tempPrompt.accept(); backend.updateTemp(JSON.stringify(tempPrompt.info)) } },
            Button { text: qsTr("&No"); onClicked: tempPrompt.close() }
        ]
    }

    // ---------- startup / command line ----------

    Component.onCompleted: {
        backend.applyWindowEffects(root)
        root.startup = root.parseOr(backend.startup(), { mode: "browse" })
        var s = root.startup
        var files = s.files || []
        function dirOf(p) { return p.substring(0, p.lastIndexOf("/")) || "/" }
        if (s.mode === "add") {
            root.addExternal(files)
        } else if (s.mode === "addto") {
            var d = root.parseOr(backend.addDefaults("[]", JSON.stringify(files)), {})
            d.archive = s.archive
            var dot = s.archive.toLowerCase()
            var fmts = root.parseOr(backend.formats(), [])
            for (var i = 0; i < fmts.length; i++) if (dot.endsWith(fmts[i].ext)) d.format = fmts[i].id
            backend.startAdd(JSON.stringify(d))
        } else if (s.mode === "extract" && files.length) {
            backend.navigate(dirOf(files[0]))
            var names = files.map(function (f) { return f.substring(f.lastIndexOf("/") + 1) })
            var ed = root.parseOr(backend.extractDefaults(JSON.stringify(names)), {})
            extractDialog.openFor(files, ed)
        } else if ((s.mode === "extracthere" || s.mode === "extractsub") && files.length) {
            backend.navigate(dirOf(files[0]))
            var sets = root.parseOr(backend.settings(), {})
            root.lastExtract = { openAfter: false, deleteArchive: 0 }
            backend.startExtract(JSON.stringify(files), JSON.stringify({
                dest: dirOf(files[0]), update: 0, overwrite: sets.overwrite || 0, paths: 0,
                keepBroken: false, subfolders: s.mode === "extractsub"
            }))
        } else if (s.mode === "extractsmart" && files.length) {
            backend.navigate(dirOf(files[0]))
            var ss = root.parseOr(backend.settings(), {})
            root.lastExtract = { openAfter: false, deleteArchive: 0 }
            backend.startExtract(JSON.stringify(files), JSON.stringify({ dest: "", smart: true, update: 0, overwrite: ss.overwrite || 0, paths: 0, keepBroken: false, subfolders: false }))
        } else if (s.mode === "screenshots") {
            shots.start(s.path, s.out)
        } else if (s.mode === "selftest") {
            selftest.start(s.path)
        } else if (s.mode === "bench") {
            bench.start(s.path)
        } else if (s.session && s.session.length) {
            for (var t = 0; t < s.session.length; t++) {
                if (t > 0) backend.newTab()
                backend.navigate(s.session[t])
            }
            root.switchTab(s.sessionActive || 0)
        } else if (root.headless) {
            Qt.quit()
        }
        for (var x = 0; s.expand && x < s.expand.length; x++) backend.toggleExpand(s.expand[x])
        if (s.exitAfterMs) exitTimer.start()
        refreshUndo()
        refreshFavorites()
        root.previewOn = root.parseOr(backend.settings(), {}).previewPane === true
        root.classicMenu = root.parseOr(backend.settings(), {}).classicMenu === true
        actMenuBar.checked = root.classicMenu
        var vm = root.parseOr(backend.settings(), {}).viewMode
        if (vm === "list" || vm === "icons") table.viewMode = vm
        table.forceActiveFocus()
    }

    // ---------- benchmark (koffer --bench DIR, run offscreen by scripts/bench.sh) ----------

    Item {
        id: bench
        property var steps: []
        property int step: 0
        property double t0: 0
        property string dir: ""
        property bool done: false
        function mark() { t0 = Date.now() }
        function report(name) { console.log("BENCH " + name + " " + Math.round(Date.now() - t0)) }
        Connections {
            target: backend
            enabled: root.startup.mode === "bench"
            function onJobFinished(kind, ok, message, data) { bench.done = true }
        }
        Timer { id: benchTimer; interval: 20; repeat: true; onTriggered: bench.tick() }
        function start(d) {
            dir = d
            backend.saveSettings(JSON.stringify({ notifications: false, trayProgress: false }))
            steps = [
                function () { mark(); backend.navigate(dir + "/flat.zip"); return true },
                function () {
                    if (!backend.inArchive || backend.busy || table.count < 200000) return false
                    report("ui_open_flat_zip_200k"); return true
                },
                function () { mark(); table.selectAll(); report("ui_select_all_200k"); console.log("BENCH_INFO selected " + table.selCount); return true },
                function () { mark(); backend.selectionText(JSON.stringify(table.selectedNames())); report("ui_status_text_200k"); return true },
                function () { mark(); table.invertSelection(); report("ui_invert_200k"); return true },
                function () { mark(); table.setCurrent(table.count - 1, 0); report("ui_jump_to_end"); return true },
                function () { mark(); backend.setSort(1); report("ui_sort_by_size_200k"); return true },
                function () { mark(); backend.setSort(0); report("ui_sort_by_name_200k"); return true },
                function () { mark(); done = false; backend.startFind(JSON.stringify({ mask: "f19999*", subfolders: true })); report("ui_find_names_200k"); return true },
                function () { mark(); backend.goUp(); backend.navigate(dir + "/tree.tar.gz"); return true },
                function () {
                    if (!backend.inArchive || backend.busy || table.count < 1) return false
                    report("ui_open_tree_tgz_200k"); mark(); root.activate("tree"); return true
                },
                function () { if (table.count < 200) return false; report("ui_enter_folder_200_dirs"); mark(); root.activate("d100"); return true },
                function () { if (table.count < 1000) return false; report("ui_enter_folder_1000_files"); return true },
                function () { mark(); done = false; root.lastExtract = { openAfter: false }; backend.startExtract("[]", JSON.stringify({ dest: dir + "/uiout", update: 0, overwrite: 1, paths: 1, keepBroken: false, subfolders: false })); return true },
                function () { if (!done || backend.busy) return false; report("ui_extract_tree_tgz_200k"); return true }
            ]
            benchTimer.start()
        }
        function tick() {
            if (step >= steps.length) { benchTimer.stop(); Qt.exit(0); return }
            if (steps[step]()) step++
        }
    }

    // ---------- screenshots (koffer --screenshots DEMO_DIR OUT_DIR, see scripts/screenshots.sh) ----------

    Item {
        id: shots
        property var steps: []
        property int step: 0
        property int ticks: 0
        property string dir: ""
        property string out: ""
        property int failures: 0

        // lets the scene settle (layout, icons, delegates) for `n` ticks of 100 ms
        function settle(n) { return ++ticks >= n }
        function grab(win, file) {
            var ok = backend.saveWindowImage(win, out + "/" + file)
            console.log((ok ? "saved " : "FAIL  ") + file)
            if (!ok) failures++
        }
        Timer { id: shotTimer; interval: 100; repeat: true; onTriggered: shots.tick() }

        function start(d, o) {
            dir = d
            out = o
            backend.saveSettings(JSON.stringify({ notifications: false, trayProgress: false, previewPane: false }))
            root.width = 1180
            root.height = 720
            steps = [
                function () { backend.navigate(dir); return true },
                function () {
                    if (backend.busy || backend.location !== dir || table.count < 3) return false
                    backend.toggleExpand("Photos")
                    table.setCurrent(table.indexOfName("Photos"), 0)
                    table.setSelection(["Photos"])
                    return true
                },
                function () { if (!settle(15)) return false; grab(root, "main.png"); return true },
                function () { backend.navigate(dir + "/project-backup.7z"); return true },
                function () {
                    if (backend.busy || !backend.inArchive || table.count < 2) return false
                    backend.toggleExpand("src")
                    root.previewOn = true
                    // the preview pane follows the current row
                    table.setCurrent(table.indexOfName("README.md"), 0)
                    table.setSelection(["README.md"])
                    return true
                },
                function () { if (!settle(20)) return false; grab(root, "archive.png"); return true },
                function () {
                    root.previewOn = false
                    extractDialog.openFor(["src"], root.parseOr(backend.extractDefaults('["src"]'), {}))
                    return true
                },
                function () { if (!settle(10)) return false; grab(extractDialog, "extract.png"); extractDialog.close(); return true },
                function () {
                    backend.navigate(dir)
                    addDialog.openWith(root.parseOr(backend.addDefaults("[]", JSON.stringify([dir + "/Photos"])), {}))
                    return true
                },
                function () { if (!settle(10)) return false; grab(addDialog, "add.png"); addDialog.close(); return true },
                // photos inside a ZIP, as thumbnails in the Icons view
                function () { backend.navigate(dir + "/Holiday photos.zip"); return true },
                function () {
                    if (backend.busy || !backend.inArchive || table.indexOfName("Photos") < 0) return false
                    root.activate("Photos")
                    return true
                },
                function () {
                    if (backend.busy || table.indexOfName("Harbour.jpg") < 0) return false
                    table.viewMode = "icons"
                    table.setSelection([])
                    return true
                },
                function () {
                    if (Object.keys(table.thumbs).length < 6 && ++ticks < 150) return false
                    ticks = 0
                    return true
                },
                function () { if (!settle(10)) return false; grab(root, "icons.png"); table.viewMode = "details"; return true }
            ]
            step = 0
            shotTimer.start()
        }
        function tick() {
            if (step >= steps.length) {
                shotTimer.stop()
                console.log(failures ? "SCREENSHOTS FAIL" : "SCREENSHOTS DONE")
                Qt.exit(failures ? 1 : 0)
                return
            }
            if (steps[step]()) { step++; ticks = 0 }
        }
    }

    // ---------- self-test (koffer --selftest DIR, run offscreen by `cargo test`) ----------

    Item {
        id: selftest
        property var steps: []
        property int step: 0
        property int waited: 0
        property var failures: []
        property string dir: ""
        property bool jobDone: false
        property bool jobOk: false
        property string jobMessage: ""
        property string jobData: ""
        property int finishedCount: 0

        function check(cond, msg) {
            if (!cond) failures.push(msg)
            console.log((cond ? "ok   " : "FAIL ") + msg)
        }
        function names() { return table.allNames() }
        function has(list, n) { return list.indexOf(n) >= 0 }
        // visible texts in a window that show a raw "&" mnemonic marker ("&Name" instead of "Name")
        function strayAmpersands(item, out) {
            out = out || []
            if (!item || !item.visible) return out
            if (typeof item.text === "string" && /&(?!amp;|lt;|gt;|quot;|nbsp;)[A-Za-z]/.test(item.text) && item.textFormat !== undefined
                    && !(item instanceof TextInput) && !(item instanceof TextEdit))
                out.push(item.text)
            var kids = item.children || []
            for (var i = 0; i < kids.length; i++) strayAmpersands(kids[i], out)
            return out
        }
        function findByName(item, name) {
            if (!item) return null
            if (item.objectName === name) return item
            var kids = item.children || []
            for (var i = 0; i < kids.length; i++) { var f = findByName(kids[i], name); if (f) return f }
            return null
        }
        function resetJob() { jobDone = false; jobOk = false; jobMessage = "" }
        function closeAll() {
            var wins = [jobsWindow, addDialog, extractDialog, settingsDialog, findDialog, wizard, favoritesDialog, messages, textPrompt, replaceDialog, passwordDialog, progressWin, infoDialog]
            for (var i = 0; i < wins.length; i++) if (wins[i].visible) wins[i].close()
        }

        Connections {
            target: backend
            enabled: root.startup.mode === "selftest"
            function onJobFinished(kind, ok, message, data) {
                selftest.jobDone = true
                selftest.jobOk = ok
                selftest.jobMessage = message
                selftest.jobData = data
                selftest.finishedCount++
            }
        }
        Timer { id: stepper; interval: 100; repeat: true; onTriggered: selftest.tick() }

        function start(d) {
            dir = d
            backend.saveSettings(JSON.stringify({ notifications: false, trayProgress: false })) // throwaway config; never touch the desktop
            root.lastExtract = { openAfter: false, deleteArchive: 0 }
            steps = [
                function () { backend.navigate(dir); return true },
                function () {
                    if (backend.busy || backend.location !== dir || table.count < 3) return false
                    var it = table.delegateItem(0)
                    check(it !== null && it.name === "..", "first row is '..' (model data reaches the delegate)")
                    check(has(names(), "docs") && has(names(), "demo.7z"), "folder lists docs and demo.7z")
                    return true
                },
                function () {
                    // frosted mode: on makes the window and list see-through, off restores them
                    backend.saveSettings(JSON.stringify({ translucent: true }))
                    check(backend.translucent && table.bgAlpha < 1 && root.color.a < 1, "frosted mode makes the window and the list translucent")
                    backend.saveSettings(JSON.stringify({ translucent: false }))
                    check(!backend.translucent && table.bgAlpha === 1 && root.color.a === 1, "turning frosted mode off restores an opaque window")
                    root.setViewMode("icons")
                    return true
                },
                function () {
                    var it = table.delegateItem(0)
                    if (!it) return false
                    check(it.name === ".." && table.view() !== null, "Icons view shows the folder")
                    table.setCurrent(1, 0)
                    check(table.selCount === 1 && table.selectedNames()[0] === backend.rowName(1), "clicking in Icons view selects that item")
                    root.setViewMode("list")
                    return true
                },
                function () {
                    var it = table.delegateItem(1)
                    if (!it) return false
                    check(it.name === backend.rowName(1) && table.selCount === 1, "List view keeps the selection")
                    root.setViewMode("details")
                    return true
                },
                function () {
                    if (!table.delegateItem(0)) return false
                    table.selectAll()
                    check(table.selCount === table.count - 1, "select all selects every item except '..'")
                    table.invertSelection()
                    check(table.selCount === 0, "invert selection clears it")
                    table.setCurrent(table.indexOfName("docs"), 0)
                    check(JSON.stringify(table.targetNames()) === '["docs"]', "clicking a row selects exactly it")
                    check(backend.selectionText(JSON.stringify(table.selectedNames())) === "docs", "status bar shows the selected item's name: " + backend.selectionText(JSON.stringify(table.selectedNames())))
                    check(/^\d+ folders?, \d+ files \(.+\)$/.test(backend.totalText), "status bar totals read like Dolphin: " + backend.totalText)
                    return true
                },
                function () {
                    // real clicks on the arrows (mouse press and release through the window)
                    var mouse = Qt.createQmlObject("import QtTest; TestCase { when: false }", root)
                    function clickArrow(name) {
                        var it = table.delegateItem(table.indexOfName(name))
                        var arrow = it ? selftest.findByName(it, "expander") : null
                        if (!arrow || !arrow.visible) return false
                        mouse.mouseClick(arrow, arrow.width / 2, arrow.height / 2, Qt.LeftButton)
                        return true
                    }
                    var log = []
                    log.push(clickArrow("docs") && table.indexOfName("docs/sub") >= 0)
                    log.push(clickArrow("docs") && table.indexOfName("docs/sub") < 0)
                    log.push(clickArrow("docs") && table.indexOfName("docs/sub") >= 0)
                    log.push(clickArrow("docs/sub") && table.indexOfName("docs/sub/notes.md") >= 0)
                    log.push(clickArrow("docs") && table.indexOfName("docs/sub") < 0)
                    // flat view is for archives only: folders on disk still open in place
                    backend.toggleFlat()
                    log.push(backend.flatView && clickArrow("docs") && table.indexOfName("docs/sub") >= 0)
                    log.push(clickArrow("docs") && table.indexOfName("docs/sub") < 0)
                    backend.toggleFlat()
                    mouse.destroy()
                    check(log.every(function (x) { return x }), "clicking the arrows opens and closes folders in place: " + JSON.stringify(log))
                    if (table.indexOfName("docs/sub") >= 0) backend.toggleExpand("docs")
                    return true
                },
                function () {
                    // Details view tree: the arrow opens a folder in place, like Dolphin
                    backend.toggleExpand("docs")
                    var i = table.indexOfName("docs/sub")
                    var it = table.delegateItem(i)
                    check(i === table.indexOfName("docs") + 1 && it !== null && it.label === "sub" && it.depth === 1, "opening docs shows docs/sub right below it, indented")
                    check(table.delegateItem(table.indexOfName("docs")).expanded && table.indexOfName("docs/readme.txt") > i, "docs is marked open and lists its files after its folders")
                    // selecting a folder selects its whole subtree
                    table.setSelection(["docs", "docs/readme.txt"])
                    check(it.isIncl, "rows inside a selected folder show as part of the selection")
                    check(!table.delegateItem(table.indexOfName("docs")).isIncl, "the selected folder itself is selected, not 'included'")
                    check(backend.selectionText(JSON.stringify(table.selectedNames())) === "docs", "a file inside a selected folder is not counted twice: " + backend.selectionText(JSON.stringify(table.selectedNames())))
                    table.setSelection([])
                    check(!it.isIncl, "clearing the selection clears the subtree highlight")
                    backend.toggleExpand("docs")
                    check(table.indexOfName("docs/sub") < 0, "closing docs hides its entries again")
                    return true
                },
                function () {
                    // archives open in the tree like folders: their listing is read in the background
                    resetJob()
                    backend.toggleExpand("demo.7z")
                    return true
                },
                function () {
                    if (!jobDone || table.indexOfName("demo.7z/docs") < 0) return false
                    var it = table.delegateItem(table.indexOfName("demo.7z/docs"))
                    check(jobOk && it !== null && it.label === "docs" && it.depth === 1 && it.hasChildren, "opening demo.7z in the tree lists its docs folder")
                    backend.toggleExpand("demo.7z/docs")
                    var f = table.delegateItem(table.indexOfName("demo.7z/docs/readme.txt"))
                    check(f !== null && f.depth === 2 && f.size === "6", "a folder inside it opens too, showing readme.txt (6 bytes)")
                    var mime = root.parseOr(backend.dragData(JSON.stringify(["demo.7z/docs/sub"])), {})
                    check(mime["application/x-kde-ark-dndextract-path"] === "/DndExtract", "entries inside it can be dragged out")
                    backend.toggleExpand("demo.7z")
                    check(table.indexOfName("demo.7z/docs") < 0 && !backend.inArchive, "closing it hides them; the folder view stays")
                    return true
                },
                function () {
                    // universal opener: a document opens in its app on double-click, but
                    // Open inside (Ctrl+PgDn) shows what it is made of
                    check(backend.canOpenInside("report.odt") && !backend.isArchiveName("report.odt"), "an .odt can be opened inside but is not treated as a plain archive")
                    backend.openInside("report.odt")
                    return true
                },
                function () {
                    if (!backend.inArchive || backend.busy) return false
                    check(table.indexOfName("content.xml") >= 0 && !backend.writable, "Open inside shows the document's parts, read-only")
                    backend.goUp()
                    return true
                },
                function () {
                    if (backend.inArchive || backend.location !== dir) return false
                    backend.applyFilter("*.7z")
                    check(table.count === 2 && table.indexOfName("demo.7z") === 1, "filter *.7z shows only demo.7z (" + backend.totalText + ")")
                    backend.applyFilter("DOC")
                    check(table.count === 2 && table.indexOfName("docs") === 1, "plain-text filter is case-insensitive")
                    backend.applyFilter("")
                    check(table.count >= 4, "clearing the filter shows everything again")
                    backend.applyFilter("demo")
                    return true
                },
                function () { root.activate("demo.7z"); return true },
                function () {
                    if (!backend.inArchive || backend.busy) return false
                    check(backend.filter === "", "opening an archive clears the filter")
                    check(root.parseOr(backend.recentArchives(), [])[0] === dir + "/demo.7z", "the opened archive heads File > Recent archives")
                    backend.saveSettings(JSON.stringify({ restoreSession: true }))
                    backend.saveSession()
                    var ses = root.parseOr(backend.settings(), {})
                    check(ses.session.length === 1 && ses.session[0] === dir + "/demo.7z", "session restore remembers the open tab: " + JSON.stringify(ses.session))
                    check(table.indexOfName("docs") >= 0, "archive root shows docs")
                    check(table.columns.length === 6, "archive view has 6 columns")
                    root.activate("docs")
                    return true
                },
                function () {
                    if (table.indexOfName("readme.txt") < 0) return false
                    check(backend.location.endsWith("demo.7z/docs"), "entered a folder inside the archive")
                    var i = table.indexOfName("readme.txt")
                    table.setCurrent(i, 0)
                    var it = table.delegateItem(i)
                    check(it !== null && it.size === "6" && it.crc.length === 8, "readme.txt shows size 6 and a CRC32")
                    root.previewOn = true
                    root.refreshPreview()
                    return true
                },
                function () {
                    // dragging a folder out of an archive starts at once (nothing extracted yet);
                    // the drop target calls back over D-Bus, like Dolphin does
                    var mime = root.parseOr(backend.dragData(JSON.stringify(["sub"])), {})
                    check(mime["application/x-kde-ark-dndextract-path"] === "/DndExtract" && mime["text/uri-list"] === undefined, "dragging out of an archive offers the drop-extract marker")
                    resetJob()
                    check(backend.dndSelfTest(dir), "the drop is sent over D-Bus")
                    return true
                },
                function () {
                    if (!jobDone) return false
                    check(jobOk && root.parseOr(jobData, {}).dnd === true, "dropping extracts the dragged folder as a background job: " + jobMessage)
                    return true
                },
                function () {
                    if (root.previewInfo.name !== "readme.txt" || root.previewInfo.kind === "info" && !root.previewInfo.note) return false
                    check(root.previewInfo.kind === "text" && root.previewInfo.text === "hello\n", "preview pane shows the text of a file inside the archive")
                    root.previewOn = false
                    resetJob()
                    backend.startFind(JSON.stringify({ mask: "*", text: "HELLO", subfolders: true }))
                    return true
                },
                function () {
                    if (!jobDone) return false
                    var r = findDialog.results
                    check(jobOk && r.length === 1 && r[0].inner === "docs/readme.txt", "text search inside the open archive finds readme.txt (case-insensitive)")
                    return true
                },
                function () {
                    addDialog.openWith(root.parseOr(backend.addDefaults("[]", JSON.stringify([dir + "/docs/readme.txt"])), {}))
                    check(addDialog.visible, "Add dialog opens")
                    var amps = strayAmpersands(addDialog.contentItem)
                    check(amps.length === 0, "Add dialog labels hide the '&' mnemonic markers: " + amps.join(" | "))
                    check(addDialog.profiles.length >= 5, "Add dialog lists the built-in profiles")
                    check(addDialog.fixedArchive && addDialog.applyProfileByName("Send by mail") && addDialog.formatId === "7z",
                          "adding into an open 7z: a zip profile keeps the archive's own format")
                    check(addDialog.spec().storeCompressed === true, "adding to a 7z stores media and archives without recompressing by default")
                    addDialog.applyProfileByName("Maximum compression")
                    check(addDialog.spec().storeCompressed === false, "the Maximum compression profile recompresses everything")
                    addDialog.saveProfile("Self-test profile")
                    check(addDialog.applyProfileByName("Self-test profile"), "a saved profile appears in the list")
                    addDialog.deleteProfile("Self-test profile")
                    check(!addDialog.applyProfileByName("Self-test profile"), "a deleted profile disappears")
                    extractDialog.openFor(["readme.txt"], root.parseOr(backend.extractDefaults('["readme.txt"]'), {}))
                    check(extractDialog.visible, "Extract dialog opens")
                    amps = strayAmpersands(extractDialog.contentItem)
                    check(amps.length === 0, "Extract dialog labels hide the '&' mnemonic markers: " + amps.join(" | "))
                    settingsDialog.openSettings()
                    check(settingsDialog.visible, "Settings dialog opens")
                    check(settingsDialog.profileNames.indexOf("Backup") >= 0 && settingsDialog.addDrop("Self-test", "Backup", "~/Archives")
                          && settingsDialog.dropChoices.length === 3, "Settings adds a drop profile: " + settingsDialog.dropChoices)
                    findDialog.open()
                    check(findDialog.visible, "Find dialog opens")
                    wizard.start([dir + "/demo.7z"], dir)
                    check(wizard.visible && wizard.choice === 0, "Wizard opens, set to unpack the selected archive")
                    var wa = selftest.findByName(wizard.contentItem, "wizardArchive"), wi = selftest.findByName(wizard.contentItem, "wizardItems")
                    var wd = selftest.findByName(wizard.contentItem, "wizardDest")
                    check(wa !== null && wa.text === dir + "/demo.7z" && wizard.problem === "", "its archive field shows the selected archive's path: " + (wa ? wa.text : "none"))
                    check(wd !== null && wd.visible && wd.text === backend.homeDir() + "/Extracted/demo", "on the same page, it unpacks to ~/Extracted/<archive name>: " + (wd ? wd.text : "none"))
                    wa.text = dir + "/risky.zip"
                    check(wd.text === backend.homeDir() + "/Extracted/risky", "the destination follows the archive picked")
                    wizard.choice = 1
                    wi.text = dir + "/docs; " + dir + "/risky.zip"
                    check(wizard.problem === "" && wizard.items().length === 2, "files and folders to pack can be typed, several separated by ';'")
                    wi.text = dir + "/no-such-folder"
                    check(wizard.problem !== "", "a path that does not exist is pointed out: " + wizard.problem)
                    favoritesDialog.openList()
                    check(favoritesDialog.visible, "Favorites dialog opens")
                    messages.showText("Self-test", "message", false)
                    check(messages.visible, "Messages dialog opens")
                    textPrompt.ask("Self-test", "label", "value", null)
                    check(textPrompt.visible, "Text prompt opens")
                    replaceDialog.ask({ path: dir + "/x", name: "x", existingSize: "1 bytes", existingTime: "", newSize: "2 bytes", newTime: "" })
                    check(replaceDialog.visible, "Replace dialog opens")
                    passwordDialog.ask("demo.7z", true)
                    check(passwordDialog.visible, "Password dialog opens")
                    progressWin.open()
                    check(progressWin.visible, "Progress window opens")
                    progressWin.setGraph(true)
                    progressWin.history = { points: [[0, 0], [0.5, 4e6], [1, 8e6], [1.5, 6e6], [6, 5e6], [6.5, 5e6]], now: 7 }
                    var legend = findByName(progressWin.contentItem, "graphLegend")
                    check(findByName(progressWin.contentItem, "speedGraph").visible && progressWin.peak === 8e6 && legend && /^Peak .*Average /.test(legend.text),
                          "the progress window shows a speed graph with peak and average: " + (legend ? legend.text : "no legend"))
                    amps = strayAmpersands(progressWin.contentItem)
                    check(amps.length === 0, "Progress window labels hide the '&' mnemonic markers: " + amps.join(" | "))
                    progressWin.setGraph(false)
                    closeAll()
                    var ed = root.parseOr(backend.extractDefaults('["readme.txt"]'), {})
                    ed.dest = dir + "/docs"
                    ed.overwrite = 0
                    ed.update = 0
                    extractDialog.openFor(["readme.txt"], ed)
                    return true
                },
                function () {
                    var p = extractDialog.plan
                    if (!p) return false
                    check(p.ask === 1 && p.new === 0 && p.rows.length === 1 && p.rows[0].path === "readme.txt" && p.rows[0].action === "ask",
                          "Extract dialog previews that readme.txt already exists at the destination: " + JSON.stringify(p))
                    check(extractDialog.planText(p) === "1 already there (you will be asked)", "the collision summary reads: " + extractDialog.planText(p))
                    closeAll()
                    resetJob()
                    backend.startInfo("[]")
                    return true
                },
                function () {
                    if (!infoDialog.visible) return false
                    check(infoDialog.info.kind === "archive" && infoDialog.info.files === "3", "Info shows 3 files in the archive")
                    infoDialog.close()
                    backend.goUp()
                    backend.goUp()
                    return true
                },
                function () {
                    if (backend.inArchive) return false
                    check(JSON.stringify(table.selectedNames()) === '["demo.7z"]', "leaving the archive selects it in the folder")
                    resetJob()
                    backend.startExtract('["demo.7z"]', JSON.stringify({ dest: dir + "/out", update: 0, overwrite: 1, paths: 0, keepBroken: false, subfolders: false }))
                    return true
                },
                function () {
                    if (!jobDone) return false
                    check(jobOk, "extract job succeeds " + jobMessage)
                    check(has(JSON.parse(backend.listDirs(dir + "/out")).dirs, "docs"), "extracted docs/ into out/")
                    resetJob()
                    backend.startChecksums('["docs"]')
                    return true
                },
                function () {
                    if (!jobDone) return false
                    var rows = checksumDialog.rows
                    var readme = rows.filter(function (r) { return r.name === "docs/readme.txt" })[0]
                    check(checksumDialog.visible && rows.length === 3, "checksums cover the 3 files in docs/")
                    check(readme && readme.sha256 === "5891b5b522d5df086d0ff0b110fbd9d21bb4fc7163af34d08286a2e846f6be03", "SHA-256 of readme.txt is correct")
                    check(backend.saveManifest(JSON.stringify(rows), dir + "/SHA256SUMS", "sha256"), "manifest saved")
                    checksumDialog.close()
                    resetJob()
                    backend.startVerify(dir + "/SHA256SUMS")
                    return true
                },
                function () {
                    if (!jobDone) return false
                    check(jobOk && jobMessage === "All 3 files match.", "manifest verifies: " + jobMessage)
                    messages.close()
                    resetJob()
                    backend.startCompare('["demo.7z"]', dir + "/out")
                    return true
                },
                function () {
                    if (!jobDone) return false
                    var res = compareDialog.result.rows || []
                    check(jobOk && res.length === 3 && compareDialog.rows.length === 0, "demo.7z matches its extracted copy (" + res.length + " files, " + compareDialog.rows.length + " differences)")
                    compareDialog.close()
                    convertDialog.openFor(["demo.7z"], "demo.7z")
                    check(convertDialog.visible, "Convert dialog opens")
                    convertDialog.close()
                    resetJob()
                    backend.startConvert('["demo.7z"]', JSON.stringify({ format: "zip", level: 3 }))
                    return true
                },
                function () {
                    if (!jobDone || backend.busy) return false
                    check(jobOk && has(names(), "demo.zip") && has(names(), "demo.7z"), "converted demo.7z to demo.zip and kept the original: " + jobMessage)
                    resetJob()
                    backend.startFind(JSON.stringify({ mask: "*.md", text: "^wor", regex: true, subfolders: true, inArchives: true }))
                    return true
                },
                function () {
                    if (!jobDone) return false
                    var r = findDialog.results
                    var inArc = r.filter(function (x) { return x.archive === dir + "/demo.7z" && x.inner === "docs/sub/notes.md" })
                    var onDisk = r.filter(function (x) { return x.path === dir + "/docs/sub/notes.md" })
                    check(jobOk && inArc.length === 1 && onDisk.length === 1, "regex search finds notes.md on disk and inside demo.7z (" + r.length + " results)")
                    root.activate("demo.zip")
                    return true
                },
                function () {
                    if (!backend.inArchive || backend.busy) return false
                    check(backend.commentSupported(), "ZIP archives accept comments")
                    commentDialog.edit("")
                    check(commentDialog.visible, "Comment dialog opens")
                    commentDialog.close()
                    resetJob()
                    backend.startSetComment("Line one\nLine two")
                    return true
                },
                function () {
                    if (!jobDone || backend.busy) return false
                    check(jobOk && backend.comment === "Line one\nLine two", "a two-line comment is saved and shown: " + JSON.stringify(backend.comment))
                    check(actUndo.enabled && root.undoInfo.label === "Change the comment of demo.zip", "Ctrl+Z offers to undo the comment: " + root.undoInfo.label)
                    resetJob()
                    backend.startUndo()
                    return true
                },
                function () {
                    if (!jobDone || backend.busy) return false
                    check(jobOk && backend.comment === "" && !actUndo.enabled, "undo removes the comment again and leaves nothing to undo")
                    root.activate("docs")
                    return true
                },
                function () {
                    if (backend.busy || table.indexOfName("sub") < 0) return false
                    // what a drag of readme.txt inside the archive may be dropped on
                    table.dragNames = ["readme.txt"]
                    check(table.canMoveInto(table.indexOfName("sub")) && table.upAt(0) && table.canMoveInto(0)
                          && !table.canMoveInto(table.indexOfName("readme.txt")) && !table.canMoveInto(table.indexOfName("data.bin")),
                          "a drag inside the archive can drop on folders and \"..\", not on itself or on files")
                    table.dragNames = ["sub"]
                    check(!table.canMoveInto(table.indexOfName("sub")), "a folder cannot be dropped into itself")
                    resetJob()
                    table.moveRequested(["readme.txt"], "sub")
                    return true
                },
                function () {
                    if (!jobDone || backend.busy) return false
                    check(jobOk && !has(names(), "readme.txt") && root.undoInfo.label === "Move readme.txt to sub in demo.zip",
                          "dropping readme.txt on sub moves it there, and Ctrl+Z offers to undo it: " + jobMessage + " " + root.undoInfo.label)
                    resetJob()
                    backend.startUndo()
                    return true
                },
                function () {
                    if (!jobDone || backend.busy || table.indexOfName("readme.txt") < 0) return false
                    check(jobOk && has(names(), "readme.txt"), "undo puts readme.txt back")
                    root.previewInfo = ({})
                    root.previewOn = true
                    table.setCurrent(table.indexOfName("readme.txt"), 0)
                    root.refreshPreview()
                    return true
                },
                function () {
                    if (root.previewInfo.name !== "readme.txt") return false
                    check(root.previewInfo.kind === "text" && root.previewInfo.text === "hello\n",
                          "the preview of a file in a ZIP is read straight into memory: " + JSON.stringify(root.previewInfo))
                    root.previewOn = false
                    backend.goUp()
                    backend.goUp()
                    return true
                },
                function () {
                    if (backend.inArchive) return false
                    resetJob()
                    backend.startAdd(JSON.stringify({ archive: dir + "/split.7z", format: "7z", level: 0, baseDir: dir, items: ["docs"], prefix: "", volume: "1500" }))
                    return true
                },
                function () {
                    if (!jobDone || backend.busy) return false
                    check(jobOk && has(names(), "split.7z.001") && has(names(), "split.7z.002"), "Add with a volume size creates split.7z.001, .002, ...")
                    backend.navigate(dir + "/split.7z.002")
                    return true
                },
                function () {
                    if (!backend.inArchive || backend.busy) return false
                    check(backend.location.endsWith("split.7z.001") && table.indexOfName("docs") >= 0, "opening part 2 opens the set from part 1")
                    check(backend.totalText.indexOf("volumes") > 0, "status bar shows the number of volumes: " + backend.totalText)
                    backend.goUp()
                    return true
                },
                function () {
                    if (backend.inArchive) return false
                    resetJob()
                    backend.startJoin('["split.7z.002"]')
                    return true
                },
                function () {
                    if (!jobDone || backend.busy) return false
                    check(jobOk && has(names(), "split.7z"), "Join volumes writes split.7z: " + jobMessage)
                    resetJob()
                    backend.startAdd(JSON.stringify({ archive: dir + "/new.tar.zst", format: "tar.zst", level: 3, baseDir: dir, items: ["docs"], prefix: "" }))
                    return true
                },
                function () {
                    if (!jobDone || backend.busy) return false
                    check(jobOk, "add job creates new.tar.zst " + jobMessage)
                    check(has(names(), "new.tar.zst"), "new archive appears in the list")
                    resetJob()
                    backend.startTest('["new.tar.zst"]')
                    return true
                },
                function () {
                    if (!jobDone) return false
                    check(jobOk, "test job reports no errors " + jobMessage)
                    // a default drop profile packs dropped files in one step, into its own folder
                    backend.saveSettings(JSON.stringify({ dropProfiles: [{ name: "Self-test drop", profile: "Fast", dest: dir + "/packed/" }], dropDefault: "Self-test drop" }))
                    resetJob()
                    root.dropFiles([dir + "/docs"])
                    return true
                },
                function () {
                    if (!jobDone || backend.busy) return false
                    check(jobOk && root.parseOr(jobData, {}).archive === dir + "/packed/docs.tar.zst",
                          "a default drop profile packs a dropped folder with its compression profile into its folder: " + jobData + " " + jobMessage)
                    backend.saveSettings(JSON.stringify({ dropDefault: "menu" }))
                    root.dropFiles([dir + "/docs"])
                    check(dropMenu.visible && dropMenu.count === 4 && dropMenu.itemAt(0).text === "Self-test drop",
                          "with \"menu\" a drop offers the drop profiles: " + dropMenu.count)
                    dropMenu.close()
                    backend.saveSettings(JSON.stringify({ dropProfiles: [], dropDefault: "" }))
                    root.dropFiles([dir + "/docs"])
                    check(addDialog.visible, "without drop profiles a drop opens the Add dialog")
                    closeAll()
                    // an archive inside an archive: nest.zip / new.tar.zst / docs / readme.txt
                    resetJob()
                    backend.startAdd(JSON.stringify({ archive: dir + "/nest.zip", format: "zip", level: 3, baseDir: dir, items: ["new.tar.zst"], prefix: "" }))
                    return true
                },
                function () {
                    if (!jobDone || backend.busy) return false
                    check(jobOk, "nest.zip is created " + jobMessage)
                    backend.navigate(dir + "/nest.zip")
                    return true
                },
                function () {
                    if (!backend.inArchive || backend.busy || table.indexOfName("new.tar.zst") < 0) return false
                    root.activate("new.tar.zst")
                    return true
                },
                function () {
                    if (backend.busy || !backend.location.endsWith("nest.zip/new.tar.zst") || table.indexOfName("docs") < 0) return false
                    check(true, "a tar.zst inside a ZIP opens on double-click: " + backend.location)
                    root.activate("docs")
                    return true
                },
                function () {
                    if (backend.busy || table.indexOfName("readme.txt") < 0) return false
                    root.previewInfo = ({})
                    root.previewOn = true
                    table.setCurrent(table.indexOfName("readme.txt"), 0)
                    root.refreshPreview()
                    return true
                },
                function () {
                    if (root.previewInfo.name !== "readme.txt") return false
                    check(root.previewInfo.kind === "text" && root.previewInfo.text === "hello\n", "the preview two archives deep shows readme.txt: " + JSON.stringify(root.previewInfo))
                    root.previewOn = false
                    // a change inside the inner archive goes back into nest.zip
                    resetJob()
                    backend.startRename("readme.txt", "inner-renamed.txt")
                    return true
                },
                function () {
                    if (!jobDone || backend.busy) return false
                    check(jobOk && has(names(), "inner-renamed.txt") && /\(inside nest\.zip\)$/.test(root.undoInfo.label),
                          "renaming inside new.tar.zst (inside nest.zip) works and is undone in nest.zip: " + jobMessage + " " + root.undoInfo.label)
                    backend.navigate(dir)
                    return true
                },
                function () {
                    if (backend.inArchive || backend.busy) return false
                    backend.navigate(dir + "/nest.zip")
                    return true
                },
                function () {
                    if (!backend.inArchive || backend.busy || table.indexOfName("new.tar.zst") < 0) return false
                    root.activate("new.tar.zst")
                    return true
                },
                function () {
                    if (backend.busy || !backend.location.endsWith("nest.zip/new.tar.zst") || table.indexOfName("docs") < 0) return false
                    root.activate("docs")
                    return true
                },
                function () {
                    if (backend.busy || table.count < 2) return false
                    check(has(names(), "inner-renamed.txt") && !has(names(), "readme.txt"), "reopened from disk, nest.zip holds the renamed file: " + names())
                    resetJob()
                    backend.startUndo()
                    return true
                },
                function () {
                    if (!jobDone || backend.busy) return false
                    check(jobOk && backend.location.endsWith("nest.zip"), "Ctrl+Z restores nest.zip and shows it again: " + jobMessage + " " + backend.location)
                    root.activate("new.tar.zst")
                    return true
                },
                function () {
                    if (backend.busy || !backend.location.endsWith("nest.zip/new.tar.zst") || table.indexOfName("docs") < 0) return false
                    root.activate("docs")
                    return true
                },
                function () {
                    if (backend.busy || table.count < 2) return false
                    check(has(names(), "readme.txt") && !has(names(), "inner-renamed.txt"), "after undo the inner archive has readme.txt again: " + names())
                    backend.navigate(dir)
                    return true
                },
                function () {
                    if (backend.inArchive || backend.busy) return false
                    resetJob()
                    backend.startExtract('["demo.7z"]', JSON.stringify({ dest: "", smart: true, update: 0, overwrite: 2, paths: 0, keepBroken: false, subfolders: false }))
                    return true
                },
                function () {
                    if (!jobDone) return false
                    var d = root.parseOr(jobData, {})
                    check(jobOk && d.dest === dir, "smart extract puts a single-folder archive next to it")
                    resetJob()
                    backend.startExtract('["risky.zip"]', JSON.stringify({ dest: dir + "/riskyout", update: 0, overwrite: 1, paths: 0, keepBroken: false, subfolders: false }))
                    return true
                },
                function () {
                    if (!confirm.visible && !jobDone) return false
                    check(confirm.visible && confirm.title.indexOf("risky.zip") >= 0, "safety check stops a disguised desktop launcher")
                    confirm.close() // = No
                    return true
                },
                function () {
                    if (!jobDone) return false
                    check(!jobOk && jobMessage === "cancelled" && JSON.parse(backend.listDirs(dir + "/riskyout")).path !== dir + "/riskyout", "answering No cancels and writes nothing")
                    // job queue: two heavy jobs run one after the other, a light job runs alongside
                    finishedCount = 0
                    backend.startTest('["demo.7z"]')
                    backend.startTest('["demo.zip"]')
                    backend.startInfo('["new.tar.zst"]')
                    var js = JSON.parse(backend.jobs)
                    var states = js.map(function (j) { return j.state }).join(",")
                    check(js.length === 3 && js.filter(function (j) { return j.state === "queued" }).length === 1 && jobsWindow.jobs.length === 3,
                          "second heavy job waits in the queue, the light job starts at once (" + states + ")")
                    jobsWindow.open()
                    check(jobsWindow.visible, "Jobs window opens")
                    guideWindow.open()
                    check(guideWindow.visible && backend.userGuide().indexOf("# Koffer user guide") === 0, "F1 opens the built-in user guide")
                    guideWindow.close()
                    return true
                },
                function () {
                    if (finishedCount < 3 || backend.busy) return false
                    check(JSON.parse(backend.jobs).length === 0, "all queued jobs finished")
                    closeAll()
                    jobsWindow.close()
                    // tabs: open an archive in tab 2, switch back to tab 1 before it has loaded
                    backend.newTab()
                    check(root.tabList.length === 2 && root.activeTab === 1, "Ctrl+T opens a second tab")
                    backend.navigate(dir + "/demo.7z")
                    root.switchTab(0)
                    return true
                },
                function () {
                    if (backend.busy) return false
                    check(!backend.inArchive && backend.location === dir, "a job started in tab 2 does not change tab 1")
                    root.switchTab(1)
                    check(backend.inArchive && backend.location.endsWith("demo.7z") && table.indexOfName("docs") >= 0, "its result lands in tab 2")
                    check(root.tabList[1].title === "demo.7z", "tab title follows the location: " + root.tabList[1].title)
                    backend.closeTab(1)
                    check(root.tabList.length === 1 && !backend.inArchive && backend.location === dir, "closing the tab returns to the remaining one")
                    // thumbnails in the Icons view: a picture on disk, then the same one inside a ZIP
                    backend.navigate(dir + "/pics")
                    table.viewMode = "icons"
                    return true
                },
                function () {
                    if (backend.busy || backend.location !== dir + "/pics" || !table.thumbs["dot.png"]) return false
                    check(/^file:\/\/.*\/thumbnails\/normal\/[0-9a-f]{32}\.png$/.test(table.thumbs["dot.png"]),
                          "a picture on disk gets a thumbnail in the shared freedesktop cache: " + table.thumbs["dot.png"])
                    backend.navigate(dir + "/pics.zip")
                    return true
                },
                function () {
                    if (backend.busy || !backend.inArchive || !table.thumbs["dot.png"]) return false
                    check(/\/koffer\/thumbnails\/[0-9a-f]{32}\.png$/.test(table.thumbs["dot.png"]), "a picture inside a ZIP gets a thumbnail too: " + table.thumbs["dot.png"])
                    var i = table.indexOfName("dot.png"), it = table.delegateItem(i)
                    var img = it ? selftest.findByName(it, "thumb") : null
                    check(img !== null && img.source.toString() === table.thumbs["dot.png"], "the Icons view shows it in place of the icon")
                    table.viewMode = "details"
                    backend.navigate(dir)
                    return true
                },
                function () {
                    if (backend.busy || backend.location !== dir) return false
                    // the clipboard (the test runs without a display, so the system clipboard that
                    // takes file lists is out of reach): what Ctrl+C copies, and Ctrl+V of text
                    var copied = root.parseOr(backend.copyFiles(JSON.stringify(["demo.7z"])), [])
                    check(copied.length === 1 && copied[0] === dir + "/demo.7z", "Ctrl+C copies the selected files: " + JSON.stringify(copied))
                    var pasted
                    clipboard.content = backend.fullPaths(JSON.stringify(["risky.zip"]))
                    pasted = root.pastePaths()
                    check(pasted.length === 1 && pasted[0] === dir + "/risky.zip", "a full name copied as text pastes as that file: " + JSON.stringify(pasted))
                    // Back / Forward (Alt+Left / Alt+Right, the mouse's side buttons)
                    backend.navigate(dir + "/docs")
                    check(backend.canGoBack && !backend.canGoForward, "a visited folder can be left with Back")
                    actBack.trigger()
                    check(backend.location === dir && backend.canGoForward, "Back returns to the folder before: " + backend.location)
                    actForward.trigger()
                    check(backend.location === dir + "/docs" && !backend.canGoForward, "Forward goes there again: " + backend.location)
                    actBack.trigger()
                    backend.navigate(dir + "/demo.7z")
                    return true
                },
                function () {
                    if (backend.busy || !backend.inArchive) return false
                    actBack.trigger()
                    check(!backend.inArchive && backend.location === dir, "Back leaves an archive for the folder it was opened from: " + backend.location)
                    actForward.trigger()
                    return true
                },
                function () {
                    if (backend.busy || !backend.inArchive) return false
                    check(backend.location.endsWith("/demo.7z") && backend.canGoBack && !backend.canGoForward, "Forward reopens the archive: " + backend.location)
                    actBack.trigger()
                    return true
                },
                function () {
                    if (backend.busy || backend.inArchive) return false
                    check(backend.location === dir && backend.canGoForward, "the history survives the round trip")
                    // menus: a menu button by default, the classic menu bar on request (Ctrl+M)
                    var burger = hamburgerButton
                    check(burger !== null && burger.visible && !classicBar.visible && hamburgerMenu.count === 8,
                          "the menu button holds the six menus and the menu bar toggle: " + hamburgerMenu.count)
                    var tools = hamburgerMenu.menuAt(2), texts = []
                    for (var t = 0; t < tools.count; t++) if (tools.itemAt(t) && tools.itemAt(t).text) texts.push(tools.itemAt(t).text)
                    check(tools.title === "Tool&s" && texts.join().indexOf("Benchmark") < 0 && texts.join().indexOf("Wizard") >= 0, "Tools has no Benchmark: " + texts.join(" | "))
                    actMenuBar.trigger()
                    check(classicBar.visible && classicBar.count === 6 && !burger.visible && root.parseOr(backend.settings(), {}).classicMenu === true,
                          "Ctrl+M shows the classic menu bar instead, and remembers it")
                    var opts = classicBar.menuAt(4), back = false
                    for (var o = 0; o < opts.count; o++) if (opts.itemAt(o) && opts.itemAt(o).action === actMenuBar) back = true
                    check(opts.title === "O&ptions" && back, "the classic menu bar's Options menu switches back to the menu button")
                    actMenuBar.trigger()
                    check(!classicBar.visible && burger.visible && root.parseOr(backend.settings(), {}).classicMenu === false, "Ctrl+M again goes back to the menu button")
                    // the Wizard unpacks straight into the folder it shows
                    wizard.start([dir + "/demo.7z"], dir)
                    selftest.findByName(wizard.contentItem, "wizardDest").text = dir + "/wizout"
                    wizard.finish()
                    check(!wizard.visible, "Extract in the Wizard starts unpacking")
                    return true
                },
                function () {
                    if (backend.busy || backend.pathKind(dir + "/wizout/docs/readme.txt") === "") return false
                    check(backend.pathKind(dir + "/wizout/docs/readme.txt") === "file", "the Wizard unpacked demo.7z into the folder it was given")
                    backend.navigate(dir + "/demo.7z")
                    return true
                },
                function () {
                    if (backend.busy || !backend.inArchive) return false
                    backend.navigate(dir + "/demo.7z/docs/sub")
                    // inside an archive the Wizard takes that archive: no field to fill in
                    root.startWizard()
                    var name = selftest.findByName(wizard.contentItem, "wizardArchiveName"), field = selftest.findByName(wizard.contentItem, "wizardArchive")
                    check(wizard.choice === 0 && wizard.inCurrent && name !== null && name.visible && !field.visible && name.text.indexOf("demo.7z") >= 0,
                          "inside an archive the Wizard uses it, shown by name: " + (name ? name.text : "none"))
                    var wd = selftest.findByName(wizard.contentItem, "wizardDest")
                    check(wd.text === backend.homeDir() + "/Extracted/demo" && wizard.problem === "", "and unpacks it to ~/Extracted/demo: " + wd.text)
                    wd.text = dir + "/wizout2"
                    wizard.finish()
                    return true
                },
                function () {
                    if (backend.busy || backend.pathKind(dir + "/wizout2/docs/readme.txt") === "") return false
                    check(backend.pathKind(dir + "/wizout2/docs/sub/notes.md") === "file", "the whole archive is unpacked, not just the folder shown")
                    // a narrow window: the columns need a horizontal scrollbar
                    root.savedWidth = root.width
                    root.width = 420
                    return true
                },
                function () {
                    if (table.hBarHeight === 0 && ++waited < 20) return false
                    var t = statusBox.mapToItem(table, 0, 0)
                    check(table.hBarHeight > 0 && t.y + statusBox.height <= table.height - table.hBarHeight + 0.5,
                          "the status box sits above the horizontal scrollbar, not on it")
                    root.width = root.savedWidth
                    backend.navigate(dir)
                    return true
                }
            ]
            stepper.start()
        }
        function tick() {
            if (step >= steps.length) {
                stepper.stop()
                console.log(failures.length ? "SELFTEST FAIL (" + failures.length + ")" : "SELFTEST PASS")
                Qt.exit(failures.length ? 1 : 0)
                return
            }
            var done = false
            try {
                done = steps[step]()
            } catch (e) {
                check(false, "step " + step + " threw: " + e)
                done = true
            }
            if (done) {
                step++
                waited = 0
            } else if (++waited > 100) {
                check(false, "step " + step + " timed out")
                step++
                waited = 0
            }
        }
    }
}
