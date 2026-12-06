#include "host.h"

#include <QApplication>
#include <QClipboard>
#include <QDBusConnection>
#include <QDBusMessage>
#include <QDBusObjectPath>
#include <QAction>
#include <QDBusConnectionInterface>
#include <QDBusError>
#include <QHash>
#include <QDBusReply>
#include <QDBusVirtualObject>
#include <QVariantMap>
#include <QMimeData>
#include <QUrl>
#include <QFile>
#include <QIcon>
#include <QMimeDatabase>
#include <QQmlApplicationEngine>
#include <QQuickStyle>
#include <QQuickWindow>
#include <QWindow>
#ifdef KOFFER_HAVE_KWINDOWSYSTEM
#include <KWindowEffects>
#endif
#include <QLocale>
#include <QStandardPaths>
#include <QTranslator>

int32_t koffer_run(bool headless)
{
    static int argc = 1;
    static char arg0[] = "koffer";
    static char *argv[] = {arg0, nullptr};
    QApplication::setApplicationName(QStringLiteral("koffer"));
    QApplication::setApplicationDisplayName(QStringLiteral("Koffer"));
    QApplication::setOrganizationName(QStringLiteral("Koffer"));
    QApplication::setDesktopFileName(QStringLiteral("org.koffer.Koffer"));
    QApplication app(argc, argv);
    QApplication::setWindowIcon(QIcon::fromTheme(QStringLiteral("org.koffer.Koffer"), QIcon::fromTheme(QStringLiteral("package-x-generic"))));
    // Translations: koffer_<locale>.qm from KOFFER_TRANSLATIONS, the user's data dir, or the install prefix.
    auto *translator = new QTranslator(&app);
    QStringList dirs;
    if (!qEnvironmentVariableIsEmpty("KOFFER_TRANSLATIONS"))
        dirs << qEnvironmentVariable("KOFFER_TRANSLATIONS");
    dirs << QStandardPaths::writableLocation(QStandardPaths::GenericDataLocation) + QStringLiteral("/koffer/translations")
         << QCoreApplication::applicationDirPath() + QStringLiteral("/../share/koffer/translations")
         << QStringLiteral("/usr/share/koffer/translations");
    for (const QString &dir : dirs) {
        if (translator->load(QLocale(), QStringLiteral("koffer"), QStringLiteral("_"), dir)) {
            QCoreApplication::installTranslator(translator);
            break;
        }
    }
    if (qEnvironmentVariableIsEmpty("QT_QUICK_CONTROLS_STYLE"))
        QQuickStyle::setStyle(QStringLiteral("org.kde.desktop"));
    // Lets the main window go translucent when the frosted setting is on.
    QQuickWindow::setDefaultAlphaBuffer(true);
    QQmlApplicationEngine engine;
    engine.setInitialProperties({{QStringLiteral("headless"), headless}});
    engine.loadFromModule("org.koffer.app", "Main");
    if (engine.rootObjects().isEmpty())
        return 1;
    return app.exec();
}

rust::String mime_info(rust::Str file_name, bool is_dir)
{
    static QMimeDatabase db;
    if (is_dir)
        return rust::String("folder\nFolder");
    const QString name = QString::fromUtf8(file_name.data(), qsizetype(file_name.size()));
    const QMimeType mt = db.mimeTypeForFile(name, QMimeDatabase::MatchExtension);
    QString icon = mt.iconName();
    if (!QIcon::hasThemeIcon(icon))
        icon = mt.genericIconName();
    QString comment = mt.comment();
    if (mt.isDefault()) {
        int dot = name.lastIndexOf(QLatin1Char('.'));
        comment = dot > 0 ? name.mid(dot + 1).toUpper() + QStringLiteral(" File") : QStringLiteral("File");
        icon = QStringLiteral("unknown");
    }
    if (!comment.isEmpty())
        comment[0] = comment[0].toUpper();
    const QByteArray out = (icon + QLatin1Char('\n') + comment).toUtf8();
    return rust::String(out.constData(), size_t(out.size()));
}

bool move_to_trash(rust::Str path)
{
    QString p = QString::fromUtf8(path.data(), qsizetype(path.size()));
    return QFile::moveToTrash(p);
}

