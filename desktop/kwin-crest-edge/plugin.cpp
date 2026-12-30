// Nizho Crest at the top edge, a KWin binary plugin.
// Must be rebuilt for every KWin release (the Containerfile stage and its guard do that check).
//
// A panel that hides asks KWin for a reveal edge, and Plasma has no setting to leave that out. A push
// against the top edge would then bring the bar and Crest down together. So while Crest takes pushes,
// this plugin takes the reveal edge of a hidden Nizho bar away (the bar stays hidden) and tells Crest
// about a push at the top middle itself. The edge goes back as soon as any of the conditions ends:
//   - org.nizho.Crest is on the bus and its property TakesPush is true;
//   - org.nizho.PrivacyIndicator is on the bus and its property Bars names the screen. Only bars with
//     the Nizho pill are in there, and that program shows the camera and microphone dots while the bar
//     is hidden, so a bar is never kept away without it;
//   - the screen has exactly one Plasma panel at its top edge.
// Without this plugin nothing here happens and every hidden bar comes back at a push, as Plasma has it.
//
// While the bar is shown, Crest's line lies on its lower edge (Rest=always). There this plugin tells Crest when the
// pointer rests on the line and when it has left. It only watches: the clicks stay with the bar and its buttons.

#include "push.h"

#include <QDBusConnection>
#include <QDBusConnectionInterface>
#include <QDBusMessage>
#include <QDBusPendingCallWatcher>
#include <QDBusPendingReply>
#include <QDBusServiceWatcher>
#include <QDBusVariant>
#include <QLoggingCategory>
#include <QPointer>
#include <QTimer>

#include <algorithm>
#include <functional>
#include <string_view>

#include <core/output.h>
#include <effect/effecthandler.h>
#include <input.h>
#include <input_event.h>
#include <input_event_spy.h>
#include <main.h>
#include <plugin.h>
#include <pointer_input.h>
#include <screenedge.h>
#include <wayland/seat.h>
#include <wayland_server.h>
#include <window.h>
#include <workspace.h>

// moc cannot see through KWin's PluginFactory_iid macro, so CMake reads the same version
// from config-kwin.h and passes the finished string. The assert keeps the two in step.
#ifndef NIZHO_PLUGIN_IID
#define NIZHO_PLUGIN_IID PluginFactory_iid
#endif
static_assert(std::string_view(NIZHO_PLUGIN_IID) == std::string_view(PluginFactory_iid), "plugin IID differs from this KWin's");

Q_LOGGING_CATEGORY(NIZHO_CREST_EDGE, "nizho.crestedge", QtInfoMsg)

namespace
{
using NizhoCrestEdge::Hold;
using NizhoCrestEdge::Rest;
using NizhoCrestEdge::Screen;

// One property of another program: its value while the program is on the bus, invalid otherwise.
// Asked once when the program appears, then heard from its change signal. Every call is
// asynchronous: KWin must never wait for a program that waits for KWin.
class Followed : public QObject
{
    Q_OBJECT
public:
    Followed(const QString &name, const QString &path, const QString &property, std::function<void()> changed)
        : m_name(name)
        , m_path(path)
        , m_property(property)
        , m_changed(std::move(changed))
        , m_watcher(name, QDBusConnection::sessionBus(), QDBusServiceWatcher::WatchForOwnerChange)
    {
        auto bus = QDBusConnection::sessionBus();
        bus.connect(name, path, QStringLiteral("org.freedesktop.DBus.Properties"), QStringLiteral("PropertiesChanged"),
                    this, SLOT(changedSignal(QString, QVariantMap, QStringList)));
        connect(&m_watcher, &QDBusServiceWatcher::serviceOwnerChanged, this, [this](const QString &, const QString &, const QString &owner) {
            set(QVariant());
            if (!owner.isEmpty()) {
                ask();
            }
        });
        ask();   // an error reply when nobody is there
    }
    QVariant value;

private Q_SLOTS:
    void changedSignal(const QString &iface, const QVariantMap &changed, const QStringList &)
    {
        if (iface == m_name && changed.contains(m_property)) {
            ++m_asked;   // an answer still on its way is older than this
            set(changed.value(m_property));
        }
    }

private:
    void ask()
    {
        QDBusMessage message = QDBusMessage::createMethodCall(m_name, m_path, QStringLiteral("org.freedesktop.DBus.Properties"), QStringLiteral("Get"));
        message << m_name << m_property;
        message.setAutoStartService(false);
        const int asked = ++m_asked;
        auto *call = new QDBusPendingCallWatcher(QDBusConnection::sessionBus().asyncCall(message, 5000), this);
        connect(call, &QDBusPendingCallWatcher::finished, this, [this, asked](QDBusPendingCallWatcher *c) {
            const QDBusPendingReply<QDBusVariant> reply = *c;
            c->deleteLater();
            if (asked == m_asked) {
                set(reply.isError() ? QVariant() : reply.value().variant());
            }
        });
    }
    void set(const QVariant &now)
    {
        if (value != now) {
            value = now;
            m_changed();
        }
    }

