import QtQuick
import QtQuick.Controls
import QtQuick.Layouts

// Progress of the running operation: Background / Pause / Cancel.
Window {
    id: win
    property var backendRef
    property var mainWindow
    property int elapsed: 0
    property bool background: false
    // the speed-over-time graph: shown or not (remembered), and its data from the backend
    property bool graphOn: false
    property var history: ({ points: [], now: 0 })

    flags: Qt.Dialog
    modality: Qt.WindowModal
    width: 460
    height: layout.implicitHeight + 24
    minimumWidth: 380
    color: sys.window
    title: backendRef ? backendRef.jobTitle : ""

    SystemPalette { id: sys; colorGroup: SystemPalette.Active }

    function fmt(s) {
        var h = Math.floor(s / 3600), m = Math.floor(s / 60) % 60, sec = s % 60
        function two(n) { return n < 10 ? "0" + n : "" + n }
        return two(h) + ":" + two(m) + ":" + two(sec)
    }
    function open() {
        elapsed = 0
        background = false
        graphOn = !!JSON.parse(backendRef.settings()).speedGraph
        history = { points: [], now: 0 }
        refreshGraph()
        visible = true
        raise()
    }
    onClosing: (close) => {
        if (backendRef.busy) {
            close.accepted = false
            backendRef.cancelJob()
        }
    }

    function refreshGraph() {
        if (!graphOn) return
        history = JSON.parse(backendRef.jobSpeedHistory())
        graph.requestPaint()
    }
    function setGraph(on) {
        graphOn = on
        backendRef.saveSettings(JSON.stringify({ speedGraph: on }))
        refreshGraph()
    }
    function speedText(v) { return Qt.locale().formattedDataSize(Math.round(v)) + "/s" }
    // peak and average of the measured speed (stalls count as 0 in the average)
    readonly property real peak: history.points.reduce(function (m, p) { return Math.max(m, p[1]) }, 0)
    readonly property real average: history.points.length ? history.points.reduce(function (a, p) { return a + p[1] }, 0) / history.points.length : 0

    Timer {
        running: win.visible && win.graphOn && win.backendRef.busy
        interval: 1000
        repeat: true
        onTriggered: win.refreshGraph()
    }

    Timer {
        running: win.visible && !win.backendRef.paused
        interval: 1000
        repeat: true
        onTriggered: win.elapsed++
    }

    ColumnLayout {
        id: layout
        anchors.fill: parent
        anchors.margins: 12
        spacing: 6
        Label { text: win.backendRef.jobHeading; font.bold: true; Layout.fillWidth: true; elide: Text.ElideMiddle }
        Label { text: win.backendRef.jobFile; Layout.fillWidth: true; elide: Text.ElideMiddle; opacity: 0.85 }
        GridLayout {
            columns: 2
            Layout.fillWidth: true
            columnSpacing: 16
            Label { text: qsTr("Elapsed time"); Layout.fillWidth: true }
            Label { text: win.fmt(win.elapsed); Layout.alignment: Qt.AlignRight }
            Label { text: qsTr("Remaining time") }
            Label {
                Layout.alignment: Qt.AlignRight
                // measured speed when there is one, else extrapolated from the percentage so far
                text: win.backendRef.paused || win.backendRef.progress >= 100 ? "--:--:--"
                    : win.backendRef.jobEta >= 0 ? win.fmt(win.backendRef.jobEta)
                    : win.backendRef.progress > 0 ? win.fmt(Math.round(win.elapsed * (100 - win.backendRef.progress) / win.backendRef.progress))
                    : "--:--:--"
            }
            Label { text: qsTr("Speed") }
            Label { text: win.backendRef.jobSpeed !== "" ? win.backendRef.jobSpeed : "--"; Layout.alignment: Qt.AlignRight }
            Label { text: qsTr("Processed") }
            Label { text: win.backendRef.progress + "%"; Layout.alignment: Qt.AlignRight }
        }
        ProgressBar {
            Layout.fillWidth: true
            from: 0
            to: 100
            value: win.backendRef.progress
            indeterminate: win.backendRef.progress === 0 && win.elapsed > 1
        }
        Label { visible: win.backendRef.paused; text: qsTr("Paused"); font.bold: true; color: "#c27d0e" }
        ToolButton {
            text: qsTr("Speed &graph")
            icon.name: win.graphOn ? "arrow-down" : "arrow-right"
            onClicked: win.setGraph(!win.graphOn)
            Layout.leftMargin: -6
        }
        Item {
            visible: win.graphOn
            Layout.fillWidth: true
            Layout.preferredHeight: 120
            Rectangle {
                anchors.fill: parent
                color: Qt.rgba(sys.base.r, sys.base.g, sys.base.b, 1)
                border.color: Qt.rgba(sys.text.r, sys.text.g, sys.text.b, 0.2)
                radius: 3
            }
            Canvas {
                id: graph
                objectName: "speedGraph"
                anchors.fill: parent
                anchors.margins: 1
                onWidthChanged: requestPaint()
                onPaint: {
                    var ctx = getContext("2d")
                    ctx.reset()
                    var pts = win.history.points, w = width, h = height
                    // faint grid: quarters of the height
                    ctx.strokeStyle = Qt.rgba(sys.text.r, sys.text.g, sys.text.b, 0.08)
                    ctx.lineWidth = 1
                    for (var g = 1; g < 4; g++) { ctx.beginPath(); ctx.moveTo(0, Math.round(h * g / 4) + 0.5); ctx.lineTo(w, Math.round(h * g / 4) + 0.5); ctx.stroke() }
                    if (pts.length < 2) return
                    var tMax = Math.max(win.history.now, pts[pts.length - 1][0], 10)
                    var vMax = win.peak * 1.15 || 1
                    // typical spacing of the points: a much larger jump is a pause or a stall
                    var dts = []
                    for (var i = 1; i < pts.length; i++) dts.push(pts[i][0] - pts[i - 1][0])
                    dts.sort(function (a, b) { return a - b })
                    var gap = Math.max(dts[Math.floor(dts.length / 2)] * 3, 2)
                    function x(t) { return t / tMax * w }
                    function y(v) { return h - 2 - v / vMax * (h - 8) }
                    // one filled shape per run of points without a gap
                    var runs = [], run = [pts[0]]
                    for (i = 1; i < pts.length; i++) {
                        if (pts[i][0] - pts[i - 1][0] > gap) { runs.push(run); run = [] }
                        run.push(pts[i])
                    }
                    runs.push(run)
                    for (var r = 0; r < runs.length; r++) {
                        var p = runs[r]
                        ctx.beginPath()
                        ctx.moveTo(x(p[0][0]), h)
                        for (i = 0; i < p.length; i++) ctx.lineTo(x(p[i][0]), y(p[i][1]))
                        ctx.lineTo(x(p[p.length - 1][0]), h)
                        ctx.closePath()
                        ctx.fillStyle = Qt.rgba(sys.highlight.r, sys.highlight.g, sys.highlight.b, 0.25)
                        ctx.fill()
                        ctx.beginPath()
                        for (i = 0; i < p.length; i++) (i ? ctx.lineTo : ctx.moveTo).call(ctx, x(p[i][0]), y(p[i][1]))
                        ctx.strokeStyle = sys.highlight
                        ctx.lineWidth = 1.5
                        ctx.stroke()
                    }
                    // the average as a dashed line
                    ctx.setLineDash([4, 3])
                    ctx.strokeStyle = Qt.rgba(sys.text.r, sys.text.g, sys.text.b, 0.45)
                    ctx.lineWidth = 1
                    ctx.beginPath(); ctx.moveTo(0, y(win.average)); ctx.lineTo(w, y(win.average)); ctx.stroke()
                }
            }
            Label {
                anchors.left: parent.left
                anchors.top: parent.top
                anchors.margins: 6
                objectName: "graphLegend"
                font: Qt.font({ pointSize: Math.max(7, Qt.application.font.pointSize - 1) })
                opacity: 0.8
                text: win.history.points.length < 2 ? qsTr("Measuring...")
                    : qsTr("Peak %1  ·  Average %2").arg(win.speedText(win.peak)).arg(win.speedText(win.average))
            }
        }
        RowLayout {
            Layout.alignment: Qt.AlignRight
            Layout.topMargin: 6
            Button {
                text: win.background ? "&Foreground" : "&Background"
                onClicked: {
                    win.background = !win.background
                    win.backendRef.setBackground(win.background)
                    if (win.background && win.mainWindow && win.mainWindow.visible) win.mainWindow.showMinimized()
                    if (win.background) win.showMinimized()
                }
            }
            Button {
                text: win.backendRef.paused ? "&Continue" : "&Pause"
                onClicked: win.backendRef.setJobPaused(!win.backendRef.paused)
            }
            Button { text: qsTr("Cancel"); onClicked: win.backendRef.cancelJob() }
        }
    }
}
