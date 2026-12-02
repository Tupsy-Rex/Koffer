import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import org.kde.kirigami as Kirigami

// Details-view file list: sortable/resizable columns, Ctrl/Shift/Insert selection, type-ahead,
// inline rename, drag out to the file manager and drop in from it.
FocusScope {
    id: ft
    property var model: null
    property int count: 0
    property bool inArchive: false
    property int sortColumn: 0
    property bool sortAscending: true
    readonly property var colTitles: [qsTr("Name"), qsTr("Size"), qsTr("Packed"), qsTr("Type"), qsTr("Modified"), qsTr("CRC32"), qsTr("Method"), qsTr("Attributes")]
    property var extraColumns: []
    readonly property var columns: inArchive ? [0, 1, 2, 3, 4, 5].concat(extraColumns) : [0, 1, 3, 4]
    property var widths: [320, 110, 110, 170, 130, 80, 150, 110]
    readonly property int totalWidth: {
        var w = 0
        for (var i = 0; i < columns.length; i++) w += widths[columns[i]]
        return w
    }
    readonly property int rowHeight: Math.max(22, fontMetrics.height + 6)
    property var selected: ({})
    property int selCount: 0
    property int currentIndex: 0
    property int anchorIndex: 0
    property string typed: ""

    signal activated(string name)
    signal contextMenuRequested(real x, real y)
    signal dragOutRequested
    signal filesDropped(var urls)
    signal renameRequested(string oldName, string newName)
    signal sortRequested(int column)
    signal groupKey(string kind)

    SystemPalette { id: sys; colorGroup: SystemPalette.Active }
    FontMetrics { id: fontMetrics }

    // Model access: `model` is the Rust Backend (a QAbstractListModel).
    // Plain JS cache (mutating its field does not notify), so bindings may call allNames().
    readonly property var _cache: ({ names: null })
    function allNames() {
        if (_cache.names === null) _cache.names = model ? JSON.parse(model.rowNames()) : []
        return _cache.names
    }
    // For the self-test: the instantiated delegate for row i (null if not created).
    function delegateItem(i) { return list.itemAtIndex(i) }
    function nameAt(i) { return model ? model.rowName(i) : "" }
    function upAt(i) { return model ? model.rowIsUp(i) : false }
    function dirAt(i) { return model ? model.rowIsDir(i) : false }

    function cellText(r, c) {
        switch (c) {
        case 0: return r.name + (r.encrypted ? "*" : "")
        case 1: return r.size
        case 2: return r.packed
        case 3: return r.kind
        case 4: return r.modified
        case 5: return r.crc
        case 6: return r.method
        case 7: return r.attrs
        }
        return ""
    }
    function selectedNames() {
        if (selCount === 0) return []
        return allNames().filter(function (n) { return selected[n] === true })
    }
    function recount() {
        var c = 0
        for (var k in selected) if (selected[k] === true) c++
        selCount = c
    }
    function setSelection(names) {
        var s = {}
        for (var i = 0; i < names.length; i++) s[names[i]] = true
        selected = s
        recount()
    }
    function addToSelection(names, on) {
        var s = Object.assign({}, selected)
        for (var i = 0; i < names.length; i++) s[names[i]] = on
        selected = s
        recount()
    }
    function clearSelection() { setSelection([]) }
    function selectAll() { setSelection(allNames()) }
    function invertSelection() {
        setSelection(allNames().filter(function (n) { return selected[n] !== true }))
    }
    function toggle(i) {
        if (i < 0 || i >= count || upAt(i)) return
        var n = nameAt(i)
        addToSelection([n], selected[n] !== true)
    }
    function selectRange(a, b) {
        var lo = Math.max(0, Math.min(a, b)), hi = Math.min(count - 1, Math.max(a, b)), n = []
        for (var i = lo; i <= hi; i++) if (!upAt(i)) n.push(nameAt(i))
        setSelection(n)
    }
    function setCurrent(i, mods) {
        if (count === 0) return
        i = Math.max(0, Math.min(count - 1, i))
        currentIndex = i
        list.positionViewAtIndex(i, ListView.Contain)
        if (mods & Qt.ShiftModifier) {
            selectRange(anchorIndex, i)
        } else if (!(mods & Qt.ControlModifier)) {
            anchorIndex = i
            if (upAt(i)) clearSelection()
            else setSelection([nameAt(i)])
        }
    }
    function currentName() { return currentIndex < count ? nameAt(currentIndex) : "" }
    // Names to act on: the selection, or the focused item if nothing is selected.
    function targetNames() {
        var s = selectedNames()
        if (s.length === 0 && currentIndex < count && !upAt(currentIndex)) s = [nameAt(currentIndex)]
        return s
    }
    function indexOfName(name) {
        for (var i = 0; i < count; i++) if (nameAt(i) === name) return i
        return -1
    }
    function focusNames(names) {
        var idx = names.length > 0 ? indexOfName(names[0]) : -1
        if (idx >= 0) {
            currentIndex = idx
            anchorIndex = idx
            setSelection(names)
            list.positionViewAtIndex(idx, ListView.Center)
        } else {
            currentIndex = 0
            anchorIndex = 0
            clearSelection()
            list.positionViewAtBeginning()
        }
        ft.forceActiveFocus()
    }
    Connections {
        target: ft.model
        function onModelReset() {
            ft._cache.names = null
            if (ft.selCount > 0) {
                var all = ft.allNames()
                ft.setSelection(all.filter(function (n) { return ft.selected[n] === true }))
            }
            if (ft.currentIndex >= ft.count) ft.currentIndex = Math.max(0, ft.count - 1)
        }
    }

    function startRename() {
        if (currentIndex >= count || upAt(currentIndex)) return
        var name = nameAt(currentIndex)
        list.positionViewAtIndex(currentIndex, ListView.Contain)
        var item = list.itemAtIndex(currentIndex)
        if (!item) return
        var p = item.mapToItem(ft, 22, 0)
        renameField.oldName = name
        renameField.text = name
        renameField.x = p.x
        renameField.y = p.y
        renameField.width = Math.max(160, widths[0] - 24)
        renameField.visible = true
        renameField.forceActiveFocus()
        var dot = dirAt(currentIndex) ? -1 : name.lastIndexOf(".")
        renameField.select(0, dot > 0 ? dot : name.length)
    }

    function beginDrag(urls) {
        if (urls.length === 0) return
        dragProxy.Drag.mimeData = { "text/uri-list": urls.join("\r\n") + "\r\n" }
        dragProxy.Drag.active = true
    }

    Item {
        id: dragProxy
        Drag.dragType: Drag.Automatic
        Drag.supportedActions: Qt.CopyAction
        Drag.proposedAction: Qt.CopyAction
        Drag.onDragFinished: dragProxy.Drag.active = false
    }

    function toggleColumn(c) {
        var cols = extraColumns.slice()
        var i = cols.indexOf(c)
        if (i >= 0) cols.splice(i, 1)
        else cols.push(c)
        cols.sort()
        extraColumns = cols
    }

    Menu {
        id: columnMenu
        MenuItem { text: qsTr("Method"); checkable: true; checked: ft.extraColumns.indexOf(6) >= 0; onTriggered: ft.toggleColumn(6) }
        MenuItem { text: qsTr("Attributes"); checkable: true; checked: ft.extraColumns.indexOf(7) >= 0; onTriggered: ft.toggleColumn(7) }
    }

    Timer { id: typeTimer; interval: 900; onTriggered: ft.typed = "" }

    Keys.onPressed: (e) => {
        var page = Math.max(1, Math.floor(list.height / rowHeight) - 1)
        var m = e.modifiers
        switch (e.key) {
        case Qt.Key_Up: setCurrent(currentIndex - 1, m); break
        case Qt.Key_Down: setCurrent(currentIndex + 1, m); break
        case Qt.Key_PageUp: setCurrent(currentIndex - page, m); break
        case Qt.Key_PageDown: setCurrent(currentIndex + page, m); break
        case Qt.Key_Home: setCurrent(0, m); break
        case Qt.Key_End: setCurrent(count - 1, m); break
        case Qt.Key_Return:
        case Qt.Key_Enter: if (currentName() !== "") activated(currentName()); break
        case Qt.Key_Backspace: activated(".."); break
        case Qt.Key_Insert:
            toggle(currentIndex)
            setCurrent(currentIndex + 1, Qt.ControlModifier)
            break
        case Qt.Key_Space: toggle(currentIndex); break
        case Qt.Key_Plus: groupKey("select"); break
        case Qt.Key_Minus: groupKey("deselect"); break
        case Qt.Key_Asterisk: groupKey("invert"); break
        default:
            if (e.text.length === 1 && e.text >= " " && !(m & (Qt.ControlModifier | Qt.AltModifier))) {
                typed += e.text.toLowerCase()
                typeTimer.restart()
                var all = allNames(), off = count - all.length
                for (var i = 0; i < all.length; i++) {
                    if (all[i].toLowerCase().indexOf(typed) === 0) { setCurrent(i + off, 0); break }
                }
            } else {
                return
            }
        }
        e.accepted = true
    }

    ColumnLayout {
        anchors.fill: parent
        spacing: 0

        Rectangle {
            id: header
            Layout.fillWidth: true
            implicitHeight: ft.rowHeight + 2
            color: sys.button
            clip: true
            Row {
                x: -list.contentX
                Repeater {
                    model: ft.columns
                    delegate: Item {
                        id: hcell
                        required property int modelData
                        width: ft.widths[modelData]
                        height: header.height
                        Rectangle { anchors.right: parent.right; width: 1; height: parent.height; color: sys.mid }
                        Rectangle { anchors.bottom: parent.bottom; width: parent.width; height: 1; color: sys.mid }
                        Label {
                            anchors.fill: parent
                            anchors.leftMargin: 6
                            anchors.rightMargin: 16
                            verticalAlignment: Text.AlignVCenter
                            horizontalAlignment: (hcell.modelData === 1 || hcell.modelData === 2) ? Text.AlignRight : Text.AlignLeft
                            text: ft.colTitles[hcell.modelData]
                            elide: Text.ElideRight
                        }
                        Label {
                            anchors.right: parent.right
                            anchors.rightMargin: 5
                            anchors.verticalCenter: parent.verticalCenter
                            visible: ft.sortColumn === hcell.modelData
                            text: ft.sortAscending ? "▴" : "▾"
                            opacity: 0.7
                        }
                        MouseArea {
                            anchors.fill: parent
                            anchors.rightMargin: 5
                            acceptedButtons: Qt.LeftButton | Qt.RightButton
                            onClicked: (m) => {
                                if (m.button === Qt.RightButton) { if (ft.inArchive) columnMenu.popup() }
                                else ft.sortRequested(hcell.modelData)
                            }
                        }
                        MouseArea {
                            property real startX: 0
                            property real startW: 0
                            anchors.right: parent.right
                            width: 7
                            height: parent.height
                            cursorShape: Qt.SplitHCursor
                            onPressed: (m) => { startX = mapToItem(ft, m.x, 0).x; startW = ft.widths[hcell.modelData] }
                            onPositionChanged: (m) => {
                                if (!pressed) return
                                var w = Math.max(40, startW + mapToItem(ft, m.x, 0).x - startX)
                                var copy = ft.widths.slice()
                                copy[hcell.modelData] = w
                                ft.widths = copy
                            }
                        }
                    }
                }
            }
        }

        ListView {
            id: list
            Layout.fillWidth: true
            Layout.fillHeight: true
            clip: true
            model: ft.model
            boundsBehavior: Flickable.StopAtBounds
            flickableDirection: Flickable.HorizontalAndVerticalFlick
            contentWidth: Math.max(width, ft.totalWidth)
            reuseItems: true
            ScrollBar.vertical: ScrollBar { policy: ScrollBar.AsNeeded }
            ScrollBar.horizontal: ScrollBar { policy: ScrollBar.AsNeeded }

            Rectangle {
                parent: list
                anchors.fill: parent
                z: -1
                color: sys.base
                MouseArea {
                    anchors.fill: parent
                    acceptedButtons: Qt.LeftButton | Qt.RightButton
                    onPressed: (m) => {
                        ft.forceActiveFocus()
                        if (!(m.modifiers & Qt.ControlModifier)) ft.clearSelection()
                        if (m.button === Qt.RightButton) {
                            var p = mapToItem(ft, m.x, m.y)
                            ft.contextMenuRequested(p.x, p.y)
                        }
                    }
                }
            }

            delegate: Rectangle {
                id: rowItem
                required property int index
                required property string name
                required property bool isDir
                required property bool isUp
                required property string size
                required property string packed
                required property string kind
                required property string modified
                required property string crc
                required property string method
                required property string attrs
                required property string iconName
                required property bool encrypted
                readonly property bool isSel: ft.selCount >= 0 && ft.selected[name] === true && !isUp
                readonly property bool isCur: index === ft.currentIndex
                width: list.contentWidth
                height: ft.rowHeight
                color: isSel ? sys.highlight : (index % 2 ? sys.alternateBase : sys.base)

                Rectangle {
                    anchors.fill: parent
                    color: "transparent"
                    border.width: 1
                    border.color: rowItem.isSel ? sys.highlightedText : sys.highlight
                    opacity: 0.6
                    visible: rowItem.isCur && ft.activeFocus
                }

                Row {
                    height: parent.height
                    Repeater {
                        model: ft.columns
                        delegate: Item {
                            id: cell
                            required property int modelData
                            width: ft.widths[modelData]
                            height: rowItem.height
                            Kirigami.Icon {
                                id: icon
                                visible: cell.modelData === 0
                                source: rowItem.iconName
                                width: 16
                                height: 16
                                x: 4
                                anchors.verticalCenter: parent.verticalCenter
                                selected: rowItem.isSel
                            }
                            Label {
                                anchors.fill: parent
                                anchors.leftMargin: cell.modelData === 0 ? 26 : 6
                                anchors.rightMargin: 6
                                verticalAlignment: Text.AlignVCenter
                                horizontalAlignment: (cell.modelData === 1 || cell.modelData === 2) ? Text.AlignRight : Text.AlignLeft
                                text: ft.cellText(rowItem, cell.modelData)
                                color: rowItem.isSel ? sys.highlightedText : sys.text
                                elide: cell.modelData === 0 ? Text.ElideMiddle : Text.ElideRight
                                font.family: cell.modelData === 5 ? "monospace" : Qt.application.font.family
                            }
                        }
                    }
                }

                MouseArea {
                    id: ma
                    anchors.fill: parent
                    acceptedButtons: Qt.LeftButton | Qt.RightButton
                    property point pressAt
                    property bool dragged: false
                    property bool pendingSingle: false
                    onPressed: (m) => {
                        ft.forceActiveFocus()
                        renameField.visible = false
                        pressAt = Qt.point(m.x, m.y)
                        dragged = false
                        pendingSingle = false
                        if (m.button === Qt.RightButton) {
                            if (!rowItem.isSel) ft.setCurrent(rowItem.index, 0)
                            var p = mapToItem(ft, m.x, m.y)
                            ft.contextMenuRequested(p.x, p.y)
                            return
                        }
                        if (m.modifiers & Qt.ControlModifier) {
                            ft.currentIndex = rowItem.index
                            ft.anchorIndex = rowItem.index
                            ft.toggle(rowItem.index)
                        } else if (m.modifiers & Qt.ShiftModifier) {
                            ft.setCurrent(rowItem.index, Qt.ShiftModifier)
                        } else if (rowItem.isSel && ft.selCount > 1) {
                            pendingSingle = true
                            ft.currentIndex = rowItem.index
                        } else {
                            ft.setCurrent(rowItem.index, 0)
                        }
                    }
                    onReleased: if (pendingSingle && !dragged) ft.setCurrent(rowItem.index, 0)
                    onPositionChanged: (m) => {
                        if (!pressed || dragged || rowItem.isUp || !(pressedButtons & Qt.LeftButton)) return
                        if (Math.abs(m.x - pressAt.x) + Math.abs(m.y - pressAt.y) > 10) {
                            dragged = true
                            if (!rowItem.isSel) ft.setCurrent(rowItem.index, 0)
                            ft.dragOutRequested()
                        }
                    }
                    onDoubleClicked: (m) => { if (m.button === Qt.LeftButton) ft.activated(rowItem.name) }
                }
            }
        }
    }

    DropArea {
        anchors.fill: parent
        onEntered: (drag) => {
            if (drag.source === dragProxy || !drag.hasUrls) drag.accepted = false
            else drag.accept(Qt.CopyAction)
        }
        onDropped: (drop) => {
            if (drop.source === dragProxy || !drop.hasUrls) return
            drop.accept(Qt.CopyAction)
            var u = []
            for (var i = 0; i < drop.urls.length; i++) u.push(drop.urls[i].toString())
            ft.filesDropped(u)
        }
    }

    TextField {
        id: renameField
        property string oldName: ""
        visible: false
        z: 10
        height: ft.rowHeight + 4
        onAccepted: {
            visible = false
            if (text !== oldName && text.length > 0) ft.renameRequested(oldName, text)
            ft.forceActiveFocus()
        }
        Keys.onEscapePressed: { visible = false; ft.forceActiveFocus() }
        onActiveFocusChanged: if (!activeFocus) visible = false
    }
}
