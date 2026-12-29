// The player of the edit window with the real nizho-convert, and with stand-ins that lie. No sound device is
// needed: without one it plays against a clock. Started by scripts/test-edit-window.py, which gives it a PATH with
// nizho-convert on it, a runtime folder of its own and CLIPS, a folder with talk.wav, clip.mp4 (red for three
// seconds, then blue), silent.mp4 and broken.mp4.
#include "../Player.h"

#include <QDir>
#include <QFile>
#include <QTemporaryDir>
#include <QTest>

class TestPlayer : public QObject
{
    Q_OBJECT

    QString clip(const char *name) const { return QDir(qEnvironmentVariable("CLIPS")).filePath(QLatin1String(name)); }

    static void setUp(Player &p, const QString &file, bool video)
    {
        p.setProperty("file", file);
        p.setProperty("video", video);
        p.setSize(QSizeF(200, 100));
    }

    static QColor middle(const Player &p) { return p.image().pixelColor(p.image().width() / 2, p.image().height() / 2); }

    // The names of what this test has started and what still runs, children of children too.
    static QStringList running()
    {
        QStringList found;
        const QStringList pids = QDir(QStringLiteral("/proc")).entryList({QStringLiteral("[0-9]*")}, QDir::Dirs);
        const QByteArray mark = "CLIPS=" + qgetenv("CLIPS");
        for (const QString &pid : pids) {
            if (pid.toLongLong() == QCoreApplication::applicationPid())
                continue;
            QFile env(QStringLiteral("/proc/%1/environ").arg(pid)), cmd(QStringLiteral("/proc/%1/cmdline").arg(pid));
            if (env.open(QIODevice::ReadOnly) && env.readAll().split('\0').contains(mark) && cmd.open(QIODevice::ReadOnly)) {
                const QByteArray line = cmd.readAll().replace('\0', ' ');
                if (line.contains("nizho-convert"))
                    found << QString::fromUtf8(line);
            }
        }
        return found;
    }

    // A program in nizho-convert's place, for one test.
    struct StandIn {
        QTemporaryDir dir;
        QByteArray path = qgetenv("PATH");
        explicit StandIn(const char *script)
        {
            QFile f(dir.filePath(QStringLiteral("nizho-convert")));
            if (f.open(QIODevice::WriteOnly))
                f.write(QByteArray("#!/usr/bin/env python3\nimport os, sys, time\nout = sys.stdout.buffer\n") + script);
            f.setPermissions(QFile::ReadOwner | QFile::WriteOwner | QFile::ExeOwner);
            qputenv("PATH", dir.path().toUtf8() + ":" + path);
        }
        ~StandIn() { qputenv("PATH", path); }
    };

private Q_SLOTS:
    void nothingIsStartedBeforePlay()
    {
        Player p;
        setUp(p, clip("clip.mp4"), true);
        QTest::qWait(200);
        QVERIFY(!p.playing());
        QCOMPARE(running(), QStringList());
    }

    void aPartOfASoundPlaysAndStopsAtItsEnd()
    {
        Player p;
        setUp(p, clip("talk.wav"), false);
        p.toggle(1, 2);
        QVERIFY(p.playing());
        QElapsedTimer t;
        QTRY_VERIFY_WITH_TIMEOUT(p.position() > 1.05, 5000);
        t.start();
        QTRY_VERIFY_WITH_TIMEOUT(!p.playing(), 5000);
        QVERIFY2(t.elapsed() > 700 && t.elapsed() < 1500, qPrintable(QString::number(t.elapsed())));   // in real time
        QCOMPARE(p.position(), 2.0);
        QCOMPARE(p.error(), QString());
        QVERIFY(!p.showing());
        // The next part starts at its own place, not where the last one ended.
        p.toggle(0, 1);
        QCOMPARE(p.position(), 0.0);
        QTRY_VERIFY_WITH_TIMEOUT(p.position() > 0.2 && p.position() < 1, 5000);
        QTRY_VERIFY_WITH_TIMEOUT(!p.playing(), 5000);
        QCOMPARE(p.position(), 1.0);
        QTRY_COMPARE_WITH_TIMEOUT(running(), QStringList(), 5000);
    }

    void theVideoShowsThePartAskedFor()
    {
        Player p;
        setUp(p, clip("clip.mp4"), true);
        p.toggle(1, 2);
        QTRY_VERIFY_WITH_TIMEOUT(p.showing(), 5000);
        QCOMPARE(p.image().size(), QSize(133, 100));   // 320 x 240 in 200 x 100
        QTRY_VERIFY_WITH_TIMEOUT(!p.playing(), 5000);
        QVERIFY2(middle(p).red() > 200 && middle(p).blue() < 60, qPrintable(middle(p).name()));
        p.toggle(2.5, 3.5);                            // across the change
        QTRY_VERIFY_WITH_TIMEOUT(p.position() > 3.2, 6000);
        QVERIFY2(middle(p).blue() > 200 && middle(p).red() < 60, qPrintable(middle(p).name()));
        QTRY_VERIFY_WITH_TIMEOUT(!p.playing(), 5000);
        QCOMPARE(p.position(), 3.5);
        QVERIFY(p.showing());                          // the last picture stays
        QCOMPARE(p.error(), QString());
    }

