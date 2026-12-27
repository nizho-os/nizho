// The Clipboard page's data, against a history made the way Klipper 6.8.4 makes it (the statements are
// from its historymodel.cpp and updateclipboardjob.cpp) by another process that keeps it open.
#include "../clips.h"
#include "bus.h"
#include <QBuffer>
#include <QClipboard>
#include <QCryptographicHash>
#include <QDBusConnection>
#include <QDBusMessage>
#include <QDir>
#include <QDirIterator>
#include <QFileInfo>
#include <QGuiApplication>
#include <QMimeData>
#include <QSignalSpy>
#include <QSqlDatabase>
#include <QSqlError>
#include <QSqlQuery>
#include <QTemporaryDir>
#include <QTest>
#include <QWindow>
#include <csignal>
#include <sys/stat.h>

static const char SCHEMA[][400] = {
    "PRAGMA journal_mode=WAL",
    "CREATE TABLE IF NOT EXISTS main (uuid char(40) PRIMARY KEY, added_time REAL NOT NULL CHECK (added_time > 0), last_used_time REAL CHECK (last_used_time > 0), mimetypes TEXT NOT NULL, text NTEXT, starred BOOLEAN)",
    "CREATE TABLE IF NOT EXISTS aux (uuid char(40) NOT NULL, mimetype TEXT NOT NULL, data_uuid char(40) NOT NULL, PRIMARY KEY (uuid, mimetype))",
    "CREATE TABLE IF NOT EXISTS version (db_version INT NOT NULL)"};

// the other process: runs each line it is given as a statement
static int klipper(const char *folder)
{
    setvbuf(stdout, nullptr, _IONBF, 0);
    QDir().mkpath(QString::fromUtf8(folder) + QStringLiteral("/data"));
    QSqlDatabase db = QSqlDatabase::addDatabase(QStringLiteral("QSQLITE"));
    db.setDatabaseName(QString::fromUtf8(folder) + QStringLiteral("/history3.sqlite"));
    QFile in, out;
    if (!db.open() || !in.open(stdin, QIODevice::ReadOnly) || !out.open(stdout, QIODevice::WriteOnly | QIODevice::Unbuffered)) return 1;
    QSqlQuery q(db);
    for (const char *s : SCHEMA) if (!q.exec(QString::fromUtf8(s))) return 2;
    out.write("ready\n");
    for (QByteArray line = in.readLine(); !line.isEmpty(); line = in.readLine())
        out.write(q.exec(QString::fromUtf8(line.trimmed())) ? "ok\n" : "bad " + q.lastError().text().toUtf8() + '\n');
    return 0;
}

static QByteArray hash(const QByteArray &d) { return QCryptographicHash::hash(d, QCryptographicHash::Sha1).toHex(); }
static int g_leaks = 0;
static QtMessageHandler g_before = nullptr;
static const char SECRET[] = "correct-horse-battery";

