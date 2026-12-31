// Crest: the Crest surface at the top of the screen. One layer-shell window per screen,
// unmapped while nothing is live. All colours, sizes and pages come from the QML look
// (qml/looks/<name>); this file only hosts windows, input masks, shortcuts and D-Bus.
//   --look NAME          look directory under qml/looks (default: build-time CREST_LOOK)
//   --open-when-idle 0|1 the shortcut opens the panel when nothing is live (default 1)
//   --open-on active|primary  the screen the panel opens on: the compositor's active output (default), or the primary screen
//   --key SEQ            test builds only (CREST_TEST_HOOKS): binds the shortcut to this key instead (needs --test-hooks)
//   --idle masked|hidden idle is a mapped window with an empty input region, or an unmapped one
//   --prewarm 0|1       hidden idle, OpenGL only: map once at start to warm the GPU context, then hide (default 1)
//   --persist 0|1       keep the GPU context and scene graph while hidden (default 1)
//   --test-hooks         test builds only (CREST_TEST_HOOKS): exports the test bus name (Live, Toggle)
// Meeting mode: while the meeting bus name (CREST_MEETING_BUS) has an owner on the session bus, Crest is covered on every
// output (reason "meeting"), separate from the KWin full-screen cover (reason "kwin").
// At rest: ~/.config/<CREST_CONFIG> holds Rest=playing (the default, also for anything unknown) or
// Rest=always. It is read at start and when it changes. "playing": the tab is there while something
// plays, and nothing else stays on the screen. "always": also a line of 3 px at the top middle of each
// screen (Rest.qml, one small window each, made only then). While the top bar is shown the line lies on
// its lower edge: a click on it opens the panel, and so does a pointer that rests there, which the KWin
// side reports with Rest(). With either choice, while the top bar is hidden
// the tab comes down after a push against the top edge, which the KWin side reports with Push().
//   --renderer software|rhi  software (default): Qt's own renderer, on the processor. A graphics driver alone takes
//                        more memory than Crest may (measured 23 Dec 2026, an empty Qt Quick window: 136 MiB on
//                        NVIDIA, 62 to 102 MiB on AMD, 21 MiB on the processor); rhi is kept for comparing
//   --sizing resize|fixed, --margin N, --reduced, --slow N, --trace
#include <QAction>
#include <QCoreApplication>
#include <QDBusConnection>
#include <QDateTime>
#include <QRegularExpression>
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
#include <QProcess>
#include <QJSValue>
#include <QQmlComponent>
#include <QQmlContext>
#include <QQmlEngine>
#include <QQuickWindow>
#include <QRegion>
#include <QScreen>
#include <QSettings>
#include <QDir>
#include <QStandardPaths>
#include <QUrl>
#include <KGlobalAccel>
#include <LayerShellQt/Window>
#include <cstdio>
#include "barchoice.h"
#include "clips.h"
#include "data/projects.h"
#include "data/shelf.h"
#include "computer.h"
#include "countdown.h"
#include "cover.h"
#include "media.h"
#include "power.h"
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
    Q_PROPERTY(QString lineUrl MEMBER m_lineUrl CONSTANT)
    Q_PROPERTY(bool idleHidden MEMBER m_idleHidden CONSTANT)
    Q_PROPERTY(bool prewarm MEMBER m_prewarm CONSTANT)
    Q_PROPERTY(QString menuDir READ menuDir CONSTANT)   // the menu at the top right: its readers are used here too
    Q_PROPERTY(bool low READ low NOTIFY lowChanged)     // the battery is low; known with Rest=always only
    Q_PROPERTY(bool homeClipboard MEMBER m_homeClipboard NOTIFY homeClipboardChanged)
    Q_PROPERTY(int notes READ notes NOTIFY notesChanged)   // notifications not looked at yet; -1 not known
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
    QString m_frameUrl, m_lineUrl, m_qmlDir, m_look;
    QQmlEngine *engine = nullptr;
    Media *media = nullptr;
    QMap<QScreen *, QQuickWindow *> wins;
    QMap<QScreen *, QQuickWindow *> lines;   // only with Rest=always
    QMap<QQuickWindow *, Rec> recs;
    bool m_systemReduced = false;
    QMap<QString, bool> m_kwinCover;   // reason "kwin": a full-screen window covers the output
    bool m_meeting = false;            // reason "meeting": the meeting bus name has an owner
    bool m_homeClipboard = false;      // HomeClipboard=true: Home shows the last thing that was copied
    bool m_always = false;             // Rest=always
    QMap<QString, int> m_bar;          // how far down the top bar reaches on an output, 0 hidden or none
    bool m_toldTakes = false;
    int m_notes = -1;
    QString m_notesFrom;               // who told m_notes: its name on the bus
    QDBusServiceWatcher m_notesWatch;
    QStringList m_toldOut, m_toldOnBar;
    int m_toldWidth = 0;
    Power *power = nullptr;
    bool low() const { return power && power->low(); }
    int notes() const { return m_notes; }
    // Quick settings, in plasmashell, tells the number of unread notifications, and nothing else about them, each time it
    // changes and when Crest starts. When plasmashell goes, the number is not known any more.
    void setNotes(int count, const QString &from)
    {
        if (from != m_notesFrom) {
            m_notesFrom = from;
            m_notesWatch.setConnection(QDBusConnection::sessionBus());
            m_notesWatch.setWatchMode(QDBusServiceWatcher::WatchForUnregistration);
            m_notesWatch.setWatchedServices(from.isEmpty() ? QStringList() : QStringList{from});
            connect(&m_notesWatch, &QDBusServiceWatcher::serviceUnregistered, this, &Host::notesGone, Qt::UniqueConnection);
        }
        count = qMax(-1, count);
        if (count == m_notes) return;
        m_notes = count;
        tlog("notes", {{"count", count}});
        emit notesChanged();
    }
    void notesGone(const QString &who) { if (who == m_notesFrom) setNotes(-1, QString()); }
    static QString menuDir() { return QUrl::fromLocalFile(QStringLiteral(CREST_MENU_DIR)).toString(); }
    bool m_testBus = false;            // test builds: system services are asked for on the session bus
    QDBusConnection systemBus() const { return m_testBus ? QDBusConnection::sessionBus() : QDBusConnection::systemBus(); }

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
        place(s, w);
        ls->setKeyboardInteractivity(LayerShellQt::Window::KeyboardInteractivityNone);
        ls->setActivateOnShow(false);
        wins[s] = w;
        recs[w] = Rec();
        QMetaObject::invokeMethod(w, "start");
        if (m_meeting || m_kwinCover.value(s->name(), false)) applyCover(s->name());
        if (media && media->live() && !m_always) QMetaObject::invokeMethod(w, "setLive", Q_ARG(QVariant, true));
        if (m_always) addLine(s);
        connect(w, &QWindow::widthChanged, this, [this, w](int) { geom(w, "size"); });
        connect(w, &QWindow::heightChanged, this, [this, w](int) { geom(w, "size"); });
        connect(w, &QWindow::visibleChanged, this, [this, w](bool v) { tlog("visible", {{"v", v}, {"screen", w->screen() ? w->screen()->name() : ""}}); if (v) geom(w, "visible"); restChanged(); });
        connect(w, SIGNAL(outChanged()), this, SLOT(outMoved()));
        connect(s, &QScreen::refreshRateChanged, w, [this, w] { pushDpr(w); });
        connect(w, &QQuickWindow::frameSwapped, this, [this, w] {
            Rec &r = recs[w];
            if (r.live.isValid() && r.on) { tlog("firstFrame", {{"ms", r.live.nsecsElapsed() / 1e6}}); r.live.invalidate(); }
            if (!r.on) return;
            if (r.last.isValid() && !r.still) r.dt.append(r.last.nsecsElapsed() / 1e6);
            r.still = false;
            r.last.start();
        });
    }
    // The compositor takes a new margin with the window's next frame, and nothing at rest draws one.
    static void setTop(QQuickWindow *w, int top)
    {
        auto *ls = LayerShellQt::Window::get(w);
        if (ls->margins().top() == top) return;
        ls->setMargins(QMargins(0, top, 0, 0));
        if (w->isVisible()) w->update();
    }
    // Where the tab comes down. A bar that reserves its place moves a window with zone 0 below itself;
    // a bar that can hide reserves nothing, so with Rest=always the place is taken from BarChanged.
    void place(QScreen *s, QQuickWindow *w)
    {
        // known: the KWin side has said how far the bar of this screen reaches; else the compositor places the tab
        const bool known = m_always || m_bar.contains(s->name());
        LayerShellQt::Window::get(w)->setExclusiveZone(known ? -1 : 0);
        setTop(w, m_margin + (known ? m_bar.value(s->name()) : 0));
    }

    // ---- the line at rest (Rest=always) ----
    void addLine(QScreen *s)
    {
        if (lines.contains(s) || !QFileInfo::exists(QUrl(m_lineUrl).toLocalFile())) return;
        QQmlComponent c(engine, QUrl::fromLocalFile(m_qmlDir + QStringLiteral("/Rest.qml")));
        QObject *o = c.beginCreate(engine->rootContext());
        if (!o) { jlog("qml-error", {{"err", c.errorString()}}); return; }
        o->setProperty("screen", QVariant::fromValue(s));
        c.completeCreate();
        auto *w = qobject_cast<QQuickWindow *>(o);
        pushDpr(w);
        w->installEventFilter(this);
        w->setPosition(s->geometry().topLeft());   // decides the screen
        w->setColor(Qt::transparent);
        w->setFlag(Qt::FramelessWindowHint);
        auto *ls = LayerShellQt::Window::get(w);
        ls->setAnchors(LayerShellQt::Window::AnchorTop);
        ls->setScope(QStringLiteral(CREST_APP "-line"));
        ls->setExclusiveZone(-1);
        ls->setKeyboardInteractivity(LayerShellQt::Window::KeyboardInteractivityNone);
        ls->setActivateOnShow(false);
        setMask(w, {}, QStringLiteral("line"));   // over windows every click, scroll and drag goes to the window below
        lines[s] = w;
        connect(w, SIGNAL(clicked()), this, SLOT(lineClicked()));
        connect(w, SIGNAL(lineWidthChanged()), this, SLOT(outMoved()));
        const QString name = s->name();
        connect(w, &QWindow::visibleChanged, this, [name](bool v) { tlog("line", {{"v", v}, {"screen", name}}); });
        connect(w, &QQuickWindow::frameSwapped, this, [name] { tlog("lineFrame", {{"screen", name}}); });
        lineState(s);
    }
    void lineState(QScreen *s)
    {
        const QString name = s->name();
        const int bar = m_bar.value(name);
        const bool plate = bar == 0 && media && media->dotsInMiddle(name);
        const bool hidden = m_meeting || m_kwinCover.value(name, false);
        if (QQuickWindow *w = wins.value(s)) {
            w->setProperty("dots", plate ? media->captureKinds() : 0);
            w->setProperty("always", m_always);
            w->setProperty("barShown", m_always && bar > 0);
            // hidden, not absent: KWin's side has spoken, and the dots know Nizho's own bar on this screen
            w->setProperty("barHides", m_bar.contains(name) && bar == 0 && media && media->barOn(name));
        }
        QQuickWindow *w = lines.value(s);
        if (!w) return;
        // On the bar the line is above it whatever is raised last; over windows it is in the layer of the tab.
        LayerShellQt::Window::get(w)->setLayer(bar > 0 ? LayerShellQt::Window::LayerOverlay : LayerShellQt::Window::LayerTop);
        setTop(w, bar > 0 ? bar - w->property("above").toInt() : 0);
        w->setProperty("onBar", bar > 0 && !hidden);
        const QQuickWindow *tab = wins.value(s);
        // The tab draws the line itself, in the same place, from its first frame until it has gone back.
        w->setProperty("shown", !hidden && !(tab && tab->property("out").toBool()) && !plate);
    }
    // Everything that follows from the choice, the bar, the dots, the cover and the tab. Setting what is
    // already set does nothing, so this may be called for every one of them.
    void restChanged()
    {
        QStringList out, onBar;
        for (auto it = wins.begin(); it != wins.end(); ++it) {
            lineState(it.key());
            if (QQuickWindow *w = lines.value(it.key()); w && w->property("onBar").toBool()) onBar.append(it.key()->name());
            if (it.value()->property("out").toBool() && m_bar.contains(it.key()->name()) && m_bar.value(it.key()->name()) == 0) out.append(it.key()->name());
        }
        if (takesPush() != m_toldTakes) { m_toldTakes = !m_toldTakes; tlog("takesPush", {{"on", m_toldTakes}}); emit takesPushChanged(); }
        if (out != m_toldOut) { m_toldOut = out; emit outChanged(); }
        const int width = lines.isEmpty() ? 0 : lines.first()->property("lineWidth").toInt();
        if (width != m_toldWidth) { m_toldWidth = width; emit lineWidthChanged(); }
        if (onBar != m_toldOnBar) { m_toldOnBar = onBar; tlog("onBar", {{"screens", onBar.join(',')}}); emit onBarChanged(); }
    }
    // Does a push against the top edge open something here? While this is false the KWin side leaves the
    // push to a hidden top bar.
    bool takesPush() const { return !m_meeting && !wins.isEmpty(); }
    void setAlways(bool on)
    {
        if (on == m_always) return;
        m_always = on;
        tlog("rest", {{"always", on}});
        if (!power) {
            power = new Power(systemBus(), this);
            connect(power, &Power::lowChanged, this, [this] { tlog("low", {{"on", low()}}); emit lowChanged(); });
        }
        power->watch(on);
        for (auto it = wins.begin(); it != wins.end(); ++it) {
            place(it.key(), it.value());
            if (on) addLine(it.key());
            QMetaObject::invokeMethod(it.value(), "endPush");
        }
        if (!on) {
            for (QQuickWindow *w : std::exchange(lines, {})) { w->destroy(); w->deleteLater(); }
            for (QScreen *s : wins.keys()) lineState(s);
        }
        liveAll(!on && media && media->live());
        restChanged();
    }
    static QString restFile() { return QStandardPaths::writableLocation(QStandardPaths::GenericConfigLocation) + QStringLiteral("/" CREST_CONFIG); }
    void readRest()
    {
        const QSettings s(restFile(), QSettings::IniFormat);
        if (const bool clip = s.value(QStringLiteral("HomeClipboard")).toString() == QLatin1String("true"); clip != m_homeClipboard) { m_homeClipboard = clip; emit homeClipboardChanged(); }
        setAlways(s.value(QStringLiteral("Rest")).toString() == QLatin1String("always"));
    }
    void push(const QString &output)
    {
        QQuickWindow *w = windowFor(output);
        tlog("push", {{"output", output}, {"taken", w && takesPush()}});
        if (w && takesPush()) QMetaObject::invokeMethod(w, "push");
    }
    // The pointer rests on the line on the bar, or has left it.
    void rest(const QString &output, bool on)
    {
        QQuickWindow *w = windowFor(output);
        tlog("restOn", {{"output", output}, {"on", on}});
        if (w && (!on || m_toldOnBar.contains(output))) QMetaObject::invokeMethod(w, "restOnLine", Q_ARG(QVariant, on));
    }
    void barChanged(const QString &output, int bottom)
    {
        bottom = qBound(0, bottom, 16384);
        if (m_bar.contains(output) && m_bar[output] == bottom) return;
        tlog("bar", {{"output", output}, {"bottom", bottom}});
        m_bar[output] = bottom;
        for (auto it = wins.begin(); it != wins.end(); ++it)
            if (it.key()->name() == output) place(it.key(), it.value());
        restChanged();
    }
    // The music started or stopped. "always": the line shows it by itself, only a pushed tab of the song has to go.
    void mediaLive(bool on)
    {
        if (!m_always) liveAll(on);
        else if (!on) for (QQuickWindow *w : std::as_const(wins)) QMetaObject::invokeMethod(w, "musicOver");
        restChanged();
    }

    void pushDpr(QQuickWindow *w)
    {
        w->setProperty("dpr", w->effectiveDevicePixelRatio());
        // the first step of a move is one frame of this screen, not of a 60 Hz one
        const double hz = w->screen() ? w->screen()->refreshRate() : 0;
        w->setProperty("frameS", hz >= 24 && hz <= 1000 ? 1 / hz : 1 / 60.0);
    }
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
        emit meetingChanged();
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
        restChanged();
    }

