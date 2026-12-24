// Crest: the Crest surface at the top of the screen. One layer-shell window per screen,
// unmapped while nothing is live. All colours, sizes and pages come from the QML look
// (qml/looks/<name>); this file only hosts windows, input masks, shortcuts and D-Bus.
//   --look NAME          look directory under qml/looks (default: build-time CREST_LOOK)
//   --open-when-idle 0|1 the shortcut opens the panel when nothing is live (default 1)
//   --open-on active|primary  the screen the panel opens on: the compositor's active output (default), or the primary screen
//   --key SEQ            test builds only (CREST_TEST_HOOKS): binds the shortcut (needs --test-hooks); default is unbound
//   --idle masked|hidden idle is a mapped window with an empty input region, or an unmapped one
//   --prewarm 0|1       hidden idle, OpenGL only: map once at start to warm the GPU context, then hide (default 1)
//   --persist 0|1       keep the GPU context and scene graph while hidden (default 1)
//   --test-hooks         test builds only (CREST_TEST_HOOKS): exports the test bus name (Live, Toggle)
// Meeting mode: while the meeting bus name (CREST_MEETING_BUS) has an owner on the session bus, Crest is covered on every
// output (reason "meeting"), separate from the KWin full-screen cover (reason "kwin").
//   --renderer software|rhi  software (default): Qt's own renderer, on the processor. A graphics driver alone takes
//                        more memory than Crest may (measured 23 Dec 2026, an empty Qt Quick window: 136 MiB on
//                        NVIDIA, 62 to 102 MiB on AMD, 21 MiB on the processor); rhi is kept for comparing
//   --sizing resize|fixed, --margin N, --reduced, --slow N, --trace
#include <QAction>
#include <QCoreApplication>
#include <QDBusConnection>
#include <QDBusConnectionInterface>
#include <QDBusContext>
#include <QDBusError>
#include <QDBusMessage>
#include <QDBusPendingCallWatcher>
#include <QDBusPendingReply>
#include <QDBusServiceWatcher>
#include <QElapsedTimer>
#include <QFile>
#include <QFileInfo>
#include <QFileSystemWatcher>
#include <QGuiApplication>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QMap>
#include <QSet>
#include <QPolygonF>
#include <QQmlComponent>
#include <QQmlContext>
#include <QQmlEngine>
#include <QQuickWindow>
#include <QRegion>
#include <QScreen>
#include <QSettings>
#include <QStandardPaths>
#include <QUrl>
#include <KGlobalAccel>
#include <LayerShellQt/Window>
#include <cstdio>
#include "media.h"
#ifdef __GLIBC__
#include <malloc.h>
#endif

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

// Qt warnings and errors go to the same JSON log, so a harness can count them (QML "warning" = failure).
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

struct Rec {
    QElapsedTimer last, live;
    QVector<double> dt;
    bool on = false;
    bool still = false;   // a tick changed nothing, so no frame was due: the next gap is not a frame time
};

class Host : public QObject
{
    Q_OBJECT
    Q_PROPERTY(bool fixedSizing MEMBER m_fixed CONSTANT)
    Q_PROPERTY(bool reduced READ reduced NOTIFY reducedChanged)
    Q_PROPERTY(double slow MEMBER m_slow CONSTANT)
    Q_PROPERTY(bool trace MEMBER m_trace CONSTANT)
    Q_PROPERTY(QString frameUrl MEMBER m_frameUrl CONSTANT)
    Q_PROPERTY(bool idleHidden MEMBER m_idleHidden CONSTANT)
    Q_PROPERTY(bool prewarm MEMBER m_prewarm CONSTANT)
#ifdef CREST_TEST_HOOKS
    Q_PROPERTY(double fadeHoldAt MEMBER m_holdAt)
#endif
public:
#ifdef CREST_TEST_HOOKS
    double m_holdAt = -1;   // test hook: the next reduced-motion cross-fade stops at this fraction
#endif
    bool m_fixed = false, m_trace = false, m_forceReduced = false, m_idleOpen = true, m_openActive = true, m_idleHidden = false, m_prewarm = true, m_persist = true;
    double m_slow = 1;
    int m_margin = 0;
    QString m_frameUrl, m_qmlDir, m_look;
    QQmlEngine *engine = nullptr;
    Media *media = nullptr;
    QMap<QScreen *, QQuickWindow *> wins;
    QMap<QQuickWindow *, Rec> recs;
    bool m_systemReduced = false;
    QMap<QString, bool> m_kwinCover;   // reason "kwin": a full-screen window covers the output
    bool m_meeting = false;            // reason "meeting": the meeting bus name has an owner

