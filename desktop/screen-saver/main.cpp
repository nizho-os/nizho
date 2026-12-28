// nizho-screen-saver-view: draws the Nizho screen saver. The colours move all the time; the mark
// comes and goes on a 28 s loop. Saver.qml and the .frag files draw the picture; this program
// gives them the time, the screen size in real pixels and the masks of the mark's four faces.
// reference.py is the picture it is checked against.
//
// It covers every screen with a layer-shell overlay and ends on any key, button, wheel, touch or
// pointer movement, which the window underneath never sees, fading out in 0.2 s (it fades in over
// 1 s). After a key it holds the keyboard a moment longer, see Watch. SIGUSR1 fades it out too;
// SIGTERM ends it at once, for the lock screen. It also ends when a screen is added or removed, or
// when it is not being shown (screen off, covered by the lock screen). It never keeps
// the screen on. Exit codes: 0 ended, 2 wrong arguments, 3 no graphics card to draw with,
// 4 it could not be shown. NIZHO_SAVER_ALLOW_SOFTWARE=1 (tests only) draws without one, and
// NIZHO_SAVER_FADE_SCALE=N (tests only) makes the fades N times longer.
//
// `--preview` ignores pointer movement for the first second.
// `--shot SECONDS FILE` saves the frame at that moment (no dither, drift or fade) and quits.

#include <QCursor>
#include <QElapsedTimer>
#include <QGuiApplication>
#include <QImage>
#include <QMouseEvent>
#include <QOffscreenSurface>
#include <QOpenGLContext>
#include <QOpenGLFunctions>
#include <QPainter>
#include <QPainterPath>
#include <QQmlComponent>
#include <QQmlContext>
#include <QQmlEngine>
#include <QQuickImageProvider>
#include <QQuickWindow>
#include <QScreen>
#include <QQuickItem>
#include <QSGTexture>
#include <QSGTextureProvider>
#include <QSet>
#include <QSocketNotifier>
#include <QTimer>
#include <QTouchEvent>

#include <KScreenDpms/Dpms>
#include <LayerShellQt/Window>

#include <sys/signalfd.h>
#include <unistd.h>

#include <algorithm>
#include <csignal>
#include <cstdio>
#include <memory>
#include <optional>
#include <utility>

// The four faces of the mark in its own 560 x 452 space, in the order right, left, under, top.
// The same outlines as FACES in reference.py.
static const char *const Faces[4] = {
    "M324,107 L358,107 C438,107 500,166 500,240 L500,444 C474,444 454,439 437,431 C412,412 392,388 378,348 L384,352 C368,300 368,190 324,107 Z",
    "M38,130 C38,120 40,112 43,106 C76,100 120,104 142,130 C154,154 160,182 160,216 L160,318 C160,384 104,430 38,438 Z",
    "M100,104 C148,142 160,180 160,216 L160,312 C166,292 184,281 206,281 C262,281 340,352 392,398 C408,412 424,424 437,431 C412,405 368,350 322,276 C270,206 200,120 100,104 Z",
    "M43,106 C58,64 100,36 152,36 C236,36 290,84 322,160 C348,222 362,290 384,352 C396,386 414,414 437,431 C404,398 366,346 322,292 C262,218 168,120 43,106 Z",
};

// The mark's height is 46 % of min(height, 0.75 width) of the screen; its box is centred.
struct MarkBox {
    static constexpr double Left = 38, Top = 36, Width = 462, Height = 408;
    static constexpr int Pad = 6;
    double scale = 0;
    QRect rect;

    explicit MarkBox(const QSize &screen)
    {
        scale = std::min<double>(screen.height(), .75 * screen.width()) * .46 / Height;
        const int w = int(Width * scale) + 2 * Pad, h = int(Height * scale) + 2 * Pad;
        rect = QRect((screen.width() - w) / 2, (screen.height() - h) / 2, w, h);
    }
};