public slots:
    // Starts a program for a page. Fixed commands by name; nothing from outside is ever part of one.
    void open(const QString &what)
    {
        static const QMap<QString, QStringList> known{
            {QStringLiteral("settings"), {QStringLiteral("cmd"), QStringLiteral("env"), QStringLiteral("NIZHO_SETTINGS_PAGE=Desktop"), QStringLiteral("nizho-settings-gtk")}},
            {QStringLiteral("Wi-Fi"), {QStringLiteral("cmd"), QStringLiteral("env"), QStringLiteral("NIZHO_SETTINGS_PAGE=Wi-Fi"), QStringLiteral("nizho-settings-gtk")}},
            {QStringLiteral("Bluetooth"), {QStringLiteral("cmd"), QStringLiteral("env"), QStringLiteral("NIZHO_SETTINGS_PAGE=Bluetooth"), QStringLiteral("nizho-settings-gtk")}},
        };
        const QStringList args = known.value(what);
        tlog("open", {{"what", what}, {"known", !args.isEmpty()}});
        if (!args.isEmpty()) QProcess::startDetached(QStringLiteral(CREST_SHELL_RUN), args);
    }
    // "Show top bar": this screen's bar stays from now on; "Hide top bar" gives it back the way it hid. The
    // bar itself does it, from inside plasmashell (plasma-statuspill, BarChoice): Crest only leaves a file
    // whose name says what is wanted. No desktop script, which can crash plasmashell.
    void keepBar(QObject *win, bool on)
    {
        QScreen *s = wins.key(qobject_cast<QQuickWindow *>(win));
        if (!s) return;
        static const QRegularExpression odd(QStringLiteral("[^A-Za-z0-9_.-]"));
        const QString output = QString(s->name()).replace(odd, QStringLiteral("_"));
        QDir dir(QStandardPaths::writableLocation(QStandardPaths::GenericConfigLocation) + QStringLiteral("/nizho-bar"));
        const QStringList old = dir.entryList({QStringLiteral("screen-*-") + output}, QDir::Files);
        const qint64 number = barNumber(dir.entryList(QDir::Files), QDateTime::currentMSecsSinceEpoch());
        const QString name = QStringLiteral("screen-%1-%2-%3").arg(number)
                                 .arg(on ? QStringLiteral("shown") : QStringLiteral("back"), output);
        const bool ok = dir.mkpath(QStringLiteral(".")) && QFile(dir.filePath(name)).open(QIODevice::WriteOnly);
        if (ok)
            for (const QString &f : old)
                if (f != name && f.section('-', 3) == output) dir.remove(f);
        tlog("keepBar", {{"on", on}, {"output", s->name()}, {"ok", ok}});
    }
    // A click on the number: quick settings opens its list on this screen.
    void showNotes(QObject *win)
    {
        if (QScreen *s = wins.key(qobject_cast<QQuickWindow *>(win))) { tlog("showNotes"); emit notesWanted(s->name()); }
    }
    void outMoved() { restChanged(); }
    void lineClicked()
    {
        QQuickWindow *w = wins.value(lines.key(qobject_cast<QQuickWindow *>(sender())));
        tlog("lineClick");
        if (w) QMetaObject::invokeMethod(w, "clickOnLine");
    }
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
    void takesPushChanged();
    void lowChanged();
    void homeClipboardChanged();
    void notesChanged();
    void notesWanted(const QString &output);
    void meetingChanged();
    void outChanged();
    void onBarChanged();
    void lineWidthChanged();
};