    const QString m_name, m_path, m_property;
    const std::function<void()> m_changed;
    QDBusServiceWatcher m_watcher;
    int m_asked = 0;
};

class CrestEdgePlugin : public KWin::Plugin, public KWin::InputEventSpy
{
    Q_OBJECT
public:
    CrestEdgePlugin()
        : m_crest(QStringLiteral("org.nizho.Crest"), QStringLiteral("/Crest"), QStringLiteral("TakesPush"), [this] { syncSoon(); })
        , m_onBar(QStringLiteral("org.nizho.Crest"), QStringLiteral("/Crest"), QStringLiteral("OnBar"), [] { })
        , m_lineWidth(QStringLiteral("org.nizho.Crest"), QStringLiteral("/Crest"), QStringLiteral("LineWidth"), [] { })
        , m_dots(QStringLiteral("org.nizho.PrivacyIndicator"), QStringLiteral("/org/nizho/PrivacyIndicator"), QStringLiteral("Bars"), [this] { syncSoon(); })
    {
        m_hold.setSingleShot(true);
        m_hold.setInterval(NizhoCrestEdge::HoldMs);
        connect(&m_hold, &QTimer::timeout, this, &CrestEdgePlugin::held);
        m_rest.setSingleShot(true);
        m_rest.setInterval(NizhoCrestEdge::RestMs);
        connect(&m_rest, &QTimer::timeout, this, &CrestEdgePlugin::rested);
        m_soon.setSingleShot(true);
        m_soon.setInterval(0);
        connect(&m_soon, &QTimer::timeout, this, &CrestEdgePlugin::sync);

        const auto windows = KWin::workspace()->windows();
        for (KWin::Window *window : windows) {
            watch(window);
        }
        connect(KWin::workspace(), &KWin::Workspace::windowAdded, this, [this](KWin::Window *window) {
            watch(window);
            syncSoon();
        });
        connect(KWin::workspace(), &KWin::Workspace::windowRemoved, this, &CrestEdgePlugin::syncSoon);
        KWin::input()->installInputEventSpy(this);
    }

    ~CrestEdgePlugin() override
    {
        if (!KWin::workspace()) {
            return;
        }
        giveBack([](KWin::Window *) { return true; });
    }

    // Runs before KWin looks at its screen edges (spies come before filters in input.cpp), so an edge
    // that Plasma has asked for again since the last look is gone before it can react to this motion.
    void pointerMotion(KWin::PointerMotionEvent *event) override
    {
        const QPointF pos = event->position;
        KWin::LogicalOutput *output = KWin::workspace()->outputAt(pos);
        const bool here = output && takesPush() && NizhoCrestEdge::nearTop(screen(output), pos.y());
        if (here) {
            sync();
        }
        const Hold::Timer what = m_push.moved(here ? NizhoCrestEdge::where(screen(output), pos.x(), pos.y()) : NizhoCrestEdge::Where::Away);
        // Asked now and again when the time is up: KWin's own edge is quicker, so by then a bar may be out
        // that this very push has brought.
        timer(what == Hold::Timer::Start && blocked(output, pos) ? m_push.used() : what);
        const bool line = output && onLine(output, pos);
        if (line) {
            m_lineOutput = output->name();
        }
        rest(m_line.moved(line, pos.x(), pos.y()));
    }
    void pointerButton(KWin::PointerButtonEvent *event) override
    {
        timer(m_push.used());
        rest(m_line.button(event->button == Qt::LeftButton, event->state == KWin::PointerButtonState::Pressed));
    }
    void pointerAxis(KWin::PointerAxisEvent *) override
    {
        timer(m_push.used());
        rest(m_line.used());
    }