// Reads the few path commands the faces use: M, L, C and Z with absolute points.
static QPainterPath facePath(const char *text)
{
    QPainterPath path;
    path.setFillRule(Qt::WindingFill);
    const QStringList words = QString::fromLatin1(text).replace(u',', u' ').split(u' ', Qt::SkipEmptyParts);
    qsizetype i = 0;
    QChar command;
    const auto number = [&] { return words.at(i++).toDouble(); };
    const auto point = [&] {
        const bool attached = words.at(i).at(0).isLetter();
        const double x = attached ? words.at(i++).mid(1).toDouble() : number();
        const double y = number();
        return QPointF(x, y);
    };
    while (i < words.size()) {
        if (words.at(i).at(0).isLetter()) {
            command = words.at(i).at(0);
            if (command == u'Z') {
                path.closeSubpath();
                ++i;
                continue;
            }
        }
        if (command == u'M') {
            path.moveTo(point());
        } else if (command == u'L') {
            path.lineTo(point());
        } else if (command == u'C') {
            const QPointF a = point(), b = point(), c = point();
            path.cubicTo(a, b, c);
        }
    }
    return path;
}

// One face's coverage, 0..255, painted at the size it is shown: its inside, or the light line on its edge.
static QImage faceMask(int face, bool line, const MarkBox &box)
{
    QImage image(box.rect.size(), QImage::Format_RGB32);
    image.fill(Qt::black);
    QPainter paint(&image);
    paint.setRenderHint(QPainter::Antialiasing);
    paint.translate(MarkBox::Pad - MarkBox::Left * box.scale, MarkBox::Pad - MarkBox::Top * box.scale);
    paint.scale(box.scale, box.scale);
    if (line) {
        // 2.2 px on a 1920x1200 screen, growing with the mark.
        QPen pen(Qt::white, 2.2 / (1200 * .46 / MarkBox::Height), Qt::SolidLine, Qt::FlatCap, Qt::SvgMiterJoin);
        pen.setMiterLimit(4);
        paint.strokePath(facePath(Faces[face]), pen);
    } else {
        paint.fillPath(facePath(Faces[face]), Qt::white);
    }
    return image;
}

// "fill/WxH" or "line/WxH" (the screen size): the four masks packed as r, g, b, a.
class MaskProvider : public QQuickImageProvider
{
public:
    MaskProvider() : QQuickImageProvider(QQuickImageProvider::Image) {}

    QImage requestImage(const QString &id, QSize *size, const QSize &) override
    {
        const QStringList screen = id.section(u'/', 1).split(u'x');
        const MarkBox box(QSize(screen.value(0).toInt(), screen.value(1).toInt()));
        const bool line = id.startsWith(u"line/");
        const QImage faces[4] = {faceMask(0, line, box), faceMask(1, line, box), faceMask(2, line, box), faceMask(3, line, box)};
        // Already "premultiplied", so Qt hands the four numbers to the shader unchanged.
        QImage packed(box.rect.size(), QImage::Format_ARGB32_Premultiplied);
        for (int y = 0; y < packed.height(); ++y) {
            QRgb *out = reinterpret_cast<QRgb *>(packed.scanLine(y));
            for (int x = 0; x < packed.width(); ++x)
                out[x] = qRgba(qRed(faces[0].pixel(x, y)), qRed(faces[1].pixel(x, y)),
                               qRed(faces[2].pixel(x, y)), qRed(faces[3].pixel(x, y)));
        }
        if (size)
            *size = packed.size();
        return packed;
    }
};

// Seconds since the first frame reached a screen, one clock for every screen, and how much of the
// saver is there: it fades in over the desktop, and out again before it ends. It fades itself (its
// windows are "docks" to KWin, which no effect animates), so it covers the whole of every screen
// for as long as any of it can be seen.
class Clock : public QObject
{
    Q_OBJECT

public:
    static constexpr double FadeIn = 1.0, FadeOut = 0.2;    // seconds

    explicit Clock(double at = 0) : m_time(at) {}
    double time() const { return m_time; }

    // 0 = the desktop, 1 = the saver.
    double alpha() const { return m_alpha; }

    void start()
    {
        if (m_clock.isValid())
            return;
        m_clock.start();
        m_timer.setTimerType(Qt::PreciseTimer);
        connect(&m_timer, &QTimer::timeout, this, &Clock::step);
        m_timer.start(16);
    }