void set_clipboard(rust::Str text, bool as_urls)
{
    const QString t = QString::fromUtf8(text.data(), qsizetype(text.size()));
    auto *mime = new QMimeData;
    if (as_urls) {
        QList<QUrl> urls;
        for (const QString &line : t.split(QLatin1Char('\n'), Qt::SkipEmptyParts))
            urls << QUrl(line);
        mime->setUrls(urls);
        // lets Dolphin paste as a copy operation
        mime->setData(QStringLiteral("application/x-kde-cutselection"), QByteArray("0"));
    } else {
        mime->setText(t);
    }
    QGuiApplication::clipboard()->setMimeData(mime);
}

rust::String clipboard_paths()
{
    const QMimeData *mime = QGuiApplication::clipboard()->mimeData();
    QStringList out;
    if (mime && mime->hasUrls()) {
        for (const QUrl &u : mime->urls())
            if (u.isLocalFile())
                out << u.toLocalFile();
    } else if (mime && mime->hasText()) {
        for (const QString &line : mime->text().split(QLatin1Char('\n'), Qt::SkipEmptyParts))
            if (line.startsWith(QLatin1Char('/')))
                out << line.trimmed();
    }
    const QByteArray b = out.join(QLatin1Char('\n')).toUtf8();
    return rust::String(b.constData(), size_t(b.size()));
}

static QString qs(rust::Str s)
{
    return QString::fromUtf8(s.data(), qsizetype(s.size()));
}

bool notify(rust::Str summary, rust::Str body, rust::Str icon, rust::Str url)
{
    QDBusMessage msg = QDBusMessage::createMethodCall(QStringLiteral("org.freedesktop.Notifications"),
                                                      QStringLiteral("/org/freedesktop/Notifications"),
                                                      QStringLiteral("org.freedesktop.Notifications"),
                                                      QStringLiteral("Notify"));
    QVariantMap hints;
    hints.insert(QStringLiteral("desktop-entry"), QStringLiteral("org.koffer.Koffer"));
    if (url.size() > 0)
        hints.insert(QStringLiteral("x-kde-urls"), QStringList{qs(url)});
    msg << QStringLiteral("Koffer") << uint(0) << qs(icon) << qs(summary) << qs(body) << QStringList() << hints << int(-1);
    QDBusReply<uint> reply = QDBusConnection::sessionBus().call(msg, QDBus::Block, 2000);
    return reply.isValid();
}

static QDBusMessage jobCall(rust::Str path, const char *method)
{
    return QDBusMessage::createMethodCall(QStringLiteral("org.kde.kuiserver"), qs(path), QStringLiteral("org.kde.JobViewV2"),
                                          QString::fromLatin1(method));
}

// The notification's Cancel / Pause / Resume buttons arrive as D-Bus signals on the job view. With no
// moc here, each signal triggers a QAction (a ready-made slot) whose triggered() calls back into Rust.
static QHash<QString, QList<QAction *>> jobActions;

rust::String jobview_start(rust::Str title, rust::Str icon, uint64_t id, rust::Fn<void(uint64_t, int32_t)> handler)
{
    QDBusMessage m = QDBusMessage::createMethodCall(QStringLiteral("org.kde.kuiserver"), QStringLiteral("/JobViewServer"),
                                                    QStringLiteral("org.kde.JobViewServer"), QStringLiteral("requestView"));
    m << QStringLiteral("Koffer") << qs(icon) << int(1 | 2); // Killable | Suspendable
    QDBusReply<QDBusObjectPath> r = QDBusConnection::sessionBus().call(m, QDBus::Block, 1500);
    if (!r.isValid())
        return rust::String();
    const QString viewPath = r.value().path();
    const QByteArray path = viewPath.toUtf8();
    rust::Str p(path.constData(), size_t(path.size()));
    QDBusMessage info = jobCall(p, "setInfoMessage");
    info << qs(title);
    QDBusConnection::sessionBus().send(info);
    const char *signalNames[] = {"cancelRequested", "suspendRequested", "resumeRequested"};
    QList<QAction *> actions;
    for (int action = 0; action < 3; ++action) {
        auto *a = new QAction(QCoreApplication::instance());
        QObject::connect(a, &QAction::triggered, [handler, id, action]() { handler(id, action); });
        QDBusConnection::sessionBus().connect(QString(), viewPath, QStringLiteral("org.kde.JobViewV2"),
                                              QString::fromLatin1(signalNames[action]), a, SLOT(trigger()));
        actions << a;
    }
    jobActions.insert(viewPath, actions);
    return rust::String(path.constData(), size_t(path.size()));
}