class TestClips : public QObject
{
    Q_OBJECT
    QProcess other;
    double clock = 1.7e9;
    void tell(const QString &sql)
    {
        QVERIFY(!sql.contains(QLatin1Char('\n')));
        other.write(sql.toUtf8() + '\n');
        QVERIFY(other.waitForReadyRead(5000));
        const QByteArray a = other.readLine();
        QVERIFY2(a == "ok\n", a.constData());
    }
    static QString q(QString s) { return QLatin1Char('\'') + s.replace(QLatin1Char('\''), QLatin1String("''")).replace(QLatin1Char('\n'), QLatin1String("'||char(10)||'")) + QLatin1Char('\''); }
    // copies something: formats and their data, as Klipper would keep it
    QString copy(const QString &text, const QList<std::pair<QString, QByteArray>> &formats, bool files = true)
    {
        QByteArray all = text.toUtf8();
        QStringList names;
        for (const auto &[name, data] : formats) { all += data; names << name; }
        const QString id = QString::fromLatin1(hash(all));
        ++clock;
        tell(QStringLiteral("INSERT INTO main (uuid, added_time, last_used_time, mimetypes, text, starred) VALUES (%1, %2, %2, %3, %4, 0)")
             .arg(q(id)).arg(clock, 0, 'f', 1).arg(q(names.join(QLatin1Char(','))), q(text)));
        QDir().mkpath(Clips::folder() + QStringLiteral("/data/") + id);
        for (const auto &[name, data] : formats) {
            tell(QStringLiteral("INSERT INTO aux (uuid, mimetype, data_uuid) VALUES (%1, %2, %3)").arg(q(id), q(name), q(QString::fromLatin1(hash(data)))));
            if (files) put(id, data);
        }
        return id;
    }
    static void put(const QString &id, const QByteArray &data)
    {
        QFile f(Clips::folder() + QStringLiteral("/data/") + id + QLatin1Char('/') + QString::fromLatin1(hash(data)));
        if (f.open(QIODevice::WriteOnly)) f.write(data);
    }
    QString text(const QString &t) { return copy(t, {{QStringLiteral("text/plain"), t.toUtf8()}, {QStringLiteral("text/plain;charset=utf-8"), t.toUtf8()}}); }
    static QByteArray png(int w, int h)
    {
        QImage img(w, h, QImage::Format_RGB32);
        img.fill(Qt::red);
        QByteArray d;
        QBuffer b(&d);
        if (b.open(QIODevice::WriteOnly)) img.save(&b, "PNG");
        return d;
    }
    void clear() { tell(QStringLiteral("DELETE FROM main")); tell(QStringLiteral("DELETE FROM aux")); }
    static QByteArray state()
    {
        QStringList lines;
        QDirIterator it(Clips::folder(), QDir::Files | QDir::Hidden, QDirIterator::Subdirectories);
        while (it.hasNext()) {
            const QString p = it.next();
            QFile f(p);
            if (!f.open(QIODevice::ReadOnly)) continue;
            struct stat st{};
            ::fstat(f.handle(), &st);
            lines << p + QLatin1Char(' ') + QString::number(st.st_mtim.tv_sec) + QLatin1Char('.') + QString::number(st.st_mtim.tv_nsec) + QLatin1Char(' ') + QString::fromLatin1(hash(f.readAll()));
        }
        lines.sort();
        return lines.join(QLatin1Char('\n')).toUtf8();
    }
    static QVariantMap at(const Clips &c, int i) { return c.items().value(i).toMap(); }
    static QString str(const Clips &c, int i, const char *key) { return at(c, i)[QLatin1String(key)].toString(); }
private slots:
    void initTestCase()
    {
        QVERIFY(Clips::folder().startsWith(QDir::homePath()) && QDir::homePath().startsWith(QDir::tempPath()));
        other.setProcessChannelMode(QProcess::ForwardedErrorChannel);
        other.start(QCoreApplication::applicationFilePath(), {QStringLiteral("--klipper"), Clips::folder()});
        QVERIFY(other.waitForReadyRead(5000));
        QCOMPARE(other.readLine(), QByteArray("ready\n"));
        tell(QStringLiteral("INSERT INTO version (db_version) VALUES (3)"));
    }
    void cleanupTestCase()
    {
        other.closeWriteChannel();
        other.waitForFinished(3000);
        QCOMPARE(g_leaks, 0);           // no message of ours or Qt's held what was copied
    }
    void init() { clear(); }

