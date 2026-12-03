#include "host.h"

#include <QApplication>
#include <QClipboard>
#include <QDBusConnection>
#include <QDBusMessage>
#include <QDBusReply>
#include <QVariantMap>
#include <QMimeData>
#include <QUrl>
#include <QFile>
#include <QIcon>
#include <QMimeDatabase>
#include <QQmlApplicationEngine>
#include <QQuickStyle>
#include <QLocale>
#include <QStandardPaths>
#include <QTranslator>

int32_t qrar_run(bool headless)
{
    static int argc = 1;
    static char arg0[] = "qrar";
    static char *argv[] = {arg0, nullptr};
    QApplication::setApplicationName(QStringLiteral("qrar"));
    QApplication::setApplicationDisplayName(QStringLiteral("QRAR"));
    QApplication::setOrganizationName(QStringLiteral("QRAR"));
    QApplication::setDesktopFileName(QStringLiteral("org.qrar.QRAR"));
    QApplication app(argc, argv);
    QApplication::setWindowIcon(QIcon::fromTheme(QStringLiteral("package-x-generic")));
    // Translations: qrar_<locale>.qm from QRAR_TRANSLATIONS, the user's data dir, or the install prefix.
    auto *translator = new QTranslator(&app);
    QStringList dirs;
    if (!qEnvironmentVariableIsEmpty("QRAR_TRANSLATIONS"))
        dirs << qEnvironmentVariable("QRAR_TRANSLATIONS");
    dirs << QStandardPaths::writableLocation(QStandardPaths::GenericDataLocation) + QStringLiteral("/qrar/translations")
         << QCoreApplication::applicationDirPath() + QStringLiteral("/../share/qrar/translations")
         << QStringLiteral("/usr/share/qrar/translations");
    for (const QString &dir : dirs) {
        if (translator->load(QLocale(), QStringLiteral("qrar"), QStringLiteral("_"), dir)) {
            QCoreApplication::installTranslator(translator);
            break;
        }
    }
    if (qEnvironmentVariableIsEmpty("QT_QUICK_CONTROLS_STYLE"))
        QQuickStyle::setStyle(QStringLiteral("org.kde.desktop"));
    QQmlApplicationEngine engine;
    engine.setInitialProperties({{QStringLiteral("headless"), headless}});
    engine.loadFromModule("org.qrar.app", "Main");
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
    hints.insert(QStringLiteral("desktop-entry"), QStringLiteral("org.qrar.QRAR"));
    if (url.size() > 0)
        hints.insert(QStringLiteral("x-kde-urls"), QStringList{qs(url)});
    msg << QStringLiteral("QRAR") << uint(0) << qs(icon) << qs(summary) << qs(body) << QStringList() << hints << int(-1);
    QDBusReply<uint> reply = QDBusConnection::sessionBus().call(msg, QDBus::Block, 2000);
    return reply.isValid();
}