    // A finger has no pointer to push with: a swipe from the edge brings the bar back, as Plasma has it.
    // The edge is there again before KWin looks for the finger, and goes with the next pointer motion.
    void touchDown(KWin::TouchDownEvent *event) override
    {
        KWin::LogicalOutput *output = KWin::workspace()->outputAt(event->pos);
        if (output && NizhoCrestEdge::nearTop(screen(output), event->pos.y())) {
            giveBack([](KWin::Window *) { return true; });
        }
    }

private:
    static Screen screen(const KWin::LogicalOutput *output)
    {
        const auto g = output->geometryF();
        return {g.x(), g.y(), g.width()};
    }
    bool takesPush() const { return m_crest.value.metaType().id() == QMetaType::Bool && m_crest.value.toBool(); }

    void timer(Hold::Timer what)
    {
        if (what == Hold::Timer::Start) {
            m_hold.start();
        } else if (what == Hold::Timer::Stop) {
            m_hold.stop();
        }
    }

    // Is the pointer on Crest's line on a bar that is shown? Asked at every motion, so the cheap questions come first.
    bool onLine(KWin::LogicalOutput *output, const QPointF &pos) const
    {
        const int width = m_lineWidth.value.toInt();
        const Screen s = screen(output);
        if (width <= 0 || qAbs(pos.x() - s.x - s.width / 2) > width || !m_onBar.value.toStringList().contains(output->name())) {
            return false;
        }
        const auto windows = KWin::workspace()->windows();
        return std::any_of(windows.begin(), windows.end(), [&](KWin::Window *w) {
            return atTop(w) && w->output() == output && !w->isHidden() && NizhoCrestEdge::onLine(s, w->frameGeometry().height(), width, pos.x(), pos.y());
        });
    }
    // Something that a click on the bar has opened: a widget's panel or a menu. Not its tooltip.
    static bool barMenuOpen()
    {
        const auto windows = KWin::workspace()->windows();
        return std::any_of(windows.begin(), windows.end(), [](KWin::Window *w) {
            return !w->isDeleted() && w->isShown() && (w->isAppletPopup() || w->isPopupMenu() || w->isDropdownMenu());
        });
    }
    void rest(Rest::Do what)
    {
        if (what == Rest::Do::Start) {
            m_rest.start();
        } else if (what != Rest::Do::Nothing) {
            m_rest.stop();
        }
        if (what == Rest::Do::Over) {
            tell(QStringLiteral("Rest"), {m_lineOutput, false});
        }
    }
    void rested()
    {
        const Rest::Do what = m_line.elapsed(busy() || barMenuOpen());
        if (what != Rest::Do::Nothing) {
            tell(QStringLiteral("Rest"), {m_lineOutput, what == Rest::Do::Start});
        }
    }
    static void tell(const QString &method, const QVariantList &what)
    {
        QDBusMessage message = QDBusMessage::createMethodCall(QStringLiteral("org.nizho.Crest"), QStringLiteral("/Crest"), QStringLiteral("org.nizho.Crest"), method);
        message.setArguments(what);
        message.setAutoStartService(false);
        QDBusConnection::sessionBus().asyncCall(message);
    }

    void watch(KWin::Window *window)
    {
        if (window->isDock()) {
            connect(window, &KWin::Window::hiddenChanged, this, &CrestEdgePlugin::syncSoon);
            connect(window, &KWin::Window::frameGeometryChanged, this, &CrestEdgePlugin::syncSoon);
        }
    }
    // Never inside a signal of the window: KWin may be in the middle of its own work on that edge.
    void syncSoon() { m_soon.start(); }

    static bool atTop(KWin::Window *window)
    {
        return !window->isDeleted() && window->isDock() && window->resourceClass() == QLatin1String("plasmashell") && window->output()
            && window->frameGeometry().top() == window->output()->geometryF().top() && window->frameGeometry().width() > window->frameGeometry().height();
    }
    static int barsAtTop(const KWin::LogicalOutput *output)
    {
        const auto windows = KWin::workspace()->windows();
        return std::count_if(windows.begin(), windows.end(), [output](KWin::Window *w) { return atTop(w) && w->output() == output; });
    }
    bool wanted(KWin::Window *window) const
    {
        return takesPush() && atTop(window) && window->isHidden() && m_dots.value.toStringList().contains(window->output()->name())
            && barsAtTop(window->output()) == 1;
    }
    static bool hasEdge(const KWin::Window *window)
    {
        const auto &edges = KWin::workspace()->screenEdges()->edges();
        return std::any_of(edges.begin(), edges.end(), [window](const auto &edge) { return edge->client() == window; });
    }

