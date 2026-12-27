// The numbers of the System page, from a made-up /proc and /sys, and that nothing is read while nobody watches.
#include "../computer.h"
#include <QDir>
#include <QFile>
#include <QGuiApplication>
#include <QSignalSpy>
#include <QStandardPaths>
#include <QTemporaryDir>
#include <QTest>
#include <unistd.h>

class TstComputer : public QObject
{
    Q_OBJECT
    QTemporaryDir root, home;
    QString group;
    void write(const QString &path, const QByteArray &text, bool plain = false)
    {
        QFile f(plain ? path : root.path() + path);
        QVERIFY(QDir().mkpath(QFileInfo(f).path()));
        QVERIFY(f.open(QIODevice::WriteOnly));
        f.write(text);
    }
    void app(const QString &unit, int anon, int file) { write(group + unit + "/memory.stat", QStringLiteral("anon %1\nfile %2\nshmem 1000000\nshmem_thp 7\n").arg(anon).arg(file).toLatin1()); }
    void entry(const QString &id, const QByteArray &more) { write(home.path() + "/applications/" + id + ".desktop", "[Desktop Entry]\nType=Application\n" + more, true); }
    void state(int busy, int idle, int bytes)
    {
        write("/proc/stat", QStringLiteral("cpu  %1 0 0 %2 0 0 0 0 0 0\ncpu0 1 1 1 1\n").arg(busy).arg(idle).toLatin1());
        write("/sys/class/net/wlan0/statistics/rx_bytes", QByteArray::number(bytes) + "\n");
    }
private slots:
    void initTestCase()
    {
        qputenv("XDG_DATA_DIRS", home.path().toLocal8Bit());
        qputenv("XDG_DATA_HOME", home.path().toLocal8Bit() + "/none");
        group = QStringLiteral("/sys/fs/cgroup/user.slice/user-%1.slice/user@%1.service/app.slice/").arg(getuid());
        write("/proc/meminfo", "MemTotal:       8000000 kB\nMemFree:  100 kB\nMemAvailable:    5000000 kB\n");
        write("/sys/class/net/wlan0/statistics/tx_bytes", "77\n");
        write("/sys/class/net/wlan0/device/x", "");
        write("/sys/class/net/tun0/statistics/rx_bytes", "999999999\n");
        write("/sys/class/net/tun0/statistics/tx_bytes", "999999999\n");
        state(100, 900, 1000000);
        entry("org.gimp.GIMP", "Name=GIMP\nIcon=gimp\n");
        entry("org.kde.dolphin", "Name=Dolphin\nIcon=/etc/passwd\n");
        entry("hidden", "Name=Helper\nNoDisplay=true\n");
        entry("small", "Name=Small\n");
        entry("firefox-esr", "Name=Firefox <b>x</b>\nIcon=firefox\n");
        app("app-flatpak-org.gimp.GIMP-1234.scope", 300000000, 5);
        app("app-org.kde.dolphin@0123.service", 100000000, 2000000000);
        app("app-org.kde.dolphin-77.scope", 50000000, 5);
        app("app-firefox\\x2desr@1.service", 900000000, 5);
        app("app-hidden@autostart.service", 2000000000, 5);
        app("app-nobody.knows-5.scope", 2000000000, 5);
        app("app-small-5.scope", 2000000, 5);
        app("app-dbus\\x2d:1.17\\x2dorg.a11y.slice", 2000000000, 5);
    }
    void appNames_data()
    {
        QTest::addColumn<QString>("unit");
        QTest::addColumn<QString>("id");
        QTest::newRow("scope") << "app-org.kde.konsole-1894.scope" << "org.kde.konsole";
        QTest::newRow("launcher") << "app-flatpak-org.gimp.GIMP-1234.scope" << "org.gimp.GIMP";
        QTest::newRow("service") << "app-kitty@15a9.service" << "kitty";
        QTest::newRow("no number") << "app-org.kde.spectacle.service" << "org.kde.spectacle";
        QTest::newRow("dash") << "app-firefox\\x2desr@1.service" << "firefox-esr";
        QTest::newRow("slice") << "app-dbus\\x2d:1.17\\x2dorg.a11y.slice" << "";
        QTest::newRow("another unit") << "pipewire.service" << "";
        QTest::newRow("nothing in it") << "app-.scope" << "";
    }
    void appNames() { QFETCH(QString, unit); QFETCH(QString, id); QCOMPARE(Computer::appOf(unit), id); }