    bool reduced() const { return m_forceReduced || m_systemReduced; }
    void readSystemReduced()
    {
        // Plasma's "Animation speed" slider at its "Instant" end writes AnimationDurationFactor=0.
        QSettings s(QStandardPaths::locate(QStandardPaths::GenericConfigLocation, QStringLiteral("kdeglobals")), QSettings::IniFormat);
        const bool r = s.value(QStringLiteral("KDE/AnimationDurationFactor"), 1.0).toDouble() == 0.0;
        if (r != m_systemReduced) { m_systemReduced = r; emit reducedChanged(); }
    }

    void addScreen(QScreen *s)
    {
        if (wins.contains(s)) return;
        QQmlComponent c(engine, QUrl::fromLocalFile(m_qmlDir + QStringLiteral("/Shell.qml")));
        QObject *o = c.beginCreate(engine->rootContext());
        if (!o) { jlog("qml-error", {{"err", c.errorString()}}); return; }
        o->setProperty("screen", QVariant::fromValue(s));
        o->setProperty("screenName", s->name());
        c.completeCreate();
        auto *w = qobject_cast<QQuickWindow *>(o);
        // The shell draws on the window's own scale. It is only final once the compositor has sent
        // the fractional scale (after the first map), so it is pushed again on every change.
        pushDpr(w);
        w->installEventFilter(this);
        w->setPosition(s->geometry().topLeft());
        w->setColor(Qt::transparent);
        w->setFlag(Qt::FramelessWindowHint);
        // keep the GPU context and scene graph while the window is hidden, so the next map is quick
        w->setPersistentGraphics(m_persist);
        w->setPersistentSceneGraph(m_persist);
        auto *ls = LayerShellQt::Window::get(w);
        ls->setLayer(LayerShellQt::Window::LayerTop);
        ls->setAnchors(LayerShellQt::Window::AnchorTop);
        ls->setScope(QStringLiteral(CREST_APP));
        ls->setExclusiveZone(0);
        ls->setMargins(QMargins(0, m_margin, 0, 0));
        ls->setKeyboardInteractivity(LayerShellQt::Window::KeyboardInteractivityNone);
        ls->setActivateOnShow(false);
        wins[s] = w;
        recs[w] = Rec();
        QMetaObject::invokeMethod(w, "start");
        if (m_meeting || m_kwinCover.value(s->name(), false)) applyCover(s->name());
        if (media && media->live()) QMetaObject::invokeMethod(w, "setLive", Q_ARG(QVariant, true));
        connect(w, &QWindow::widthChanged, this, [this, w](int) { geom(w, "size"); });
        connect(w, &QWindow::heightChanged, this, [this, w](int) { geom(w, "size"); });
        connect(w, &QWindow::visibleChanged, this, [this, w](bool v) { tlog("visible", {{"v", v}, {"screen", w->screen() ? w->screen()->name() : ""}}); if (v) geom(w, "visible"); });
        connect(w, &QQuickWindow::frameSwapped, this, [this, w] {
            Rec &r = recs[w];
            if (r.live.isValid() && r.on) { tlog("firstFrame", {{"ms", r.live.nsecsElapsed() / 1e6}}); r.live.invalidate(); }
            if (!r.on) return;
            if (r.last.isValid() && !r.still) r.dt.append(r.last.nsecsElapsed() / 1e6);
            r.still = false;
            r.last.start();
        });
    }
    void pushDpr(QQuickWindow *w) { w->setProperty("dpr", w->effectiveDevicePixelRatio()); }
    bool eventFilter(QObject *o, QEvent *e) override
    {
        if (e->type() == QEvent::DevicePixelRatioChange)
            if (auto *w = qobject_cast<QQuickWindow *>(o)) { pushDpr(w); geom(w, "dpr"); }
        return false;
    }
    void geom(QQuickWindow *w, const char *why)
    {
        tlog("geometry", {{"why", why}, {"screen", w->screen() ? w->screen()->name() : ""}, {"x", w->x()}, {"y", w->y()},
                          {"w", w->width()}, {"h", w->height()}, {"dpr", w->devicePixelRatio()},
                          {"screenDpr", w->screen() ? w->screen()->devicePixelRatio() : 0}});
    }
    QQuickWindow *windowFor(const QString &name)
    {
        for (auto it = wins.begin(); it != wins.end(); ++it)
            if (it.key()->name() == name) return it.value();
        return nullptr;
    }
    QQuickWindow *primaryTarget()
    {
        QQuickWindow *w = wins.value(QGuiApplication::primaryScreen());
        return w ? w : (wins.isEmpty() ? nullptr : wins.first());
    }
    // Show or hide the panel on the screen the person is on.
    // What a Wayland client can know: pointer positions reach it only while the pointer is over one
    // of its own surfaces, and it is told nothing about other programs' windows. Crest has no window
    // while idle, so QCursor::pos() was a stale value and the panel always opened on the first screen.
    // KWin does know, and gives it out as org.kde.KWin.activeOutputName: its "active output". Checked on
    // KWin 6.7.4 with two outputs (23 Dec 2026): it is the output of whichever came last, a pointer move
    // or a window becoming active. So it follows the pointer for a mouse user, and the window just
    // switched to (pointer resting on the other screen) for a keyboard user. One question at the
    // shortcut answers both, with the rule KWin uses to place its own things.
    // An open panel closes where it is, with no question. No answer within 150 ms: the primary screen.
    void toggle()
    {
        for (QQuickWindow *w : std::as_const(wins))
            if (w->property("wantOpen").toBool()) { toggleOn(w); return; }
        if (!m_openActive || wins.size() < 2) { toggleOn(primaryTarget()); return; }
        QDBusMessage q = QDBusMessage::createMethodCall(QStringLiteral("org.kde.KWin"), QStringLiteral("/KWin"),
                                                        QStringLiteral("org.kde.KWin"), QStringLiteral("activeOutputName"));
        auto *watch = new QDBusPendingCallWatcher(QDBusConnection::sessionBus().asyncCall(q, 150), this);
        connect(watch, &QDBusPendingCallWatcher::finished, this, [this](QDBusPendingCallWatcher *c) {
            const QDBusPendingReply<QString> r = *c;
            c->deleteLater();
            QQuickWindow *w = r.isError() ? nullptr : windowFor(r.value());
            tlog("active-output", {{"name", r.isError() ? QString() : r.value()}, {"known", w != nullptr}});
            toggleOn(w ? w : primaryTarget());
        });
    }