// Is this the program `name`: the compositor, or Plasma's shell? exe is the target of /proc/PID/exe ("" when it
// cannot be read), comm is /proc/PID/comm. kwin_wayland carries file capabilities, so the kernel does not let its own user
// read /proc/PID/exe: then only the short process name is left, which the same user can set.
// This keeps other programs from calling by accident; it is not a boundary against the same user.
static bool callerIs(const QString &name, const QString &exe, const QString &comm)
{
    if (!exe.isEmpty()) return QFileInfo(exe).fileName() == name;
    return comm.trimmed() == name;
}

#ifdef CREST_TEST_HOOKS
static bool g_anyCaller = false;   // --test-hooks: the test harness calls SetCovered itself
#endif

// CREST_BUS: what the KWin side tells Crest (kwin-script/, desktop/kwin-crest-edge). Accepted only from KWin.
// Anybody may read TakesPush (a push would open something) and Out (the screens whose tab or panel is
// out at the very top, for the dots that lie on it), OnBar (the screens with the line on the bar's lower
// edge) and LineWidth.
// Notifications(count) is accepted from plasmashell alone, where quick settings lives (its backend/CrestNotes.qml);
// ShowNotifications(output) asks quick settings to open its list on that screen.
class CoverIface : public QObject, protected QDBusContext
{
    Q_OBJECT
    Q_CLASSINFO("D-Bus Interface", CREST_BUS)
    Q_PROPERTY(bool TakesPush READ takesPush)
    Q_PROPERTY(QStringList Out READ out)
    Q_PROPERTY(QStringList OnBar READ onBar)
    Q_PROPERTY(int LineWidth READ lineWidth)
public:
    Host *h;
    explicit CoverIface(Host *host) : h(host)
    {
        connect(h, &Host::takesPushChanged, this, [this] { tell(QStringLiteral("TakesPush"), takesPush()); });
        connect(h, &Host::outChanged, this, [this] { tell(QStringLiteral("Out"), out()); });
        connect(h, &Host::onBarChanged, this, [this] { tell(QStringLiteral("OnBar"), onBar()); });
        connect(h, &Host::notesWanted, this, &CoverIface::ShowNotifications);
        connect(h, &Host::lineWidthChanged, this, [this] { tell(QStringLiteral("LineWidth"), lineWidth()); });
    }
    bool takesPush() const { return h->m_toldTakes; }
    QStringList out() const { return h->m_toldOut; }
    QStringList onBar() const { return h->m_toldOnBar; }
    int lineWidth() const { return h->m_toldWidth; }
public slots:
    Q_SCRIPTABLE void SetCovered(const QString &output, bool covered) { if (fromKwin()) h->setCovered(output, covered); }
    Q_SCRIPTABLE void BarChanged(const QString &output, int bottom) { if (fromKwin()) h->barChanged(output, bottom); }
    Q_SCRIPTABLE void Push(const QString &output) { if (fromKwin()) h->push(output); }
    Q_SCRIPTABLE void Rest(const QString &output, bool on) { if (fromKwin()) h->rest(output, on); }
    Q_SCRIPTABLE void Notifications(int count) { if (from(QStringLiteral("plasmashell"))) h->setNotes(count, message().service()); }
signals:
    Q_SCRIPTABLE void ShowNotifications(const QString &output);
private:
    static void tell(const QString &name, const QVariant &value)
    {
        QDBusMessage m = QDBusMessage::createSignal(QStringLiteral("/Crest"), QStringLiteral("org.freedesktop.DBus.Properties"), QStringLiteral("PropertiesChanged"));
        m << QStringLiteral(CREST_BUS) << QVariantMap{{name, value}} << QStringList();
        QDBusConnection::sessionBus().send(m);
    }
    bool fromKwin() { return from(QStringLiteral("kwin_wayland")); }
    bool from(const QString &program)
    {
#ifdef CREST_TEST_HOOKS
        if (g_anyCaller) return true;
#endif
        const uint pid = connection().interface()->servicePid(message().service());
        const QString base = QStringLiteral("/proc/%1/").arg(pid);
        const QString exe = pid ? QFile::symLinkTarget(base + QStringLiteral("exe")) : QString();
        QFile cf(base + QStringLiteral("comm"));
        const QString comm = pid && cf.open(QIODevice::ReadOnly) ? QString::fromUtf8(cf.readAll()) : QString();
        if (!callerIs(program, exe, comm)) {
            jlog("caller-refused", {{"method", message().member()}, {"pid", double(pid)}, {"exe", exe}, {"comm", comm.trimmed()}});
            sendErrorReply(QDBusError::AccessDenied, program + QStringLiteral(" alone may call this"));
            return false;
        }
        return true;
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
    Q_SCRIPTABLE void Push(const QString &screen) { h->push(screen); }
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

// Crest once shipped without a key, and KDE saved that "none" for every account that ran it. Such an account gets the
// key once. Whether that was done is noted first, and without the note nothing is given: a "none" that the person has
// chosen since must stay, also after an older version ran in between. `keys` is empty when another action has the key.
static void giveKeyOnce(QAction *act, const QList<QKeySequence> &keys)
{
    const QString dir = QStandardPaths::writableLocation(QStandardPaths::GenericStateLocation) + QStringLiteral("/" CREST_APP);
    QFile note(dir + QStringLiteral("/key-given"));
    if (note.exists() || !QDir().mkpath(dir) || !note.open(QIODevice::WriteOnly | QIODevice::NewOnly)) return;
    if (keys.isEmpty() || !KGlobalAccel::self()->shortcut(act).isEmpty()) return;
    KGlobalAccel::self()->setShortcut(act, keys, KGlobalAccel::NoAutoloading);
    tlog("key-given", {{"now", !KGlobalAccel::self()->shortcut(act).isEmpty()}});
}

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
        else if (a == "--test-hooks") testHooks = host.m_testBus = true;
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
    host.m_lineUrl = QUrl::fromLocalFile(lookDir + QStringLiteral("/Line.qml")).toString();
    qmlRegisterType<Cover>("Crest", 1, 0, "Cover");
    qmlRegisterType<PathIcon>("Crest", 1, 0, "PathIcon");
    QQmlEngine engine;
    host.engine = &engine;
    Media media;
    host.media = &media;
    engine.addImageProvider(QStringLiteral("media-art"), media.artProvider());
    engine.rootContext()->setContextProperty(QStringLiteral("Media"), &media);
    Computer computer(host.systemBus());
    engine.addImageProvider(QStringLiteral("app-icon"), new AppIcon);
    engine.rootContext()->setContextProperty(QStringLiteral("Computer"), &computer);
    Clips clips;
    Projects projects;
    Shelf shelf;
    const auto judge = [&] {          // names of files and folders are nobody else's business either
        const QString why = host.m_meeting ? QStringLiteral("meeting") : media.hiddenWhy();
        clips.setHidden(why);
        projects.setHidden(why);
        shelf.setHidden(why);
    };
    QObject::connect(&media, &Media::changed, &clips, judge);
    QObject::connect(&host, &Host::meetingChanged, &clips, judge);
    QObject::connect(&host, &Host::homeClipboardChanged, &clips, [&] { clips.setHomeAllowed(host.m_homeClipboard); });
    judge();
    engine.addImageProvider(QStringLiteral("clip"), clips.provider());
    engine.rootContext()->setContextProperty(QStringLiteral("Clips"), &clips);
    engine.rootContext()->setContextProperty(QStringLiteral("Projects"), &projects);
    engine.addImageProvider(QStringLiteral("shelf"), shelf.provider());
    engine.rootContext()->setContextProperty(QStringLiteral("Shelf"), &shelf);
    Countdown countdown(QStandardPaths::writableLocation(QStandardPaths::RuntimeLocation) + QStringLiteral("/" CREST_APP "/timer.json"));
    engine.rootContext()->setContextProperty(QStringLiteral("Countdown"), &countdown);
    QQmlComponent lookComp(&engine, QUrl::fromLocalFile(lookDir + QStringLiteral("/Look.qml")));
    QObject *look = lookComp.create();
    if (!look) { jlog("look-error", {{"err", lookComp.errorString()}}); return 1; }
    engine.rootContext()->setContextProperty(QStringLiteral("Look"), look);
    engine.rootContext()->setContextProperty(QStringLiteral("Host"), &host);

    // Reading and compiling a page takes longer than a frame. It is done once, a moment after the start and beside
    // the main thread, so that opening Crest only has to put the page together.
    QTimer::singleShot(1000, &host, [&] {
        const QVariant v = look->property("pages");
        const QVariantList pages = v.canConvert<QJSValue>() ? v.value<QJSValue>().toVariant().toList() : v.toList();
        for (const QVariant &page : pages)
            new QQmlComponent(&engine, QUrl::fromLocalFile(lookDir + QLatin1Char('/') + page.toMap().value(QStringLiteral("file")).toString()), QQmlComponent::Asynchronous, &engine);
        // Home reads these with Plasma's own modules, each of which is loaded in one go
        for (const char *reader : {"Battery", "Network", "Bluetooth", "Sound", "Brightness"})
            new QQmlComponent(&engine, QUrl(Host::menuDir() + QStringLiteral("/backend/%1.qml").arg(QLatin1String(reader))), QQmlComponent::Asynchronous, &engine);
    });

    host.readSystemReduced();
    QFileSystemWatcher watcher;
    const QString kg = QStandardPaths::locate(QStandardPaths::GenericConfigLocation, QStringLiteral("kdeglobals"));
    if (!kg.isEmpty()) {
        watcher.addPath(kg);
        QObject::connect(&watcher, &QFileSystemWatcher::fileChanged, &host, [&](const QString &p) { host.readSystemReduced(); watcher.addPath(p); });
    }
    // The choice for the rest. While there is no such file (every account that never chose) its folder is
    // watched; Settings may write the file in place or put a new one there.
    host.readRest();
    QFileSystemWatcher restWatch;
    const QString restFile = Host::restFile(), restDir = QFileInfo(restFile).path();
    const auto watchRest = [&] {
        const bool there = QFileInfo::exists(restFile);
        if (there && !restWatch.files().contains(restFile)) restWatch.addPath(restFile);
        if (there && !restWatch.directories().isEmpty()) restWatch.removePath(restDir);
        if (!there && restWatch.directories().isEmpty()) restWatch.addPath(restDir);
    };
    watchRest();
    const auto restMoved = [&] { watchRest(); host.readRest(); };
    QObject::connect(&restWatch, &QFileSystemWatcher::fileChanged, &host, restMoved);
    QObject::connect(&restWatch, &QFileSystemWatcher::directoryChanged, &host, [&] { if (QFileInfo::exists(restFile)) restMoved(); });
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
    bus.registerObject(QStringLiteral("/Crest"), &cover, QDBusConnection::ExportScriptableSlots | QDBusConnection::ExportScriptableProperties | QDBusConnection::ExportScriptableSignals);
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

    // Meta+C shows and hides the panel; System Settings > Shortcuts changes it. What is saved for the account wins,
    // and a key that something else has stays there: KDE would save it for both, so it is asked first.
    const QList<QKeySequence> keys{QKeySequence(Qt::META | Qt::Key_C)};
    const bool keyIsFree = KGlobalAccel::isGlobalShortcutAvailable(keys.first());   // not free too when it is ours already
    auto *act = new QAction(&app);
    act->setObjectName(QStringLiteral("show-crest"));
    act->setText(QStringLiteral("Show or hide Crest"));
    KGlobalAccel::self()->setDefaultShortcut(act, keys);
#ifdef CREST_TEST_HOOKS
    if (testHooks && !key.isEmpty()) KGlobalAccel::self()->setShortcut(act, {QKeySequence(key)}, KGlobalAccel::NoAutoloading);
    else
#endif
    {
        KGlobalAccel::self()->setShortcut(act, keyIsFree ? keys : QList<QKeySequence>(), KGlobalAccel::Autoloading);
        giveKeyOnce(act, keyIsFree ? keys : QList<QKeySequence>());
    }
    QObject::connect(act, &QAction::triggered, &host, [&] { tlog("shortcut"); host.toggle(); });

    // The tab is there while something plays, or (Rest=always) the line shows it.
    QObject::connect(&media, &Media::liveChanged, &host, [&] { host.mediaLive(media.live()); });
    QObject::connect(&media, &Media::dotsMoved, &host, [&] { host.restChanged(); });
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
    host.restChanged();   // TakesPush is true from here on, whatever was chosen for the rest
    QObject::connect(&app, &QGuiApplication::screenAdded, &host, [&](QScreen *s) { tlog("screenAdded", {{"name", s->name()}}); host.addScreen(s); });
    QObject::connect(&app, &QGuiApplication::screenRemoved, &host, [&](QScreen *s) {
        tlog("screenRemoved", {{"name", s->name()}});
        if (QQuickWindow *w = host.lines.take(s)) { w->destroy(); w->deleteLater(); }
        if (QQuickWindow *w = host.wins.take(s)) { host.recs.remove(w); w->destroy(); w->deleteLater(); }
        host.m_bar.remove(s->name());
        host.restChanged();
    });
    return app.exec();
}

#include "main.moc"