void jobview_update(rust::Str path, uint32_t percent, rust::Str file, rust::Str time)
{
    QDBusMessage pct = jobCall(path, "setPercent");
    pct << uint(percent);
    QDBusConnection::sessionBus().send(pct);
    if (file.size() > 0) {
        QDBusMessage f = jobCall(path, "setDescriptionField");
        f << uint(0) << QStringLiteral("File") << qs(file);
        QDBusConnection::sessionBus().send(f);
    }
    if (time.size() > 0) {
        QDBusMessage t = jobCall(path, "setDescriptionField");
        t << uint(1) << QStringLiteral("Time") << qs(time);
        QDBusConnection::sessionBus().send(t);
    }
}

void jobview_speed(rust::Str path, uint64_t bytesPerSecond)
{
    QDBusMessage m = jobCall(path, "setSpeed");
    m << qulonglong(bytesPerSecond);
    QDBusConnection::sessionBus().send(m);
}

bool grab_window(rust::Str title, rust::Str path)
{
    // renders the window's scene into an image; works offscreen too, frame and all window content
    const QString want = qs(title);
    for (QWindow *w : QGuiApplication::topLevelWindows()) {
        auto *qw = qobject_cast<QQuickWindow *>(w);
        if (qw && qw->isVisible() && qw->title() == want)
            return qw->grabWindow().save(qs(path), "PNG");
    }
    return false;
}

bool jobview_available()
{
    QDBusConnectionInterface *bus = QDBusConnection::sessionBus().interface();
    return bus && bus->isServiceRegistered(QStringLiteral("org.kde.kuiserver")).value();
}

void jobview_suspend(rust::Str path, bool suspended)
{
    QDBusMessage m = jobCall(path, "setSuspended");
    m << suspended;
    QDBusConnection::sessionBus().send(m);
}

void jobview_finish(rust::Str path, rust::Str error)
{
    for (QAction *a : jobActions.take(qs(path)))
        a->deleteLater();
    QDBusMessage m = jobCall(path, "terminate");
    m << qs(error);
    QDBusConnection::sessionBus().send(m);
}

static QDBusMessage walletCall(const char *method)
{
    return QDBusMessage::createMethodCall(QStringLiteral("org.kde.kwalletd6"), QStringLiteral("/modules/kwalletd6"),
                                          QStringLiteral("org.kde.KWallet"), QString::fromLatin1(method));
}
static const QString kWalletFolder = QStringLiteral("Koffer Archives");
// passwords saved while the app was still called QRAR
static const QString kLegacyWalletFolder = QStringLiteral("QRAR Archives");
static const QString kAppId = QStringLiteral("Koffer");

bool wallet_available()
{
    QDBusReply<bool> r = QDBusConnection::sessionBus().call(walletCall("isEnabled"), QDBus::Block, 1500);
    return r.isValid() && r.value();
}

// Opens the local wallet; KWallet may ask the user to unlock it or allow Koffer. Returns -1 on failure.
static int walletHandle()
{
    if (!wallet_available())
        return -1;
    QDBusReply<QString> w = QDBusConnection::sessionBus().call(walletCall("localWallet"), QDBus::Block, 1500);
    if (!w.isValid())
        return -1;
    QDBusMessage o = walletCall("open");
    o << w.value() << qlonglong(0) << kAppId;
    QDBusReply<int> h = QDBusConnection::sessionBus().call(o, QDBus::Block, 120000);
    return h.isValid() ? h.value() : -1;
}