    // Fades out from wherever it is, then says so.
    void leave()
    {
        if (m_leaving.isValid())
            return;
        m_leaving.start();
        m_from = m_alpha;
        if (!m_clock.isValid()) {    // never on a screen: nothing to fade
            QMetaObject::invokeMethod(this, &Clock::gone, Qt::QueuedConnection);
            return;
        }
        m_timer.start(16);
    }

signals:
    void tick();
    void gone();

private:
    static double ease(double x)
    {
        x = std::clamp(x, 0.0, 1.0);
        return x * x * (3 - 2 * x);
    }

    void step()
    {
        m_time = m_clock.elapsed() / 1000.0;
        if (!m_leaving.isValid()) {
            m_alpha = ease(m_time / (FadeIn * m_slow));
            // 30 frames a second are enough for the colours; the fades take every frame.
            if (m_alpha >= 1 && m_timer.interval() != 33)
                m_timer.start(33);
        } else {
            const double since = m_leaving.elapsed() / 1000.0;
            m_alpha = m_from * (1 - ease(since / (FadeOut * m_slow)));
            // One frame after the last step, so that the empty picture is on the screen.
            if (since >= FadeOut * m_slow + 0.03) {
                m_timer.stop();
                emit gone();
            }
        }
        emit tick();
    }

    // Tests only: stretches both fades, so that they can be looked at frame by frame.
    const double m_slow = std::max(1, qEnvironmentVariableIntValue("NIZHO_SAVER_FADE_SCALE"));
    double m_time, m_alpha = 0, m_from = 0;
    QElapsedTimer m_clock, m_leaving;
    QTimer m_timer;
};

// What Saver.qml needs for one screen's window.
class Saver : public QObject
{
    Q_OBJECT
    Q_PROPERTY(bool still READ still CONSTANT)
    Q_PROPERTY(double time READ time NOTIFY timeChanged)          // seconds since the first frame
    Q_PROPERTY(double alpha READ alpha NOTIFY timeChanged)        // how much of the saver is there
    Q_PROPERTY(QSize screenSize READ screenSize NOTIFY sizeChanged)  // real pixels
    Q_PROPERTY(QPoint boxOrigin READ boxOrigin NOTIFY sizeChanged)
    Q_PROPERTY(QSize boxSize READ boxSize NOTIFY sizeChanged)
    Q_PROPERTY(QString maskKey READ maskKey NOTIFY sizeChanged)

public:
    Saver(bool still, Clock *clock) : m_still(still), m_clock(clock)
    {
        connect(clock, &Clock::tick, this, &Saver::timeChanged);
    }

    bool still() const { return m_still; }
    double time() const { return m_clock->time(); }
    double alpha() const { return m_clock->alpha(); }
    QSize screenSize() const { return m_screen; }
    QPoint boxOrigin() const { return MarkBox(m_screen).rect.topLeft(); }
    QSize boxSize() const { return MarkBox(m_screen).rect.size(); }
    QString maskKey() const { return QStringLiteral("%1x%2").arg(m_screen.width()).arg(m_screen.height()); }

    void watch(QQuickWindow *window)
    {
        m_window = window;
        window->installEventFilter(this);
        connect(window, &QWindow::widthChanged, this, &Saver::measure);
        connect(window, &QWindow::heightChanged, this, &Saver::measure);
        measure();
        // The clock starts when the first frame is on a screen, so the 1 s rise is seen.
        if (!m_still)
            connect(window, &QQuickWindow::frameSwapped, m_clock, &Clock::start, Qt::QueuedConnection);
    }

    bool eventFilter(QObject *object, QEvent *event) override
    {
        if (event->type() == QEvent::DevicePixelRatioChange)
            QMetaObject::invokeMethod(this, &Saver::measure, Qt::QueuedConnection);
        return QObject::eventFilter(object, event);
    }

signals:
    void timeChanged();
    void sizeChanged();

private:
    void measure()
    {
        const QSize size = (QSizeF(m_window->size()) * m_window->effectiveDevicePixelRatio()).toSize();
        if (size == m_screen || size.isEmpty())
            return;
        m_screen = size;
        emit sizeChanged();
    }