    // The three operations the harness and the shortcut use.
    void liveAll(bool on)
    {
        tlog("live", {{"on", on}});
        for (QQuickWindow *w : std::as_const(wins)) {
            recs[w].live.start();   // shortcut/D-Bus call -> first frame the compositor got
            QMetaObject::invokeMethod(w, "setLive", Q_ARG(QVariant, on));
        }
    }
    void toggleOn(QQuickWindow *w)
    {
        if (!w) return;
        tlog("toggle", {{"screen", wins.key(w) ? wins.key(w)->name() : QString()}});   // a hidden window's own screen() is not final
        recs[w].live.start();
        QMetaObject::invokeMethod(w, "togglePanel", Q_ARG(QVariant, m_idleOpen));
    }
    // Reason "kwin": the KWin script reports a full-screen window on this output.
    void setCovered(const QString &output, bool covered)
    {
        tlog("covered", {{"reason", "kwin"}, {"output", output}, {"covered", covered}});
        m_kwinCover[output] = covered;
        applyCover(output);
    }
    // Reason "meeting": covered on every output while meeting mode is on.
    void setMeeting(bool on)
    {
        if (on == m_meeting) return;
        m_meeting = on;
        tlog("meeting", {{"on", on}});
        for (auto it = wins.begin(); it != wins.end(); ++it) applyCover(it.key()->name());
    }
    // A window is covered if either reason holds.
    void applyCover(const QString &output)
    {
        if (QQuickWindow *w = windowFor(output)) {
            const bool c = m_meeting || m_kwinCover.value(output, false);
            tlog("cover", {{"output", output}, {"covered", c}, {"kwin", m_kwinCover.value(output, false)}, {"meeting", m_meeting}});
            QMetaObject::invokeMethod(w, "setCovered", Q_ARG(QVariant, c));
        }
    }

public slots:
    void log(const QString &ev, const QVariantMap &m) { tlog(ev, QJsonObject::fromVariantMap(m)); }
    void setMask(QObject *win, const QVariantList &pts, const QString &why)
    {
        auto *w = qobject_cast<QQuickWindow *>(win);
        QPolygonF pf;
        for (const QVariant &v : pts) pf << v.toPointF();
        // An empty QRegion would mean "no mask" (the whole window takes input). An empty list therefore
        // becomes a 1x1 px region just outside the window, which the compositor clips to nothing.
        QRegion r = pf.isEmpty() ? QRegion(-8, -8, 1, 1) : QRegion(pf.toPolygon(), Qt::WindingFill);
        w->setMask(r);
        const QRect b = r.boundingRect();
        tlog("mask", {{"why", why}, {"bounds", QString("%1,%2 %3x%4").arg(b.x()).arg(b.y()).arg(b.width()).arg(b.height())}});
    }
    void beginMotion(QObject *win, const QString &label)
    {
        Rec &r = recs[qobject_cast<QQuickWindow *>(win)];
        r.dt.clear(); r.last.invalidate(); r.on = true; r.still = false;
        tlog("begin", {{"label", label}});
    }
    void endMotion(QObject *win, const QString &label, const QString &reason)
    {
        Rec &r = recs[qobject_cast<QQuickWindow *>(win)];
        r.on = false;
        double sum = 0, mx = 0; int slow = 0;
        QJsonArray dts;
        for (double d : r.dt) { sum += d; mx = qMax(mx, d); if (d > 20) slow++; dts.append(qRound(d * 10) / 10.0); }
        tlog("frames", {{"label", label}, {"reason", reason}, {"n", r.dt.size()}, {"avgMs", r.dt.isEmpty() ? 0 : sum / r.dt.size()},
                        {"maxMs", mx}, {"over20ms", slow}, {"dts", dts}});
    }
    // A window went back to idle (unmapped): give back what was only needed while it was drawn.
    void released(QObject *win)
    {
        if (auto *w = qobject_cast<QQuickWindow *>(win)) w->releaseResources();
        engine->collectGarbage();
#ifdef __GLIBC__
        malloc_trim(0);
#endif
        tlog("released");
    }
    void still(QObject *win) { recs[qobject_cast<QQuickWindow *>(win)].still = true; }
    void markLive(QObject *win) { recs[qobject_cast<QQuickWindow *>(win)].live.start(); }
    void traceFrame(double td, double p, double vtd, double vp)
    {
        tlog("tr", {{"td", td}, {"p", p}, {"vtd", vtd}, {"vp", vp}});
    }
    void setKeyboard(QObject *win, bool on)
    {
        auto *w = qobject_cast<QQuickWindow *>(win);
        auto *ls = LayerShellQt::Window::get(w);
        ls->setKeyboardInteractivity(on ? LayerShellQt::Window::KeyboardInteractivityOnDemand : LayerShellQt::Window::KeyboardInteractivityNone);
        if (on) w->requestActivate();
    }
signals:
    void reducedChanged();
};

