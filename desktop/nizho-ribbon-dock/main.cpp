// Ribbon Dock: one layer-shell window per screen at the bottom edge. Colours, sizes and shapes come
// from the QML (qml/Dock.qml, qml/Ribbon.js, qml/looks/nizho); this file hosts windows and input masks.
//   --trace          write the JSON event log to stderr (errors and Qt warnings are always written)
// Harness builds (-DRIBBON_TEST_HOOKS=ON) also take:
//   --grab PATH      save the first window's pixels to PATH after the idle check, then quit
//   --z N            size factor (0.8, 1.0, 1.15) instead of the screen-height rule
//   --theme dark|light
//   --probe-file P   write reference points outside and inside the outline to P (JSON) for the click test, and log presses
//   --reduced-motion   as if animations were off in KDE
//   --position centre|left   override the config's dock position
//   --pins a;b;c     launchers (desktop ids) instead of the default list
//   --fake-tasks state1|state4   a fixed task list (the approved still's states) instead of the real tasks
//   --fake-count N   how many fake apps (the five icons repeat), default 5
//   --icons-dir DIR  folder with the fake tasks' icons
//   --launch ID      after the first frame, start the pinned app with this id through the model
//   --grab-startup P save the window to P-startup.png / P-attention.png when an app starts / needs attention
//   --idle-check S   count frames for S seconds after the first one, then run the mask self-test and PSS read
#include <QAction>
#include <QCoreApplication>
#include <QKeySequence>
#include <KGlobalAccel>
#include <QElapsedTimer>
#include <QEvent>
#include <QMouseEvent>
#include <QFile>
#include <QFileInfo>
#include <QFileSystemWatcher>
#include <QDesktopServices>
#include <QDir>
#include <QUrl>
#include <QGuiApplication>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QMap>
#include <QPixmapCache>
#include <QPolygonF>
#include <QQmlComponent>
#include <QQmlContext>
#include <QQmlEngine>
#include <QQuickWindow>
#include <QRegion>
#include <QScreen>
#include <QTimer>
#include <LayerShellQt/Window>
#include <cmath>
#include <cstdio>
#include <malloc.h>

#include <QDBusConnection>
#include <QDBusConnectionInterface>
#include <QDBusMessage>
#include <QDBusPendingCallWatcher>
#include <QDBusPendingReply>
#include <QDBusServiceWatcher>
#include <QProcess>
#include <QSettings>
#include <QStandardPaths>
#include <QStringList>

#include "pictures.h"
#include "ribbonsurface.h"
#include "taskicon.h"

static QElapsedTimer T;
static void jlog(const QString &ev, QJsonObject o = {})
{
    o["t"] = double(T.nsecsElapsed()) / 1e6;
    o["ev"] = ev;
    fprintf(stderr, "J %s\n", QJsonDocument(o).toJson(QJsonDocument::Compact).constData());
    fflush(stderr);
}

// Everything that is not an error goes through tlog, which writes only under --trace.
static bool g_trace = false;
static void tlog(const QString &ev, const QJsonObject &o = {})
{
    if (g_trace) jlog(ev, o);
}

// Qt warnings and errors go to the same JSON log, so a harness can count them.
static void qtMessage(QtMsgType t, const QMessageLogContext &c, const QString &m)
{
    if (t == QtDebugMsg || t == QtInfoMsg) {
        if (m.contains(QLatin1String("renderer"), Qt::CaseInsensitive) || m.contains(QLatin1String("vendor"), Qt::CaseInsensitive))
            tlog(QStringLiteral("gpu-info"), {{"msg", m}});
        return;
    }
    jlog(t == QtWarningMsg ? QStringLiteral("qt-warning") : QStringLiteral("qt-error"),
         {{"msg", m}, {"file", QString::fromUtf8(c.file ? c.file : "")}, {"line", c.line}});
}

// A value from the dock's own config, read as KDE writes it (QSettings would cut "a;b" at the semicolon, a comment mark in INI).
static QString rcReadFile(const QString &path, const QString &key, const QString &group, const QString &def = QString())
{
    QFile f(path);
    if (!f.open(QIODevice::ReadOnly | QIODevice::Text)) return def;
    bool general = false;
    while (!f.atEnd()) {
        const QString line = QString::fromUtf8(f.readLine()).trimmed();
        if (line.startsWith(QLatin1Char('['))) { general = line == QLatin1Char('[') + group + QLatin1Char(']'); continue; }
        if (general && line.startsWith(key + QLatin1Char('='))) {
            QString v = line.mid(key.size() + 1).trimmed();
            if (v.size() >= 2 && v.startsWith(QLatin1Char('"')) && v.endsWith(QLatin1Char('"'))) v = v.mid(1, v.size() - 2);
            return v;
        }
    }
    return def;
}
static QString rcRead(const QString &key, const QString &def = QString())
{
    return rcReadFile(QStandardPaths::writableLocation(QStandardPaths::GenericConfigLocation) + QStringLiteral("/nizho-ribbon-dockrc"), key, QStringLiteral("General"), def);
}

