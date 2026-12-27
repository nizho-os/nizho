#include "computer.h"
#include "media.h"
#include <QDBusArgument>
#include <QDBusMessage>
#include <QDBusObjectPath>
#include <QDBusPendingCallWatcher>
#include <QDBusPendingReply>
#include <QDir>
#include <QElapsedTimer>
#include <QFile>
#include <QIcon>
#include <QMap>
#include <algorithm>
#include <unistd.h>

Computer::Computer(const QDBusConnection &upower, QObject *parent, const QString &root) : QObject(parent), root(root), bus(upower)
{
    const QString uid = QString::number(getuid());
    group = QStringLiteral("/sys/fs/cgroup/user.slice/user-%1.slice/user@%1.service/app.slice").arg(uid);
    timer.setInterval(stepMs);
    connect(&timer, &QTimer::timeout, this, &Computer::tick);
    // processor and network need two looks: the second one comes soon, so that a page has its numbers at once
    second.setSingleShot(true);
    second.setInterval(FIRST);
    connect(&second, &QTimer::timeout, this, &Computer::sample);
}

void Computer::watch(bool on)
{
    users = qMax(0, users + (on ? 1 : -1));
    if (on && users == 1) {
        ticks = 0;
        sample();
        timer.start();
        second.start();
    } else if (!on && users == 0) {
        timer.stop();
        second.stop();
        total = used = 0;
        cpuPart = rate = -1;
        cpuAll = cpuBusy = netBytes = 0;
        netAt = 0;
        cpuSamples.clear(); netSamples.clear();
        emit sampled();
    }
}

void Computer::look(bool on)
{
    lookers = qMax(0, lookers + (on ? 1 : -1));
    if (on && lookers == 1) {
        readApps();
        askCharge();
    } else if (!on && lookers == 0) {
        appList.clear(); chargeList.clear();
        emit appsChanged(); emit chargeChanged();
    }
}

void Computer::tick()
{
    sample();
    if (cpuPart >= 0) cpuSamples.append(cpuPart);
    if (rate >= 0) netSamples.append(rate);
    while (cpuSamples.size() > KEPT) cpuSamples.removeFirst();
    while (netSamples.size() > KEPT) netSamples.removeFirst();
    emit sampled();
    if (++ticks % APPS == 0 && lookers > 0) readApps();
}

QByteArray Computer::file(const QString &path, qint64 most) const
{
    QFile f(root + path);
    return f.open(QIODevice::ReadOnly) ? f.read(most) : QByteArray();
}

void Computer::sample()
{
    QMap<QByteArray, double> mem;
    for (const QByteArray &line : file(QStringLiteral("/proc/meminfo")).split('\n')) {
        const int colon = line.indexOf(':');
        if (colon > 0) mem[line.left(colon)] = line.mid(colon + 1).trimmed().split(' ').first().toDouble() * 1024;
    }
    total = mem.value("MemTotal");
    used = mem.contains("MemAvailable") ? total - mem.value("MemAvailable") : 0;

    // the first line: user nice system idle iowait irq softirq steal, since the start
    const QList<QByteArray> c = file(QStringLiteral("/proc/stat"), 512).split('\n').first().simplified().split(' ');
    if (c.size() >= 9 && c[0] == "cpu") {
        quint64 all = 0;
        for (int i = 1; i <= 8; ++i) all += c[i].toULongLong();
        const quint64 busy = all - c[4].toULongLong() - c[5].toULongLong();
        if (cpuAll > 0 && all > cpuAll) cpuPart = qBound(0.0, double(qint64(busy - cpuBusy)) / double(all - cpuAll), 1.0);
        cpuBusy = busy; cpuAll = all;
    }

    // what the real network devices received: a tunnel's traffic goes through them too and counts once
    quint64 bytes = 0;
    const QString net = QStringLiteral("/sys/class/net/");
    for (const QString &dev : QDir(root + net).entryList(QDir::Dirs | QDir::NoDotAndDotDot)) {
        if (!QFile::exists(root + net + dev + QStringLiteral("/device"))) continue;
        bytes += file(net + dev + QStringLiteral("/statistics/rx_bytes"), 32).trimmed().toULongLong();
    }
    const qint64 now = QDateTime::currentMSecsSinceEpoch();
    if (netAt > 0 && now > netAt && netBytes > 0 && bytes >= netBytes) rate = double(bytes - netBytes) * 1000 / double(now - netAt);
    netBytes = bytes; netAt = now;
    emit sampled();
}

QString Computer::appOf(const QString &unit)
{
    // app[-<launcher>]-<name>[@<number>].service and app[-<launcher>]-<name>-<number>.scope; "-" inside a part is "\x2d"
    if (!unit.startsWith(QLatin1String("app-"))) return {};
    QString s = unit.mid(4);
    if (s.endsWith(QLatin1String(".service"))) {
        s.chop(8);
        s = s.section(QLatin1Char('@'), 0, 0);
    } else if (s.endsWith(QLatin1String(".scope"))) {
        s.chop(6);
        const int dash = s.lastIndexOf(QLatin1Char('-'));
        if (dash < 0) return {};
        s.truncate(dash);
    } else {
        return {};
    }
    s = s.section(QLatin1Char('-'), -1);
    return s.replace(QLatin1String("\\x2d"), QLatin1String("-"));
}

