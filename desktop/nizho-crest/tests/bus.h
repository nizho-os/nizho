// A session bus of the test's own, in a new folder. The real one is never used: its address is
// replaced before anything asks for it.
#pragma once
#include <QFile>
#include <QProcess>
#include <QProcessEnvironment>
#include <QString>

class TestBus
{
public:
    explicit TestBus(const QString &dir)
    {
        qputenv("DBUS_SESSION_BUS_ADDRESS", "unix:path=/nonexistent/crest-test");
        const QString conf = dir + QStringLiteral("/bus.conf");
        QFile f(conf);
        if (!f.open(QIODevice::WriteOnly)) return;
        f.write("<busconfig><type>session</type><listen>unix:dir=" + dir.toUtf8() + "</listen><auth>EXTERNAL</auth>"
                "<policy context=\"default\"><allow send_destination=\"*\" eavesdrop=\"true\"/><allow eavesdrop=\"true\"/><allow own=\"*\"/></policy></busconfig>");
        f.close();
        QProcessEnvironment e;
        e.insert(QStringLiteral("PATH"), QStringLiteral("/usr/bin"));
        e.insert(QStringLiteral("XDG_RUNTIME_DIR"), dir);
        p.setProcessEnvironment(e);
        p.start(QStringLiteral("/usr/bin/dbus-daemon"), {QStringLiteral("--config-file=") + conf, QStringLiteral("--print-address"), QStringLiteral("--nofork")});
        if (!p.waitForReadyRead(5000)) return;
        const QByteArray address = p.readLine().trimmed();
        if (!address.contains(dir.toUtf8())) return;
        qputenv("DBUS_SESSION_BUS_ADDRESS", address);
        up = true;
    }
    ~TestBus() { p.terminate(); p.waitForFinished(2000); }
    bool up = false;
private:
    QProcess p;
};
