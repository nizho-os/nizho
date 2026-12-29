// The parts of media.cpp that judge what a player sends: text, picture addresses, picture files,
// how often and on which thread a picture is read, and what is given out while the screen is shared
// or nobody can tell whether it is.
// It never reaches a session bus: main() points the bus address at a socket that does not exist.
#include "../media.h"
#include <QDir>
#include <QFile>
#include <QImage>
#include <QJSEngine>
#include <QStandardPaths>
#include <QElapsedTimer>
#include <QTemporaryDir>
#include <QSignalSpy>
#include <QTest>
#include <QThread>
#include <QUrl>
#include <sys/stat.h>

class TestMedia : public QObject
{
    Q_OBJECT
    QTemporaryDir dir;   // under /tmp: a place a player may use
    QString write(const QString &name, const QByteArray &data)
    {
        const QString p = dir.filePath(name);
        QFile f(p);
        if (f.open(QIODevice::WriteOnly)) f.write(data);
        return p;
    }
    QString picture(const QString &name, int w, int h)
    {
        QImage img(w, h, QImage::Format_RGB32);
        img.fill(Qt::red);
        const QString p = dir.filePath(name);
        img.save(p);
        return p;
    }
    QString address(const QString &path) { return QUrl::fromLocalFile(path).toString(); }
    // privacy dots that are there, have a reading and report no screen capture
    static void dotsFine(Media &media) { media.testDots(true, true, QStringLiteral("ok"), QStringLiteral("[]")); }
    static QImage ask(MediaArt &art, const QString &id, const QSize &box)
    {
        QImage got;
        QThread *t = QThread::create([&] { QSize s; got = art.requestImage(id, &s, box); });   // as the image thread does
        t->start();
        t->wait();
        delete t;
        return got;
    }
private slots:
    void howManyDots()
    {
        const auto use = [](const char *kind) { return QStringLiteral("{\"kind\":\"%1\",\"name\":\"x\"}").arg(QLatin1String(kind)); };
        QCOMPARE(Media::kindsFrom(QStringLiteral("[]")), 0);
        QCOMPARE(Media::kindsFrom(QLatin1Char('[') + use("camera") + QLatin1Char(',') + use("camera") + QLatin1Char(']')), 1);
        QCOMPARE(Media::kindsFrom(QLatin1Char('[') + use("camera") + QLatin1Char(',') + use("microphone") + QLatin1Char(',') + use("screen") + QLatin1Char(']')), 3);
        for (const char *bad : {"", "not json", "{}", "[1,2]", "[{}]", "[{\"kind\":7}]"}) QCOMPARE(Media::kindsFrom(QLatin1String(bad)), 0);
        Media m;
        QSignalSpy moved(&m, &Media::dotsMoved);
        m.testDots(true, true, QStringLiteral("ok"), QLatin1Char('[') + use("microphone") + QLatin1Char(']'));
        QCOMPARE(m.captureKinds(), 1);
        QVERIFY(m.dotsInMiddle(QStringLiteral("Test-1")) && !m.dotsInMiddle(QStringLiteral("Test-2")));
        m.testDots(true, true, QStringLiteral("ok"), QStringLiteral("[]"));
        QVERIFY(!m.dotsInMiddle(QStringLiteral("Test-1")));
        QCOMPARE(moved.count(), 2);
        m.testDotsSignal({{QStringLiteral("Middle"), QStringList{QStringLiteral("Test-2")}}});
        QCOMPARE(m.captureKinds(), 0);   // a change of one property leaves the other
        QCOMPARE(moved.count(), 3);
    }
    void text()
    {
        // the marks plain_text in nizho-shell-common removes
        QCOMPARE(Media::clean(QStringLiteral("a\u061cb\u200ec\u200fd\u200be\ufefff")), QStringLiteral("abcdef"));
        QCOMPARE(Media::clean(QStringLiteral("a\nb\tc\u0007d")), QStringLiteral("a b c d"));
        QCOMPARE(Media::clean(QStringLiteral("x\u202egpj.exe\u2066y")), QStringLiteral("xgpj.exey"));
        QCOMPARE(Media::clean(QString(100000, QLatin1Char('a'))).size(), 200);
        const QString pairs = QStringLiteral("a") + QString::fromUcs4(U"\U0001F3B5").repeated(150);
        QVERIFY(!Media::clean(pairs).back().isHighSurrogate());
        const QString tamil = QStringLiteral("நிலா שלום مرحبا");
        QCOMPARE(Media::clean(tamil), tamil);
        QCOMPARE(Media::clean(QStringLiteral("   ")), QString());
        // Nothing that can be seen: a title of these is no title, and the player's name is shown.
        QCOMPARE(Media::clean(QStringLiteral("\u3164\u115f\u1160\uffa0\u2060\u2064\u00ad\ufffc\u2800\U000e0041\U000e007f")), QString());
        QCOMPARE(Media::clean(QStringLiteral("a\u2060b\u206ec\u00add\U000e0041e \U0001f3b5")), QStringLiteral("abcde \U0001f3b5"));
    }
    // a browser may give a live stream a length of years: no length then, and no line that would creep along
    void lengths()
    {
        const qint64 day = 24LL * 3600 * 1000000;
        QCOMPARE(Media::lengthOf(538000000), 538000000);
        QCOMPARE(Media::lengthOf(day), day);
        QCOMPARE(Media::lengthOf(day + 1), 0);
        QCOMPARE(Media::lengthOf(8640000000000LL), 0);
        QCOMPARE(Media::lengthOf(std::numeric_limits<qlonglong>::max()), 0);
        QCOMPARE(Media::lengthOf(0), 0);
        QCOMPARE(Media::lengthOf(-5), 0);
    }
    void addresses()
    {
        // telling a local file's address from the text alone: no file is touched
        const int before = MediaArt::fileWork;
        for (const char *bad : {"", "http://example.invalid/a.png", "https://example.invalid/a.png", "data:image/png;base64,AAAA",
                                "file://host/tmp/a.png", "/tmp/a.png", "smb://server/share/a.png"})
            QVERIFY2(MediaArt::localPath(QLatin1String(bad)).isEmpty(), bad);
        QCOMPARE(MediaArt::localPath(QStringLiteral("file:///tmp/a%20b.png")), QStringLiteral("/tmp/a b.png"));
        QCOMPARE(MediaArt::localPath(QStringLiteral("file://localhost/tmp/a.png")), QStringLiteral("/tmp/a.png"));
        QCOMPARE(int(MediaArt::fileWork), before);

        const QString ok = picture(QStringLiteral("a.png"), 4, 4);
        QCOMPARE(MediaArt::resolve(ok, {}), QFileInfo(ok).canonicalFilePath());
        for (const char *bad : {"", "tmp/a.png", "/etc/hostname", "/proc/self/environ", "/dev/zero", "/tmp/../etc/hostname", "/tmp/nothing-here.png"})
            QVERIFY2(MediaArt::resolve(QLatin1String(bad), {}).isEmpty(), bad);
        QCOMPARE(MediaArt::resolve(MediaArt::localPath(QStringLiteral("file:///tmp/%2e%2e/etc/hostname")), {}), QString());
        QVERIFY(QFile::link(QStringLiteral("/etc/hostname"), dir.filePath(QStringLiteral("link.png"))));
        QVERIFY(MediaArt::resolve(dir.filePath(QStringLiteral("link.png")), {}).isEmpty());
        // a link to a picture in an allowed place is followed, also a relative one and one through a linked folder
        QVERIFY(QFile::link(QStringLiteral("a.png"), dir.filePath(QStringLiteral("to-a.png"))));
        QVERIFY(QFile::link(dir.path(), dir.filePath(QStringLiteral("loop"))));
        QCOMPARE(MediaArt::resolve(dir.filePath(QStringLiteral("to-a.png")), {}), QFileInfo(ok).canonicalFilePath());
        QCOMPARE(MediaArt::resolve(dir.filePath(QStringLiteral("loop/loop/to-a.png")), {}), QFileInfo(ok).canonicalFilePath());
        QVERIFY(QFile::link(QStringLiteral("self.png"), dir.filePath(QStringLiteral("self.png"))));
        QVERIFY(MediaArt::resolve(dir.filePath(QStringLiteral("self.png")), {}).isEmpty());   // and it ends
    }
    // Nizho's Firefox names its cover by the path inside its sandbox; the file is in the saved profile.
    void coversOfTheSandboxedFirefox()
    {
        const QByteArray before = qgetenv("HOME");
        const QString home = dir.filePath(QStringLiteral("home"));
        qputenv("HOME", home.toUtf8());
        const QString kept = home + QStringLiteral("/.local/share/nizho/firefox-profile/firefox/firefox-mpris");
        const QString named = home + QStringLiteral("/.mozilla/firefox/firefox-mpris/");
        QVERIFY(QDir().mkpath(kept));
        QImage img(4, 4, QImage::Format_RGB32);
        img.fill(Qt::red);
        QVERIFY(img.save(kept + QStringLiteral("/2_0.png")));
        QVERIFY(img.save(home + QStringLiteral("/.local/share/nizho/firefox-profile/firefox/other.png")));
        QVERIFY(QFile::link(QStringLiteral("/etc/hostname"), kept + QStringLiteral("/link.png")));
        const QString found = MediaArt::resolve(named + QStringLiteral("2_0.png"), {});
        const QString want = QFileInfo(kept + QStringLiteral("/2_0.png")).canonicalFilePath();
        const QString gone = MediaArt::resolve(named + QStringLiteral("2_1.png"), {});
        const QString link = MediaArt::resolve(named + QStringLiteral("link.png"), {});
        const QString elsewhere = MediaArt::resolve(home + QStringLiteral("/.mozilla/firefox/other.png"), {});
        const QString refused = MediaArt::resolve(named + QStringLiteral("2_0.png"), {QFileInfo(home).canonicalFilePath() + QStringLiteral("/.local")});
        qputenv("HOME", before);
        QCOMPARE(found, want);
        QCOMPARE(gone, QString());
        QCOMPARE(link, QString());
        QCOMPARE(elsewhere, QString());   // only the folder Firefox keeps covers in
        QCOMPARE(refused, QString());
    }
    // Network and FUSE mounts are never read, and nothing below one is even asked about: a server that
    // no longer answers would hold the thread for minutes.
    void networkMounts()
    {
        const QByteArray info =
            "36 35 98:0 / / rw,relatime shared:1 - ext4 /dev/a rw\n"
            "40 36 0:50 / /run/user/1000/kio-fuse-AbCdEf rw,nosuid - fuse.kio-fuse kio-fuse rw\n"
            "41 36 0:51 / /mnt/my\\040share rw - cifs //server/x rw\n"
            "42 36 0:52 / /data rw - autofs systemd-1 rw\n"
            "43 42 8:1 / /data rw - ext4 /dev/b rw\n"
            "44 36 0:53 / /net rw - autofs auto.net rw\n"
            "45 36 0:54 / /home/u/nfs rw shared:9 master:2 - nfs4 server:/x rw\n"
            "46 36 0:55 / /run/user/1000/doc rw - fuse.portal portal rw\n"
            "broken line\n";
        QStringList got = MediaArt::refusedMounts(info);
        got.sort();
        QCOMPARE(got, QStringList({QStringLiteral("/home/u/nfs"), QStringLiteral("/mnt/my share"), QStringLiteral("/net"),
                                   QStringLiteral("/run/user/1000/doc"), QStringLiteral("/run/user/1000/kio-fuse-AbCdEf")}));

        // a folder that stands for a share
        const QString share = dir.filePath(QStringLiteral("share"));
        QVERIFY(QDir().mkpath(share));
        const QString inside = picture(QStringLiteral("share/a.png"), 4, 4);
        QVERIFY(QFile::link(inside, dir.filePath(QStringLiteral("cover.png"))));
        QVERIFY(QFile::link(share, dir.filePath(QStringLiteral("folder"))));
        QVERIFY(!MediaArt::resolve(inside, {}).isEmpty());
        QVERIFY(!MediaArt::resolve(dir.filePath(QStringLiteral("cover.png")), {}).isEmpty());
        const QStringList refused{QFileInfo(share).canonicalFilePath()};
        QVERIFY(MediaArt::resolve(inside, refused).isEmpty());
        QVERIFY(MediaArt::resolve(dir.filePath(QStringLiteral("cover.png")), refused).isEmpty());        // through a link
        QVERIFY(MediaArt::resolve(dir.filePath(QStringLiteral("folder/a.png")), refused).isEmpty());     // through a linked folder
        QVERIFY(MediaArt::resolve(dir.filePath(QStringLiteral("share/../share/a.png")), refused).isEmpty());

        // where network folders, GVfs and the document portal live under the runtime folder, mounted or not
        const QString runtime = QStandardPaths::writableLocation(QStandardPaths::RuntimeLocation);
        QVERIFY(runtime.startsWith(QDir::tempPath()));
        for (const char *sub : {"doc/by-app/x", "gvfs/smb-share", "kio-fuse-QwErTy/smb/server"}) {
            QVERIFY(QDir().mkpath(runtime + QLatin1Char('/') + QLatin1String(sub)));
            QImage img(4, 4, QImage::Format_RGB32);
            const QString file = runtime + QLatin1Char('/') + QLatin1String(sub) + QStringLiteral("/a.png");
            QVERIFY(img.save(file));
            QVERIFY2(MediaArt::resolve(file, {}).isEmpty(), sub);
        }
        QImage img(4, 4, QImage::Format_RGB32);
        QVERIFY(img.save(runtime + QStringLiteral("/cover.png")));
        QVERIFY(!MediaArt::resolve(runtime + QStringLiteral("/cover.png"), {}).isEmpty());
    }
    // The address goes to the picture provider as text. Paths are followed and files read only when
    // the image thread asks, once for each picture.
    void pathsAreFollowedOnTheImageThreadOnly()
    {
        const QString file = picture(QStringLiteral("thread.png"), 200, 200);
        MediaArt art;
        int reads = 0;
        art.onRead = [&](bool, QSize, double) { ++reads; };
        int before = MediaArt::fileWork;
        art.set(address(file), 1);
        QCOMPARE(int(MediaArt::fileWork), before);
        QCOMPARE(ask(art, QStringLiteral("1"), QSize(22, 22)).size(), QSize(22, 22));
        QCOMPARE(int(MediaArt::fileWork), before + 1);
        QCOMPARE(ask(art, QStringLiteral("1"), QSize(22, 22)).size(), QSize(22, 22));   // the tab on a second screen
        QCOMPARE(int(MediaArt::fileWork), before + 1);
        QCOMPARE(ask(art, QStringLiteral("0"), QSize(22, 22)).size(), QSize(1, 1));     // a picture no longer current
        QCOMPARE(reads, 1);

        Media media;
        dotsFine(media);
        before = MediaArt::fileWork;
        media.testShow(QStringLiteral("t"), QStringLiteral("a"), address(file));
        QVERIFY(!media.art().isEmpty());
        media.testShow(QStringLiteral("t"), QStringLiteral("a"), QStringLiteral("file:///etc/hostname"));
        media.testShow(QStringLiteral("t"), QStringLiteral("a"), QStringLiteral("http://example.invalid/a.png"));
        QVERIFY(media.art().isEmpty());
        QCOMPARE(int(MediaArt::fileWork), before);
    }
    // One new picture a second, however fast a player changes it.
    void oneNewPictureASecond()
    {
        const QString a = picture(QStringLiteral("one.png"), 300, 300), b = picture(QStringLiteral("two.png"), 300, 300);
        MediaArt art;
        art.set(address(a), 1);
        QCOMPARE(ask(art, QStringLiteral("1"), QSize(50, 50)).size(), QSize(50, 50));
        QElapsedTimer t;
        t.start();
        art.set(address(b), 2);
        QCOMPARE(ask(art, QStringLiteral("2"), QSize(50, 50)).size(), QSize(50, 50));
        QVERIFY2(t.elapsed() >= 900, qPrintable(QString::number(t.elapsed())));

        Media media;
        dotsFine(media);
        media.testShow(QStringLiteral("1"), QString(), address(a));
        const QString first = media.art();
        QVERIFY(!first.isEmpty());
        int changes = 0;
        connect(&media, &Media::changed, this, [&] { if (!media.art().isEmpty() && media.art() != first) ++changes; });
        t.start();
        for (int i = 0; i < 200; ++i) media.testShow(QString::number(i), QString(), address(i % 2 ? a : b));
        QVERIFY(media.art().isEmpty());   // not the old picture under a new title
        QCOMPARE(changes, 0);
        QTRY_VERIFY_WITH_TIMEOUT(!media.art().isEmpty() && media.art() != first, 1500);
        QVERIFY2(t.elapsed() >= 900, qPrintable(QString::number(t.elapsed())));
    }
    // Nothing that names the track or the player leaves the service while the screen is recorded or
    // shared, and none while nobody can tell: not known counts as shared.
    void nothingIsGivenOutWhileSharedOrNotKnown()
    {
        QVERIFY(!Media::sharedFrom(QStringLiteral("[]")));
        QVERIFY(!Media::sharedFrom(QStringLiteral("[{\"kind\":\"microphone\",\"name\":\"x\"},{\"kind\":\"camera\",\"name\":\"y\"}]")));
        QVERIFY(Media::sharedFrom(QStringLiteral("[{\"kind\":\"microphone\"},{\"kind\":\"screen\",\"name\":\"OBS\",\"source\":\"portal\"}]")));
        // what cannot be read counts as shared
        for (const char *odd : {"", "{}", "null", "[1]", "[{\"kind\":\"screen\"", "not json"})
            QVERIFY2(Media::sharedFrom(QLatin1String(odd)), odd);
        QVERIFY(Media::sharedFrom(QStringLiteral("[") + QString(300000, QLatin1Char(' ')) + QStringLiteral("]")));

        // the rule: shown only with dots that are there, have answered, say "ok" and report no capture
        const QString ok = QStringLiteral("ok");
        QCOMPARE(Media::whyHidden(true, true, ok, false), QString());
        QCOMPARE(Media::whyHidden(true, true, ok, true), QStringLiteral("shared"));
        QCOMPARE(Media::whyHidden(false, true, ok, false), QStringLiteral("off"));      // no owner of the name
        QCOMPARE(Media::whyHidden(true, false, ok, false), QStringLiteral("unread"));   // no answer
        QCOMPARE(Media::whyHidden(true, true, QStringLiteral("unknown"), false), QStringLiteral("unread"));   // PipeWire could not be read
        QCOMPARE(Media::whyHidden(true, true, QString(), false), QStringLiteral("unread"));

        // The cases the quick settings are tested with, so the two can't come apart.
        QFile table(QFINDTESTDATA("../../../scripts/qml/titles-hidden-cases.js"));
        QVERIFY(table.open(QIODevice::ReadOnly));
        const QVariantList cases = QJSEngine().evaluate(QString::fromUtf8(table.readAll()).remove(QStringLiteral(".pragma library")) + QStringLiteral(";CASES")).toVariant().toList();
        QVERIFY(cases.size() > 10);
        for (const QVariant &v : cases) {
            const QVariantMap c = v.toMap();
            const QString state = c.value(QStringLiteral("state")).toString(), list = c.value(QStringLiteral("captures")).toString();
            QCOMPARE(Media::whyHidden(c.value(QStringLiteral("there")).toBool(), !state.isEmpty(), state, Media::sharedFrom(list)),
                     c.value(QStringLiteral("why")).toString());
        }

        const QString file = picture(QStringLiteral("secret.png"), 100, 100);
        Media media;
        auto nothingNamed = [&](const char *why) {
            QVERIFY(media.hidden());
            QCOMPARE(media.hiddenWhy(), QLatin1String(why));
            QCOMPARE(media.title(), QString());
            QCOMPARE(media.artist(), QString());
            QCOMPARE(media.art(), QString());
            QCOMPARE(media.icon(), QString());
            const QVariantList players = media.players();
            QCOMPARE(players.size(), 1);
            QCOMPARE(players[0].toMap().value(QStringLiteral("name")).toString(), QString());
            QVERIFY(media.available() && media.playing());   // play and pause still work
        };
        // before the dots have said anything (sign-in, dots switched off): nothing, from the first moment
        media.testShow(QStringLiteral("Secret title"), QStringLiteral("Secret artist"), address(file));
        nothingNamed("off");
        media.testDots(true, false, QString(), QStringLiteral("[]"));
        nothingNamed("unread");
        media.testDots(true, true, QStringLiteral("unknown"), QStringLiteral("[]"));
        nothingNamed("unread");

        int told = 0;
        connect(&media, &Media::changed, this, [&] { ++told; });
        dotsFine(media);
        QVERIFY(told > 0);
        QVERIFY(!media.hidden());
        QCOMPARE(media.hiddenWhy(), QString());
        QCOMPARE(media.title(), QStringLiteral("Secret title"));
        QCOMPARE(media.artist(), QStringLiteral("Secret artist"));
        QCOMPARE(media.players()[0].toMap().value(QStringLiteral("name")).toString(), QStringLiteral("test"));
        const QString shown = media.art();
        QVERIFY(!shown.isEmpty());

        media.testDots(true, true, ok, QStringLiteral("[{\"kind\":\"screen\",\"name\":\"OBS\"}]"));
        nothingNamed("shared");
        // an item that still holds the old address gets nothing
        QCOMPARE(ask(*media.artProvider(), shown.section(QLatin1Char('/'), -1), QSize(100, 100)).size(), QSize(1, 1));
        media.testShow(QStringLiteral("Another secret"), QStringLiteral("x"), address(file));   // a new track while shared
        nothingNamed("shared");
        // the dots crash during the share: their name goes, and still nothing is named
        media.testDots(false, false, QString(), QStringLiteral("[]"));
        nothingNamed("off");

        media.testCalm(50);
        dotsFine(media);
        QTRY_COMPARE(media.title(), QStringLiteral("Another secret"));
        QTRY_VERIFY_WITH_TIMEOUT(!media.art().isEmpty(), 1500);
    }
    // The question "share your screen" records the screen for its previews and ends before the share
    // itself is seen. In between nothing is named; seen in a VM on 25 December 2026, for 1.9 seconds.
    void nothingIsNamedBetweenTheQuestionAndTheShare()
    {
        const QString screen = QStringLiteral("[{\"kind\":\"screen\"}]");
        Media media;
        media.testCalm(300);
        media.testShow(QStringLiteral("Secret title"), QStringLiteral("Secret artist"), QString());
        dotsFine(media);
        QVERIFY(!media.hidden());   // no share seen: nothing to wait for
        int named = 0;
        media.testDots(true, true, QStringLiteral("ok"), screen);   // the question is open
        connect(&media, &Media::changed, this, [&] { if (!media.hidden() || !media.title().isEmpty()) ++named; });
        dotsFine(media);                                            // it was answered
        QCOMPARE(media.hiddenWhy(), QStringLiteral("shared"));
        QTest::qWait(150);
        media.testDots(true, true, QStringLiteral("ok"), screen);   // the share is seen
        QTest::qWait(400);                                          // the wait from before must not end it
        QCOMPARE(media.hiddenWhy(), QStringLiteral("shared"));
        dotsFine(media);
        media.testDots(false, false, QString(), QStringLiteral("[]"));   // the dots go, for longer than the wait
        QTest::qWait(400);
        dotsFine(media);
        QCOMPARE(media.hiddenWhy(), QStringLiteral("shared"));
        QCOMPARE(named, 0);
        QTRY_VERIFY(!media.hidden());
        QCOMPARE(media.title(), QStringLiteral("Secret title"));
    }
    // The dots send State first and the list after it. Dots that come back to "ok" during a share
    // must not name the track between the two messages: a changed State alone is not an answer.
    void aChangedStateAloneNamesNothing()
    {
        Media media;
        media.testShow(QStringLiteral("Secret title"), QStringLiteral("Secret artist"), QString());
        media.testDots(true, true, QStringLiteral("unknown"), QStringLiteral("[]"));   // no reading, empty list
        QCOMPARE(media.hiddenWhy(), QStringLiteral("unread"));
        int named = 0;
        connect(&media, &Media::changed, this, [&] { if (!media.hidden() || !media.title().isEmpty()) ++named; });
        media.testDotsSignal({{QStringLiteral("State"), QStringLiteral("ok")}});
        QVERIFY(media.hidden());
        QCOMPARE(media.title(), QString());
        media.testDotsSignal({{QStringLiteral("Captures"), QStringLiteral("[{\"kind\":\"screen\"}]")}});
        QVERIFY(media.hidden());
        QCOMPARE(named, 0);
        // the same State again is no change: an answer that was given still counts
        media.testCalm(20);
        dotsFine(media);
        QTRY_VERIFY(!media.hidden());
        media.testDotsSignal({{QStringLiteral("State"), QStringLiteral("ok")}});
        QVERIFY(!media.hidden());
        media.testDotsSignal({{QStringLiteral("Captures"), QStringLiteral("[{\"kind\":\"screen\"}]")}});
        QCOMPARE(media.hiddenWhy(), QStringLiteral("shared"));
    }
    void times()
    {
        const qint64 day = 24LL * 3600 * 1000000;
        QCOMPARE(Media::time(-5), 0);
        QCOMPARE(Media::time(538000000), 538000000);
        QCOMPARE(Media::time(std::numeric_limits<qlonglong>::max()), 100 * day);
        QCOMPARE(Media::time(std::numeric_limits<qlonglong>::min()), 0);
    }
    void icons()
    {
        qputenv("XDG_DATA_HOME", dir.path().toUtf8());
        qputenv("XDG_DATA_DIRS", dir.path().toUtf8());   // not the build computer's own firefox.desktop
        QDir(dir.path()).mkpath(QStringLiteral("applications"));
        write(QStringLiteral("applications/a.desktop"), "[Desktop Entry]\nIcon=my-icon\n[Other]\nIcon=no\n");
        write(QStringLiteral("applications/b.desktop"), "[Desktop Entry]\nIcon=/etc/hostname\n");
        QCOMPARE(Media::iconName(QStringLiteral("a")), QStringLiteral("my-icon"));
        QCOMPARE(Media::iconName(QStringLiteral("b")), QString());
        QCOMPARE(Media::iconName(QStringLiteral("../a")), QString());
        QCOMPARE(Media::iconName(QStringLiteral("/etc/passwd")), QString());
        QCOMPARE(Media::iconName(QString()), QString());
        // Firefox says "firefox"; the image's desktop file is org.mozilla.firefox.desktop
        write(QStringLiteral("applications/org.mozilla.firefox.desktop"), "[Desktop Entry]\nIcon=firefox-long\n");
        QCOMPARE(Media::iconName(QStringLiteral("firefox")), QStringLiteral("firefox-long"));
        write(QStringLiteral("applications/firefox.desktop"), "[Desktop Entry]\nIcon=firefox-short\n");
        QCOMPARE(Media::iconName(QStringLiteral("firefox")), QStringLiteral("firefox-short"));
    }
    void appNames()
    {
        qputenv("XDG_DATA_HOME", dir.path().toUtf8());
        qputenv("XDG_DATA_DIRS", dir.path().toUtf8());
        QDir(dir.path()).mkpath(QStringLiteral("applications"));
        write(QStringLiteral("applications/n.desktop"), "[Other]\nName=no\n[Desktop Entry]\nGenericName=no\nName[ta]=no\nName= My\tApp \n[More]\nName=no\n");
        write(QStringLiteral("applications/none.desktop"), "[Desktop Entry]\nIcon=a\n");
        QCOMPARE(Media::appName(QStringLiteral("n")), QStringLiteral("My App"));
        QCOMPARE(Media::appName(QStringLiteral("none")), QString());
        QCOMPARE(Media::appName(QStringLiteral("missing")), QString());
        QCOMPARE(Media::appName(QStringLiteral("../applications/n")), QString());
        QCOMPARE(Media::appName(dir.path() + QStringLiteral("/applications/n")), QString());
        QCOMPARE(Media::appName(QString()), QString());
        // the image's own file, and the name Firefox gives there
        QFile ours(QFINDTESTDATA("../../../system/org.mozilla.firefox.desktop"));
        QVERIFY(ours.open(QIODevice::ReadOnly));
        write(QStringLiteral("applications/org.mozilla.firefox.desktop"), ours.readAll());
        QCOMPARE(Media::appName(QStringLiteral("org.mozilla.firefox")), QStringLiteral("Firefox"));
        // the installed app's name goes first; a player without an installed app keeps its own
        Media media;
        media.testShow(QString(), QString(), QString());
        dotsFine(media);
        MediaPlayer *p = media.findChild<MediaPlayer *>();
        auto shown = [&] { return media.players()[0].toMap().value(QStringLiteral("name")).toString() + QLatin1Char('|') + media.title(); };
        p->identity = QStringLiteral("Mozilla org.mozilla.firefox");
        p->setEntry(QStringLiteral("missing"));
        QCOMPARE(shown(), QStringLiteral("Mozilla org.mozilla.firefox|Mozilla org.mozilla.firefox"));
        p->setEntry(QStringLiteral("org.mozilla.firefox"));
        QCOMPARE(shown(), QStringLiteral("Firefox|Firefox"));
        QCOMPARE(p->desktopEntry, QStringLiteral("org.mozilla.firefox"));   // the icon still goes by it
        media.testDots(false, false, QString(), QString());
        QCOMPARE(shown(), QStringLiteral("|"));
    }
    void pictures()
    {
        const QSize box(404, 284);
        QCOMPARE(MediaArt::load(picture(QStringLiteral("big.png"), 2000, 2000), box).size(), QSize(404, 404));
        // the tile at 300 % is 1212 x 852: the largest picture taken fills it, a larger one is refused
        QCOMPARE(MediaArt::load(picture(QStringLiteral("largest.png"), 3000, 3000), QSize(1212, 852)).size(), QSize(1212, 1212));
        QVERIFY(MediaArt::load(picture(QStringLiteral("over.png"), 3001, 10), box).isNull());
        QVERIFY(MediaArt::load(picture(QStringLiteral("tall.jpg"), 10, 3001), box).isNull());
        QCOMPARE(MediaArt::load(picture(QStringLiteral("small.jpg"), 40, 40), box).size(), QSize(40, 40));
        QVERIFY(MediaArt::load(picture(QStringLiteral("wide.png"), 7000, 10), box).isNull());
        QVERIFY(MediaArt::load(write(QStringLiteral("a.svg"), "<svg xmlns='http://www.w3.org/2000/svg' width='9' height='9'/>"), box).isNull());
        QVERIFY(MediaArt::load(write(QStringLiteral("svg.png"), "<svg/>"), box).isNull());
        QVERIFY(MediaArt::load(write(QStringLiteral("broken.png"), "\x89PNG\r\n\x1a\nxxxx"), box).isNull());
        QVERIFY(MediaArt::load(write(QStringLiteral("heavy.jpg"), QByteArray("\xff\xd8\xff") + QByteArray(9 << 20, 'x')), box).isNull());
        const QString pipe = dir.filePath(QStringLiteral("pipe.png"));
        QCOMPARE(::mkfifo(QFile::encodeName(pipe).constData(), 0600), 0);
        QVERIFY(MediaArt::load(pipe, box).isNull());   // and it returns at once
        QVERIFY(MediaArt::load(dir.path(), box).isNull());
    }
    // what the dots remember: only what can be read, names only when nothing is shared
    void whatWasUsed()
    {
        const QString text = QStringLiteral(R"({"since":1000,"unchecked":[[1100,1200],[1900,0],"x",[5]],"uses":[
            {"kind":"microphone","name":"Fire<b>fox</b>\nx","source":"app","path":null,"app_id":"../evil","from":1300,"to":1400},
            {"kind":"camera","name":"","source":"portal","path":null,"app_id":"org.gnome.Cheese","from":1500,"to":0},
            {"kind":"keyboard","name":"x","from":1500,"to":0},{"kind":"screen","name":"x","from":1500,"to":1400},{"kind":"screen","from":"soon"},7]})");
        const QVariantMap m = Media::usesFrom(text, true);
        QCOMPARE(m.value("since").toDouble(), 1000.0);
        const QVariantList uses = m.value("uses").toList(), gaps = m.value("unchecked").toList();
        QCOMPARE(uses.size(), 2);
        QCOMPARE(uses[0].toMap().value("name").toString(), Media::clean("Fire<b>fox</b>\nx"));
        QVERIFY(uses[0].toMap().value("own").toBool() && uses[0].toMap().value("icon").toString().isEmpty());
        QCOMPARE(uses[1].toMap().value("name").toString(), QStringLiteral("org.gnome.Cheese"));
        QCOMPARE(uses[1].toMap().value("to").toDouble(), 0.0);
        QCOMPARE(gaps.size(), 2);
        for (const QVariant &u : Media::usesFrom(text, false).value("uses").toList())
            QVERIFY(u.toMap().value("name").toString().isEmpty() && u.toMap().value("icon").toString().isEmpty() && !u.toMap().value("own").toBool());
        for (const char *odd : {"", "[]", "{", R"({"since":0,"uses":[]})", R"({"since":-4})", R"({"since":"x"})"}) QVERIFY(Media::usesFrom(odd, true).isEmpty());
        QVERIFY(Media::usesFrom(QString(600 << 10, ' ') + text, true).isEmpty());
    }
    // The switch holds eight; a player beyond that is heard all the same, and the one that plays is in it.
    void manyPlayers()
    {
        Media media;
        dotsFine(media);
        const auto named = [&] {
            QStringList out;
            for (const QVariant &v : media.players()) out << v.toMap().value(QStringLiteral("name")).toString() + (v.toMap().value(QStringLiteral("current")).toBool() ? "*" : "");
            return out.join(QLatin1Char(' '));
        };
        for (int i = 1; i <= 9; ++i) media.testPlayer(QStringLiteral("p%1").arg(i), QStringLiteral("Paused"));
        media.testPlayer(QStringLiteral("p9"), QStringLiteral("Playing"));
        QVERIFY(media.playing());
        QCOMPARE(media.players().size(), 8);
        QVERIFY2(named().contains(QStringLiteral("p9*")), qPrintable(named()));
        // one that was there first and starts later takes over, and the one that played before stays near
        media.testPlayer(QStringLiteral("p9"), QStringLiteral("Paused"));
        media.testPlayer(QStringLiteral("p8"), QStringLiteral("Playing"));
        QVERIFY2(named().contains(QStringLiteral("p8*")) && named().contains(QStringLiteral("p9")), qPrintable(named()));
        // all of them playing: still eight, with the one shown
        for (int i = 1; i <= 12; ++i) media.testPlayer(QStringLiteral("p%1").arg(i), QStringLiteral("Playing"));
        QCOMPARE(media.players().size(), 8);
        QVERIFY2(named().contains(QStringLiteral("p12*")), qPrintable(named()));
        // the chosen one stays in the switch, however long ago it began
        media.select(QStringLiteral("org.mpris.MediaPlayer2.p1"));
        QVERIFY2(named().contains(QStringLiteral("p1*")), qPrintable(named()));
        // and a flood of names is not all kept
        for (int i = 0; i < 200; ++i) media.testPlayer(QStringLiteral("x%1").arg(i), QStringLiteral("Playing"));
        QVERIFY(media.findChildren<MediaPlayer *>().size() <= 64);
        QCOMPARE(media.players().size(), 8);
    }

    void whatWasUsedIsHeard()
    {
        Media media;
        QVERIFY(media.uses().isEmpty());
        QSignalSpy s(&media, &Media::usesChanged);
        media.testDotsSignal({{QStringLiteral("History"), QStringLiteral(R"({"since":5,"uses":[{"kind":"camera","name":"Cam","from":6,"to":7}],"unchecked":[]})")}});
        QCOMPARE(s.count(), 1);
        QCOMPARE(media.uses().value("uses").toList().value(0).toMap().value("name").toString(), QString());   // the dots have not said "ok"
        dotsFine(media);
        const QVariantMap told{{QStringLiteral("History"), QStringLiteral(R"({"since":5,"uses":[{"kind":"camera","name":"Cam","from":6,"to":7}],"unchecked":[]})")}};
        media.testDotsSignal(told);
        QCOMPARE(media.uses().value("uses").toList().value(0).toMap().value("name").toString(), QStringLiteral("Cam"));
        const int before = s.count();
        media.testDotsSignal({{QStringLiteral("Captures"), QStringLiteral(R"([{"kind":"screen"}])")}});
        QVERIFY(s.count() > before);
        QCOMPARE(media.uses().value("uses").toList().value(0).toMap().value("name").toString(), QString());
    }
};

int main(int argc, char **argv)
{
    // no bus of the person's is ever reached from here, and the runtime folder is the test's own
    qputenv("DBUS_SESSION_BUS_ADDRESS", "unix:path=/nonexistent/crest-test-bus");
    QTemporaryDir runtime;
    QFile::setPermissions(runtime.path(), QFile::ReadOwner | QFile::WriteOwner | QFile::ExeOwner);
    qputenv("XDG_RUNTIME_DIR", runtime.path().toUtf8());
    QCoreApplication app(argc, argv);
    TestMedia test;
    return QTest::qExec(&test, argc, argv);
}
#include "tst_media.moc"