void Computer::readApps()
{
    QMap<QString, double> each;
    for (const QString &unit : QDir(root + group).entryList({QStringLiteral("app-*")}, QDir::Dirs | QDir::NoDotAndDotDot)) {
        const QString id = appOf(unit);
        if (id.isEmpty()) continue;
        // what its programs hold themselves; files it read are in the cache and can go at any time
        for (const QByteArray &line : file(group + QLatin1Char('/') + unit + QStringLiteral("/memory.stat")).split('\n'))
            if (line.startsWith("anon ") || line.startsWith("shmem ")) each[id] += line.mid(line.indexOf(' ') + 1).toDouble();
    }
    QList<std::pair<double, QString>> order;
    for (auto it = each.cbegin(); it != each.cend(); ++it) order.append({it.value(), it.key()});
    std::sort(order.begin(), order.end(), [](const auto &a, const auto &b) { return a.first > b.first; });
    QVariantList now;
    for (const auto &[bytes, id] : std::as_const(order)) {
        if (now.size() == 3 || bytes < 1e6) break;
        const QString name = Media::appName(id);
        if (name.isEmpty() || Media::isHidden(id)) continue;
        now.append(QVariantMap{{QStringLiteral("name"), name}, {QStringLiteral("icon"), Media::iconName(id)}, {QStringLiteral("bytes"), bytes}});
    }
    if (now == appList) return;
    appList = now;
    emit appsChanged();
}

QVariantList Computer::chargeFrom(const QVariantList &rows)
{
    QMap<qint64, QVariantMap> line;
    for (const QVariant &v : rows) {
        const QVariantList r = v.toList();
        if (r.size() < 3) continue;
        const double level = r[1].toDouble();
        const uint state = r[2].toUInt();
        // UPower marks a moment it knows nothing about (a start, a wake) with state 0
        if (r[0].toLongLong() <= 0 || level <= 0 || level > 100 || state == 0) continue;
        const qint64 t = r[0].toLongLong() * 1000;
        line[t] = {{QStringLiteral("t"), double(t)}, {QStringLiteral("level"), level}, {QStringLiteral("charging"), state == 1}};
    }
    QVariantList out;
    for (const QVariantMap &m : std::as_const(line)) out.append(m);
    return out;
}

// UPower keeps its own record of the battery. The page asks for the last hours when it opens.
void Computer::askCharge()
{
    const QString name = QStringLiteral("org.freedesktop.UPower"), device = name + QStringLiteral(".Device");
    auto *list = new QDBusPendingCallWatcher(bus.asyncCall(QDBusMessage::createMethodCall(name, QStringLiteral("/org/freedesktop/UPower"), name, QStringLiteral("EnumerateDevices")), 3000), this);
    connect(list, &QDBusPendingCallWatcher::finished, this, [this, name, device](QDBusPendingCallWatcher *c) {
        const QDBusPendingReply<QList<QDBusObjectPath>> r = *c;
        c->deleteLater();
        if (r.isError()) return;
        // The computer's own battery: "battery_BAT0". With two of them neither record is the level that is shown.
        QStringList own;
        for (const QDBusObjectPath &path : r.value())
            if (path.path().section(QLatin1Char('/'), -1).startsWith(QLatin1String("battery_"))) own.append(path.path());
        if (own.size() == 1) {
            QDBusMessage q = QDBusMessage::createMethodCall(name, own.first(), device, QStringLiteral("GetHistory"));
            q << QStringLiteral("charge") << uint(HOURS * 3600) << uint(120);
            auto *w = new QDBusPendingCallWatcher(bus.asyncCall(q, 3000), this);
            connect(w, &QDBusPendingCallWatcher::finished, this, [this](QDBusPendingCallWatcher *d) {
                const QDBusMessage m = d->reply();
                d->deleteLater();
                if (lookers == 0 || m.type() != QDBusMessage::ReplyMessage || m.arguments().isEmpty()) return;
                QVariantList rows;
                const auto a = m.arguments().first().value<QDBusArgument>();
                if (a.currentType() != QDBusArgument::ArrayType) return;
                for (a.beginArray(); !a.atEnd();) {
                    uint t = 0, state = 0;
                    double v = 0;
                    a.beginStructure(); a >> t >> v >> state; a.endStructure();
                    rows.append(QVariant(QVariantList{t, v, state}));
                }
                a.endArray();
                chargeList = chargeFrom(rows);
                emit chargeChanged();
            });
        }
    });
}

QPixmap AppIcon::requestPixmap(const QString &id, QSize *size, const QSize &wanted)
{
    const QSize box = wanted.isValid() && !wanted.isEmpty() ? wanted.boundedTo({512, 512}) : QSize(48, 48);
    const QPixmap p = QIcon::fromTheme(id).pixmap(box, 1.0);
    if (size) *size = p.size();
    return p;
}