class Host : public QObject
{
    Q_OBJECT
    Q_PROPERTY(QString theme MEMBER m_theme NOTIFY themeChanged)   // "dark" (default) or "light": the dock stays dark unless the menu says otherwise
    Q_PROPERTY(QString accent MEMBER m_accent NOTIFY accentChanged)   // the user's accent colour (#rrggbb) from KDE, or empty
    Q_PROPERTY(double zOverride MEMBER m_z CONSTANT)
    Q_PROPERTY(QStringList pins MEMBER m_pins NOTIFY pinsChanged)   // one list for the docks of all screens
    Q_PROPERTY(bool testHooks READ testHooks CONSTANT)   // true only in builds made with RIBBON_TEST_HOOKS
    Q_PROPERTY(bool autoHide READ autoHide NOTIFY autoHideChanged)
    Q_PROPERTY(bool trashFull MEMBER m_trashFull NOTIFY trashFullChanged)
    Q_PROPERTY(bool trash READ trash CONSTANT)   // the Trash end of the dock (the still comparisons with fake tasks leave it out unless --trash)
    Q_PROPERTY(bool noCover MEMBER m_noCover CONSTANT)   // test builds: a covering window does not hide the dock
    Q_PROPERTY(bool reducedMotion MEMBER m_reduced NOTIFY reducedMotionChanged)   // KDE's animation speed is 0, or --reduced-motion
    Q_PROPERTY(QString position MEMBER m_position CONSTANT)   // "centre" or "left"
    Q_PROPERTY(QString fakeTasks MEMBER m_fake CONSTANT)
    Q_PROPERTY(int fakeCount MEMBER m_fakeCount CONSTANT)
    Q_PROPERTY(QString iconsDir MEMBER m_iconsDir CONSTANT)
public:
    bool eventFilter(QObject *o, QEvent *e) override
    {
        if (qEnvironmentVariableIsSet("RIBBON_EVDBG") && (e->type() == QEvent::Enter || e->type() == QEvent::Leave || e->type() == QEvent::MouseMove || e->type() == QEvent::HoverMove || e->type() == QEvent::HoverEnter)) tlog("ev", {{"type", int(e->type())}});
        if (e->type() == QEvent::Enter || e->type() == QEvent::Leave) {   // the pointer entered or left a dock window
            if (auto *w = qobject_cast<QQuickWindow *>(o)) { w->setProperty("pointerIn", e->type() == QEvent::Enter); tlog("pointer", {{"in", e->type() == QEvent::Enter}}); }
        }
        if (e->type() == QEvent::DevicePixelRatioChange) {
            if (auto *w = qobject_cast<QQuickWindow *>(o)) syncDpr(w, "event");
        }
#ifdef RIBBON_TEST_HOOKS
        if (e->type() == QEvent::MouseButtonPress) {
            if (auto *w = qobject_cast<QQuickWindow *>(o)) {
                const QPointF l = static_cast<QMouseEvent *>(e)->position(), g = toGlobal(w, l);
                tlog("press", {{"x", g.x()}, {"y", g.y()}, {"localX", l.x()}, {"localY", l.y()}});
            }
        }
#endif
        return false;
    }
    // A bottom-anchored layer window: Qt does not know its position, so it follows from the screen's geometry.
    QPointF toGlobal(QQuickWindow *w, const QPointF &local) const
    {
        const QRect g = w->screen()->geometry();
        return QPointF(g.x() + local.x(), g.y() + g.height() - w->height() + local.y());
    }
    void syncDpr(QQuickWindow *w, const char *why)
    {
        const qreal d = w->devicePixelRatio();
        if (w->property("dpr").toDouble() == d) return;
        tlog("dpr", {{"why", why}, {"dpr", d}});
        w->setProperty("dpr", d);
    }
    QString m_theme = QStringLiteral("dark");
    double m_z = 0;
    QStringList m_pins;          // task manager launcher urls
    QStringList m_keptPins;      // the list as kept, with apps that are not installed just now
    int m_fakeCount = 5;
    bool m_reduced = false;
    bool m_reducedFixed = false;   // --reduced-motion was given
    bool m_autoHide = false;
    QString m_accent;
    bool m_noCover = false;
    bool m_trashOn = false;
    bool m_trashFull = false;
    bool m_accentFixed = false;
    bool m_themeFixed = false;   // --theme was given: the config does not override it
    QString m_position = QStringLiteral("centre");
    QString m_fake, m_iconsDir, m_launch, m_grabStartup;
    QStringList m_grabbedWhy;
    QString m_qmlDir, m_grab, m_probeFile;
    double m_idleCheck = -1;
    QQmlEngine *engine = nullptr;
    QMap<QScreen *, QQuickWindow *> wins;
    QMap<QQuickWindow *, QRegion> masks;
    QMap<QQuickWindow *, QPainterPath> outlines;
    QMap<QQuickWindow *, int> frames;
    QElapsedTimer sinceFirst;
    bool firstSeen = false;

    void addScreen(QScreen *s)
    {
        if (wins.contains(s)) return;
        QQmlComponent c(engine, QUrl::fromLocalFile(m_qmlDir + QStringLiteral("/Dock.qml")));
        QObject *o = c.beginCreate(engine->rootContext());
        if (!o) { jlog("qml-error", {{"err", c.errorString()}}); return; }
        if (auto *own = qobject_cast<QWindow *>(o)) own->setScreen(s);   // before the QML reads its size
        o->setProperty("screenName", s->name());
        c.completeCreate();
        auto *w = qobject_cast<QQuickWindow *>(o);
        if (!w) { jlog("qml-error", {{"err", "Dock.qml root is not a window"}}); delete o; return; }
        w->setColor(Qt::transparent);
        w->setFlag(Qt::FramelessWindowHint);
        auto *ls = LayerShellQt::Window::get(w);
        ls->setScreen(s);
        ls->setLayer(LayerShellQt::Window::LayerTop);
        ls->setAnchors(LayerShellQt::Window::Anchors(LayerShellQt::Window::AnchorBottom | LayerShellQt::Window::AnchorLeft
                                                     | LayerShellQt::Window::AnchorRight));
        ls->setScope(QStringLiteral(RIBBON_APP));
        ls->setExclusiveZone(0);
        ls->setKeyboardInteractivity(LayerShellQt::Window::KeyboardInteractivityNone);
        ls->setActivateOnShow(false);
        wins[s] = w;
        w->installEventFilter(this);
        syncDpr(w, "create");
        frames[w] = 0;
        connect(w, &QWindow::widthChanged, this, [this, w](int) { geom(w, "size"); });
        connect(w, &QWindow::heightChanged, this, [this, w](int) { geom(w, "size"); });
        connect(w, &QWindow::visibleChanged, this, [this, w](bool v) { if (v) { syncDpr(w, "visible"); geom(w, "visible"); } });
        connect(w, &QQuickWindow::frameSwapped, this, [this, w] { onFrame(w); });
        QMetaObject::invokeMethod(w, "start");
    }

    void geom(QQuickWindow *w, const char *why)
    {
        const qreal d = w->devicePixelRatio();
        tlog("geometry", {{"why", why}, {"screen", w->screen() ? w->screen()->name() : ""}, {"x", w->x()}, {"y", w->y()},
                          {"w", w->width()}, {"h", w->height()}, {"dpr", d},
                          {"bufferW", int(std::ceil(w->width() * d - 1e-6))}, {"bufferH", int(std::ceil(w->height() * d - 1e-6))}});
    }