    void kinds_data()
    {
        QTest::addColumn<QString>("formats");
        QTest::addColumn<QString>("text");
        QTest::addColumn<QString>("kind");
        QTest::addColumn<QString>("shown");
        const auto row = [](const char *name, const char *formats, const QString &text, const char *kind, const QString &shown) {
            QTest::newRow(name) << QString::fromLatin1(formats) << text << QString::fromLatin1(kind) << shown;
        };
        row("words", "text/plain", QStringLiteral("  Meeting moved\nto 4 pm  "), "text", QStringLiteral("Meeting moved to 4 pm"));
        row("link", "text/plain", QStringLiteral("https://example.org/a%20b?q=1#top"), "link", QStringLiteral("example.org"));
        row("link with a password in it", "text/plain", QStringLiteral("https://me:hunter2@example.org:8443/"), "link", QStringLiteral("example.org:8443"));
        row("look-alike", "text/plain", QStringLiteral("https://ex\u0430mple.org/"), "link", QStringLiteral("xn--exmple-4nf.org"));
        row("words with a link", "text/plain", QStringLiteral("see https://example.org"), "text", QStringLiteral("see https://example.org"));
        row("not a web link", "text/plain", QStringLiteral("javascript:alert(1)"), "text", QStringLiteral("javascript:alert(1)"));
        row("colour", "text/plain", QStringLiteral("#C8553D\n"), "colour", QStringLiteral("#C8553D"));
        row("colour, short", "text/plain", QStringLiteral("#fff"), "colour", QStringLiteral("#fff"));
        row("colour, rgb", "text/plain", QStringLiteral("rgb(200, 85, 61)"), "colour", QStringLiteral("rgb(200, 85, 61)"));
        row("no colour", "text/plain", QStringLiteral("rgb(300, 85, 61)"), "text", QStringLiteral("rgb(300, 85, 61)"));
        row("a number sign", "text/plain", QStringLiteral("#1234"), "text", QStringLiteral("#1234"));
        row("files", "text/plain,text/uri-list", QStringLiteral("file:///home/x/a%20b.txt file:///home/x/c%2Fd.png"), "files", QStringLiteral("a b.txt, d.png"));
        row("picture", "image/png", QString(), "image", QString());
        row("nothing", "text/html", QString(), "", QString());
        row("only marks", "text/plain", QStringLiteral("\u202e\u200b"), "", QString());
        row("turned round", "text/plain", QStringLiteral("<b>a</b>\u202egnp.exe\u0007"), "text", QStringLiteral("<b>a</b>gnp.exe"));
    }
    void kinds()
    {
        QFETCH(QString, formats);
        QFETCH(QString, text);
        QFETCH(QString, kind);
        QFETCH(QString, shown);
        const Clips::Item i = Clips::judge(formats.split(QLatin1Char(',')), text, true);
        QCOMPARE(i.kind, kind);
        QCOMPARE(i.text, shown);
    }
    void parts()
    {
        const QStringList plain{QStringLiteral("text/plain")};
        QCOMPARE(Clips::judge(plain, QStringLiteral("#C8553D80"), true).colour, QStringLiteral("#80c8553d"));
        QCOMPARE(Clips::judge(plain, QStringLiteral("rgb(200, 85, 61)"), true).colour, QStringLiteral("#c8553d"));
        const auto link = [&](const QString &s) { return Clips::judge(plain, QStringLiteral("https://") + s, true); };
        QCOMPARE(link(QStringLiteral("example.org/a%20b\u202e/c?token=hunter2#key")).path, QStringLiteral("/a b/c"));
        QVERIFY(link(QStringLiteral("example.org/x?token=1")).more);
        QVERIFY(!link(QStringLiteral("example.org/")).more && link(QStringLiteral("example.org/")).path.isEmpty());
        // made to look like another site at its front
        const QString front = QStringLiteral("www.my-bank.example.") + QStringLiteral("a.").repeated(100) + QStringLiteral("evil.test");
        QVERIFY(link(front + QStringLiteral(":444/login")).text.startsWith(QChar(0x2026)));
        QVERIFY(link(front + QStringLiteral(":444/login")).text.endsWith(QStringLiteral("a.evil.test:444")));
        QVERIFY(!link(front).text.contains(QStringLiteral("my-bank")));
        const Clips::Item cut = Clips::judge(plain, QString(4000, QLatin1Char('a')), false);
        QVERIFY(cut.more && cut.text.size() == 200);
        QCOMPARE(Clips::judge(plain, QStringLiteral("https://example.org/") + QString(3980, QLatin1Char('a')), false).kind, QStringLiteral("text"));   // the end is not known
        QVERIFY(!Clips::judge(plain, QStringLiteral("short"), true).more);
        QCOMPARE(Clips::judge({QStringLiteral("text/uri-list")}, QStringLiteral("file:///a file:///b"), true).count, 2);
        QCOMPARE(Clips::judge({QStringLiteral("text/uri-list")}, QStringLiteral("file:///a/lab%20report.PDF"), true).ending, QStringLiteral(".pdf"));
        QVERIFY(Clips::judge({QStringLiteral("text/uri-list")}, QStringLiteral("file:///a.pdf file:///b.pdf"), true).ending.isEmpty());
    }
    void lines()
    {
        const QStringList plain{QStringLiteral("text/plain")};
        const auto body = [&](const QString &s) { return Clips::judge(plain, s, true).body; };
        QCOMPARE(body(QStringLiteral("\n\n  one\r\n\ttwo \u202e words\n\nthree\n\n")), QStringLiteral("  one\n    two words\n\nthree"));
        QCOMPARE(body(QStringLiteral("l\n").repeated(50)).count(QLatin1Char('\n')), 8);
        QCOMPARE(body(QString(4000, QLatin1Char('a'))).size(), 700);
        QVERIFY(body(QString(200, QLatin1Char(' ')) + QStringLiteral("x")).size() <= 25);
        const auto code = [&](const char *s) { return Clips::judge(plain, QString::fromUtf8(s), true).code; };
        for (const char *s : {"def mean(values):\n    total = 0\n    for v in values:\n        total += v\n    return total / len(values)\n\nmarks = [72, 64]\nprint(mean(marks))",
                              "#include <stdio.h>\nint main(void)\n{\n    return 0;\n}", "let x = 1;", "<ul>\n  <li>one</li>\n</ul>", "$ git status", "PATH=/usr/bin\nHOME=/tmp/x"})
            QVERIFY2(code(s), s);
        for (const char *s : {"Meeting moved to 4 pm, same room.", "The lab report is due on Monday. Please add the second table,\ncheck the units in part three (see the notes)\nand write two lines about why.",
                              "Milk\nBread\nRice, 2 kg", "Dear Sir,\n\nthank you for your letter.\n\nWith kind regards", "Room 4 (second floor)", "- one\n- two\n  - three\n- four"})
            QVERIFY2(!code(s), s);
    }