    const bool m_still;
    Clock *const m_clock;
    QSize m_screen{1280, 800};
    QQuickWindow *m_window = nullptr;
};

// Ends the saver: on input, on a change of screens and when nothing of it is being shown.
// The input that ends it stays here: the pictures stay, empty, until every button and finger is up
// again, so the window underneath gets neither half of it. After a key the pictures go and the
// keyboard is held on: someone who takes the saver for a lock types a password, and that must not
// run on into the window underneath. It is let go once no key was used for half a second and none is
// down, 3 s after the first key at the latest. The hold is a surface of this program: whatever ends
// the program, a lock (SIGTERM) or a crash, ends it.
class Watch : public QObject
{
    Q_OBJECT

public:
    Watch(QList<QQuickWindow *> windows, QWindow *keys, Clock *clock, bool preview)
        : m_windows(std::move(windows)), m_clock(clock), m_preview(preview)
    {
        for (QQuickWindow *window : std::as_const(m_windows))
            window->installEventFilter(this);
        keys->installEventFilter(this);
        connect(qApp, &QGuiApplication::screenAdded, this, [] { QCoreApplication::exit(0); });
        connect(qApp, &QGuiApplication::screenRemoved, this, [] { QCoreApplication::exit(0); });

        // Input, or being told to (SIGUSR1), fades it out; a screen that has changed or gone, and
        // a lock (SIGTERM, from nizho-screen-saver), end it at once.
        m_end.setSingleShot(true);
        connect(&m_end, &QTimer::timeout, this, [this] {
            m_waited = true;
            m_gone ? finish() : leave();
        });
        connect(clock, &Clock::gone, this, [this] {
            m_gone = true;
            if (held() && !m_waited)
                m_end.start(1000);    // in case the release never comes
            else
                finish();
        });
        m_quiet.setSingleShot(true);
        m_quiet.setInterval(500);
        connect(&m_quiet, &QTimer::timeout, this, &Watch::finish);
        m_enough.setSingleShot(true);
        m_enough.setInterval(3000);
        connect(&m_enough, &QTimer::timeout, this, [this] {
            m_typing = false;
            finish();
        });

        // With the screens off KWin may still take frames, so ask about them too. Reports the
        // state as it is when we start, then every change.
        connect(&m_dpms, &KScreen::Dpms::modeChanged, this, &Watch::power);

        m_started.start();
        connect(&m_look, &QTimer::timeout, this, &Watch::look);
        m_look.start(100);
    }

    bool eventFilter(QObject *object, QEvent *event) override
    {
        switch (event->type()) {
        case QEvent::KeyPress:
        case QEvent::KeyRelease: {
            const auto *key = static_cast<QKeyEvent *>(event);
            if (key->isAutoRepeat())
                return true;
            if (event->type() == QEvent::KeyPress)
                m_keys.insert(key->nativeScanCode());
            else
                m_keys.remove(key->nativeScanCode());
            typed();
            return true;
        }
        case QEvent::MouseButtonPress:
        case QEvent::MouseButtonDblClick:
        case QEvent::MouseButtonRelease:
            m_buttons = static_cast<QMouseEvent *>(event)->buttons();
            event->type() == QEvent::MouseButtonRelease ? release() : press();
            return true;
        case QEvent::TabletPress:
        case QEvent::TabletRelease:
            event->type() == QEvent::TabletPress ? press() : release();
            return true;
        case QEvent::TouchBegin:
            m_touch = true;
            press();
            event->accept();
            return true;
        case QEvent::TouchUpdate:
            event->accept();
            return true;
        case QEvent::TouchEnd:
        case QEvent::TouchCancel:
            m_touch = false;
            release();
            event->accept();
            return true;
        case QEvent::Wheel:
        case QEvent::NativeGesture:
            // A touchpad scroll is many events: wait for them to stop.
            if (!m_gone)
                m_end.start(200);
            return true;
        case QEvent::Enter:
            moved(object, static_cast<QEnterEvent *>(event)->position());
            return true;
        case QEvent::MouseMove:
            moved(object, static_cast<QMouseEvent *>(event)->position());
            return true;
        case QEvent::Close:    // the compositor took the surface away
            QCoreApplication::exit(0);
            return false;
        default:
            return false;
        }
    }

private:
    bool held() const { return m_buttons != Qt::NoButton || m_touch; }