    static QString rendererName(QQuickWindow *w)
    {
        switch (w->rendererInterface()->graphicsApi()) {
        case QSGRendererInterface::Software: return QStringLiteral("software");
        case QSGRendererInterface::OpenGL: return QStringLiteral("rhi-opengl");
        case QSGRendererInterface::Vulkan: return QStringLiteral("rhi-vulkan");
        default: return QStringLiteral("rhi-other");
        }
    }

    void onFrame(QQuickWindow *w)
    {
        {   // a frame swapped while the window is not a whole number of device pixels tall is a resampled frame
            const qreal d = w->devicePixelRatio(), hp = w->height() * d;
            if (std::abs(hp - std::round(hp)) > 1e-6) tlog("fractionalFrame", {{"h", w->height()}, {"dpr", d}, {"deviceH", hp}});
            else if (d != 1.0) tlog("wholeFrame", {{"h", w->height()}, {"dpr", d}});
        }
        if (!firstSeen) {
            firstSeen = true;
            sinceFirst.start();
            tlog("firstFrame", {{"ms", double(T.nsecsElapsed()) / 1e6}, {"renderer", rendererName(w)}});
#ifdef RIBBON_TEST_HOOKS
            if (w == wins.first() && !m_launch.isEmpty())
                QTimer::singleShot(1500, this, [this, w] {
                    QVariant ok;
                    QMetaObject::invokeMethod(w, "launchHook", Q_RETURN_ARG(QVariant, ok), Q_ARG(QVariant, m_launch));
                    tlog("launch", {{"id", m_launch}, {"found", ok.toBool()}});
                });
            if (w == wins.first() && !m_probeFile.isEmpty()) QTimer::singleShot(400, this, [this, w] { writeProbes(w); });
            if (w == wins.first()) {
                const double wait = m_idleCheck >= 0 ? m_idleCheck : 0.8;
                QTimer::singleShot(int(wait * 1000), this, [this, w] { finishChecks(w); });
            }
#endif
            return;
        }
        frames[w]++;
        tlog("frame", {{"sinceFirstMs", sinceFirst.nsecsElapsed() / 1e6}});
    }

#ifdef RIBBON_TEST_HOOKS
    void writeProbes(QQuickWindow *w)
    {
        QVariant v;
        QMetaObject::invokeMethod(w, "probes", Q_RETURN_ARG(QVariant, v));
        const QVariantMap m = v.toMap();
        QJsonObject o;
        int wrong = 0;
        for (const char *kind : {"outside", "inside"}) {
            QJsonArray arr;
            for (const QVariant &pv : m.value(kind).toList()) {
                const QVariantList p = pv.toList();
                const QPointF g = toGlobal(w, QPointF(p.at(0).toDouble(), p.at(1).toDouble()));
                const bool inMask = masks.value(w).contains(QPoint(p.at(0).toInt(), p.at(1).toInt()));
                if (inMask != (QByteArray(kind) == "inside")) wrong++;
                arr.append(QJsonObject{{"x", g.x()}, {"y", g.y()}, {"localX", p.at(0).toInt()}, {"localY", p.at(1).toInt()}, {"inMask", inMask}});
            }
            o[kind] = arr;
        }
        for (const char *key : {"mark", "grid", "cell", "cap", "trash"}) {   // the mark and the grid, for the click scenarios
            QJsonArray a2;
            for (const QVariant &pv : m.value(key).toList()) {
                const QVariantList p = pv.toList();
                const QPointF g = toGlobal(w, QPointF(p.at(0).toDouble(), p.at(1).toDouble()));
                a2.append(QJsonObject{{"x", g.x()}, {"y", g.y()}});
            }
            o[key] = a2;
        }
        QJsonArray slotArr;   // the centre of every app slot, for the click scenarios
        for (const QVariant &pv : m.value("slots").toList()) {
            const QVariantList p = pv.toList();
            const QPointF g = toGlobal(w, QPointF(p.at(0).toDouble(), p.at(1).toDouble()));
            slotArr.append(QJsonObject{{"x", g.x()}, {"y", g.y()}});
        }
        o["slots"] = slotArr;
        o["maskDisagrees"] = wrong;
        QFile f(m_probeFile);
        if (f.open(QIODevice::WriteOnly)) f.write(QJsonDocument(o).toJson(QJsonDocument::Compact));
        tlog("probes", {{"file", m_probeFile}, {"maskDisagrees", wrong}});
    }

    // Idle result, mask self-test, PSS, then the grab. Everything is logged as results of this run only.
    void finishChecks(QQuickWindow *w)
    {
        tlog("idle", {{"seconds", m_idleCheck}, {"framesAfterFirst", frames[w]}});
        tlog("paint", {{"stats", ribbonRenderStats()}});
        maskSelfTest(w);
        QFile f(QStringLiteral("/proc/self/smaps_rollup"));
        if (f.open(QIODevice::ReadOnly)) {
            for (const QByteArray &l : f.readAll().split('\n'))
                if (l.startsWith("Pss")) tlog("pss", {{"line", QString::fromUtf8(l)}});
        }
        if (!m_grab.isEmpty()) {
            const QImage img = w->grabWindow();
            tlog("grab", {{"path", m_grab}, {"w", img.width()}, {"h", img.height()}, {"ok", img.save(m_grab)}});
        }
        QCoreApplication::quit();
    }