rust::String wallet_read(rust::Str key)
{
    const int h = walletHandle();
    if (h < 0)
        return rust::String();
    QDBusMessage m = walletCall("readPassword");
    m << h << kWalletFolder << qs(key) << kAppId;
    QDBusReply<QString> r = QDBusConnection::sessionBus().call(m, QDBus::Block, 5000);
    QString value = r.isValid() ? r.value() : QString();
    if (value.isEmpty()) {
        QDBusMessage legacy = walletCall("readPassword");
        legacy << h << kLegacyWalletFolder << qs(key) << kAppId;
        QDBusReply<QString> lr = QDBusConnection::sessionBus().call(legacy, QDBus::Block, 5000);
        if (lr.isValid())
            value = lr.value();
    }
    const QByteArray v = value.toUtf8();
    return rust::String(v.constData(), size_t(v.size()));
}

bool wallet_write(rust::Str key, rust::Str value)
{
    const int h = walletHandle();
    if (h < 0)
        return false;
    QDBusMessage f = walletCall("createFolder");
    f << h << kWalletFolder << kAppId;
    QDBusConnection::sessionBus().call(f, QDBus::Block, 5000);
    QDBusMessage m = walletCall("writePassword");
    m << h << kWalletFolder << qs(key) << qs(value) << kAppId;
    QDBusReply<int> r = QDBusConnection::sessionBus().call(m, QDBus::Block, 5000);
    return r.isValid() && r.value() == 0;
}

void set_window_blur(bool enabled)
{
#ifdef KOFFER_HAVE_KWINDOWSYSTEM
    for (QWindow *w : QGuiApplication::topLevelWindows())
        if (w->objectName() == QLatin1String("kofferMain"))
            KWindowEffects::enableBlurBehind(w, enabled);
#else
    Q_UNUSED(enabled);
#endif
}

// ---------- drag-out from archives (Ark's DnD extract protocol) ----------

namespace {
const QString kDndPath = QStringLiteral("/DndExtract");
const QString kDndIface = QStringLiteral("org.kde.ark.DndExtract");

class DndExtractObject : public QDBusVirtualObject
{
public:
    explicit DndExtractObject(rust::Fn<void(rust::Str)> handler) : m_handler(handler) {}

    bool handleMessage(const QDBusMessage &message, const QDBusConnection &connection) override
    {
        if (message.interface() != kDndIface || message.member() != QStringLiteral("extractSelectedFilesTo"))
            return false;
        const QVariantList args = message.arguments();
        if (args.size() != 1 || !args.first().canConvert<QString>()) {
            connection.send(message.createErrorReply(QDBusError::InvalidArgs, QStringLiteral("expected one string")));
            return true;
        }
        // reply first: the caller (the file manager) waits for it, and extraction runs as a job
        connection.send(message.createReply());
        const QByteArray dir = args.first().toString().toUtf8();
        m_handler(rust::Str(dir.constData(), size_t(dir.size())));
        return true;
    }

    QString introspect(const QString &path) const override
    {
        Q_UNUSED(path)
        return QStringLiteral(
            "<interface name=\"org.kde.ark.DndExtract\">"
            "<method name=\"extractSelectedFilesTo\"><arg name=\"path\" type=\"s\" direction=\"in\"/></method>"
            "</interface>");
    }

private:
    rust::Fn<void(rust::Str)> m_handler;
};
}

rust::String dnd_register(rust::Fn<void(rust::Str)> handler)
{
    static bool registered = false;
    QDBusConnection bus = QDBusConnection::sessionBus();
    if (!bus.isConnected())
        return rust::String();
    if (!registered) {
        auto *obj = new DndExtractObject(handler);
        obj->setParent(QCoreApplication::instance());
        if (!bus.registerVirtualObject(kDndPath, obj)) {
            delete obj;
            return rust::String();
        }
        registered = true;
    }
    return rust::String(bus.baseService().toStdString());
}

bool dnd_call_self(rust::Str dir)
{
    QDBusConnection bus = QDBusConnection::sessionBus();
    if (!bus.isConnected())
        return false;
    QDBusMessage m = QDBusMessage::createMethodCall(bus.baseService(), kDndPath, kDndIface, QStringLiteral("extractSelectedFilesTo"));
    m.setArguments({QString::fromUtf8(dir.data(), qsizetype(dir.size()))});
    return bus.send(m);
}

rust::String format_size(uint64_t bytes)
{
    return rust::String(QLocale().formattedDataSize(qint64(bytes), 1).toStdString());
}