    void press() { m_end.start(1000); }    // in case the release never comes

    void release()
    {
        if (!m_end.isActive() || held())
            return;
        m_end.stop();
        m_gone ? finish() : leave();
    }

    // The picture leaves on the press: the hold sees to the release.
    void typed()
    {
        m_quiet.start();
        if (!m_keyed) {
            m_keyed = m_typing = true;
            m_enough.start();
        }
        leave();
    }

    // The picture has faded out: takes the surfaces away, and lets the keyboard go when it may.
    void finish()
    {
        if (!m_gone || (held() && !m_waited))
            return;
        for (QQuickWindow *window : std::as_const(m_windows))
            window->hide();
        if (!m_typing || (!m_quiet.isActive() && m_keys.isEmpty()))
            QCoreApplication::exit(0);
        else if (!std::exchange(m_holding, true))
            ::alarm(4);    // ends this program should it hang, and with it the hold
    }

public:
    void leave() { m_clock->leave(); }

private:

    // The first report of where the pointer is (it comes when a window appears under it) is not
    // movement. Positions are compared on the whole desktop, so crossing to another screen counts.
    void moved(QObject *object, const QPointF &inWindow)
    {
        const QPointF at = QPointF(static_cast<QWindow *>(object)->screen()->geometry().topLeft()) + inWindow;
        const bool settling = m_preview && (m_shownAt < 0 || m_started.elapsed() - m_shownAt < 1000);
        if (!m_pointer || settling)
            m_pointer = at;
        else if ((at - *m_pointer).manhattanLength() > 3)
            leave();
    }

    // Leaves when every screen is off; never wakes one.
    void power(KScreen::Dpms::Mode mode, QScreen *screen)
    {
        if (mode == KScreen::Dpms::On) {
            m_off.remove(screen);
            m_wasOn = true;
            return;
        }
        m_off.insert(screen);
        if (m_off.size() >= m_windows.size())
            QCoreApplication::exit(m_wasOn ? 0 : 4);
    }

    // Not shown (screen off, lock screen over it): 2 s of that ends it, 1.5 s if it never was.
    void look()
    {
        if (m_gone)
            return;    // the pictures have been taken away
        const qint64 now = m_started.elapsed();
        if (std::any_of(m_windows.cbegin(), m_windows.cend(), [](const QQuickWindow *w) { return w->isExposed(); })) {
            if (m_shownAt < 0)
                m_shownAt = now;
            m_lastShown = now;
        } else if (now - m_lastShown >= (m_shownAt < 0 ? 1500 : 2000)) {
            QCoreApplication::exit(m_shownAt < 0 ? 4 : 0);
        }
    }

    const QList<QQuickWindow *> m_windows;
    Clock *const m_clock;
    const bool m_preview;
    bool m_gone = false;      // faded out: only waiting for what is held to come up
    bool m_waited = false;    // already waited for a release that did not come
    bool m_keyed = false;     // a key ended it
    bool m_typing = false;    // and the 3 s since that key are not over
    bool m_holding = false;   // the pictures have gone, the keyboard is still held
    QElapsedTimer m_started;
    QTimer m_end, m_look, m_quiet, m_enough;
    qint64 m_shownAt = -1, m_lastShown = 0;
    std::optional<QPointF> m_pointer;
    QSet<quint32> m_keys;
    Qt::MouseButtons m_buttons = Qt::NoButton;
    bool m_touch = false;
    KScreen::Dpms m_dpms;
    QSet<QScreen *> m_off;
    bool m_wasOn = false;
};