    // 40 points 2 px outside and 40 points 2 px inside, along the outline: the region must agree.
    void maskSelfTest(QQuickWindow *w)
    {
        const QPainterPath path = outlines.value(w);
        const QRegion mask = masks.value(w);
        const int W = w->width(), H = w->height();
        int total = 0, fails = 0, outTested = 0, inTested = 0;
        QVector<QPair<QPointF, QPointF>> cand;   // (outside, inside)
        const int N = 2000;
        for (int i = 0; i < N; ++i) {
            const qreal t = qreal(i) / N;
            const QPointF p = path.pointAtPercent(t), q = path.pointAtPercent(t + 1.0 / (N * 4));
            const QPointF dir = q - p;
            const qreal len = std::hypot(dir.x(), dir.y());
            if (len < 1e-9) continue;
            // inside lies to the right of the direction of travel in y-down coordinates: n = (-dy, dx)
            const QPointF n(-dir.y() / len, dir.x() / len);
            const QPointF in = p + 2 * n, out = p - 2 * n;
            auto ok = [&](const QPointF &a) { return a.x() >= 2 && a.x() < W - 2 && a.y() >= 2 && a.y() < H - 6; };
            if (!ok(p) || !ok(in) || !ok(out)) continue;
            cand.append({out, in});
        }
        const int want = 40;
        for (int k = 0; k < want && !cand.isEmpty(); ++k) {
            const auto &c = cand.at(qsizetype(double(k) * cand.size() / want));
            outTested++; inTested++;
            if (mask.contains(QPoint(qRound(c.first.x() - 0.5), qRound(c.first.y() - 0.5)))) fails++;
            if (!mask.contains(QPoint(qRound(c.second.x() - 0.5), qRound(c.second.y() - 0.5)))) fails++;
        }
        total = outTested + inTested;
        tlog("maskSelfTest", {{"candidates", cand.size()}, {"outside", outTested}, {"inside", inTested}, {"tested", total}, {"failures", fails}});
    }
#endif