// Is this the compositor? exe is the target of /proc/PID/exe ("" when it cannot be read), comm is
// /proc/PID/comm. kwin_wayland carries file capabilities, so the kernel does not let its own user
// read /proc/PID/exe: then only the short process name is left, which the same user can set.
// This keeps other programs from calling by accident; it is not a boundary against the same user.
static bool callerIsKwin(const QString &exe, const QString &comm)
{
    if (!exe.isEmpty()) return QFileInfo(exe).fileName() == QLatin1String("kwin_wayland");
    return comm.trimmed() == QLatin1String("kwin_wayland");
}

#ifdef CREST_TEST_HOOKS
static bool g_anyCaller = false;   // --test-hooks: the test harness calls SetCovered itself
#endif

// CREST_BUS: the only thing the KWin cover script needs. SetCovered is accepted only from KWin.
class CoverIface : public QObject, protected QDBusContext
{
    Q_OBJECT
    Q_CLASSINFO("D-Bus Interface", CREST_BUS)
public:
    Host *h;
    explicit CoverIface(Host *host) : h(host) {}
public slots:
    Q_SCRIPTABLE void SetCovered(const QString &output, bool covered)
    {
#ifdef CREST_TEST_HOOKS
        if (g_anyCaller) { h->setCovered(output, covered); return; }
#endif
        const uint pid = connection().interface()->servicePid(message().service());
        const QString base = QStringLiteral("/proc/%1/").arg(pid);
        const QString exe = pid ? QFile::symLinkTarget(base + QStringLiteral("exe")) : QString();
        QFile cf(base + QStringLiteral("comm"));
        const QString comm = pid && cf.open(QIODevice::ReadOnly) ? QString::fromUtf8(cf.readAll()) : QString();
        if (!callerIsKwin(exe, comm)) {
            jlog("setcovered-refused", {{"pid", double(pid)}, {"exe", exe}, {"comm", comm.trimmed()}});
            sendErrorReply(QDBusError::AccessDenied, QStringLiteral("only the compositor may call this"));
            return;
        }
        h->setCovered(output, covered);
    }
};

