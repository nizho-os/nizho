// The panel's timer: what it asks of systemd (a stand-in here), what it says, and that it is found again.
#include "../countdown.h"
#include "../barchoice.h"
#include <QDateTime>
#include <QDir>
#include <QFile>
#include <QSignalSpy>
#include <QTemporaryDir>
#include <QTest>

class TstCountdown : public QObject
{
    Q_OBJECT
    QTemporaryDir dir;
    QString file;
    QStringList asked;
    QList<std::function<void(bool)>> answers;
    Countdown::Run stand() { return [this](const QStringList &c, std::function<void(bool)> done) { asked.append(c.join(QLatin1Char(' '))); answers.append(done); }; }
private slots:
    void init() { file = dir.path() + "/run/timer.json"; QFile::remove(file); asked.clear(); answers.clear(); }

    void one()
    {
        Countdown c(file, nullptr, stand());
        QVERIFY(!c.isRunning() && !c.isPaused() && c.length() == 1500 && c.left() == 0 && asked.isEmpty() && !QFile::exists(file));
        const qint64 before = QDateTime::currentSecsSinceEpoch();
        c.start(1500);
        QVERIFY(c.isRunning());
        QVERIFY(c.left() >= 1499 && c.left() <= 1500);
        QCOMPARE(asked.size(), 1);
        QVERIFY2(asked[0].startsWith("SYSTEMD-RUN --user --quiet --collect --unit=nizho-crest-timer-"), qPrintable(asked[0]));
        QVERIFY(asked[0].contains(QStringLiteral(" --on-calendar=@%1 ").arg(before + 1500)) || asked[0].contains(QStringLiteral(" --on-calendar=@%1 ").arg(before + 1501)));
        QVERIFY(asked[0].contains(" DONE 25 minutes "));
        const QString unit = asked[0].section("--unit=", 1).section(' ', 0, 0);

        c.pause();
        QVERIFY(c.isPaused() && !c.isRunning());
        QCOMPARE(asked.last(), "SYSTEMCTL --user --quiet stop " + unit + ".timer");
        const int rest = c.left();
        QTest::qWait(1100);
        QCOMPARE(c.left(), rest);         // it stands still

        c.resume();
        QVERIFY(c.isRunning() && c.length() == 1500 && c.left() >= rest - 1 && c.left() <= rest);
        const QString second = asked.last().section("--unit=", 1).section(' ', 0, 0);
        QVERIFY(second != unit);
        // another length while it runs: the new one is there before the old one goes
        c.start(300);
        QVERIFY(asked[asked.size() - 2].contains(" 5 minutes "));
        QCOMPARE(asked.last(), "SYSTEMCTL --user --quiet stop " + second + ".timer");
        c.stop();
        QVERIFY(!c.isRunning() && c.left() == 0 && c.length() == 300 && !QFile::exists(file));
        const int n = asked.size();
        c.stop(); c.pause(); c.resume(); c.start(0); c.start(-5); c.start(Countdown::MOST + 1);
        QCOMPARE(asked.size(), n);
    }
    void names_of_their_own()
    {
        // in one millisecond: with the same name, stopping the old one would stop the new one
        Countdown c(file, nullptr, stand());
        for (int i = 0; i < 50; ++i) c.start(300 + i);
        QStringList made;
        for (const QString &a : std::as_const(asked)) if (a.startsWith("SYSTEMD-RUN")) made.append(a.section("--unit=", 1).section(' ', 0, 0));
        QCOMPARE(made.size(), 50);
        QCOMPARE(made.removeDuplicates(), 0);
        QVERIFY(!asked.last().contains(made.last()));
    }
    void its_end()
    {
        Countdown c(file, nullptr, stand());
        c.start(1);
        QSignalSpy s(&c, &Countdown::changed);
        QTRY_VERIFY_WITH_TIMEOUT(!c.isRunning(), 1500);
        QCOMPARE(s.count(), 1);
        QCOMPARE(asked.size(), 1);        // nothing is stopped: the unit does its work
        QVERIFY(!QFile::exists(file) && !c.hasFailed());
    }
    void systemd_says_no()
    {
        Countdown c(file, nullptr, stand());
        c.start(300);
        c.start(900);
        answers[0](false);                // the first one: long replaced
        QVERIFY(c.isRunning());
        answers[1](false);
        QVERIFY(!c.isRunning() && c.hasFailed() && !QFile::exists(file));
        c.start(300);
        QVERIFY(c.isRunning() && !c.hasFailed());
        answers.last()(true);
        QVERIFY(c.isRunning());
    }
    void found_again()
    {
        double end;
        { Countdown c(file, nullptr, stand()); c.start(1500); end = c.end(); }
        QCOMPARE(asked.size(), 1);        // Crest going away ends nothing
        QCOMPARE(QFile::permissions(file) & QFile::Permissions(0x0777), QFile::Permissions(QFile::ReadUser | QFile::WriteUser));      // 0600
        {
            Countdown c(file, nullptr, stand());
            QVERIFY(c.isRunning() && c.end() == end && c.length() == 1500);
            QVERIFY2(asked.last().startsWith("SYSTEMCTL --user --quiet is-active nizho-crest-timer-"), qPrintable(asked.last()));
            answers.last()(true);
            QVERIFY(c.isRunning());
            c.pause();
        }
        {
            Countdown c(file, nullptr, stand());
            QVERIFY(c.isPaused() && c.left() > 1490);
            c.resume();
        }
        Countdown c(file, nullptr, stand());
        QVERIFY(c.isRunning());
        answers.last()(false);            // somebody ended the unit
        QVERIFY(!c.isRunning() && !QFile::exists(file));
    }
    void bad_files_data()
    {
        QTest::addColumn<QByteArray>("text");
        const QByteArray soon = QByteArray::number(QDateTime::currentMSecsSinceEpoch() + 60000);
        QTest::newRow("nothing") << QByteArray();
        QTest::newRow("no json") << QByteArray("{{{");
        QTest::newRow("over") << QByteArray(R"({"length":300,"end":1000,"unit":"nizho-crest-timer-1"})");
        QTest::newRow("too long") << QByteArray(R"({"length":999999,"left":999999})");
        QTest::newRow("another unit") << "{\"length\":300,\"end\":" + soon + ",\"unit\":\"plasma-kwin_wayland\"}";
        QTest::newRow("an option") << "{\"length\":300,\"end\":" + soon + ",\"unit\":\"--all\"}";
        QTest::newRow("ends after its length") << "{\"length\":30,\"end\":" + soon + ",\"unit\":\"nizho-crest-timer-1\"}";
        QTest::newRow("more left than its length") << QByteArray(R"({"length":300,"left":301})");
    }
    void bad_files()
    {
        QFETCH(QByteArray, text);
        QDir().mkpath(dir.path() + "/run");
        QFile f(file);
        QVERIFY(f.open(QIODevice::WriteOnly));
        f.write(text); f.close();
        Countdown c(file, nullptr, stand());
        QVERIFY(!c.isRunning() && !c.isPaused() && asked.isEmpty());
    }
    void the_real_way_to_start()
    {
        // The programs of this test build do not exist: the answer is a plain no, and nothing hangs.
        Countdown c(file);
        c.start(300);
        QTRY_VERIFY(c.hasFailed());
        QVERIFY(!c.isRunning());
    }
    // "Show top bar" after a choice made while the clock was ahead: the new one must be the newest.
    void aChoiceIsNumberedAboveEveryOneInTheFolder()
    {
        const qint64 now = 1700000000000;
        QCOMPARE(barNumber({}, now), now);
        QCOMPARE(barNumber({"all-1699999999999-hidden", "note"}, now), now);
        QCOMPARE(barNumber({"all-1700019800000-hidden", "screen-1700000000005-shown-DP-1"}, now), now + 19800001);
        QCOMPARE(barNumber({"screen-1700019800000-back-DP-1"}, now), now + 19800001);
        QCOMPARE(barNumber({"all-1700086400001-hidden", "all-99999999999999-hidden", "all-5-shown"}, now), now);
    }
};
QTEST_GUILESS_MAIN(TstCountdown)
#include "tst_countdown.moc"