// Whether there is nothing but the processor to draw with: that would heat the laptop to show a
// screen saver. Asked of a context that shows nothing.
static bool softwareGraphics()
{
    if (QQuickWindow::sceneGraphBackend() == u"software")
        return true;
    QOpenGLContext context;
    if (!context.create())
        return true;
    QOffscreenSurface surface;
    surface.setFormat(context.format());
    surface.create();
    if (!context.makeCurrent(&surface))
        return true;
    const auto *name = context.functions()->glGetString(GL_RENDERER);
    const QByteArray renderer = QByteArray(reinterpret_cast<const char *>(name)).toLower();
    context.doneCurrent();
    return renderer.isEmpty() || renderer.contains("llvmpipe") || renderer.contains("softpipe")
        || renderer.contains("swrast") || renderer.contains("swiftshader") || renderer.contains("software");
}

// Each colour pass asks the window for another frame when its input changes, although the frame
// being prepared draws it anyway: 60 frames a second for a picture that changes 30 times, and about
// twice the graphics work. That one request is cut here, on the render thread, while both threads
// are still. The window's own picture changes on every tick, so no frame is lost. This leans on a
// connection inside Qt Quick: should a later Qt name it otherwise, nothing breaks, the second frame
// comes back and test-screen-saver-fade.py says so.
static void drawOncePerChange(QQuickItem *item)
{
    if (item->isTextureProvider() && item->textureProvider()) {
        if (QSGTexture *texture = item->textureProvider()->texture(); texture && texture->metaObject()->indexOfSignal("updateRequested()") >= 0)
            QObject::disconnect(texture, SIGNAL(updateRequested()), item, SLOT(update()));
    }
    const auto children = item->childItems();
    for (QQuickItem *child : children)
        drawOncePerChange(child);
}

// One overlay over the whole of one screen, panels included.
static void overlay(QQuickWindow *window, QScreen *screen)
{
    window->setScreen(screen);
    auto *layer = LayerShellQt::Window::get(window);
    layer->setScreen(screen);
    layer->setScope(QStringLiteral("dock"));    // KWin: a dock, which no effect scales or fades
    layer->setLayer(LayerShellQt::Window::LayerOverlay);
    layer->setAnchors(LayerShellQt::Window::Anchors(LayerShellQt::Window::AnchorTop | LayerShellQt::Window::AnchorBottom
                                                    | LayerShellQt::Window::AnchorLeft | LayerShellQt::Window::AnchorRight));
    layer->setExclusiveZone(-1);
    layer->setKeyboardInteractivity(LayerShellQt::Window::KeyboardInteractivityNone);
    window->setCursor(Qt::BlankCursor);
}

// The keyboard is held by one surface of its own, a transparent pixel on the screen in use. When it
// goes, KWin gives the keyboard back to a window on that surface's screen. Held by the overlays
// themselves it goes to whichever screen's overlay was taken last, and typing is lost.
static QQuickWindow *keyboardHolder()
{
    auto *window = new QQuickWindow;
    window->setColor(Qt::transparent);
    window->setFlag(Qt::WindowTransparentForInput);    // no pointer or touch: the overlays have those
    window->resize(1, 1);
    auto *layer = LayerShellQt::Window::get(window);
    layer->setScope(QStringLiteral("dock"));
    layer->setLayer(LayerShellQt::Window::LayerOverlay);
    layer->setAnchors(LayerShellQt::Window::Anchors(LayerShellQt::Window::AnchorTop | LayerShellQt::Window::AnchorLeft));
    layer->setExclusiveZone(-1);
    layer->setKeyboardInteractivity(LayerShellQt::Window::KeyboardInteractivityExclusive);
    layer->setWantsToBeOnActiveScreen(true);
    return window;
}

