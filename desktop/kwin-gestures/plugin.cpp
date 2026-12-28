// Nizho touchpad gestures, a KWin binary plugin.
// Must be rebuilt for every KWin release (the Containerfile stage and its guard do that check).

#include "decision.h"

#include <KConfigGroup>
#include <KConfigWatcher>
#include <KSharedConfig>

#include <QDBusConnection>
#include <QDBusMessage>
#include <QDBusPendingCall>
#include <QLoggingCategory>
#include <QPointF>

#include <chrono>
#include <string_view>
#include <vector>

#include <effect/effecthandler.h>
#include <input.h>
#include <input_event.h>
#include <input_event_spy.h>
#include <main.h>
#include <plugin.h>
#include <virtualdesktops.h>
#include <window.h>
#include <workspace.h>

// moc cannot see through KWin's PluginFactory_iid macro, so CMake reads the same version
// from config-kwin.h and passes the finished string. The assert keeps the two in step.
#ifndef NIZHO_PLUGIN_IID
#define NIZHO_PLUGIN_IID PluginFactory_iid
#endif
static_assert(std::string_view(NIZHO_PLUGIN_IID) == std::string_view(PluginFactory_iid), "plugin IID differs from this KWin's");

Q_LOGGING_CATEGORY(NIZHO_GESTURES, "nizho.gestures", QtInfoMsg)

namespace
{
using NizhoGestures::Action;
using NizhoGestures::Choices;
using NizhoGestures::Direction;
using NizhoGestures::View;

// Knows whether the last swipe is over. A spy sees every end, also those that never get to the filter
// below because the screen was locked, or KWin itself took them, while the fingers were down.
class Lift : public KWin::InputEventSpy
{
public:
    void swipeGestureEnd(KWin::PointerSwipeGestureEndEvent *) override
    {
        seen = true;
    }
    void swipeGestureCancelled(KWin::PointerSwipeGestureCancelEvent *) override
    {
        seen = true;
    }
    bool seen = true;
};

// Stands before KWin's own gestures (GlobalShortcut in KWin's order) and behind its lock screen,
// so a swipe on the lock screen never gets here. Swipe in decision.h says what goes on to KWin.
// The overview is moved by KWin: it is given the swipe with four fingers that it knows, and nothing
// in here animates anything.
class NizhoGesturesPlugin : public KWin::Plugin, public KWin::InputEventFilter
{
    Q_OBJECT
public:
    NizhoGesturesPlugin()
        : KWin::InputEventFilter(KWin::InputFilterOrder::TabBox)
    {
        m_config = KSharedConfig::openConfig(QStringLiteral("kwinrc"));
        m_watcher = KConfigWatcher::create(m_config);
        connect(m_watcher.data(), &KConfigWatcher::configChanged, this, [this](const KConfigGroup &group) {
            if (group.name() == QLatin1String("NizhoGestures")) {
                reload();
            }
        });
        reload();

        KWin::input()->installInputEventSpy(&m_lift);
        KWin::input()->installInputEventFilter(this);
    }

    // KWin sees every beginning and every end. Without an update in between it does nothing.
    bool swipeGestureBegin(KWin::PointerSwipeGestureBeginEvent *event) override
    {
        if (m_telling) {
            return false;
        }
        if (m_lift.seen) {
            if (!m_swipe.isOver()) {
                // The lift never got here, so not to KWin's gestures either. They would add the next swipe to this one.
                m_swipe.reset();
                forget(event->time);
            }
            m_lift.seen = false;
        }
        const auto *manager = KWin::VirtualDesktopManager::self();
        const int fingers = event->fingerCount;
        m_swipe.begin(fingers, fingers == 4 ? m_four : m_three, manager ? manager->grid().height() : 1);
        return false;
    }

