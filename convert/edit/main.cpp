// nizho-edit: the small window behind the "Edit" entries: crop or black out parts
// of a picture or a video, draw on a picture, put a picture on a background, and
// trim, split or beep over parts of a sound or video.
//   nizho-edit crop|redact|annotate|background|trim|split|bleep FILE
// It only collects what you chose. The work is done by nizho-convert, which
// runs it in the sandbox and never changes the original. What the window shows of the
// file is made there too (Boxed.h): nothing here opens it.

#include "Boxed.h"
#include "Player.h"

#include <QColor>
#include <QDateTime>
#include <QDesktopServices>
#include <QDir>
#include <QLocale>
#include <QSettings>
#include <QMouseEvent>
#include <QFile>
#include <QFileInfo>
#include <QFileSystemWatcher>
#include <QFont>
#include <QFontDatabase>
#include <QJsonDocument>
#include <QJsonArray>
#include <QJsonObject>
#include <QKeyEvent>
#include <QGuiApplication>
#include <QHash>
#include <QProcess>
#include <QIcon>
#include <QPainter>
#include <QPen>
#include <QQmlApplicationEngine>
#include <QQuickImageProvider>
#include <QQmlContext>
#include <QQuickStyle>
#include <QQuickItem>
#include <QImage>
#include <QQuickWindow>
#include <QStandardPaths>
#include <QTemporaryFile>
#include <QTimer>
#include <QUrl>

#include <sys/stat.h>

// Theme icons for the tool buttons, by name ("image://icon/draw-freehand"), as the wheel does.
class IconProvider : public QQuickImageProvider
{
public:
    IconProvider() : QQuickImageProvider(QQuickImageProvider::Pixmap) {}
    // "NAME" or "NAME?tint=RRGGBB": a tinted icon is drawn in that one colour, the colour of the words beside
    // it. "nizho-box" is drawn here: an outlined box (the theme's rectangle icons are all filled).
    QPixmap requestPixmap(const QString &request, QSize *size, const QSize &requested) override
    {
        const QString id = request.section('?', 0, 0);
        const QColor tint(QStringLiteral("#") + request.section(QStringLiteral("?tint="), 1, 1));
        const int side = requested.width() > 0 ? requested.width() : 32;
        QPixmap pm;
        if (id == QLatin1String("nizho-box")) {
            pm = QPixmap(side, side);
            pm.fill(Qt::transparent);
            QPainter paint(&pm);
            paint.setRenderHint(QPainter::Antialiasing);
            const qreal w = side / 11.0;   // the theme's line weight at this size
            paint.setPen(QPen(tint.isValid() ? tint : QColor(0x23, 0x26, 0x29), w));
            paint.drawRoundedRect(QRectF(side * 0.18, side * 0.18, side * 0.64, side * 0.64), w, w);
        } else {
            pm = QIcon::fromTheme(id).pixmap(side, side);
            if (tint.isValid() && !pm.isNull()) {
                QPainter paint(&pm);
                paint.setCompositionMode(QPainter::CompositionMode_SourceIn);
                paint.fillRect(pm.rect(), tint);
            }
        }
        if (size)
            *size = pm.size();
        return pm;
    }
};

// The pictures the sandbox made, by name: "image://boxed/picture" and "image://boxed/wave".
class BoxedProvider : public QQuickImageProvider
{
public:
    BoxedProvider(const QImage &picture, const QImage &wave)
        : QQuickImageProvider(QQuickImageProvider::Image), m_picture(picture), m_wave(wave) {}
    QImage requestImage(const QString &id, QSize *size, const QSize &) override
    {
        const QImage &image = id == QLatin1String("wave") ? m_wave : m_picture;
        if (size)
            *size = image.size();
        return image;
    }

private:
    const QImage m_picture, m_wave;
};

