// Is the battery low? From UPower's own signals, without asking on a clock, and only while Rest=always:
// the line at the top edge takes the warning colour then.
#pragma once
#include <QDBusConnection>
#include <QObject>
#include <QVariantMap>

class QDBusMessage;

class Power : public QObject
{
    Q_OBJECT
public:
    static constexpr int LOW = 20;   // the same as LOW in MenuText.js, so the bar and the line agree
    explicit Power(const QDBusConnection &bus, QObject *parent = nullptr) : QObject(parent), bus(bus) {}
    void watch(bool on);
    bool low() const { return isLow; }
    // `device`: UPower's DisplayDevice, `onBattery`: UPower's OnBattery
    static bool lowFrom(const QVariantMap &device, bool onBattery);

signals:
    void lowChanged();

private slots:
    void moved(const QDBusMessage &m);
    void askAll();

private:
    void ask(const QString &path, const QString &iface);
    void heard(const QString &iface, const QVariantMap &props);
    void settle();
    QDBusConnection bus;
    QVariantMap device;
    bool onBattery = false, isLow = false, watching = false;
};
