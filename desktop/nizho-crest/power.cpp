#include "power.h"
#include <QDBusMessage>
#include <QDBusPendingCallWatcher>
#include <QDBusPendingReply>
#include <QDBusServiceWatcher>

static const QString NAME = QStringLiteral("org.freedesktop.UPower");
static const QString DEVICE = QStringLiteral("org.freedesktop.UPower.Device");
static const QString ROOT_PATH = QStringLiteral("/org/freedesktop/UPower");
static const QString DEVICE_PATH = QStringLiteral("/org/freedesktop/UPower/devices/DisplayDevice");
static const QString PROPS = QStringLiteral("org.freedesktop.DBus.Properties");

bool Power::lowFrom(const QVariantMap &d, bool onBattery)
{
    constexpr uint BATTERY = 2, CHARGING = 1, FULL = 4;
    const uint state = d.value(QStringLiteral("State")).toUInt();
    return onBattery && d.value(QStringLiteral("IsPresent")).toBool() && d.value(QStringLiteral("Type")).toUInt() == BATTERY
        && state != 0 && state != CHARGING && state != FULL
        && qRound(d.value(QStringLiteral("Percentage"), 100.0).toDouble()) <= LOW;
}

void Power::watch(bool on)
{
    if (on == watching) return;
    watching = on;
    const auto turn = [&](const QString &path) {
        const QString signal = QStringLiteral("PropertiesChanged");
        if (on) bus.connect(NAME, path, PROPS, signal, this, SLOT(moved(QDBusMessage)));
        else bus.disconnect(NAME, path, PROPS, signal, this, SLOT(moved(QDBusMessage)));
    };
    turn(ROOT_PATH);
    turn(DEVICE_PATH);
    if (on) {
        auto *w = new QDBusServiceWatcher(NAME, bus, QDBusServiceWatcher::WatchForOwnerChange, this);
        connect(w, &QDBusServiceWatcher::serviceOwnerChanged, this, [this](const QString &, const QString &, const QString &now) {
            if (now.isEmpty()) { device.clear(); onBattery = false; settle(); }
            else askAll();
        });
        askAll();
    } else {
        qDeleteAll(findChildren<QDBusServiceWatcher *>());
        device.clear();
        onBattery = false;
        settle();
    }
}

void Power::askAll()
{
    ask(ROOT_PATH, NAME);
    ask(DEVICE_PATH, DEVICE);
}

void Power::ask(const QString &path, const QString &iface)
{
    QDBusMessage q = QDBusMessage::createMethodCall(NAME, path, PROPS, QStringLiteral("GetAll"));
    q << iface;
    auto *w = new QDBusPendingCallWatcher(bus.asyncCall(q, 5000), this);
    connect(w, &QDBusPendingCallWatcher::finished, this, [this, iface](QDBusPendingCallWatcher *c) {
        const QDBusPendingReply<QVariantMap> r = *c;
        c->deleteLater();
        if (!r.isError() && watching) heard(iface, r.value());
    });
}

void Power::moved(const QDBusMessage &m)
{
    const QVariantList a = m.arguments();
    if (watching && a.size() >= 2) heard(a[0].toString(), qdbus_cast<QVariantMap>(a[1]));
}

void Power::heard(const QString &iface, const QVariantMap &props)
{
    if (iface == NAME) onBattery = props.value(QStringLiteral("OnBattery"), onBattery).toBool();
    else if (iface == DEVICE)
        for (const char *k : {"IsPresent", "Type", "State", "Percentage"})
            if (props.contains(QLatin1String(k))) device[QLatin1String(k)] = props.value(QLatin1String(k));
    settle();
}

void Power::settle()
{
    const bool l = lowFrom(device, onBattery);
    if (l == isLow) return;
    isLow = l;
    emit lowChanged();
}