    void sync()
    {
        giveBack([this](KWin::Window *window) { return !wanted(window); });
        if (!takesPush()) {
            return;
        }
        const auto windows = KWin::workspace()->windows();
        for (KWin::Window *window : windows) {
            if (wanted(window) && hasEdge(window)) {
                KWin::workspace()->screenEdges()->reserve(window, KWin::ElectricNone);
                if (!m_taken.contains(window)) {
                    m_taken.append(window);
                    qCInfo(NIZHO_CREST_EDGE) << "a push on" << window->output()->name() << "goes to Crest";
                }
            }
        }
    }

    // A bar that is still hidden gets its reveal edge again; one that KWin cannot give an edge is shown.
    void giveBack(const std::function<bool(KWin::Window *)> &which)
    {
        for (qsizetype i = m_taken.size() - 1; i >= 0; --i) {
            KWin::Window *window = m_taken.at(i);
            if (window && !which(window)) {
                continue;
            }
            m_taken.removeAt(i);
            if (window && !window->isDeleted() && window->isHidden() && !hasEdge(window)) {
                qCInfo(NIZHO_CREST_EDGE) << "a push on" << window->output()->name() << "brings the top bar again";
                if (!KWin::workspace()->screenEdges()->reserve(window, KWin::ElectricTop)) {
                    window->showOnScreenEdge();
                }
            }
        }
    }

    static bool busy()
    {
        auto *pointer = KWin::input()->pointer();
        return pointer->areButtonsPressed() || pointer->isConstrained() || KWin::waylandServer()->seat()->isDrag()
            || KWin::waylandServer()->isScreenLocked() || KWin::workspace()->moveResizeWindow()
            || (KWin::effects && KWin::effects->hasActiveFullScreenEffect());
    }

    // Is something in the way that also keeps KWin's own edges quiet, or is this no edge at all?
    bool blocked(KWin::LogicalOutput *output, const QPointF &pos) const
    {
        if (busy()) {
            return true;
        }
        const auto outputs = KWin::workspace()->outputs();
        for (const KWin::LogicalOutput *other : outputs) {
            if (other != output && other->geometryF().contains(QPointF(pos.x(), output->geometryF().y() - 1))) {
                return true;   // a screen lies above
            }
        }
        const auto windows = KWin::workspace()->windows();
        for (KWin::Window *window : windows) {
            if (window->isFullScreen() && window->isShown() && window->output() == output && window->isOnCurrentDesktop() && window->isOnCurrentActivity()) {
                return true;
            }
            if (atTop(window) && window->output() == output && window->isHidden() && hasEdge(window)) {
                return true;   // that push brings a bar, and one push does one thing
            }
        }
        return false;
    }

    void held()
    {
        const QPointF pos = KWin::input()->pointer()->pos();
        KWin::LogicalOutput *output = KWin::workspace()->outputAt(pos);
        if (!m_push.elapsed() || !output || !takesPush() || blocked(output, pos)) {
            return;
        }
        tell(QStringLiteral("Push"), {output->name()});
    }

    QTimer m_hold, m_soon, m_rest;
    Hold m_push;
    Rest m_line;
    QString m_lineOutput;   // the screen of the line that m_line is about
    QList<QPointer<KWin::Window>> m_taken;
    Followed m_crest, m_onBar, m_lineWidth, m_dots;
};

class CrestEdgeFactory : public KWin::PluginFactory
{
    Q_OBJECT
    Q_PLUGIN_METADATA(IID NIZHO_PLUGIN_IID FILE "metadata.json")
    // Without this, KWin's qobject_cast to PluginFactory fails and it refuses the plugin.
    Q_INTERFACES(KWin::PluginFactory)

public:
    std::unique_ptr<KWin::Plugin> create() const override
    {
        // The sign-in screen is a KWin too, started with --no-global-shortcuts. There is no Crest there, and a fault
        // in here must never keep anyone from signing in.
        if (!KWin::kwinApp()->supportsGlobalShortcuts()) {
            return nullptr;
        }
        return std::make_unique<CrestEdgePlugin>();
    }
};

} // namespace

#include "plugin.moc"