    void theHistory()
    {
        text(QStringLiteral("first"));
        copy(QString(), {{QStringLiteral("image/png"), png(300, 200)}});
        text(QStringLiteral("https://example.org/x"));
        text(QStringLiteral("z").repeated(1000000));
        const QByteArray before = state();
        Clips c;
        c.setActive(true);
        QCOMPARE(c.why(), QStringLiteral("off"));       // until somebody says that nothing is shared
        QVERIFY(c.items().isEmpty());
        c.setHidden(QString());
        QCOMPARE(c.why(), QString());
        QCOMPARE(c.items().size(), 4);
        QCOMPARE(str(c, 0, "text").size(), 200);
        QVERIFY(at(c, 0)[QStringLiteral("more")].toBool());
        QCOMPARE(str(c, 1, "kind"), QStringLiteral("link"));
        QCOMPARE(at(c, 1)[QStringLiteral("when")].toDouble(), (clock - 1) * 1000);
        QCOMPARE(str(c, 2, "kind"), QStringLiteral("image"));
        QCOMPARE(at(c, 2)[QStringLiteral("width")].toInt(), 300);
        QCOMPARE(str(c, 3, "text"), QStringLiteral("first"));
        QCOMPARE(state(), before);                      // not a byte of it changed, nor a file added
        QVERIFY(QSqlDatabase::connectionNames().isEmpty());
        for (int i = 0; i < 40; ++i) text(QStringLiteral("n%1").arg(i));
        c.setActive(false);
        QVERIFY(c.items().isEmpty());
        c.setActive(true);
        QCOMPARE(c.items().size(), 12);
        QCOMPARE(str(c, 0, "text"), QStringLiteral("n39"));
    }
    void passwords()
    {
        text(QStringLiteral("fine"));
        // whatever it is that carries the mark, and whatever the mark says
        const std::pair<QString, QByteArray> mark{QStringLiteral("x-kde-passwordManagerHint"), "secret"}, odd{QStringLiteral("X-KDE-PasswordManagerHint"), "x"};
        copy(QLatin1String(SECRET), {{QStringLiteral("text/plain"), SECRET}, mark});
        copy(QStringLiteral("https://example.org/") + QLatin1String(SECRET), {{QStringLiteral("text/plain"), "x"}, odd});
        copy(QStringLiteral("#C8553D"), {{QStringLiteral("text/plain"), "#C8553D"}, mark});
        copy(QStringLiteral("file:///a"), {{QStringLiteral("text/uri-list"), "file:///a"}, mark});
        copy(QString(), {{QStringLiteral("image/png"), png(8, 8)}, mark});
        Clips c;
        c.setHidden(QString());
        c.setActive(true);
        QCOMPARE(c.items().size(), 1);
        QCOMPARE(str(c, 0, "text"), QStringLiteral("fine"));
    }
    // Home reads the same history. The page that opens after it, or Home after the page, is told that there is something.
    void homeAndThePage()
    {
        text(QStringLiteral("fine"));
        Clips c;
        c.setHidden(QString());
        c.setHomeAllowed(true);
        c.setHomeOpen(true);
        QVERIFY(!c.last().isEmpty() && c.items().isEmpty());
        QSignalSpy changed(&c, &Clips::changed);
        c.setActive(true);
        QCOMPARE(changed.count(), 1);
        QCOMPARE(c.items().size(), 1);
        c.setHomeOpen(false);
        QCOMPARE(changed.count(), 2);
        QVERIFY(c.last().isEmpty());
        c.setHomeOpen(true);
        QCOMPARE(changed.count(), 3);
        QVERIFY(!c.last().isEmpty());
        c.setHomeAllowed(false);
        QCOMPARE(changed.count(), 4);
        QVERIFY(c.last().isEmpty());
        c.setHomeOpen(false);
        QCOMPARE(changed.count(), 4);          // it was not shown there: nothing is new
    }
    // While the screen is shared or a meeting is on there is nothing to see, ask for or paste.
    void hiddenThings()
    {
        const QString id = copy(QString(), {{QStringLiteral("image/png"), png(40, 20)}});
        Clips c;
        c.setHidden(QString());
        c.setActive(true);
        QCOMPARE(c.items().size(), 1);
        QSignalSpy picked(&c, &Clips::picked);
        for (const char *why : {"shared", "off", "unread", "meeting"}) {
            QSignalSpy changed(&c, &Clips::changed);
            c.setHidden(QLatin1String(why));
            QCOMPARE(changed.count(), 1);
            QCOMPARE(c.why(), QLatin1String(why));
            QVERIFY(c.items().isEmpty() && c.last().isEmpty());
            c.paste(id);
            QCOMPARE(picked.count(), 0);
            std::unique_ptr<QQuickImageResponse> r(c.provider()->requestImageResponse(id, QSize(64, 64)));
            QSignalSpy done(r.get(), &QQuickImageResponse::finished);
            QVERIFY(done.count() || done.wait(3000) || !r->errorString().isEmpty());
            QVERIFY(!r->errorString().isEmpty());
            QTest::qWait(20);
        }
        c.setHidden(QString());
        QCOMPARE(c.items().size(), 1);
    }
    void whatCannotBeRead()
    {
        text(QStringLiteral("x"));
        Clips c;
        c.setHidden(QString());
        tell(QStringLiteral("UPDATE version SET db_version = 4"));
        c.setActive(true);
        QCOMPARE(c.why(), QStringLiteral("none"));
        QVERIFY(c.items().isEmpty());
        tell(QStringLiteral("UPDATE version SET db_version = 3"));
        // names that are no sums lead nowhere
        tell(QStringLiteral("INSERT INTO main (uuid, added_time, last_used_time, mimetypes, text) VALUES ('../../../etc', 1, 1.9e9, 'image/png', '')"));
        const QString id = copy(QString(), {{QStringLiteral("image/png"), png(4, 4)}});
        tell(QStringLiteral("UPDATE aux SET data_uuid = '../../../../../../../etc/hostname' WHERE uuid = '%1'").arg(id));
        c.setActive(false);
        c.setActive(true);
        QCOMPARE(c.items().size(), 1);
        QCOMPARE(c.why(), QString());
        const QByteArray home = qgetenv("HOME");
        QTemporaryDir empty;
        qputenv("HOME", empty.path().toUtf8());
        c.setActive(false);
        c.setActive(true);
        const QString why = c.why();
        const bool nothing = QDir(empty.path()).isEmpty();
        QDir().mkpath(Clips::folder());
        QFile f(Clips::folder() + QStringLiteral("/history3.sqlite"));
        const bool wrote = f.open(QIODevice::WriteOnly) && f.write(QByteArray(9000, 'x')) == 9000;
        f.close();
        c.setActive(false);
        c.setActive(true);
        const QString broken = c.why();
        qputenv("HOME", home);
        QCOMPARE(why, QStringLiteral("none"));
        QVERIFY(nothing && wrote);
        QCOMPARE(broken, QStringLiteral("none"));
    }
    // Klipper says that something changed, before it has written a picture's file.
    void quiet()
    {
        text(QStringLiteral("x"));
        Clips c;
        c.setHidden(QString());
        QSignalSpy changed(&c, &Clips::changed);
        c.setActive(true);
        c.setHomeOpen(true);                             // Home may not show it
        QCOMPARE(changed.count(), 1);
        c.setHomeAllowed(true);                          // now it may: `last` is there
        QCOMPARE(changed.count(), 2);
        c.setHidden(QString());
        c.setHomeOpen(true);
        QCOMPARE(changed.count(), 2);                    // nothing new: the page is not drawn again
    }
    void asItHappens()
    {
        QDBusConnection k = QDBusConnection::connectToBus(qEnvironmentVariable("DBUS_SESSION_BUS_ADDRESS"), QStringLiteral("klipper"));
        QVERIFY(k.registerService(QStringLiteral("org.kde.klipper")));
        const auto say = [&] { k.send(QDBusMessage::createSignal(QStringLiteral("/klipper"), QStringLiteral("org.kde.klipper.klipper"), QStringLiteral("clipboardHistoryUpdated"))); };
        Clips c;
        c.setHidden(QString());
        c.setActive(true);
        QTest::qWait(50);
        const QByteArray data = png(30, 20);
        say();
        const QString id = copy(QString(), {{QStringLiteral("image/png"), data}}, false);
        QTest::qWait(300);
        QVERIFY(c.items().isEmpty());
        put(id, data);
        QTRY_COMPARE_WITH_TIMEOUT(c.items().size(), 1, 1000);
        text(QStringLiteral("next"));
        say();
        QTRY_COMPARE_WITH_TIMEOUT(c.items().size(), 2, 1000);
        // shut: a change is not even noted
        c.setActive(false);
        QSignalSpy changed(&c, &Clips::changed);
        say();
        QTest::qWait(400);
        QCOMPARE(changed.count(), 0);
        for (QTimer *t : c.findChildren<QTimer *>()) QVERIFY(!t->isActive());
        k.unregisterService(QStringLiteral("org.kde.klipper"));
        QDBusConnection::disconnectFromBus(QStringLiteral("klipper"));
    }
    void pasting()
    {
        const QString note = QDir::homePath() + QStringLiteral("/pressed"), script = QDir::homePath() + QStringLiteral("/paste");
        QFile f(script);
        QVERIFY(f.open(QIODevice::WriteOnly));
        f.write("#!/bin/sh\necho \"$1\" > '" + note.toUtf8() + "'\n");
        f.close();
        f.setPermissions(QFile::ReadOwner | QFile::WriteOwner | QFile::ExeOwner);
        const QString only = text(QStringLiteral("only in the table"));
        QVERIFY(QDir(Clips::folder() + QStringLiteral("/data/") + only).removeRecursively());
        const QString exact = text(QStringLiteral("two\nlines  ")), picture = copy(QString(), {{QStringLiteral("image/png"), png(40, 20)}});
        const QString id = copy(QStringLiteral("bold"), {{QStringLiteral("text/plain"), "bold"}, {QStringLiteral("text/html"), "<b>bold</b>"}});
        text(QStringLiteral("newer"));
        Clips c;
        c.pasteProgram = script;
        c.setHidden(QString());
        c.setActive(true);
        QSignalSpy picked(&c, &Clips::picked);
        const QByteArray before = state();
        QGuiApplication::clipboard()->setText(QStringLiteral("before"));
        c.paste(id);
        QCOMPARE(picked.count(), 1);
        QCOMPARE(QGuiApplication::clipboard()->text(), QStringLiteral("bold"));
        QCOMPARE(QGuiApplication::clipboard()->mimeData()->html(), QStringLiteral("<b>bold</b>"));
        QTRY_VERIFY_WITH_TIMEOUT(QFile::exists(note) && QFileInfo(note).size(), 3000);
        // while the panel has the keyboard no key is pressed, and if it keeps it none ever is
        QVERIFY(QFile::remove(note));
        const auto withPanel = [&](int ms) {
            {
                QWindow panel;
                panel.show();
                panel.requestActivate();
                QTRY_COMPARE(QGuiApplication::focusWindow(), &panel);
                c.paste(id);
                QTest::qWait(ms);
                QVERIFY(!QFile::exists(note));
            }
            emit qGuiApp->focusWindowChanged(nullptr);       // KWin has this said; the offscreen platform does not
        };
        withPanel(300);
        QTRY_VERIFY_WITH_TIMEOUT(QFile::exists(note), 800);
        QVERIFY(QFile::remove(note));
        withPanel(1100);
        QTest::qWait(300);
        QVERIFY(!QFile::exists(note));
        picked.clear();
        picked << QVariantList();
        c.paste(exact);
        QCOMPARE(picked.count(), 2);
        QCOMPARE(QGuiApplication::clipboard()->text(), QStringLiteral("two\nlines  "));   // as it was copied, not as it is shown
        c.paste(picture);
        QCOMPARE(picked.count(), 3);
        QCOMPARE(QGuiApplication::clipboard()->mimeData()->data(QStringLiteral("image/png")), png(40, 20));   // the picture itself, in full
        c.paste(only);
        QCOMPARE(picked.count(), 4);
        QCOMPARE(QGuiApplication::clipboard()->text(), QStringLiteral("only in the table"));
        for (const char *bad : {"", "../x", "x' OR 1=1 --", "0000000000000000000000000000000000000000"}) c.paste(QLatin1String(bad));
        c.setActive(false);
        c.paste(id);
        QTest::qWait(150);
        QCOMPARE(picked.count(), 4);
        QCOMPARE(state(), before);
    }
    // The picture that is only on the clipboard: a stand-in for nizho-copied hands out `give`,
    // waits for `next` and ends with 0.
    void theClipboardNow()
    {
        const QString give = QDir::homePath() + QStringLiteral("/give"), next = QDir::homePath() + QStringLiteral("/next"), script = QDir::homePath() + QStringLiteral("/copied"),
                      pids = QDir::homePath() + QStringLiteral("/pids"), pressed = QDir::homePath() + QStringLiteral("/pressed2"), paste = QDir::homePath() + QStringLiteral("/paste2");
        const auto write = [](const QString &p, const QByteArray &d) {
            QFile f(p);
            if (!f.open(QIODevice::WriteOnly) || f.write(d) != d.size()) qFatal("write");
            f.setPermissions(QFile::ReadOwner | QFile::WriteOwner | QFile::ExeOwner);
        };
        write(script, "#!/bin/sh\necho $$ >> '" + pids.toUtf8() + "'\ncat '" + give.toUtf8() + "'\nwhile [ ! -e '" + next.toUtf8() + "' ]; do sleep 0.05; done\nrm '" + next.toUtf8() + "'\n");
        write(paste, "#!/bin/sh\necho \"$1\" > '" + pressed.toUtf8() + "'\n");
        const QByteArray one = png(300, 200), two = png(300, 200).replace("IDAT", "IDAX");
        text(QStringLiteral("words"));
        write(give, one);
        const QByteArray before = state();
        Clips c;
        c.copiedProgram = script;
        c.pasteProgram = paste;
        c.setHidden(QString());
        QTest::qWait(100);
        QVERIFY(!QFile::exists(pids));                   // not started before a page asks
        c.setActive(true);
        QTRY_COMPARE(c.items().size(), 2);
        QCOMPARE(str(c, 0, "id"), QStringLiteral("now"));
        QCOMPARE(at(c, 0)[QStringLiteral("width")].toInt(), 300);
        QCOMPARE(at(c, 0)[QStringLiteral("when")].toDouble(), 0.0);
        const QString address = str(c, 0, "picture");
        const auto draw = [&](const QString &a) {
            std::unique_ptr<QQuickImageResponse> r(c.provider()->requestImageResponse(a.mid(int(qstrlen("image://clip/"))), QSize(150, 100)));
            QSignalSpy done(r.get(), &QQuickImageResponse::finished);
            if (!done.count()) done.wait(8000);
            std::unique_ptr<QQuickTextureFactory> t(r->errorString().isEmpty() ? r->textureFactory() : nullptr);
            return t ? t->image() : QImage();
        };
        const QImage small = draw(address);
        QCOMPARE(small.size(), QSize(150, 100));
        QCOMPARE(small.pixelColor(75, 50), QColor(Qt::red));
        QCOMPARE(state(), before);
        // pasted as it is: what is on the clipboard is not touched
        QGuiApplication::clipboard()->setText(QStringLiteral("untouched"));
        c.paste(QStringLiteral("now"));
        QTRY_VERIFY(QFile::exists(pressed));
        QCOMPARE(QGuiApplication::clipboard()->text(), QStringLiteral("untouched"));
        // another picture of the same size: another address
        write(give, two);
        write(next, {});
        QTRY_VERIFY(!str(c, 0, "picture").isEmpty() && str(c, 0, "picture") != address);
        QVERIFY(draw(address).isNull());
        // half a picture, then none
        write(give, one.left(one.size() - 5));
        write(next, {});
        QTRY_COMPARE(c.items().size(), 1);
        write(give, {});
        write(next, {});
        QTest::qWait(300);
        QCOMPARE(c.items().size(), 1);
        // more than is held
        write(give, one + QByteArray(33 << 20, 'x') + one);
        write(next, {});
        QTest::qWait(600);
        QCOMPARE(c.items().size(), 1);
        // the history has the same picture: once is enough
        write(give, one);
        copy(QString(), {{QStringLiteral("image/png"), one}});
        c.setActive(false);
        c.setActive(true);
        QTest::qWait(400);
        QCOMPARE(c.items().size(), 2);
        QVERIFY(str(c, 0, "id") != QStringLiteral("now"));
        // hidden or shut: gone, and nothing runs
        write(give, two);
        c.setActive(false);
        c.setActive(true);
        QTRY_COMPARE(c.items().size(), 3);
        const QString seen = str(c, 0, "picture");
        c.setHidden(QStringLiteral("shared"));
        QVERIFY(c.items().isEmpty() && draw(seen).isNull());
        QFile f(pids);
        QVERIFY(f.open(QIODevice::ReadOnly));
        const QList<QByteArray> started = f.readAll().split('\n');
        QVERIFY(started.size() > 5);
        for (const QByteArray &pid : started)
            if (!pid.isEmpty()) QVERIFY2(::kill(pid.toInt(), 0) != 0, pid.constData());
    }
    void home()
    {
        text(QStringLiteral("newest"));
        Clips c;
        c.setHidden(QString());
        c.setHomeOpen(true);
        QVERIFY(c.last().isEmpty() && c.items().isEmpty() && QSqlDatabase::connectionNames().isEmpty());
        c.setHomeAllowed(true);
        QVERIFY(!c.last().isEmpty());
        c.setHomeAllowed(false);
        QVERIFY(c.last().isEmpty());
        c.setHomeOpen(false);
        c.setHomeAllowed(true);
        QVERIFY(c.last().isEmpty());
        c.setHomeOpen(true);
        QCOMPARE(c.last()[QStringLiteral("text")].toString(), QStringLiteral("newest"));
        QVERIFY(c.items().isEmpty());                    // the list belongs to its own page
        c.setHidden(QStringLiteral("shared"));
        QVERIFY(c.last().isEmpty());
        c.setHidden(QString());
        QVERIFY(!c.last().isEmpty());
        c.setHomeOpen(false);
        QVERIFY(c.last().isEmpty());
    }
};

int main(int argc, char **argv)
{
    if (argc == 3 && !strcmp(argv[1], "--klipper")) {
        QCoreApplication app(argc, argv);
        return klipper(argv[2]);
    }
    QTemporaryDir home;
    qputenv("HOME", home.path().toUtf8());
    for (const char *v : {"XDG_CONFIG_HOME", "XDG_STATE_HOME", "XDG_CACHE_HOME", "XDG_DATA_HOME", "KLIPPER_DATABASE"}) qunsetenv(v);
    TestBus bus(home.path());
    if (!bus.up) { fprintf(stderr, "needs dbus-daemon\n"); return 1; }
    QGuiApplication app(argc, argv);
    g_before = qInstallMessageHandler([](QtMsgType t, const QMessageLogContext &c, const QString &m) {
        if (m.contains(QLatin1String(SECRET)) || m.contains(QLatin1String("newest")) || m.contains(QLatin1String("example.org"))) ++g_leaks;
        if (g_before) g_before(t, c, m);
    });
    TestClips t;
    return QTest::qExec(&t, argc, argv);
}
#include "tst_clips.moc"