class Edit : public QObject
{
    Q_OBJECT
    Q_PROPERTY(bool dark READ dark NOTIFY darkChanged)   // follows a switch while the window is open
    Q_PROPERTY(QColor accent READ accent NOTIFY darkChanged)   // the same
    Q_PROPERTY(QString tool MEMBER m_tool CONSTANT)
    Q_PROPERTY(QString fileName READ fileName CONSTANT)
    Q_PROPERTY(QString filePath MEMBER m_file CONSTANT)
    Q_PROPERTY(qreal duration READ duration CONSTANT)
    Q_PROPERTY(bool isVideo READ isVideo CONSTANT)
    Q_PROPERTY(QUrl pictureUrl READ pictureUrl CONSTANT)
    Q_PROPERTY(QUrl waveUrl READ waveUrl CONSTANT)
    Q_PROPERTY(QVariantMap hidden READ hidden NOTIFY hiddenChanged)
    Q_PROPERTY(bool autoFind MEMBER m_autoFind CONSTANT)
    Q_PROPERTY(bool inspectorOpen READ inspectorOpen WRITE setInspectorOpen NOTIFY inspectorOpenChanged)

public:
    QString m_tool;
    QString m_file;
    QString m_seen;             // which state of the file the window shows: "SIZE:TIME"
    bool m_autoFind = false;    // "Find private text": Black out that starts by finding private text
    Boxed::Picture m_picture;   // the picture itself, or one frame of the video
    QImage m_wave;              // for sound and video: the waveform
    mutable qreal m_duration = -1;
    QVariantMap m_hidden;       // the hidden details mat2 finds, read once before the window shows

    QString fileName() const { return QFileInfo(m_file).fileName(); }
    QUrl fileUrl() const { return QUrl::fromLocalFile(m_file); }

    bool isVideo() const
    {
        static const QStringList video{"mp4", "mkv", "webm", "mov", "avi", "m4v", "ogv"};
        return video.contains(QFileInfo(m_file).suffix().toLower());
    }

    // What the picture tools draw on: the picture itself, or a frame of the video.
    QUrl pictureUrl() const { return hasPicture() ? QUrl(QStringLiteral("image://boxed/picture")) : QUrl(); }
    QUrl waveUrl() const { return m_wave.isNull() ? QUrl() : QUrl(QStringLiteral("image://boxed/wave")); }
    bool hasPicture() const { return !m_picture.image.isNull(); }

    // The sound drawn as a waveform, for the timeline. A file with no sound simply has none.
    void loadWave()
    {
        m_wave = Boxed::picture({QStringLiteral("--waveform"), m_file, dark() ? QStringLiteral("1") : QStringLiteral("0")}).image;
    }

    // Length of a sound or video in seconds, asked of nizho-convert (sandboxed). 0 if unknown.
    qreal duration() const
    {
        if (m_duration >= 0)
            return m_duration;
        m_duration = 0;
        if (m_tool != QLatin1String("trim") && m_tool != QLatin1String("split") && m_tool != QLatin1String("bleep")
            && !isVideo())
            return 0;
        QProcess p;
        p.start(QStringLiteral("nizho-convert"), {QStringLiteral("--duration"), m_file});
        if (p.waitForFinished(15000))
            m_duration = QString::fromUtf8(p.readAllStandardOutput()).trimmed().toDouble();
        return m_duration;
    }

    // The frame a video is shown with: a second in, or the middle of a short clip.
    QStringList frameTime() const
    {
        if (!isVideo())
            return {};
        const qreal len = duration();
        return {QString::number(len > 0 ? qMin<qreal>(1.0, len / 2) : 0, 'f', 3)};
    }

    // Read before anything else is, so that a file replaced in between counts as changed.
    void see()
    {
        struct stat info;
        if (::stat(QFile::encodeName(m_file).constData(), &info) == 0)
            m_seen = QStringLiteral("%1:%2").arg(qint64(info.st_size)).arg(qint64(info.st_mtim.tv_sec) * 1000000000 + info.st_mtim.tv_nsec);
    }

    // question: --preview tells the person when the file can't be shown, --poster does not.
    bool loadPicture(const QString &question)
    {
        m_picture = Boxed::picture(QStringList{question, m_file} + frameTime());
        return hasPicture();
    }