    bool swipeGestureUpdate(KWin::PointerSwipeGestureUpdateEvent *event) override
    {
        if (m_telling) {
            return false;
        }
        const auto update = m_swipe.update(event->delta.x(), event->delta.y(), view);
        if (update.restart) {
            forget(event->time);
            KWin::PointerSwipeGestureBeginEvent begin{.fingerCount = update.restart, .time = event->time};
            tell(&KWin::InputEventFilter::swipeGestureBegin, &begin);
        }
        if (update.moves != Direction::None) {
            qCInfo(NIZHO_GESTURES) << "swipe -> the overview moves with the hand," << (update.moves == Direction::Up ? "up" : "down");
        }
        if (update.action != Action::Default && update.action != Action::Nothing) {
            // Not from inside the event: what is done may well change what KWin does with events.
            QMetaObject::invokeMethod(this, [action = update.action] {
                act(action);
            }, Qt::QueuedConnection);
        }
        if (!update.pass) {
            return true;
        }
        event->delta = QPointF(update.dx, update.dy);
        return false;
    }

    bool swipeGestureEnd(KWin::PointerSwipeGestureEndEvent *) override
    {
        if (!m_telling) {
            m_swipe.end();
        }
        return false;
    }

    bool swipeGestureCancelled(KWin::PointerSwipeGestureCancelEvent *event) override
    {
        if (m_telling) {
            return false;
        }
        const auto back = m_swipe.cancel();
        if (back.pass) {
            KWin::PointerSwipeGestureUpdateEvent update{.delta = QPointF(back.dx, back.dy), .time = event->time};
            tell(&KWin::InputEventFilter::swipeGestureUpdate, &update);
        }
        return false;
    }

private:
    // An event of our own, the way every touchpad event takes. It is on its way inside of one, so the
    // lock screen, which stands before us, has let that one through.
    void tell(auto method, auto *event)
    {
        m_telling = true;
        KWin::input()->processFilters(method, event);
        m_telling = false;
    }

    // KWin drops the swipe it is in the middle of.
    void forget(std::chrono::microseconds time)
    {
        KWin::PointerSwipeGestureCancelEvent cancel{.time = time};
        tell(&KWin::InputEventFilter::swipeGestureCancelled, &cancel);
    }

    // What the overview shows, or will show when it has come to rest. Not isEffectActive(): that stays
    // true while it closes.
    static View view()
    {
        const KWin::Effect *overview = KWin::effects ? KWin::effects->findEffect(QStringLiteral("overview")) : nullptr;
        if (!overview) {
            return View::Missing;
        }
        if (overview->property("gridPartialActivationFactor").toReal() > 0.5) {
            return View::Grid;
        }
        return overview->property("overviewPartialActivationFactor").toReal() > 0.5 ? View::Windows : View::Closed;
    }

    void reload()
    {
        m_config->reparseConfiguration();
        const KConfigGroup group = m_config->group(QStringLiteral("NizhoGestures"));
        // The switch there was before the single choices. Off now means every way with three fingers.
        const Action three = group.readEntry("Enabled", true) ? Action::Default : Action::Nothing;
        for (const Direction direction : NizhoGestures::directions) {
            const Action set = read(group, 3, direction);
            m_three.set(direction, set == Action::Default ? three : set);
            m_four.set(direction, read(group, 4, direction));
        }
        qCInfo(NIZHO_GESTURES) << "choices read";
    }

    static Action read(const KConfigGroup &group, int fingers, Direction direction)
    {
        const std::string_view key = NizhoGestures::keyName(fingers, direction);
        const QByteArray word = group.readEntry(QString::fromLatin1(key.data(), key.size()), QString()).toUtf8();
        return NizhoGestures::actionFromName(std::string_view(word.constData(), word.size()));
    }

    static void act(Action action)
    {
        if (!KWin::effects || KWin::effects->isScreenLocked()) {
            return;
        }
        const View shown = view();
        if (NizhoGestures::needsWindow(action) && (shown == View::Windows || shown == View::Grid)) {
            return;
        }
        switch (action) {
        case Action::NextApp:
            showApp(1);
            return;
        case Action::PreviousApp:
            showApp(-1);
            return;
        case Action::Launcher:
            // What the Nizho button in the bar and the dock call too.
            call(QStringLiteral("org.kde.plasmashell"), QStringLiteral("/PlasmaShell"), QStringLiteral("org.kde.PlasmaShell"),
                 QStringLiteral("activateLauncherMenu"), {});
            return;
        default:
            break;
        }
        const auto shortcut = NizhoGestures::shortcutFor(action);
        if (shortcut.name.empty()) {
            return;
        }
        const QString name = QString::fromLatin1(shortcut.name.data(), shortcut.name.size());
        call(QStringLiteral("org.kde.kglobalaccel"),
             QLatin1String("/component/") + QLatin1String(shortcut.component.data(), shortcut.component.size()),
             QStringLiteral("org.kde.kglobalaccel.Component"), QStringLiteral("invokeShortcut"), {name});
    }