int main(int argc, char **argv)
{
    // SIGUSR1 asks it to fade out. Blocked before any thread starts, then read as a file.
    sigset_t leaveSignal;
    sigemptyset(&leaveSignal);
    sigaddset(&leaveSignal, SIGUSR1);
    pthread_sigmask(SIG_BLOCK, &leaveSignal, nullptr);
    const int asked = signalfd(-1, &leaveSignal, SFD_CLOEXEC | SFD_NONBLOCK);

    QQuickWindow::setGraphicsApi(QSGRendererInterface::OpenGL);
    QGuiApplication app(argc, argv);
    app.setApplicationName(QStringLiteral("nizho-screen-saver-view"));
    app.setDesktopFileName(QStringLiteral("org.nizho.screensaver"));
    app.setQuitOnLastWindowClosed(false);

    const QStringList args = app.arguments().mid(1);
    const bool preview = args == QStringList{QStringLiteral("--preview")};
    bool still = false;
    double at = 0;
    QString file;
    if (!args.isEmpty() && !preview) {
        bool number = false;
        if (args.size() == 3 && args.at(0) == u"--shot")
            at = args.at(1).toDouble(&number);
        if (!number || at < 0) {
            std::fputs("usage: nizho-screen-saver-view [--preview | --shot SECONDS FILE]\n", stderr);
            return 2;
        }
        still = true;
        file = args.at(2);
    }

    if (qEnvironmentVariable("NIZHO_SAVER_ALLOW_SOFTWARE") != u"1" && softwareGraphics()) {
        std::fputs("nizho-screen-saver-view: no graphics card to draw with\n", stderr);
        return 3;
    }

    QList<QScreen *> screens = still ? QList<QScreen *>{app.primaryScreen()} : app.screens();
    screens.removeIf([](const QScreen *s) { return !s || s->geometry().isEmpty() || s->name().isEmpty(); });
    if (screens.isEmpty())
        return 4;

    Clock clock(at);
    QQmlEngine engine;
    engine.addImageProvider(QStringLiteral("mask"), new MaskProvider);
    QQmlComponent component(&engine, QUrl(QStringLiteral("qrc:/Saver.qml")));
    QList<QQuickWindow *> windows;
    for (QScreen *screen : std::as_const(screens)) {
        auto *saver = new Saver(still, &clock);
        saver->setParent(&engine);
        auto *context = new QQmlContext(&engine, &engine);
        context->setContextProperty(QStringLiteral("saver"), saver);
        auto *window = qobject_cast<QQuickWindow *>(component.create(context));
        if (!window) {
            std::fputs(qPrintable(component.errorString()), stderr);
            return 1;
        }
        window->setParent(nullptr);
        overlay(window, screen);
        saver->watch(window);
        QObject::connect(window, &QQuickWindow::afterSynchronizing, window,
                         [window] { drawOncePerChange(window->contentItem()); }, Qt::DirectConnection);
        windows << window;
    }

    std::unique_ptr<QQuickWindow> keys;
    std::optional<Watch> watch;
    if (!still) {
        keys.reset(keyboardHolder());
        watch.emplace(windows, keys.get(), &clock, preview);
        if (asked >= 0) {
            auto *notifier = new QSocketNotifier(asked, QSocketNotifier::Read, &app);
            QObject::connect(notifier, &QSocketNotifier::activated, &app, [asked, &watch] {
                signalfd_siginfo info;
                if (read(asked, &info, sizeof info) == sizeof info && watch)
                    watch->leave();
            });
        }
        keys->show();
    }
    for (QQuickWindow *window : std::as_const(windows))
        window->show();

    if (still) {
        // Grab once the compositor has given the window the size of the screen.
        QQuickWindow *window = windows.first();
        auto *wait = new QTimer(&app);
        QObject::connect(wait, &QTimer::timeout, &app, [window, file, ready = 0, tries = 0]() mutable {
            if (++tries > 200) {
                std::fputs("nizho-screen-saver-view: the window never filled the screen\n", stderr);
                QCoreApplication::exit(1);
                return;
            }
            if (!window->isExposed() || window->size() != window->screen()->size() || ++ready < 3)
                return;
            const QImage image = window->grabWindow();
            const bool saved = !image.isNull() && image.save(file);
            if (!saved)
                std::fputs("nizho-screen-saver-view: could not save the picture\n", stderr);
            QCoreApplication::exit(saved ? 0 : 1);
        });
        wait->start(100);
    }
    const int code = app.exec();
    watch.reset();
    qDeleteAll(windows);
    return code;
}

#include "main.moc"