#ifdef CREST_TEST_HOOKS
// CREST_TEST_BUS: only with --test-hooks.
class TestIface : public QObject
{
    Q_OBJECT
    Q_CLASSINFO("D-Bus Interface", CREST_TEST_BUS)
public:
    Host *h;
    explicit TestIface(Host *host) : h(host) {}
public slots:
    Q_SCRIPTABLE void Live(bool on) { h->liveAll(on); }
    Q_SCRIPTABLE void Toggle() { h->toggle(); }
    Q_SCRIPTABLE void Note(const QString &s) { tlog("note", {{"s", s}}); }
    Q_SCRIPTABLE void ToggleOn(const QString &screen) { h->toggleOn(h->windowFor(screen)); }
    Q_SCRIPTABLE void FadeArm(double x) { h->m_holdAt = x; tlog("fadeArm", {{"x", x}}); }
    Q_SCRIPTABLE void FadeSeek(double x)
    {
        for (QQuickWindow *w : std::as_const(h->wins)) QMetaObject::invokeMethod(w, "fadeSeek", Q_ARG(QVariant, x));
    }
    Q_SCRIPTABLE void FadeRelease()
    {
        h->m_holdAt = -1;
        for (QQuickWindow *w : std::as_const(h->wins)) QMetaObject::invokeMethod(w, "fadeResume");
    }
    Q_SCRIPTABLE void GrowOnly(const QString &screen) { if (auto *w = h->windowFor(screen)) QMetaObject::invokeMethod(w, "growOnly"); }
};
#endif