    // kglobalaccel lives inside KWin, so a blocking call would wait for ourselves.
    static void call(const QString &service, const QString &path, const QString &interface, const QString &method, const QVariantList &arguments)
    {
        qCInfo(NIZHO_GESTURES) << "swipe ->" << path << method << arguments;
        QDBusMessage message = QDBusMessage::createMethodCall(service, path, interface, method);
        message.setAutoStartService(false);
        message.setArguments(arguments);
        QDBusConnection::sessionBus().asyncCall(message);
    }

    // KWin's own "Walk Through Windows" goes by what was used last. Without a held key each call is a
    // walk of its own, so it only changes between two windows, and back is not the reverse of next.
    // So the order here is that in which the apps were opened. Only this desktop counts.
    static void showApp(int step)
    {
        KWin::Workspace *workspace = KWin::workspace();
        if (!workspace) {
            return;
        }
        const auto name = [](const KWin::Window *window) {
            return window->desktopFileName().isEmpty() ? window->resourceClass() : window->desktopFileName();
        };
        // Without a name a window belongs to no app, and the walk would end at it.
        const auto counts = [&name](const KWin::Window *window) {
            return !name(window).isEmpty() && window->isClient() && !window->isDeleted() && window->wantsTabFocus() && !window->isAppletPopup()
                && !window->skipSwitcher() && window->isOnCurrentDesktop() && window->isOnCurrentActivity();
        };
        std::vector<QString> apps;
        const auto windows = workspace->windows();
        for (const KWin::Window *window : windows) {
            if (counts(window)) {
                apps.push_back(name(window));
            }
        }
        const KWin::Window *active = workspace->activeWindow();
        const QString app = NizhoGestures::stepApp(apps, active && counts(active) ? name(active) : QString(), step);
        if (app.isEmpty()) {
            return;
        }
        // Its topmost window. One that was put away comes back only if the app has no other.
        KWin::Window *found = nullptr;
        for (KWin::Window *window : workspace->stackingOrder()) {
            if (counts(window) && name(window) == app && (!found || found->isMinimized() || !window->isMinimized())) {
                found = window;
            }
        }
        if (found) {
            qCInfo(NIZHO_GESTURES) << "swipe -> app" << app;
            workspace->activateWindow(found);
        }
    }

    KSharedConfig::Ptr m_config;
    KConfigWatcher::Ptr m_watcher;
    Choices m_three;
    Choices m_four;
    NizhoGestures::Swipe m_swipe;
    Lift m_lift;
    bool m_telling = false; // the event is one of ours
};

class NizhoGesturesFactory : public KWin::PluginFactory
{
    Q_OBJECT
    Q_PLUGIN_METADATA(IID NIZHO_PLUGIN_IID FILE "metadata.json")
    // Without this, KWin's qobject_cast to PluginFactory fails and it refuses the plugin
    // ("Failed to get plugin factory"), the same as KWin's own plugins declare it.
    Q_INTERFACES(KWin::PluginFactory)

public:
    std::unique_ptr<KWin::Plugin> create() const override
    {
        // The sign-in screen is a KWin too, started with --no-global-shortcuts. KWin has no gestures of its
        // own then, so there is nothing to choose, and a fault in here must never keep anyone from signing in.
        if (!KWin::kwinApp()->supportsGlobalShortcuts()) {
            return nullptr;
        }
        return std::make_unique<NizhoGesturesPlugin>();
    }
};

} // namespace

#include "plugin.moc"