    // The inspector panel on the right: open or closed, remembered for next time.
    bool inspectorOpen() const { return QSettings(QStringLiteral("nizho"), QStringLiteral("nizho-edit")).value("inspector", true).toBool(); }
    void setInspectorOpen(bool open)
    {
        if (open == inspectorOpen())
            return;
        QSettings(QStringLiteral("nizho"), QStringLiteral("nizho-edit")).setValue("inspector", open);
        Q_EMIT inspectorOpenChanged();
    }

    // What the inspector lists: plain facts read from the file itself, nothing guessed.
    Q_INVOKABLE QVariantMap details() const
    {
        const QFileInfo fi(m_file);
        const QLocale loc;
        static const QStringList audio{"mp3", "wav", "flac", "ogg", "oga", "opus", "m4a", "aac"};
        const QString ext = fi.suffix().toLower();
        QString kind = isVideo() ? QStringLiteral("Video") : audio.contains(ext) ? QStringLiteral("Sound") : QStringLiteral("Picture");
        QVariantMap d;
        d["kind"] = kind;
        d["format"] = ext.toUpper();
        d["size"] = loc.formattedDataSize(fi.size(), 1, QLocale::DataSizeIecFormat);
        // A date that reads as one everywhere: "5 Nov 2026, 13:35", month in the user's language.
        d["changed"] = loc.toString(fi.lastModified(), QStringLiteral("d MMM yyyy, HH:mm"));
        d["folder"] = shortFolder(fi);
        return d;
    }

    // The folder with the home part written as "~". Compared by real path: on Nizho /home is a
    // link to /var/home, so the same folder can be spelled both ways.
    static QString shortFolder(const QFileInfo &fi)
    {
        const QString folder = fi.dir().canonicalPath().isEmpty() ? fi.absolutePath() : fi.dir().canonicalPath();
        const QString home = QDir(QDir::homePath()).canonicalPath();
        if (!home.isEmpty() && (folder == home || folder.startsWith(home + QLatin1Char('/'))))
            return QStringLiteral("~") + folder.mid(home.size());
        return QDir::toNativeSeparators(folder);
    }

    QVariantMap hidden() const { return m_hidden; }

    // Asks nizho-convert (which reads them in the sandbox with mat2's library) what the file carries.
    // In the background: the window opens at once and the panel fills in when the answer comes.
    void readHidden()
    {
        m_hidden = {{QStringLiteral("checking"), true}};
        auto *p = new QProcess(this);
        connect(p, &QProcess::finished, this, [this, p](int code) {
            m_hidden = code == 0 ? QJsonDocument::fromJson(p->readAllStandardOutput()).object().toVariantMap()
                                 : QVariantMap{};
            p->deleteLater();
            Q_EMIT hiddenChanged();
        });
        connect(p, &QProcess::errorOccurred, this, [this, p](QProcess::ProcessError e) {
            if (e != QProcess::FailedToStart)
                return;
            m_hidden = {};
            p->deleteLater();
            Q_EMIT hiddenChanged();
        });
        p->start(QStringLiteral("nizho-convert"), {QStringLiteral("--details"), m_file});
        // A reading that hangs is stopped after a minute; "finished" then clears "Checking…".
        QTimer::singleShot(60000, p, [p] { p->terminate(); });
    }

    // Saves a copy without them, next to the file (nizho-convert clean, the same as the menu entry).
    Q_INVOKABLE bool removeHidden() const
    {
        return QProcess::startDetached(QStringLiteral("nizho-convert"), {QStringLiteral("clean"), m_file});
    }

    Q_INVOKABLE void openFile() const { QDesktopServices::openUrl(fileUrl()); }
    // Whether the icon theme has this icon: a button whose icon is missing shows only its words.
    Q_INVOKABLE bool hasIcon(const QString &name) const
    {
        return name == QLatin1String("nizho-box") || QIcon::hasThemeIcon(name);   // nizho-box is drawn by the provider
    }

