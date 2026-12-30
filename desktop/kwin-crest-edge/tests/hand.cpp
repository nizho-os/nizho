// Test only, never in the image: moves the pointer and a finger in the hidden KWin of
// scripts/test-crest-bar-live.py, and tells what KWin knows about the panels. Over D-Bus,
// org.nizho.TestHand /Hand. Refuses to work on a real session's bus.
#include <QDBusConnection>
#include <QFile>
#include <QTimer>

#include <chrono>

#include <core/output.h>
#include <input.h>
#include <input_event.h>
#include <keyboard_input.h>
#include <plugin.h>
#include <pointer_input.h>
#include <screenedge.h>
#include <touch_input.h>
#include <wayland/seat.h>
#include <wayland_server.h>
#include <window.h>
#include <workspace.h>

using namespace std::chrono_literals;

class Hand : public KWin::Plugin
{
    Q_OBJECT
    Q_CLASSINFO("D-Bus Interface", "org.nizho.TestHand")
public:
    Hand()
    {
        if (qEnvironmentVariable("DBUS_SESSION_BUS_ADDRESS").contains(QLatin1String("/run/user/"))) {
            return;
        }
        // Without a real device KWin tells programs that there is neither a pointer nor a keyboard.
        QTimer::singleShot(200, this, [this] {
            KWin::waylandServer()->seat()->setHasPointer(true);
            KWin::waylandServer()->seat()->setHasKeyboard(true);
            KWin::waylandServer()->seat()->setHasTouch(true);
            auto bus = QDBusConnection::sessionBus();
            bus.registerObject(QStringLiteral("/Hand"), this, QDBusConnection::ExportScriptableSlots);
            bus.registerService(QStringLiteral("org.nizho.TestHand"));
        });
    }

public Q_SLOTS:
    Q_SCRIPTABLE void Move(double x, double y)
    {
        KWin::input()->pointer()->processMotionAbsolute(QPointF(x, y), now());
        KWin::input()->pointer()->processFrame();
    }
    // A throw: `steps` motions of (dx, dy), as a mouse sends them, 8 ms apart.
    Q_SCRIPTABLE void Throw(double dx, double dy, int steps)
    {
        if (steps < 1) {
            return;
        }
        KWin::input()->pointer()->processMotion(QPointF(dx, dy), QPointF(dx, dy), now(), nullptr);
        KWin::input()->pointer()->processFrame();
        QTimer::singleShot(8, this, [=, this] { Throw(dx, dy, steps - 1); });
    }
    Q_SCRIPTABLE void Button(bool down)
    {
        KWin::input()->pointer()->processButton(0x110, down ? KWin::PointerButtonState::Pressed : KWin::PointerButtonState::Released, now());
        KWin::input()->pointer()->processFrame();
    }
    Q_SCRIPTABLE void RightButton(bool down)
    {
        KWin::input()->pointer()->processButton(0x111, down ? KWin::PointerButtonState::Pressed : KWin::PointerButtonState::Released, now());
        KWin::input()->pointer()->processFrame();
    }
    // Keys down in this order and up again, by their Linux codes (125 is Meta, 46 C, 1 Escape)
    Q_SCRIPTABLE void Keys(const QString &codes)
    {
        const auto list = codes.split(QLatin1Char('+'));
        for (const QString &c : list) {
            KWin::input()->keyboard()->processKey(c.toUInt(), KWin::KeyboardKeyState::Pressed, now());
        }
        for (auto c = list.crbegin(); c != list.crend(); ++c) {
            KWin::input()->keyboard()->processKey(c->toUInt(), KWin::KeyboardKeyState::Released, now());
        }
    }
    Q_SCRIPTABLE void Wheel()
    {
        KWin::input()->pointer()->processAxis(KWin::PointerAxis::Vertical, 15, 120, KWin::PointerAxisSource::Wheel, false, now());
        KWin::input()->pointer()->processFrame();
    }
    // A finger from (x, y) down by `length` px.
    Q_SCRIPTABLE void Swipe(double x, double y, double length)
    {
        auto *touch = KWin::input()->touch();
        touch->processDown(0, QPointF(x, y), now());
        touch->frame();
        for (int i = 1; i <= 10; ++i) {
            touch->processMotion(0, QPointF(x, y + length * i / 10), now());
            touch->frame();
        }
        touch->processUp(0, now());
        touch->frame();
    }
    // One line for each Plasma panel: "output top height hidden edge" and the pointer.
    Q_SCRIPTABLE QStringList Bars()
    {
        QStringList out;
        const auto windows = KWin::workspace()->windows();
        for (KWin::Window *w : windows) {
            if (!w->isDock() || w->resourceClass() != QLatin1String("plasmashell")) {
                continue;
            }
            bool edge = false;
            for (const auto &e : KWin::workspace()->screenEdges()->edges()) {
                edge |= e->client() == w;
            }
            const auto g = w->frameGeometry();
            out << QStringLiteral("%1 %2 %3 %4 %5").arg(w->output()->name()).arg(g.y() - w->output()->geometryF().y()).arg(g.height()).arg(w->isHidden() ? "hidden" : "shown", edge ? "edge" : "noedge");
        }
        return out;
    }
    // "class|title|x|y|w|h|layer|shown" for every window; the program's name for one without a title (layer surfaces)
    Q_SCRIPTABLE QStringList Windows()
    {
        QStringList out;
        const auto windows = KWin::workspace()->windows();
        for (KWin::Window *w : windows) {
            const auto g = w->frameGeometry();
            out << QStringLiteral("%1|%2|%3|%4|%5|%6|%7|%8").arg(w->resourceClass(), w->caption().isEmpty() ? program(w->pid()) : w->caption()).arg(g.x()).arg(g.y()).arg(g.width()).arg(g.height()).arg(int(w->layer())).arg(w->isShown());
        }
        return out;
    }

private:
    static QString program(pid_t pid)
    {
        QFile f(QStringLiteral("/proc/%1/comm").arg(pid));
        return f.open(QIODevice::ReadOnly) ? QString::fromUtf8(f.readAll()).trimmed() : QString();
    }
    std::chrono::microseconds now() const
    {
        return std::chrono::duration_cast<std::chrono::microseconds>(std::chrono::steady_clock::now().time_since_epoch());
    }
};

class HandFactory : public KWin::PluginFactory
{
    Q_OBJECT
    Q_PLUGIN_METADATA(IID NIZHO_PLUGIN_IID FILE "hand.json")
    Q_INTERFACES(KWin::PluginFactory)
public:
    std::unique_ptr<KWin::Plugin> create() const override { return std::make_unique<Hand>(); }
};

#include "hand.moc"