    bool testHooks() const
    {
#ifdef RIBBON_TEST_HOOKS
        return true;
#else
        return false;
#endif
    }
    bool autoHide() const { return m_autoHide; }
    bool trash() const { return m_fake.isEmpty() || m_trashOn; }
signals:
    void pinsChanged();
    void reducedMotionChanged();
    void autoHideChanged();
    void themeChanged();
    void trashFullChanged();
    void accentChanged();
    void launcherReported(int id, bool shown);
    void plasmaGone();
public slots:
    // Pins and the auto-hide choice live in ~/.config/nizho-ribbon-dockrc (General/Pins, General/AutoHide).
    QString rcPath() const { return QStandardPaths::writableLocation(QStandardPaths::GenericConfigLocation) + QStringLiteral("/nizho-ribbon-dockrc"); }
    // kwriteconfig6 keeps the file in KDE's own layout ([General], not QSettings' [%General]); the switch and Settings use it too
    void writeRc(const QString &key, const QString &value)
    {
        QProcess::startDetached(QStringLiteral("kwriteconfig6"), {QStringLiteral("--file"), rcPath(), QStringLiteral("--group"), QStringLiteral("General"), QStringLiteral("--key"), key, value});
    }
    // An app that is not installed leaves its pin behind: a slot with nothing to open is not shown.
    static QStringList installed(const QStringList &urls)
    {
        QStringList out;
        for (const QString &u : urls)
            if (!u.startsWith(QLatin1String("applications:")) || !QStandardPaths::locate(QStandardPaths::ApplicationsLocation, u.mid(13)).isEmpty()) out << u;
        return out;
    }
    // Apps came or went while the dock runs.
    void appsChanged()
    {
        const QStringList now = installed(m_keptPins);
        if (now == m_pins) return;
        m_pins = now;
        emit pinsChanged();
        tlog("pins", {{"pins", m_pins.join(QLatin1Char(' '))}});
    }
    void savePins(const QStringList &urls)
    {
        m_keptPins = urls;
        // The other screens' docks show the same pins, so they take the new list too.
        if (urls != m_pins) { m_pins = urls; emit pinsChanged(); }
        QStringList ids;
        for (const QString &u : urls) {
            if (!u.startsWith(QLatin1String("applications:"))) continue;
            QString id = u.mid(13);
            if (id.endsWith(QLatin1String(".desktop"))) id.chop(8);
            if (!id.isEmpty()) ids << id;
        }
        writeRc(QStringLiteral("Pins"), ids.join(QLatin1Char(';')));
    }
    // The Trash: opened in the file manager through KDE's trash:/ ; emptied with ktrash. Whether it holds anything is read from the folder.
    // Files dropped on the Trash. Only files on this computer; a file that cannot be moved stays where it is.
    // From a folder that may not be written, Qt puts a copy in the Trash, leaves the file and says it worked (Qt 6.11),
    // so the folder is asked first and the file is looked for afterwards.
    static bool toTrash(const QUrl &u)
    {
        if (!u.isLocalFile()) return false;
        const QFileInfo f(QDir::cleanPath(u.toLocalFile()));
        if (!QFileInfo(f.absolutePath()).isWritable() || !QFile::moveToTrash(f.absoluteFilePath())) return false;
        const QFileInfo now(f.absoluteFilePath());
        return !now.exists() && !now.isSymLink();
    }
    // Returns the names of the files that stayed.
    QStringList moveToTrash(const QList<QUrl> &urls)
    {
        QStringList left;
        for (const QUrl &u : urls)
            if (!toTrash(u)) left << (u.fileName().isEmpty() ? u.toDisplayString() : u.fileName());
        tlog("trashDrop", {{"files", int(urls.size())}, {"moved", int(urls.size() - left.size())}});
        refreshTrash();
        return left;
    }
    // The launcher of a dropped file, or nothing: only a .desktop file on this computer that has the name of an
    // installed app. Any other pin would be gone at the next start, because savePins() keeps installed apps only.
    QString installedApp(const QUrl &u) const
    {
        const QString name = u.isLocalFile() ? u.fileName() : QString();
        if (!name.endsWith(QLatin1String(".desktop")) || QStandardPaths::locate(QStandardPaths::ApplicationsLocation, name).isEmpty()) return {};
        return QStringLiteral("applications:") + name;
    }
    void openTrash() { QDesktopServices::openUrl(QUrl(QStringLiteral("trash:/"))); }
    void emptyTrash()
    {
#ifdef RIBBON_TEST_HOOKS
        tlog("trashEmpty", {{"ran", false}});   // test builds never empty a Trash: the call is only logged
        return;
#endif
        if (!QProcess::startDetached(QStringLiteral("ktrash6"), {QStringLiteral("--empty")}))
            QProcess::startDetached(QStringLiteral("ktrash5"), {QStringLiteral("--empty")});
        tlog("trashEmpty", {});
    }
    bool trashHasFiles() const
    {
        const QString d = QStandardPaths::writableLocation(QStandardPaths::GenericDataLocation) + QStringLiteral("/Trash/files");
        return !QDir(d).isEmpty(QDir::AllEntries | QDir::NoDotAndDotDot | QDir::Hidden | QDir::System);
    }
    void refreshTrash() { const bool f = trashHasFiles(); if (f != m_trashFull) { m_trashFull = f; emit trashFullChanged(); } }
    QString trashDir() const { return QStandardPaths::writableLocation(QStandardPaths::GenericDataLocation) + QStringLiteral("/Trash/files"); }
    void setLight(bool on)
    {
        m_theme = on ? QStringLiteral("light") : QStringLiteral("dark");
        writeRc(QStringLiteral("Theme"), on ? QStringLiteral("Light") : QStringLiteral("Dark"));
        emit themeChanged();
    }
    // Read KDE's accent colour (kdeglobals, General/AccentColor = r,g,b) and the dock's own Theme key again.
    void rereadLook()
    {
        if (!m_reducedFixed) {
            const bool still = readReduced();
            if (still != m_reduced) { m_reduced = still; tlog("reducedMotion", {{"on", still}}); emit reducedMotionChanged(); }
        }
        const QString a = m_accentFixed ? m_accent : readAccent();
        if (a != m_accent) { m_accent = a; tlog("accent", {{"value", a}}); emit accentChanged(); }
        if (!m_themeFixed) {
            const QString t = rcRead(QStringLiteral("Theme")).toLower() == QLatin1String("light") ? QStringLiteral("light") : QStringLiteral("dark");
            if (t != m_theme) { m_theme = t; emit themeChanged(); }
        }
    }
    // KDE's animation speed (kdeglobals, KDE/AnimationDurationFactor): 0 means no animations.
    static bool readReduced()
    {
        const QString v = rcReadFile(QStandardPaths::writableLocation(QStandardPaths::GenericConfigLocation) + QStringLiteral("/kdeglobals"), QStringLiteral("AnimationDurationFactor"), QStringLiteral("KDE"), QStringLiteral("1"));
        bool ok = false;
        const double f = v.toDouble(&ok);
        return ok && f == 0;
    }
    static QString readAccent()
    {
        const QString v = rcReadFile(QStandardPaths::writableLocation(QStandardPaths::GenericConfigLocation) + QStringLiteral("/kdeglobals"), QStringLiteral("AccentColor"), QStringLiteral("General"));
        const QStringList p = v.split(QLatin1Char(','));
        if (p.size() != 3) return QString();
        bool ok = true; int c[3];
        for (int i = 0; i < 3; ++i) { c[i] = p[i].trimmed().toInt(&ok); if (!ok || c[i] < 0 || c[i] > 255) return QString(); }
        return QStringLiteral("#%1%2%3").arg(c[0], 2, 16, QLatin1Char('0')).arg(c[1], 2, 16, QLatin1Char('0')).arg(c[2], 2, 16, QLatin1Char('0'));
    }
    void setAutoHide(bool on)
    {
        m_autoHide = on;
        writeRc(QStringLiteral("AutoHide"), on ? QStringLiteral("true") : QStringLiteral("false"));
        emit autoHideChanged();
    }
    // The label window: a bottom-left anchored layer window, no input, `left` px from the screen's left edge and `bottom` px above its bottom edge.
    void placeLabel(QQuickWindow *w, int left, int bottom)
    {
        auto *ls = LayerShellQt::Window::get(w);
        ls->setScreen(w->screen());
        ls->setLayer(LayerShellQt::Window::LayerTop);
        ls->setAnchors(LayerShellQt::Window::Anchors(LayerShellQt::Window::AnchorBottom | LayerShellQt::Window::AnchorLeft));
        ls->setMargins(QMargins(left, 0, 0, bottom));
        ls->setScope(QStringLiteral(RIBBON_APP "-label"));
        ls->setExclusiveZone(0);
        ls->setKeyboardInteractivity(LayerShellQt::Window::KeyboardInteractivityNone);
        ls->setActivateOnShow(false);
    }
    // The launcher: the Plasma applet org.nizho.launcher, opened through plasmashell (the top bar's brand button makes the same call).
    // grid: first set the applet's remembered "all apps as grid" choice, so the launcher opens on the grid.
    void openLauncher(bool grid, bool open)
    {
        if (!open) { callPlasma(QStringLiteral("activateLauncherMenu"), {}); return; }
        if (grid) {
            const QString js = QStringLiteral("var all = panels(); for (var i = 0; i < all.length; ++i) { var ws = all[i].widgets(); "
                "for (var j = 0; j < ws.length; ++j) if (ws[j].type == 'org.nizho.launcher') { ws[j].currentConfigGroup = ['General']; "
                "ws[j].writeConfig('allAppsAsGrid', true); ws[j].reloadConfig(); } }");
            callPlasma(QStringLiteral("evaluateScript"), {js});
        }
        callPlasma(QStringLiteral("activateLauncherMenu"), {});
    }
    void callPlasma(const QString &method, const QVariantList &args)
    {
        QDBusMessage m = QDBusMessage::createMethodCall(QStringLiteral("org.kde.plasmashell"), QStringLiteral("/PlasmaShell"),
                                                        QStringLiteral("org.kde.PlasmaShell"), method);
        m.setArguments(args);
        QDBusConnection::sessionBus().asyncCall(m);
    }
    // Switch to virtual desktop n (1-based) through KWin, the call its own pager makes.
    void switchDesktop(int n)
    {
        QDBusMessage m = QDBusMessage::createMethodCall(QStringLiteral("org.kde.KWin"), QStringLiteral("/KWin"), QStringLiteral("org.kde.KWin"), QStringLiteral("setCurrentDesktop"));
        m << n;
        QDBusConnection::sessionBus().asyncCall(m);
    }
    // Keyboard mode of a dock window: the dock takes the keyboard while its focus ring is on (Esc gives it back).
    void setKeyboard(QQuickWindow *w, bool on)
    {
        auto *ls = LayerShellQt::Window::get(w);
        ls->setKeyboardInteractivity(on ? LayerShellQt::Window::KeyboardInteractivityExclusive : LayerShellQt::Window::KeyboardInteractivityNone);
    }
public slots:
    // D-Bus org.nizho.RibbonDock: Focus() puts the focus ring on the dock (the global shortcut Meta+Alt+D calls it).
    // With several screens it is the dock of the screen in use (KWin's active output), else the primary screen's.
    Q_SCRIPTABLE void Focus()
    {
        if (wins.isEmpty()) return;
        QDBusMessage m = QDBusMessage::createMethodCall(QStringLiteral("org.kde.KWin"), QStringLiteral("/KWin"), QStringLiteral("org.kde.KWin"), QStringLiteral("activeOutputName"));
        auto *w = new QDBusPendingCallWatcher(QDBusConnection::sessionBus().asyncCall(m, 500), this);
        connect(w, &QDBusPendingCallWatcher::finished, this, [this, w] {
            w->deleteLater();
            const QDBusPendingReply<QString> r = *w;
            focusOn(r.isError() ? QString() : r.value());
        });
    }
    // LauncherShown(id, shown): a top bar's launcher (id: its applet number) opened or closed. Only it knows when Esc closed it.
    Q_SCRIPTABLE void LauncherShown(int id, bool shown)
    {
        tlog("launcherShown", {{"id", id}, {"shown", shown}});
        emit launcherReported(id, shown);
    }
    void focusOn(const QString &output)
    {
        QQuickWindow *to = wins.value(QGuiApplication::primaryScreen());
        for (auto it = wins.cbegin(); it != wins.cend(); ++it)
            if (it.key()->name() == output) to = it.value();
        if (!to && !wins.isEmpty()) to = wins.first();
        if (to) QMetaObject::invokeMethod(to, "focusDock");
    }
    // Above full-screen windows too (KWin puts them over the Top layer), so the pointer can reach a hidden dock on one.
    void setOverlay(QQuickWindow *w, bool on)
    {
        LayerShellQt::Window::get(w)->setLayer(on ? LayerShellQt::Window::LayerOverlay : LayerShellQt::Window::LayerTop);
        w->requestUpdate();   // the new layer counts from the next commit, and a dock at rest makes none
    }
    // Hidden dock: only a 1 px strip along the screen's bottom edge takes input, so the pointer can reach it and bring the dock back.
    void setMaskStrip(QObject *win, const QString &why)
    {
        auto *w = qobject_cast<QQuickWindow *>(win);
        if (!w) return;
        const QRegion r(0, w->height() - 1, w->width(), 1);
        w->setMask(r);
        masks[w] = r;
        tlog("mask", {{"why", why}, {"x", 0}, {"y", w->height() - 1}, {"w", w->width()}, {"h", 1}});
    }
    // The menu window: the whole screen, above the dock, takes the keyboard while open.
    void placeFullScreen(QQuickWindow *w)
    {
        auto *ls = LayerShellQt::Window::get(w);
        ls->setScreen(w->screen());
        ls->setLayer(LayerShellQt::Window::LayerTop);
        ls->setAnchors(LayerShellQt::Window::Anchors(LayerShellQt::Window::AnchorBottom | LayerShellQt::Window::AnchorLeft
                                                     | LayerShellQt::Window::AnchorRight | LayerShellQt::Window::AnchorTop));
        ls->setScope(QStringLiteral(RIBBON_APP "-menu"));
        ls->setExclusiveZone(-1);
        ls->setKeyboardInteractivity(LayerShellQt::Window::KeyboardInteractivityExclusive);
        ls->setActivateOnShow(true);
    }
    // KWin's window view: spread out the windows with these ids (from the task model's WinIdList). False if KWin can't.
    bool windowView(const QVariantList &ids)
    {
        QStringList list;
        for (const QVariant &v : ids) list << v.toString();
        static const QString name = QStringLiteral("org.kde.KWin.Effect.WindowView1");
        auto bus = QDBusConnection::sessionBus();
        if (list.size() < 2 || !bus.interface() || !bus.interface()->isServiceRegistered(name)) return false;
        QDBusMessage m = QDBusMessage::createMethodCall(name, QStringLiteral("/org/kde/KWin/Effect/WindowView1"), name, QStringLiteral("activate"));
        m << list;
        return bus.send(m);
    }
    // Test hook: save the window to <prefix>-<why>.png shortly after the first app starts or first needs attention.
    void grabWhen(QObject *win, const QString &why)
    {
#ifdef RIBBON_TEST_HOOKS
        auto *w = qobject_cast<QQuickWindow *>(win);
        if (!w || m_grabStartup.isEmpty() || m_grabbedWhy.contains(why)) return;
        m_grabbedWhy << why;
        QTimer::singleShot(150, this, [this, w, why] { tlog("grabWhen", {{"why", why}, {"ok", w->grabWindow().save(m_grabStartup + QLatin1Char('-') + why + QStringLiteral(".png"))}}); });
#else
        Q_UNUSED(win) Q_UNUSED(why)
#endif
    }
    void log(const QString &ev, const QVariantMap &m) { tlog(ev, QJsonObject::fromVariantMap(m)); }
    // The input region is the outline: path -> fill polygon -> region, cut to the window. An empty
    // result becomes a 1x1 px region outside the window (an empty QRegion would mean "no mask").
    void setMaskPath(QObject *win, const QVariantList &rows, const QString &why)
    {
        auto *w = qobject_cast<QQuickWindow *>(win);
        if (!w) return;
        const QPainterPath path = RibbonSurface::pathFromRows(rows);
        const QPolygonF poly = path.toFillPolygon();
        QRegion r = QRegion(poly.toPolygon(), Qt::WindingFill) & QRect(0, 0, w->width(), w->height());
        if (r.isEmpty()) r = QRegion(-8, -8, 1, 1);
        w->setMask(r);
        masks[w] = r;
        outlines[w] = path;
        const QRect b = r.boundingRect();
        tlog("mask", {{"why", why}, {"bounds", QString("%1,%2 %3x%4").arg(b.x()).arg(b.y()).arg(b.width()).arg(b.height())},
                      {"x", b.x()}, {"y", b.y()}, {"w", b.width()}, {"h", b.height()}, {"winW", w->width()}, {"winH", w->height()},
                      {"inside", QRect(0, 0, w->width(), w->height()).contains(b) || r.boundingRect() == QRect(-8, -8, 1, 1)}});
    }
};

