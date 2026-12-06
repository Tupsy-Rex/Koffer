import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import org.kde.kirigami as Kirigami

// Details-view file list: sortable/resizable columns, Ctrl/Shift/Insert selection, type-ahead,
// inline rename, drag out to the file manager and drop in from it.
FocusScope {
    id: ft
    property var model: null
    // "details" (columns), "list" (small icons flowing in columns) or "icons" (large icon grid)
    property string viewMode: "details"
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
    readonly property int rowHeight: Math.max(22, fontMetrics.height + 5) // Dolphin: 22 px at the default font
    property var selected: ({})
    property int selCount: 0
    property int currentIndex: 0
    property int anchorIndex: 0
    property string typed: ""

    signal activated(string name)
    signal contextMenuRequested(real x, real y)
    signal dragOutRequested
    signal expandToggled(string name)
    // room left under the last row for what lies over the list's bottom edge (the status box)
    property int bottomInset: 0
    // height of the horizontal scrollbar while it shows, so the status box can sit above it
    readonly property real hBarHeight: {
        var b = viewMode === "details" ? listHBar : gridHBar
        return b.size < 1 ? b.height : 0
    }
    signal filesDropped(var urls)
    // rows dragged inside the open archive and dropped on a folder row (or ".." = one folder up)
    signal moveRequested(var names, string target)
    // the rows being dragged, and the row a drag inside the archive would move them into
    property var dragNames: []
    // Icons view: row name -> file URL of its thumbnail (filled in by the backend as they are made)
    property var thumbs: ({})
    property int dropRow: -1
    signal renameRequested(string oldName, string newName)
    signal sortRequested(int column)
    signal groupKey(string kind)
    signal filterKey

    SystemPalette { id: sys; colorGroup: SystemPalette.Active }
    // Below 1 in frosted mode so the blurred desktop shows through the list.
    property real bgAlpha: 1
    function bg(c) { return bgAlpha >= 1 ? c : Qt.rgba(c.r, c.g, c.b, bgAlpha) }
    FontMetrics { id: fontMetrics }

    // Model access: `model` is the Rust Backend (a QAbstractListModel).
    // Plain JS cache (mutating its field does not notify), so bindings may call allNames().
    readonly property var _cache: ({ names: null })
    function allNames() {
        if (_cache.names === null) _cache.names = model ? JSON.parse(model.rowNames()) : []
        return _cache.names
    }
    // The view currently shown.
    function view() { return viewMode === "details" ? list : grid }
    // For the self-test: the instantiated delegate for row i (null if not created).
    function delegateItem(i) { return view().itemAtIndex(i) }
    function nameAt(i) { return model ? model.rowName(i) : "" }
    function upAt(i) { return model ? model.rowIsUp(i) : false }
    function dirAt(i) { return model ? model.rowIsDir(i) : false }

    // Details view tree, like Dolphin: Right opens a folder (or steps into it), Left closes it
    // (or steps up to the folder it is in)
    function treeKey(right) {
        var it = list.itemAtIndex(currentIndex)
        if (!it || it.isUp) return
        if (right) {
            if (it.hasChildren && !it.expanded) expandToggled(it.name)
            else if (it.expanded) setCurrent(currentIndex + 1, 0)
        } else if (it.expanded) {
            expandToggled(it.name)
        } else if (it.depth > 0) {
            setCurrent(indexOfName(it.name.substring(0, it.name.lastIndexOf("/"))), 0)
        }
    }

    function cellText(r, c) {
        switch (c) {
        case 0: return r.label + (r.encrypted ? "*" : "")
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
    // Whether a folder that contains `name` (a tree path like "docs/sub/file") is selected:
    // selecting a folder selects everything in it.
    function included(name) {
        for (var i = name.lastIndexOf("/"); i > 0; i = name.lastIndexOf("/")) {
            name = name.substring(0, i)
            if (selected[name] === true) return true
        }
        return false
    }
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
        reveal(i)
        if (mods & Qt.ShiftModifier) {
            selectRange(anchorIndex, i)
        } else if (!(mods & Qt.ControlModifier)) {
            anchorIndex = i
            if (upAt(i)) clearSelection()
            else setSelection([nameAt(i)])
        }
    }
    // Scrolls row i into view, above the status box that lies over the list's bottom edge.
    function reveal(i) {
        var v = view()
        v.positionViewAtIndex(i, ListView.Contain)
        var it = v.itemAtIndex(i)
        if (!it) return
        var over = it.y + it.height - v.contentY - (v.height - bottomInset)
        if (over > 0) v.contentY += over
    }
    function currentName() { return currentIndex < count ? nameAt(currentIndex) : "" }
    // Names to act on: the selection, or the focused item if nothing is selected.
    function targetNames() {
        var s = selectedNames()
        if (s.length === 0 && currentIndex < count && !upAt(currentIndex)) s = [nameAt(currentIndex)]
        return s
    }
    function indexOfName(name) { return model ? model.rowIndex(name) : -1 }
    function focusNames(names) {
        var idx = names.length > 0 ? indexOfName(names[0]) : -1
        if (idx >= 0) {
            currentIndex = idx
            anchorIndex = idx
            setSelection(names)
            view().positionViewAtIndex(idx, ListView.Center)
        } else {
            currentIndex = 0
            anchorIndex = 0
            clearSelection()
            view().positionViewAtBeginning()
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
            // another folder or archive: the old thumbnails do not belong to these names
            if (ft.thumbsFor !== ft.model.location) { ft.thumbs = ({}); ft.thumbsFor = ft.model.location }
            if (ft.viewMode === "icons") thumbTimer.restart()
        }
        function onThumbnailsReady(info) {
            var add = JSON.parse(info), t = Object.assign({}, ft.thumbs)
            for (var k in add) t[k] = add[k]
            ft.thumbs = t
        }
    }
    // thumbnails for the Icons view: asked for (again) when the listing or the view changes
    property string thumbsFor: ""
    onViewModeChanged: if (viewMode === "icons") thumbTimer.restart()
    Timer {
        id: thumbTimer
        interval: 150
        onTriggered: {
            if (!ft.model || ft.viewMode !== "icons") return
            ft.model.requestThumbnails(JSON.stringify(ft.allNames()))
        }
    }

    function startRename() {
        if (currentIndex >= count || upAt(currentIndex)) return
        var name = nameAt(currentIndex)
        view().positionViewAtIndex(currentIndex, ListView.Contain)
        var item = view().itemAtIndex(currentIndex)
        if (!item) return
        var p = viewMode === "icons" ? item.mapToItem(ft, 0, item.height - rowHeight - 4) : item.mapToItem(ft, 22, 0)
        renameField.oldName = name
        renameField.text = name
        renameField.x = p.x
        renameField.y = p.y
        renameField.width = viewMode === "details" ? Math.max(160, widths[0] - 24) : Math.max(160, grid.cellWidth)
        renameField.visible = true
        renameField.forceActiveFocus()
        var dot = dirAt(currentIndex) ? -1 : name.lastIndexOf(".")
        renameField.select(0, dot > 0 ? dot : name.length)
    }

    // ---- mouse handling shared by all three views (ma = the delegate's MouseArea) ----
    function rowPressed(ma, index, isSel, m) {
        ft.forceActiveFocus()
        renameField.visible = false
        ma.pressAt = Qt.point(m.x, m.y)
        ma.dragged = false
        ma.pendingSingle = false
        if (m.button === Qt.RightButton) {
            if (!isSel) setCurrent(index, 0)
            var p = ma.mapToItem(ft, m.x, m.y)
            contextMenuRequested(p.x, p.y)
            return
        }
        if (m.modifiers & Qt.ControlModifier) {
            currentIndex = index
            anchorIndex = index
            toggle(index)
        } else if (m.modifiers & Qt.ShiftModifier) {
            setCurrent(index, Qt.ShiftModifier)
        } else if (isSel && selCount > 1) {
            ma.pendingSingle = true
            currentIndex = index
        } else {
            setCurrent(index, 0)
        }
    }
    function rowReleased(ma, index) {
        if (ma.pendingSingle && !ma.dragged) setCurrent(index, 0)
    }
    function rowMoved(ma, index, isSel, isUp, m) {
        if (!ma.pressed || ma.dragged || isUp || !(ma.pressedButtons & Qt.LeftButton)) return
        if (Math.abs(m.x - ma.pressAt.x) + Math.abs(m.y - ma.pressAt.y) > 10) {
            ma.dragged = true
            if (!isSel) setCurrent(index, 0)
            dragOutRequested()
        }
    }
    function backgroundPressed(area, m) {
        ft.forceActiveFocus()
        if (!(m.modifiers & Qt.ControlModifier)) clearSelection()
        if (m.button === Qt.RightButton) {
            var p = area.mapToItem(ft, m.x, m.y)
            contextMenuRequested(p.x, p.y)
        }
    }

    // `mime`: format -> data, from backend.dragData (file URLs, or the archive drop-extract marker)
    // Whether the dragged rows can move into row `i`: a folder (or "..") inside the open archive
    // that is not one of them and not inside one of them.
    function canMoveInto(i) {
        if (!inArchive || i < 0 || i >= count || dragNames.length === 0) return false
        if (upAt(i)) return true
        if (!dirAt(i)) return false
        var n = nameAt(i)
        for (var k = 0; k < dragNames.length; k++) if (n === dragNames[k] || n.startsWith(dragNames[k] + "/")) return false
        return true
    }
    // the row under a point of the table, -1 for none
    function rowAtPoint(x, y) {
        var v = view(), p = ft.mapToItem(v, x, y)
        return v.indexAt(p.x + v.contentX, p.y + v.contentY)
    }
    function beginDrag(mime, names) {
        if (Object.keys(mime).length === 0) return
        dragNames = names || []
        dragProxy.Drag.mimeData = mime
        dragProxy.Drag.active = true
    }

    Item {
        id: dragProxy
        Drag.dragType: Drag.Automatic
        Drag.supportedActions: Qt.CopyAction
        Drag.proposedAction: Qt.CopyAction
        Drag.onDragFinished: { dragProxy.Drag.active = false; ft.dropRow = -1 }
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
        var m = e.modifiers
        var perRow = viewMode === "icons" ? Math.max(1, Math.floor(grid.width / grid.cellWidth)) : 1
        var perCol = viewMode === "list" ? Math.max(1, Math.floor(grid.height / grid.cellHeight)) : 1
        var page = viewMode === "details" ? Math.max(1, Math.floor(list.height / rowHeight) - 1)
                 : viewMode === "icons" ? perRow * Math.max(1, Math.floor(grid.height / grid.cellHeight)) : perCol
        switch (e.key) {
        case Qt.Key_Up: setCurrent(currentIndex - perRow, m); break
        case Qt.Key_Down: setCurrent(currentIndex + perRow, m); break
        case Qt.Key_Left: if (viewMode === "details") { treeKey(false); break } setCurrent(currentIndex - perCol, m); break
        case Qt.Key_Right: if (viewMode === "details") { treeKey(true); break } setCurrent(currentIndex + perCol, m); break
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
        case Qt.Key_Slash: filterKey(); break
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
            visible: ft.viewMode === "details"
            Layout.fillWidth: true
            implicitHeight: ft.rowHeight + 2
            color: ft.bg(sys.button)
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
            bottomMargin: ft.bottomInset // the last row can scroll above the status box
            visible: ft.viewMode === "details"
            Layout.fillWidth: true
            Layout.fillHeight: true
            clip: true
            model: ft.viewMode === "details" ? ft.model : null
            boundsBehavior: Flickable.StopAtBounds
            flickableDirection: Flickable.HorizontalAndVerticalFlick
            contentWidth: Math.max(width, ft.totalWidth)
            reuseItems: true
            ScrollBar.vertical: ScrollBar { policy: ScrollBar.AsNeeded }
            ScrollBar.horizontal: ScrollBar { id: listHBar; policy: ScrollBar.AsNeeded }

            Rectangle {
                parent: list
                anchors.fill: parent
                z: -1
                color: ft.bg(sys.base)
                MouseArea {
                    id: listBg
                    anchors.fill: parent
                    acceptedButtons: Qt.LeftButton | Qt.RightButton
                    onPressed: (m) => ft.backgroundPressed(listBg, m)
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
                required property string label
                required property int depth
                required property bool hasChildren
                required property bool expanded
                readonly property bool isSel: ft.selCount >= 0 && ft.selected[name] === true && !isUp
                // inside a selected folder: part of the selection, shown lighter
                readonly property bool isIncl: !isSel && depth > 0 && ft.selCount > 0 && ft.included(name)
                readonly property bool isCur: index === ft.currentIndex
                // the expand arrow's strip, left of the icon; the row's MouseArea handles its clicks
                readonly property real arrowLeft: 4 + depth * 16
                readonly property bool arrowHovered: ma.containsMouse && onArrow(ma.mouseX)
                function onArrow(x) { return hasChildren && ft.columns[0] === 0 && x >= arrowLeft - 2 && x < arrowLeft + 18 }
                width: list.contentWidth
                height: ft.rowHeight
                color: isSel ? sys.highlight
                    : isIncl ? Qt.tint(ft.bg(index % 2 ? sys.alternateBase : sys.base), Qt.alpha(sys.highlight, 0.3))
                    : ft.bg(index % 2 ? sys.alternateBase : sys.base)

                Rectangle {
                    anchors.fill: parent
                    color: "transparent"
                    border.width: 1
                    border.color: rowItem.isSel ? sys.highlightedText : sys.highlight
                    opacity: 0.6
                    visible: rowItem.isCur && ft.activeFocus
                }
                // the folder a drag inside the archive would move the rows into
                Rectangle {
                    anchors.fill: parent
                    color: Qt.alpha(sys.highlight, 0.25)
                    border.width: 2
                    border.color: sys.highlight
                    visible: rowItem.index === ft.dropRow
                }

                Row {
                    height: parent.height
                    z: 1 // above the row's MouseArea, so the expand arrow gets its clicks
                    Repeater {
                        model: ft.columns
                        delegate: Item {
                            id: cell
                            required property int modelData
                            width: ft.widths[modelData]
                            height: rowItem.height
                            // Dolphin-style tree: an arrow opens a folder in place
                            readonly property int indent: 4 + rowItem.depth * 16
                            Kirigami.Icon {
                                id: expander
                                objectName: "expander"
                                visible: cell.modelData === 0 && rowItem.hasChildren
                                source: rowItem.expanded ? "go-down-symbolic" : (Qt.application.layoutDirection === Qt.RightToLeft ? "go-previous-symbolic" : "go-next-symbolic")
                                width: 12
                                height: 12
                                x: cell.indent + 2
                                anchors.verticalCenter: parent.verticalCenter
                                color: rowItem.isSel ? sys.highlightedText : sys.text
                                opacity: rowItem.arrowHovered ? 1 : 0.7
                            }
                            Kirigami.Icon {
                                id: icon
                                visible: cell.modelData === 0
                                source: rowItem.iconName
                                width: 16
                                height: 16
                                x: rowItem.isUp ? 4 : cell.indent + 18
                                anchors.verticalCenter: parent.verticalCenter
                                selected: rowItem.isSel
                            }
                            Label {
                                anchors.fill: parent
                                anchors.leftMargin: cell.modelData === 0 ? icon.x + 22 : 6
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
                    hoverEnabled: true
                    property point pressAt
                    property bool dragged: false
                    property bool pendingSingle: false
                    onPressed: (m) => {
                        // a press on the arrow opens or closes the folder in place; nothing else
                        if (m.button === Qt.LeftButton && !m.modifiers && rowItem.onArrow(m.x)) {
                            ma.dragged = true
                            ft.expandToggled(rowItem.name)
                            return
                        }
                        ft.rowPressed(ma, rowItem.index, rowItem.isSel, m)
                    }
                    onReleased: ft.rowReleased(ma, rowItem.index)
                    onPositionChanged: (m) => ft.rowMoved(ma, rowItem.index, rowItem.isSel, rowItem.isUp, m)
                    onDoubleClicked: (m) => { if (m.button === Qt.LeftButton && !rowItem.onArrow(m.x)) ft.activated(rowItem.name) }
                }
            }
        }

        // List and Icons views
        GridView {
            id: grid
            bottomMargin: ft.bottomInset
            visible: ft.viewMode !== "details"
            Layout.fillWidth: true
            Layout.fillHeight: true
            clip: true
            model: ft.viewMode !== "details" ? ft.model : null
            flow: ft.viewMode === "list" ? GridView.FlowTopToBottom : GridView.FlowLeftToRight
            cellWidth: ft.viewMode === "list" ? 260 : 120
            cellHeight: ft.viewMode === "list" ? ft.rowHeight : 112
            boundsBehavior: Flickable.StopAtBounds
            reuseItems: true
            ScrollBar.vertical: ScrollBar { policy: ScrollBar.AsNeeded }
            ScrollBar.horizontal: ScrollBar { id: gridHBar; policy: ScrollBar.AsNeeded }

            Rectangle {
                parent: grid
                anchors.fill: parent
                z: -1
                color: ft.bg(sys.base)
                MouseArea {
                    id: gridBg
                    anchors.fill: parent
                    acceptedButtons: Qt.LeftButton | Qt.RightButton
                    onPressed: (m) => ft.backgroundPressed(gridBg, m)
                }
            }

            delegate: Item {
                id: cellItem
                required property int index
                required property string name
                required property bool isDir
                required property bool isUp
                required property string size
                required property string iconName
                required property bool encrypted
                readonly property bool isSel: ft.selCount >= 0 && ft.selected[name] === true && !isUp
                readonly property bool isCur: index === ft.currentIndex
                readonly property bool big: ft.viewMode === "icons"
                readonly property string thumb: big && !isDir && !isUp ? (ft.thumbs[name] || "") : ""
                width: grid.cellWidth
                height: grid.cellHeight

                Rectangle {
                    anchors.fill: parent
                    anchors.margins: 2
                    radius: 3
                    color: cellItem.isSel ? sys.highlight : cellItem.index === ft.dropRow ? Qt.alpha(sys.highlight, 0.25) : "transparent"
                    border.width: cellItem.index === ft.dropRow ? 2 : cellItem.isCur && ft.activeFocus ? 1 : 0
                    border.color: sys.highlight
                }
                Kirigami.Icon {
                    source: cellItem.iconName
                    visible: thumbImage.status !== Image.Ready
                    width: cellItem.big ? 64 : 16
                    height: width
                    x: cellItem.big ? (parent.width - width) / 2 : 6
                    y: cellItem.big ? 6 : (parent.height - height) / 2
                    selected: cellItem.isSel
                }
                // the picture itself, once its thumbnail is ready
                Image {
                    id: thumbImage
                    objectName: "thumb"
                    visible: status === Image.Ready
                    source: cellItem.thumb
                    x: 8
                    y: 6
                    width: parent.width - 16
                    height: 64
                    fillMode: Image.PreserveAspectFit
                    asynchronous: true
                    sourceSize.width: 128
                    sourceSize.height: 128
                }
                Label {
                    x: cellItem.big ? 4 : 28
                    y: cellItem.big ? 74 : 0
                    width: parent.width - (cellItem.big ? 8 : 34)
                    height: cellItem.big ? parent.height - 76 : parent.height
                    verticalAlignment: cellItem.big ? Text.AlignTop : Text.AlignVCenter
                    horizontalAlignment: cellItem.big ? Text.AlignHCenter : Text.AlignLeft
                    text: cellItem.name + (cellItem.encrypted ? "*" : "")
                    wrapMode: cellItem.big ? Text.WrapAtWordBoundaryOrAnywhere : Text.NoWrap
                    maximumLineCount: cellItem.big ? 2 : 1
                    elide: Text.ElideMiddle
                    color: cellItem.isSel ? sys.highlightedText : sys.text
                }
                MouseArea {
                    id: gma
                    anchors.fill: parent
                    acceptedButtons: Qt.LeftButton | Qt.RightButton
                    property point pressAt
                    property bool dragged: false
                    property bool pendingSingle: false
                    onPressed: (m) => ft.rowPressed(gma, cellItem.index, cellItem.isSel, m)
                    onReleased: ft.rowReleased(gma, cellItem.index)
                    onPositionChanged: (m) => ft.rowMoved(gma, cellItem.index, cellItem.isSel, cellItem.isUp, m)
                    onDoubleClicked: (m) => { if (m.button === Qt.LeftButton) ft.activated(cellItem.name) }
                    ToolTip.visible: containsMouse && cellItem.big && !cellItem.isUp
                    ToolTip.delay: 800
                    ToolTip.text: cellItem.name + (cellItem.isDir ? "" : "\n" + cellItem.size + " " + qsTr("bytes"))
                    hoverEnabled: cellItem.big
                }
            }
        }
    }

    DropArea {
        anchors.fill: parent
        onEntered: (drag) => {
            if (drag.source === dragProxy) {
                // inside the archive: rows can be dragged onto its folders
                if (!ft.inArchive) drag.accepted = false
                else ft.dropRow = ft.canMoveInto(ft.rowAtPoint(drag.x, drag.y)) ? ft.rowAtPoint(drag.x, drag.y) : -1
            } else if (!drag.hasUrls) drag.accepted = false
            else drag.accept(Qt.CopyAction)
        }
        onPositionChanged: (drag) => {
            if (drag.source !== dragProxy) return
            var i = ft.rowAtPoint(drag.x, drag.y)
            ft.dropRow = ft.canMoveInto(i) ? i : -1
            drag.accepted = ft.dropRow >= 0
        }
        onExited: ft.dropRow = -1
        onDropped: (drop) => {
            if (drop.source === dragProxy) {
                var i = ft.rowAtPoint(drop.x, drop.y)
                ft.dropRow = -1
                if (!ft.canMoveInto(i)) return
                drop.accept(Qt.CopyAction)
                ft.moveRequested(ft.dragNames, ft.upAt(i) ? ".." : ft.nameAt(i))
                return
            }
            if (!drop.hasUrls) return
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