// trace: how many players are given out with a name
static int namesGiven(const Media &media)
{
    int n = 0;
    const QVariantList list = media.players();
    for (const QVariant &p : list)
        if (!p.toMap().value(QStringLiteral("name")).toString().isEmpty()) ++n;
    return n;
}

int main(int argc, char **argv)
{
    T.start();
    qInstallMessageHandler(qtMessage);
    QString renderer = QStringLiteral("software");
#ifdef CREST_TEST_HOOKS
    QString key;
    bool testHooks = false;
#endif
    Host host;
    host.m_look = QStringLiteral(CREST_LOOK);
    for (int i = 1; i < argc; ++i) {
        const QString a = argv[i];
        auto nx = [&]() { return i + 1 < argc ? QString(argv[++i]) : QString(); };
        if (a == "--renderer") renderer = nx();
        else if (a == "--sizing") host.m_fixed = nx() == "fixed";
        else if (a == "--margin") host.m_margin = nx().toInt();
        else if (a == "--look") host.m_look = nx();
#ifdef CREST_TEST_HOOKS
        else if (a == "--key") key = nx();
#endif
        else if (a == "--reduced") host.m_forceReduced = true;
        else if (a == "--slow") host.m_slow = qMax(1.0, nx().toDouble());
        else if (a == "--trace") host.m_trace = g_trace = true;
#ifdef CREST_TEST_HOOKS
        else if (a == "--test-hooks") testHooks = true;
#endif
        else if (a == "--open-when-idle") host.m_idleOpen = nx() != "0";
        else if (a == "--open-on") host.m_openActive = nx() != "primary";
        else if (a == "--idle") host.m_idleHidden = nx() == "hidden";
        else if (a == "--prewarm") host.m_prewarm = nx() != "0";
        else if (a == "--persist") host.m_persist = nx() != "0";
    }
    QGuiApplication app(argc, argv);
    app.setDesktopFileName(QStringLiteral(CREST_DESKTOP_ID));
    app.setApplicationName(QStringLiteral(CREST_APP));
    // must be chosen before the first window exists
    if (renderer == "software") {
        QQuickWindow::setSceneGraphBackend(QStringLiteral("software"));
        host.m_prewarm = false;   // nothing to warm: no graphics context, no shaders
    }

    host.m_qmlDir = QStringLiteral(CREST_QML_DIR);
    const QString lookDir = host.m_qmlDir + QStringLiteral("/looks/") + host.m_look;
    host.m_frameUrl = QUrl::fromLocalFile(lookDir + QStringLiteral("/Frame.qml")).toString();
    QQmlEngine engine;
    host.engine = &engine;
    Media media;
    host.media = &media;
    engine.addImageProvider(QStringLiteral("media-art"), media.artProvider());
    engine.rootContext()->setContextProperty(QStringLiteral("Media"), &media);
    QQmlComponent lookComp(&engine, QUrl::fromLocalFile(lookDir + QStringLiteral("/Look.qml")));
    QObject *look = lookComp.create();
    if (!look) { jlog("look-error", {{"err", lookComp.errorString()}}); return 1; }
    engine.rootContext()->setContextProperty(QStringLiteral("Look"), look);
    engine.rootContext()->setContextProperty(QStringLiteral("Host"), &host);

    host.readSystemReduced();
    QFileSystemWatcher watcher;
    const QString kg = QStandardPaths::locate(QStandardPaths::GenericConfigLocation, QStringLiteral("kdeglobals"));
    if (!kg.isEmpty()) {
        watcher.addPath(kg);
        QObject::connect(&watcher, &QFileSystemWatcher::fileChanged, &host, [&](const QString &p) { host.readSystemReduced(); watcher.addPath(p); });
    }
    jlog("start", {{"look", host.m_look}, {"renderer", renderer}, {"sizing", host.m_fixed ? "fixed" : "resize"}, {"slow", host.m_slow},
                   {"reduced", host.reduced()}, {"platform", app.platformName()}, {"pid", double(QCoreApplication::applicationPid())}});

    auto bus = QDBusConnection::sessionBus();
    if (!bus.registerService(QStringLiteral(CREST_BUS))) {
        // Another program owns the name, so the compositor's calls would never reach this Crest.
        // Quit with an error: systemd shows the failure and retries a few times, then stops.
        jlog("bus-name-taken");
        return 1;
    }
    CoverIface cover(&host);
    bus.registerObject(QStringLiteral("/Crest"), &cover, QDBusConnection::ExportScriptableSlots);
#ifdef CREST_TEST_HOOKS
    TestIface test(&host);
    g_anyCaller = testHooks;
    if (testHooks) bus.registerObject(QStringLiteral("/CrestTest"), &test, QDBusConnection::ExportScriptableSlots);
#endif

    // Meeting mode: the meeting service publishes CREST_MEETING_BUS on the session bus while it is on.
    const QString meetingName = QStringLiteral(CREST_MEETING_BUS);
    QDBusServiceWatcher meetingWatch(meetingName, bus, QDBusServiceWatcher::WatchForOwnerChange);
    QObject::connect(&meetingWatch, &QDBusServiceWatcher::serviceOwnerChanged, &host,
                     [&](const QString &, const QString &, const QString &newOwner) { host.setMeeting(!newOwner.isEmpty()); });

    // The shortcut ships unbound; the user sets it in System Settings > Shortcuts.
    auto *act = new QAction(&app);
    act->setObjectName(QStringLiteral("show-crest"));
    act->setText(QStringLiteral("Show or hide Crest"));
    KGlobalAccel::self()->setDefaultShortcut(act, {});
#ifdef CREST_TEST_HOOKS
    if (testHooks && !key.isEmpty()) KGlobalAccel::self()->setShortcut(act, {QKeySequence(key)}, KGlobalAccel::NoAutoloading);
    else
#endif
    KGlobalAccel::self()->setShortcut(act, {}, KGlobalAccel::Autoloading);
    QObject::connect(act, &QAction::triggered, &host, [&] { tlog("shortcut"); host.toggle(); });

    // The tab is there while something plays.
    QObject::connect(&media, &Media::liveChanged, &host, [&] { host.liveAll(media.live()); });
    // under --trace only: what the media service published (lengths and flags, never the text)
    QObject::connect(&media, &Media::changed, &host, [&] {
        tlog("media", {{"live", media.live()}, {"playing", media.playing()}, {"players", int(media.players().size())},
                       {"titleChars", int(media.title().size())}, {"artistChars", int(media.artist().size())},
                       {"art", !media.art().isEmpty()}, {"icon", !media.icon().isEmpty()}, {"hidden", media.hidden()},
                       {"why", media.hiddenWhy()}, {"names", namesGiven(media)}});
    });
    // from the image thread: a cover was read (whether it may be shown, its size, how long it took)
    if (g_trace) media.artProvider()->onRead = [](bool shown, QSize size, double ms) {
        tlog("art", {{"shown", shown}, {"w", size.width()}, {"h", size.height()}, {"ms", ms}});
    };
    // Screens first, then the owner check, so a meeting that is already on covers them at once.
    for (QScreen *s : QGuiApplication::screens()) host.addScreen(s);
    if (bus.interface()) host.setMeeting(bus.interface()->isServiceRegistered(meetingName));
    media.start();
    QObject::connect(&app, &QGuiApplication::screenAdded, &host, [&](QScreen *s) { tlog("screenAdded", {{"name", s->name()}}); host.addScreen(s); });
    QObject::connect(&app, &QGuiApplication::screenRemoved, &host, [&](QScreen *s) {
        tlog("screenRemoved", {{"name", s->name()}});
        if (QQuickWindow *w = host.wins.take(s)) { host.recs.remove(w); w->destroy(); w->deleteLater(); }
    });
    return app.exec();
}

#include "main.moc"