    // Opens the folder with this file selected, as the file manager's own "Show in folder" does.
    Q_INVOKABLE void showInFolder() const
    {
        QProcess::startDetached(QStringLiteral("dbus-send"),
                                {"--session", "--dest=org.freedesktop.FileManager1", "--type=method_call",
                                 "/org/freedesktop/FileManager1", "org.freedesktop.FileManager1.ShowItems",
                                 // (a comma would end the entry)
                                 "array:string:" + fileUrl().toString(QUrl::FullyEncoded).replace(QLatin1Char(','), QLatin1String("%2C")), "string:"});
    }

    // Black out: ask nizho-convert to read the picture (OCR, in the sandbox) and suggest boxes over
    // email addresses, card and phone numbers. Runs in the background; privateFound() brings the boxes.
    Q_INVOKABLE void findPrivate()
    {
        auto *p = new QProcess(this);
        // If nizho-convert can't even start, say so instead of leaving the button busy for ever.
        connect(p, &QProcess::errorOccurred, this, [this, p](QProcess::ProcessError e) {
            if (e != QProcess::FailedToStart)
                return;
            p->deleteLater();
            Q_EMIT privateFound({}, QStringLiteral("the text reader could not be started"));
        });
        connect(p, &QProcess::finished, this, [this, p](int code) {
            const QByteArray out = p->readAllStandardOutput();
            const QString err = QString::fromUtf8(p->readAllStandardError()).trimmed().section(QLatin1String(": "), 1);
            p->deleteLater();
            if (code != 0) {
                // Plain words, not the tool's own message (e.g. "Could not initialize tesseract").
                const QString why = err.contains(QLatin1String("tesseract"), Qt::CaseInsensitive)
                                        ? QStringLiteral("text recognition is not available on this computer")
                                        : QStringLiteral("the picture could not be read");
                Q_EMIT privateFound({}, why);
                return;
            }
            Q_EMIT privateFound(QJsonDocument::fromJson(out).array().toVariantList(), QString());
        });
        p->start(QStringLiteral("nizho-convert"), QStringList{QStringLiteral("--find-private"), m_file} + frameTime());
        // Reading a picture never takes this long. Asked first, so that it removes its work folder.
        QTimer::singleShot(120000, p, [p] {
            p->terminate();
            QTimer::singleShot(10000, p, &QProcess::kill);
        });
    }

    // Work still running when the window closes (OCR, details) is stopped, not left behind.
    ~Edit() override
    {
        for (QProcess *p : findChildren<QProcess *>()) {
            p->disconnect();
            Boxed::stop(*p);
        }
    }

Q_SIGNALS:
    void inspectorOpenChanged();
    void hiddenChanged();
    void privateFound(const QVariantList &found, const QString &error);
    void darkChanged();

public:
    // Settings > Reduce motion writes AnimationDurationFactor = 0: the details panel then only fades.
    Q_INVOKABLE bool reduceMotion() const
    {
        QSettings kde(QDir::homePath() + QStringLiteral("/.config/kdeglobals"), QSettings::IniFormat);
        return kde.value(QStringLiteral("KDE/AnimationDurationFactor"), 1).toDouble() <= 0.0;
    }

    // The colours on the screen (System Settings can change them too); nizho-look, the last choice in Nizho
    // Settings, only where kdeglobals does not name them.
    bool dark() const
    {
        const QSettings kde(QDir::homePath() + QStringLiteral("/.config/kdeglobals"), QSettings::IniFormat);
        const QStringList rgb = kde.value(QStringLiteral("Colors:Window/BackgroundNormal")).toStringList();
        if (rgb.size() >= 3)
            return qGray(rgb[0].toInt(), rgb[1].toInt(), rgb[2].toInt()) < 128;
        QFile f(QDir::homePath() + QStringLiteral("/.config/nizho-look"));
        if (f.open(QIODevice::ReadOnly))
            return f.readAll().trimmed() != "light";
        return true;
    }