    void numbers()
    {
        Computer c(QDBusConnection(QStringLiteral("none")), nullptr, root.path());
        QCOMPARE(c.memoryTotal(), 0.0);
        QSignalSpy seen(&c, &Computer::sampled);
        QTest::qWait(20);
        QCOMPARE(seen.count(), 0);
        c.watch(true);
        QCOMPARE(c.memoryTotal(), 8000000.0 * 1024);
        QCOMPARE(c.memoryUsed(), 3000000.0 * 1024);
        QCOMPARE(c.cpu(), -1.0);          // one look says nothing about now
        QCOMPARE(c.netRate(), -1.0);
        QVERIFY(c.cpuLine().isEmpty());
        QVERIFY(c.apps().isEmpty());      // no page asks for them
        c.look(true);
        // the three largest that have a name in the launcher; what files take is not counted
        QStringList told;
        for (const QVariant &v : c.apps()) told.append(v.toMap().value("name").toString() + " " + QString::number(v.toMap().value("bytes").toDouble() / 1e6) + " " + v.toMap().value("icon").toString());
        QCOMPARE(told, QStringList({"Firefox <b>x</b> 901 firefox", "GIMP 301 gimp", "Dolphin 152 "}));

        state(150, 1050, 5000000);        // 50 of 200, and 4 MB
        write("/sys/class/net/wlan0/statistics/tx_bytes", "900000000\n");      // sent: not told
        QTRY_VERIFY_WITH_TIMEOUT(c.cpu() >= 0, 700);       // the second look comes before the first whole second
        QCOMPARE(c.cpu(), 0.25);
        QVERIFY2(c.netRate() > 6e6 && c.netRate() < 14e6, qPrintable(QString::number(c.netRate())));
        QVERIFY(c.cpuLine().isEmpty());                     // the line has whole seconds only
        state(160, 1090, 5000000);        // 10 of 50, and nothing received
        QTRY_COMPARE_WITH_TIMEOUT(c.cpuLine().size(), 1, 1500);
        QCOMPARE(c.cpuLine().first().toDouble(), 0.2);
        QCOMPARE(c.netLine().first().toDouble(), 0.0);
        c.look(false);
        QVERIFY(c.apps().isEmpty() && c.watching());

        c.watch(true); c.watch(false);    // two pages for a moment: one is left
        QVERIFY(c.watching() && !c.cpuLine().isEmpty());
        c.watch(false);
        QVERIFY(!c.watching() && c.cpuLine().isEmpty() && c.apps().isEmpty() && c.cpu() < 0);
        QCOMPARE(c.memoryTotal(), 0.0);
        const int n = seen.count();
        QTest::qWait(Computer::stepMs + 300);
        QCOMPARE(seen.count(), n);        // no clock is left
        QVERIFY(c.findChildren<QTimer *>().isEmpty());
        c.watch(true); c.watch(false);    // shut at once: the quick second look does not come
        const int m = seen.count();
        QTest::qWait(Computer::FIRST + 100);
        QCOMPARE(seen.count(), m);
    }
    void battery()
    {
        // as UPower gives it: newest first, 0 = nothing known
        const QVariantList rows{QVariant(QVariantList{4000u, 80.0, 0u}), QVariant(QVariantList{3000u, 75.5, 1u}), QVariant(QVariantList{2000u, 60.0, 2u}),
                                QVariant(QVariantList{1500u, 0.0, 2u}), QVariant(QVariantList{1000u, 70.0, 2u}), QVariant(QVariantList{1u}), QVariant(5)};
        const QVariantList got = Computer::chargeFrom(rows);
        QCOMPARE(got.size(), 3);
        QCOMPARE(got[0].toMap().value("t").toDouble(), 1000000.0);
        QCOMPARE(got[2].toMap().value("level").toDouble(), 75.5);
        QVERIFY(got[2].toMap().value("charging").toBool() && !got[1].toMap().value("charging").toBool());
    }
};
QTEST_MAIN(TstComputer)
#include "tst_computer.moc"
