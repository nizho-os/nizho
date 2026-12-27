// Numbers of this computer for the System page: memory, the apps that use most of it, processor, network
// speed, and the battery's level over the last hours. Read from /proc, /sys, the session's own cgroups and
// UPower's own record. Processor, network and memory are read once a second while Crest is open, on any page,
// between watch(true) and watch(false); the apps and the battery's hours only while the page asks for them,
// between look(true) and look(false). With Crest shut nothing is read and nothing is kept. Nothing leaves the
// computer.
#pragma once
#include <QDBusConnection>
#include <QDateTime>
#include <QObject>
#include <QQuickImageProvider>
#include <QTimer>
#include <QVariantList>

class Computer : public QObject
{
    Q_OBJECT
    // bytes; 0 = not known
    Q_PROPERTY(double memoryTotal READ memoryTotal NOTIFY sampled)
    Q_PROPERTY(double memoryUsed READ memoryUsed NOTIFY sampled)
    // the apps with a window or an entry in the launcher that use most memory: [{name, icon, bytes}]
    Q_PROPERTY(QVariantList apps READ apps NOTIFY appsChanged)
    // 0 .. 1, and received bytes a second; -1 until two samples are there
    Q_PROPERTY(double cpu READ cpu NOTIFY sampled)
    Q_PROPERTY(double netRate READ netRate NOTIFY sampled)
    // the samples of the last half minute, oldest first: one each `stepMs`
    Q_PROPERTY(QVariantList cpuLine READ cpuLine NOTIFY sampled)
    Q_PROPERTY(QVariantList netLine READ netLine NOTIFY sampled)
    Q_PROPERTY(int stepMs READ step CONSTANT)
    // the battery's level: [{t (ms since 1970), level, charging}], oldest first
    Q_PROPERTY(QVariantList charge READ charge NOTIFY chargeChanged)
public:
    explicit Computer(const QDBusConnection &upower, QObject *parent = nullptr, const QString &root = QString());
    Q_INVOKABLE void watch(bool on);
    Q_INVOKABLE void look(bool on);
    double memoryTotal() const { return total; }
    double memoryUsed() const { return used; }
    double cpu() const { return cpuPart; }
    double netRate() const { return rate; }
    QVariantList apps() const { return appList; }
    QVariantList cpuLine() const { return cpuSamples; }
    QVariantList netLine() const { return netSamples; }
    QVariantList charge() const { return chargeList; }
    int step() const { return stepMs; }

    static constexpr int stepMs = 1000, FIRST = 300, KEPT = 31, APPS = 6, HOURS = 8;
    // "app-flatpak-org.gimp.GIMP-1234.scope" -> "org.gimp.GIMP"; empty for what is no app
    static QString appOf(const QString &unit);
    static QVariantList chargeFrom(const QVariantList &rows);   // rows of [time, level, state], in any order
    bool watching() const { return users > 0; }

signals:
    void sampled();
    void appsChanged();
    void chargeChanged();

private:
    void sample();
    void tick();
    void readApps();
    void askCharge();
    QByteArray file(const QString &path, qint64 most = 65536) const;
    QString root, group;
    QDBusConnection bus;
    QTimer timer, second;
    int users = 0, lookers = 0, ticks = 0;
    double total = 0, used = 0, cpuPart = -1, rate = -1;
    quint64 cpuBusy = 0, cpuAll = 0, netBytes = 0;
    qint64 netAt = 0;
    QVariantList appList, cpuSamples, netSamples, chargeList;
};

// image://app-icon/<name>: an icon of the desktop's theme. Names only, never a file.
class AppIcon : public QQuickImageProvider
{
public:
    AppIcon() : QQuickImageProvider(QQuickImageProvider::Pixmap) {}
    QPixmap requestPixmap(const QString &id, QSize *size, const QSize &wanted) override;
};