    // The accent chosen in Settings, as Nizho's other apps read it: AccentColor, else the colour scheme's selection
    // colour, else Nizho's green. A value that is no colour counts as missing.
    QColor accent() const
    {
        const QSettings kde(QDir::homePath() + QStringLiteral("/.config/kdeglobals"), QSettings::IniFormat);
        // (QSettings keeps the keys of [General] without a group.)
        for (const char *key : {"AccentColor", "Colors:Selection/BackgroundNormal"}) {
            const QStringList rgb = kde.value(QLatin1String(key)).toStringList();
            QColor colour(rgb.value(0).trimmed());   // "#rrggbb"
            if (rgb.size() >= 3) {
                bool r = false, g = false, b = false;
                colour = QColor(rgb[0].toInt(&r), rgb[1].toInt(&g), rgb[2].toInt(&b));
                if (!r || !g || !b)
                    continue;
            }
            if (colour.isValid())
                return colour;
        }
        return QColor(0x4D, 0xB4, 0x91);
    }

    // The picture's size after its rotation tag is applied: the size the tools work in.
    Q_INVOKABLE QSize imageSize() const { return m_picture.original; }

    // Hand the choice to nizho-convert and close; false when that did not work. args are plain strings, never a shell line.
    Q_INVOKABLE bool apply(const QStringList &args)
    {
        const QString command = m_tool == QLatin1String("split") ? QStringLiteral("split-media") : m_tool;
        QStringList pass = args;
        if (m_tool == QLatin1String("annotate") && !args.isEmpty() && args.first().size() > 64 * 1024) {
            // A long drawing does not fit in one command-line argument: hand it over as a file in the
            // private runtime folder (only this user can read it); nizho-convert removes it once read.
            QTemporaryFile f(QStandardPaths::writableLocation(QStandardPaths::RuntimeLocation)
                             + QStringLiteral("/nizho-edit-XXXXXX.json"));
            f.setAutoRemove(false);
            if (!f.open() || f.write(args.first().toUtf8()) < 0) {
                qCritical("nizho-edit: could not save the drawing for nizho-convert");
                return false;
            }
            pass = {QLatin1Char('@') + f.fileName()};
        }
        if (!QProcess::startDetached(QStringLiteral("nizho-convert"),
                                     QStringList{QStringLiteral("--as-seen"), m_seen, command, m_file} + pass)) {
            qCritical("nizho-edit: could not start nizho-convert");
            return false;   // keep the window, so the work is not lost
        }
        QGuiApplication::quit();
        return true;
    }
};