int main(int argc, char **argv)
{
    T.start();
    qInstallMessageHandler(qtMessage);
    Host host;
    QStringList pinIds;
    bool pinsGiven = false, pinsKept = false;
    {   // ~/.config/nizho-ribbon-dockrc, [General] Position=Centre|Left (the Settings page writes it)
        host.m_autoHide = rcRead(QStringLiteral("AutoHide")) == QLatin1String("true");
        host.m_reduced = Host::readReduced();
        host.m_position = rcRead(QStringLiteral("Position"), QStringLiteral("Centre")).toLower();
        if (host.m_position != QLatin1String("left")) host.m_position = QStringLiteral("centre");
    }
    for (int i = 1; i < argc; ++i) {
        const QString a = argv[i];
        auto nx = [&]() { return i + 1 < argc ? QString(argv[++i]) : QString(); };
        if (a == "--trace") g_trace = true;
#ifdef RIBBON_TEST_HOOKS
        else if (a == "--grab") host.m_grab = nx();
        else if (a == "--z") host.m_z = nx().toDouble();
        else if (a == "--theme") { host.m_theme = nx() == "light" ? QStringLiteral("light") : QStringLiteral("dark"); host.m_themeFixed = true; }
        else if (a == "--accent") { host.m_accent = nx(); host.m_accentFixed = true; }
        else if (a == "--pins") { pinIds = nx().split(QLatin1Char(';'), Qt::SkipEmptyParts); pinsGiven = true; }
        else if (a == "--fake-tasks") host.m_fake = nx();
        else if (a == "--icons-dir") host.m_iconsDir = nx();
        else if (a == "--reduced-motion") host.m_reduced = host.m_reducedFixed = true;
        else if (a == "--position") host.m_position = nx().toLower();
        else if (a == "--fake-count") host.m_fakeCount = nx().toInt();
        else if (a == "--launch") host.m_launch = nx();
        else if (a == "--grab-startup") host.m_grabStartup = nx();
        else if (a == "--probe-file") host.m_probeFile = nx();
        else if (a == "--idle-check") host.m_idleCheck = nx().toDouble();
        else if (a == "--no-cover") host.m_noCover = true;
        else if (a == "--trash") host.m_trashOn = true;   // the click test puts a full-screen window behind the dock
#endif
    }
    // Flat shapes and one image: the software renderer draws them without a GPU context. RIBBON_RENDERER=rhi
    // or an existing QT_QUICK_BACKEND keeps the other choice.
    const bool envBackend = qEnvironmentVariableIsSet("QT_QUICK_BACKEND");
    const bool wantRhi = qgetenv("RIBBON_RENDERER") == "rhi";
    if (!envBackend && !wantRhi) QQuickWindow::setGraphicsApi(QSGRendererInterface::Software);
    // The default pins are the launchers Classic's dock starts with, so both docks show the same apps.
    if (!pinsGiven) {   // the dock's own list (written by nizho-dock-switch and the dock), else the image's launchers
        // An empty list is a choice too: every app was unpinned. Only a file without the key is a first start.
        const QString own = rcRead(QStringLiteral("Pins"));
        pinsKept = !own.isNull();
        pinIds = own.split(QLatin1Char(';'), Qt::SkipEmptyParts);
    }
    if (!pinsGiven && !pinsKept) {   // first start of an account that had Classic: keep its pins
        const QString cfg = QStandardPaths::writableLocation(QStandardPaths::GenericConfigLocation);
        for (const char *d : {"KDE", "generic"}) {
            QSettings old(cfg + QStringLiteral("/crystal-dock/") + QLatin1String(d) + QStringLiteral("/panel_1.conf"), QSettings::IniFormat);
            pinIds = old.value(QStringLiteral("launchers")).toString().split(QLatin1Char(';'), Qt::SkipEmptyParts);
            if (!pinIds.isEmpty()) break;
        }
    }
    if (!pinsGiven && !pinsKept && pinIds.isEmpty()) {
        QSettings conf(QStringLiteral(RIBBON_PINS_CONF), QSettings::IniFormat);
        pinIds = conf.value(QStringLiteral("launchers")).toString().split(QLatin1Char(';'), Qt::SkipEmptyParts);
    }
    for (const QString &id : std::as_const(pinIds)) {
        host.m_keptPins << QStringLiteral("applications:%1.desktop").arg(id);
    }
    host.m_pins = pinsGiven ? host.m_keptPins : Host::installed(host.m_keptPins);
    QGuiApplication app(argc, argv);
    // The portal looks the id up as <id>.desktop; the file itself ships with the unit in step 14.
    app.setDesktopFileName(QStringLiteral(RIBBON_DESKTOP_ID));
    app.setApplicationName(QStringLiteral(RIBBON_APP));

    qmlRegisterType<RibbonSurface>("Nizho.Ribbon", 1, 0, "RibbonSurface");
    qmlRegisterType<TaskIcon>("Nizho.Ribbon", 1, 0, "TaskIcon");
    // One dock per account: a second start only asks the first to take the focus (this is what the shortcut launches).
    {
        auto bus = QDBusConnection::sessionBus();
        if (bus.interface() && bus.interface()->isServiceRegistered(QStringLiteral("org.nizho.RibbonDock"))) {
            QDBusMessage m = QDBusMessage::createMethodCall(QStringLiteral("org.nizho.RibbonDock"), QStringLiteral("/"), QStringLiteral("org.nizho.RibbonDock"), QStringLiteral("Focus"));
            const QDBusMessage reply = bus.call(m, QDBus::Block, 2000);
            // A failed call is a failed start: systemd then restarts the unit or the Classic fallback takes over.
            const bool ok = reply.type() == QDBusMessage::ReplyMessage;
            tlog("second-instance", {{"focused", ok}});
            return ok ? 0 : 1;
        }
        bus.registerObject(QStringLiteral("/"), QStringLiteral("org.nizho.RibbonDock"), &host, QDBusConnection::ExportScriptableSlots);
        auto *plasma = new QDBusServiceWatcher(QStringLiteral("org.kde.plasmashell"), bus, QDBusServiceWatcher::WatchForUnregistration, &app);
        QObject::connect(plasma, &QDBusServiceWatcher::serviceUnregistered, &host, &Host::plasmaGone);
        // Meta+Alt+D: "Focus the dock". Registered with KDE's global shortcuts like the format wheel's keys, so a
        // shortcut the user changed in System Settings is kept.
        auto *focusAction = new QAction(&app);
        focusAction->setObjectName(QStringLiteral("focus-dock"));
        focusAction->setText(QStringLiteral("Focus the dock"));
        focusAction->setProperty("componentName", QStringLiteral("nizho-ribbon-dock"));
        focusAction->setProperty("componentDisplayName", QStringLiteral("Nizho Ribbon Dock"));
        const QList<QKeySequence> focusKeys{QKeySequence(Qt::META | Qt::ALT | Qt::Key_D)};
        KGlobalAccel::self()->setDefaultShortcut(focusAction, focusKeys);
        KGlobalAccel::self()->setShortcut(focusAction, focusKeys);
        QObject::connect(focusAction, &QAction::triggered, &host, [&host] { tlog("focus-shortcut", {}); host.Focus(); });
    }
    // the look follows KDE live: the accent (kdeglobals) and the dock's own Theme key; both files are replaced when written, so the folder is watched
    host.rereadLook();
    QFileSystemWatcher lookWatch;
    QTimer lookDebounce;
    lookDebounce.setSingleShot(true); lookDebounce.setInterval(200);
    QObject::connect(&lookDebounce, &QTimer::timeout, &host, [&host] { host.rereadLook(); });
    const QString cfgDir = QStandardPaths::writableLocation(QStandardPaths::GenericConfigLocation);
    lookWatch.addPath(cfgDir);
    lookWatch.addPath(cfgDir + QStringLiteral("/kdeglobals"));
    lookWatch.addPath(cfgDir + QStringLiteral("/nizho-ribbon-dockrc"));
    auto relook = [&lookWatch, &lookDebounce, cfgDir](const QString &) {
        for (const char *f : {"/kdeglobals", "/nizho-ribbon-dockrc"})
            if (!lookWatch.files().contains(cfgDir + QLatin1String(f)) && QFile::exists(cfgDir + QLatin1String(f))) lookWatch.addPath(cfgDir + QLatin1String(f));
        lookDebounce.start();
    };
    QObject::connect(&lookWatch, &QFileSystemWatcher::fileChanged, &host, relook);
    QObject::connect(&lookWatch, &QFileSystemWatcher::directoryChanged, &host, relook);
    // the Trash icon is full or empty: the folder is watched (nothing runs while it does not change)
    QFileSystemWatcher trashWatch;
    {
        const QString td = host.trashDir();
        QDir().mkpath(td);
        trashWatch.addPath(td);
        QObject::connect(&trashWatch, &QFileSystemWatcher::directoryChanged, &host, [&host] { host.refreshTrash(); });
        host.refreshTrash();
    }
    // Pinned apps that are removed or put back: the folders of the installed apps are watched. An update replaces
    // a file in one step or two, so it is looked at a moment later.
    QFileSystemWatcher appsWatch;
    QTimer appsDebounce;
    appsDebounce.setSingleShot(true); appsDebounce.setInterval(1000);
    QObject::connect(&appsDebounce, &QTimer::timeout, &host, [&host] { host.appsChanged(); });
    for (const QString &d : QStandardPaths::standardLocations(QStandardPaths::ApplicationsLocation))
        if (QFileInfo(d).isDir()) appsWatch.addPath(d);
    if (!pinsGiven) QObject::connect(&appsWatch, &QFileSystemWatcher::directoryChanged, &host, [&appsDebounce] { appsDebounce.start(); });
    QPixmapCache::setCacheLimit(2048);   // KB. Each icon is measured on a large pixmap once; Qt would keep ten MB of them.
    host.m_qmlDir = QStringLiteral(RIBBON_QML_DIR);
    QQmlEngine engine;
    host.engine = &engine;
    engine.addImageProvider(QStringLiteral("dock"), new Pictures(host.m_qmlDir + QStringLiteral("/../assets")));
    engine.rootContext()->setContextProperty(QStringLiteral("Host"), &host);
    tlog("start", {{"platform", app.platformName()}, {"renderer", envBackend ? "env QT_QUICK_BACKEND=" + qEnvironmentVariable("QT_QUICK_BACKEND") : (wantRhi ? "rhi" : "software")}, {"pid", double(QCoreApplication::applicationPid())}, {"pins", host.m_pins.join(QLatin1Char(' '))}});

    for (QScreen *s : QGuiApplication::screens()) host.addScreen(s);
    // No dock could be made (the QML did not load): stop with an error, so systemd tries again and then puts Classic on.
    if (host.wins.isEmpty() && !QGuiApplication::screens().isEmpty()) { jlog("no-dock"); return 1; }
    // The name says "the dock is up": the service is Type=dbus, so it counts as started only from here on.
    if (!QDBusConnection::sessionBus().registerService(QStringLiteral("org.nizho.RibbonDock"))) { jlog("no-bus-name"); return 1; }
    // Starting up needs far more memory than running: once it has settled, the freed part goes back to the system. Runs once.
    QTimer::singleShot(8000, &host, [&engine] {
        engine.collectGarbage();
        QPixmapCache::clear();
        malloc_trim(0);
    });
    QObject::connect(&app, &QGuiApplication::screenAdded, &host, [&](QScreen *s) { tlog("screenAdded", {{"name", s->name()}}); host.addScreen(s); });
    QObject::connect(&app, &QGuiApplication::screenRemoved, &host, [&](QScreen *s) {
        tlog("screenRemoved", {{"name", s->name()}});
        if (QQuickWindow *w = host.wins.take(s)) { host.masks.remove(w); host.outlines.remove(w); host.frames.remove(w); w->destroy(); w->deleteLater(); }
    });
    return app.exec();
}

#include "main.moc"