    void aVideoWithNoSoundPlaysToItsEnd()
    {
        Player p;
        setUp(p, clip("silent.mp4"), true);
        p.toggle(0, -1);
        QTRY_VERIFY_WITH_TIMEOUT(p.showing(), 5000);
        QTRY_VERIFY_WITH_TIMEOUT(!p.playing(), 6000);
        QVERIFY2(p.position() > 1.8 && p.position() < 2.3, qPrintable(QString::number(p.position())));
        QCOMPARE(p.error(), QString());
    }

    void aPartWithNoLengthPlaysNothing()
    {
        Player p;
        setUp(p, clip("talk.wav"), false);
        p.toggle(2, 2.01);
        QVERIFY(!p.playing());
    }

    void stoppingAndClosingLeaveNothingRunning()
    {
        {
            Player p;
            setUp(p, clip("clip.mp4"), true);
            p.toggle(0, -1);
            QTRY_VERIFY_WITH_TIMEOUT(p.showing(), 5000);
            p.toggle(0, -1);
            QVERIFY(!p.playing());
            QTRY_COMPARE_WITH_TIMEOUT(running(), QStringList(), 5000);
            for (int i = 0; i < 6; ++i)   // an impatient person
                p.toggle(0, -1);
            p.toggle(0, -1);
            QTRY_VERIFY_WITH_TIMEOUT(p.position() > 0.2, 5000);
        }                                 // the window closes while it plays
        QTRY_COMPARE_WITH_TIMEOUT(running(), QStringList(), 5000);
        QCOMPARE(QDir(qEnvironmentVariable("TMPDIR")).entryList({QStringLiteral("nizho-convert-*")}, QDir::Dirs), QStringList());
    }

    void aBrokenFileIsToldAndNotShown()
    {
        for (const char *name : {"broken.mp4", "gone.mp4"}) {
            Player p;
            setUp(p, clip(name), true);
            p.toggle(0, 2);
            QTRY_VERIFY_WITH_TIMEOUT(!p.playing(), 10000);
            QVERIFY2(!p.error().isEmpty() && !p.error().contains(QLatin1Char('/')), qPrintable(p.error()));
            QVERIFY(!p.showing());
        }
    }

    void aLieAboutTheSizeIsNotBelieved()
    {
        for (const char *lie : {"nizho-frames 9999 9999 25000\\n", "nizho-frames 0 5 25000\\n", "nizho-frames -5 5 25000\\n",
                                "nizho-frames 10 10 999999\\n", "nizho-frames 10 10\\n", "\\n", "x"}) {
            StandIn fake(QByteArray("if sys.argv[1] == '--play-frames':\n    out.write(b'" + QByteArray(lie) + "' + b'x' * 99999)\n").constData());
            Player p;
            setUp(p, clip("clip.mp4"), true);
            p.toggle(0, 2);
            QTRY_VERIFY_WITH_TIMEOUT(!p.playing(), 5000);
            QCOMPARE(p.error(), QStringLiteral("it could not be played"));
            QVERIFY(!p.showing());
        }
    }

    void aFloodIsReadOnlyAsFastAsItIsPlayed()
    {
        StandIn fake("if sys.argv[1] == '--play-frames':\n    out.write(b'nizho-frames 1280 720 25000\\n')\n"
                     "while True: out.write(b'x' * 1000000)\n");
        const auto memory = [] {
            QFile f(QStringLiteral("/proc/self/statm"));
            return f.open(QIODevice::ReadOnly) ? f.readAll().split(' ').value(1).toLongLong() * 4096 : 0;
        };
        const qint64 before = memory();
        Player p;
        setUp(p, clip("clip.mp4"), true);
        p.toggle(0, -1);
        QTRY_VERIFY_WITH_TIMEOUT(p.position() > 1.5, 8000);
        QVERIFY2(memory() - before < 60 << 20, qPrintable(QString::number((memory() - before) >> 20) + " MiB"));
        QVERIFY2(p.position() < 4, "the clock ran ahead");
        p.toggle(0, 0);
        QVERIFY(!p.playing());
    }

    void soundIsNotLeftWithoutAnEnd()
    {
        // The picture never comes; the sound does, and has an end.
        StandIn fake("if sys.argv[1] == '--play-sound':\n    out.write(b'\\0' * 192000)\n");
        Player p;
        setUp(p, clip("clip.mp4"), true);
        p.toggle(0, -1);
        QTRY_VERIFY_WITH_TIMEOUT(!p.playing(), 5000);
        QVERIFY(p.position() > 0.9 && p.position() < 1.2);
    }
};

QTEST_MAIN(TestPlayer)
#include "tst_player.moc"