int main(int argc, char **argv)
{
    // Flat drawing needs no GPU; software keeps the window light and works in a VM.
    if (qEnvironmentVariableIsEmpty("QT_QUICK_BACKEND"))
        qputenv("QT_QUICK_BACKEND", "software");
    QGuiApplication app(argc, argv);
    app.setApplicationName(QStringLiteral("nizho-edit"));
    app.setDesktopFileName(QStringLiteral("org.nizho.edit"));
    QQuickStyle::setStyle(QStringLiteral("Basic"));
    // The type Nizho's own apps use (Inter for words, Noto Serif for titles), when it is installed.
    for (const QString &family : {QStringLiteral("Inter"), QStringLiteral("Inter Variable")}) {
        if (QFontDatabase::hasFamily(family)) {   // packaged under either name
            QFont f(family);
            f.setPointSizeF(QGuiApplication::font().pointSizeF());
            QGuiApplication::setFont(f);
            break;
        }
    }

    const QStringList a = app.arguments();
    static const QStringList tools{"crop", "redact", "annotate", "background", "trim", "split", "bleep"};
    const bool find = a.size() == 4 && a[1] == QLatin1String("redact") && a[3] == QLatin1String("--find-private");
    if ((a.size() != 3 && !find) || !tools.contains(a[1]) || !QFileInfo(a[2]).isFile()) {
        qCritical("usage: nizho-edit crop|redact|annotate|background|trim|split|bleep FILE\n"
                  "       nizho-edit redact FILE --find-private");
        return 2;
    }

    Edit edit;
    edit.m_tool = a[1];
    edit.m_file = QFileInfo(a[2]).absoluteFilePath();
    edit.m_autoFind = find;
    edit.see();
    edit.duration();   // asked once, before the window is drawn, so no property read waits on it later
    edit.readHidden();
    const bool timeTool = edit.m_tool == QLatin1String("trim") || edit.m_tool == QLatin1String("split")
                          || edit.m_tool == QLatin1String("bleep");
    if (!timeTool && !edit.loadPicture(QStringLiteral("--preview"))) {
        qCritical("nizho-edit: %s could not be shown", qPrintable(edit.fileName()));
        return 1;
    }
    if (timeTool) {
        edit.loadWave();
        if (edit.isVideo())
            edit.loadPicture(QStringLiteral("--poster"));   // shown until it plays; the tool works without it
    }

    // Icons come from the desktop's theme; without one (a bare session), Breeze in the matching shade.
    QStringList iconDirs = QIcon::themeSearchPaths();
    for (const QString &dir : QStandardPaths::locateAll(QStandardPaths::GenericDataLocation, QStringLiteral("icons"),
                                                         QStandardPaths::LocateDirectory))
        if (!iconDirs.contains(dir))
            iconDirs << dir;
    QIcon::setThemeSearchPaths(iconDirs);
    if (QIcon::themeName().isEmpty() || QIcon::themeName() == QLatin1String("hicolor"))
        QIcon::setThemeName(edit.dark() ? QStringLiteral("breeze-dark") : QStringLiteral("breeze"));

    qmlRegisterType<Player>("org.nizho.edit", 1, 0, "Player");
    QQmlApplicationEngine engine;
    engine.addImportPath(QStringLiteral(":/"));   // org.nizho.motion, compiled in (desktop/nizho-motion)
    engine.addImageProvider(QStringLiteral("icon"), new IconProvider);
    engine.addImageProvider(QStringLiteral("boxed"), new BoxedProvider(edit.m_picture.image, edit.m_wave));
    engine.rootContext()->setContextProperty(QStringLiteral("edit"), &edit);
    // A switch between light and dark while the window is open. KDE replaces kdeglobals, so its folder is watched.
    QFileSystemWatcher colours({QDir::homePath() + QStringLiteral("/.config")});
    QObject::connect(&colours, &QFileSystemWatcher::directoryChanged, &edit, &Edit::darkChanged);
    engine.load(QUrl(QStringLiteral("qrc:/Edit.qml")));
    auto *window = engine.rootObjects().isEmpty() ? nullptr
                                                  : qobject_cast<QQuickWindow *>(engine.rootObjects().first());
    if (!window) {
        qCritical("nizho-edit: the window could not be loaded (see the messages above)");
        return 1;
    }

    // For testing without a screen. NIZHO_EDIT_EVENTS replays mouse events as
    // "p X Y" (press), "m X Y" (move), "r X Y" (release), ";"-separated, in window
    // coordinates, and keys as "t TEXT" (types it), "k enter", "k tab", "k esc" and "k undo"; "close" is the
    // window's own X. NIZHO_EDIT_SCREENSHOT then saves the window and quits.
    const QStringList events = qEnvironmentVariable("NIZHO_EDIT_EVENTS").split(';', Qt::SkipEmptyParts);
    if (!events.isEmpty())
        window->requestActivate();   // keyboard shortcuts only reach the active window, also without a screen
    int delay = 500;
    for (const QString &e : events) {
        const QString line = e.trimmed();
        if (line == QLatin1String("close")) {
            QTimer::singleShot(delay += 40, window, &QWindow::close);
            continue;
        }
        static const QHash<QString, QKeyCombination> named{{QStringLiteral("k tab"), Qt::Key_Tab}, {QStringLiteral("k esc"), Qt::Key_Escape},
                                                           {QStringLiteral("k undo"), Qt::CTRL | Qt::Key_Z}};
        if (named.contains(line)) {
            QTimer::singleShot(delay += 40, [window, key = named.value(line)] {
                QKeyEvent down(QEvent::KeyPress, key.key(), key.keyboardModifiers());
                QKeyEvent up(QEvent::KeyRelease, key.key(), key.keyboardModifiers());
                QCoreApplication::sendEvent(window, &down);
                QCoreApplication::sendEvent(window, &up);
            });
            continue;
        }
        if (line.startsWith(QLatin1String("t ")) || line == QLatin1String("k enter")) {
            const bool enter = line == QLatin1String("k enter");
            const QString text = enter ? QString() : line.mid(2);
            QTimer::singleShot(delay += 40, [window, text, enter] {
                const auto send = [window](int key, const QString &t) {
                    QKeyEvent down(QEvent::KeyPress, key, Qt::NoModifier, t);
                    QKeyEvent up(QEvent::KeyRelease, key, Qt::NoModifier, t);
                    QCoreApplication::sendEvent(window, &down);
                    QCoreApplication::sendEvent(window, &up);
                };
                if (enter)
                    send(Qt::Key_Return, QStringLiteral("\r"));
                for (const QChar c : text)
                    send(c.isDigit() ? Qt::Key_0 + c.digitValue() : c == ':' ? Qt::Key_Colon : c == '.' ? Qt::Key_Period
                                                                                                       : Qt::Key_A + (c.toLower().unicode() - 'a'),
                         QString(c));
            });
            continue;
        }
        const QStringList f = line.split(' ', Qt::SkipEmptyParts);
        if (f.size() != 3)
            continue;
        QTimer::singleShot(delay += 40, [window, f] {
            const QPointF p(f[1].toDouble(), f[2].toDouble());
            const auto type = f[0] == "p" ? QEvent::MouseButtonPress
                              : f[0] == "r" ? QEvent::MouseButtonRelease : QEvent::MouseMove;
            const auto buttons = f[0] == "r" ? Qt::NoButton : Qt::LeftButton;
            QMouseEvent ev(type, p, p, window->mapToGlobal(p), Qt::LeftButton, buttons, Qt::NoModifier);
            QCoreApplication::sendEvent(window, &ev);
        });
    }
    // For testing the details panel's slide without a screen: NIZHO_EDIT_SLIDE_DIR=DIR toggles the panel after the
    // window is up, then every 16 ms (60 Hz) saves the window as DIR/fNNN.png and appends the picture area's
    // right edge (window pixels) to DIR/frames.txt, for 60 frames, then quits.
    const QString slideDir = qEnvironmentVariable("NIZHO_EDIT_SLIDE_DIR");
    if (!slideDir.isEmpty()) {
        auto *slot = window->findChild<QQuickItem *>(QStringLiteral("inspectorSlot"));
        auto *n = new int(0);
        QTimer::singleShot(900, [window, slot, &edit, slideDir, n] {
            auto *log = new QFile(slideDir + QStringLiteral("/frames.txt"));
            log->open(QIODevice::WriteOnly | QIODevice::Text);
            edit.setInspectorOpen(!edit.inspectorOpen());
            auto *tick = new QTimer(window);
            tick->setInterval(16);
            QObject::connect(tick, &QTimer::timeout, window, [window, slot, log, slideDir, n] {
                const QImage img = window->grabWindow();
                img.save(QStringLiteral("%1/f%2.png").arg(slideDir).arg(*n, 3, 10, QLatin1Char('0')));
                log->write(QStringLiteral("%1 %2 %3\n").arg(*n).arg(window->width() - slot->width()).arg(img.width()).toUtf8());
                if (++*n >= 60) { log->close(); QGuiApplication::quit(); }
            });
            tick->start();
        });
    }
    const QString shot = qEnvironmentVariable("NIZHO_EDIT_SCREENSHOT");
    if (!shot.isEmpty())
        QTimer::singleShot(delay + 700, [window, shot] {
            window->grabWindow().save(shot);
            QCoreApplication::exit();   // quit() would ask the window first, and that may ask the person
        });
    return app.exec();
}

#include "main.moc"
