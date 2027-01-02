// The Files page's data: what is taken, kept and dropped, and how pictures of files are made.
#include "../data/box.h"
#include "../data/shelf.h"
#include "bus.h"
#include <QCryptographicHash>
#include <QDBusConnection>
#include <QDateTime>
#include <QDir>
#include <QFileInfo>
#include <QGuiApplication>
#include <QImageWriter>
#include <QPainter>
#include <QPdfWriter>
#include <QQmlEngine>
#include <QQmlComponent>
#include <QSignalSpy>
#include <QStandardPaths>
#include <QTemporaryDir>
#include <QTest>
#include <sys/stat.h>

class Wheel : public QObject
{
    Q_OBJECT
    Q_CLASSINFO("D-Bus Interface", "org.nizho.Wheel")
public:
    QStringList got;
public slots:
    Q_SCRIPTABLE void ShowFiles(const QStringList &paths) { got = paths; }
};
class FileManager : public QObject
{
    Q_OBJECT
    Q_CLASSINFO("D-Bus Interface", "org.freedesktop.FileManager1")
public:
    QStringList got;
public slots:
    Q_SCRIPTABLE void ShowItems(const QStringList &addresses, const QString &) { got = addresses; }
};

class TestShelf : public QObject
{
    Q_OBJECT
    QTemporaryDir dir;
    QString in(const QString &p) const { return dir.filePath(p); }
    QUrl file(const QString &name, const QByteArray &data = "x")
    {
        const QString p = in(name);
        QDir().mkpath(QFileInfo(p).path());
        QFile f(p);
        if (f.open(QIODevice::WriteOnly)) f.write(data);
        return QUrl::fromLocalFile(p);
    }
    QString photo(const QString &name, int w, int h, const char *format = "jpg")
    {
        QImage img(w, h, QImage::Format_RGB32);
        img.fill(Qt::red);
        for (int y = 0; y < h / 2; ++y) for (int x = 0; x < w; ++x) img.setPixel(x, y, 0xff0000ff);   // the top half is blue
        const QString p = in(name);
        img.save(p, format);
        return p;
    }
    static bool blue(QRgb c) { return qBlue(c) > 200 && qRed(c) < 60; }
    static bool red(QRgb c) { return qRed(c) > 200 && qBlue(c) < 60; }
    static bool tool(const char *name) { return QFile::exists(QStringLiteral("/usr/bin/") + QLatin1String(name)) && QFile::exists(QStringLiteral("/usr/bin/bwrap")); }
    void thumb(const QString &path, const char *folder, int side, const QByteArray &uri, qint64 time)
    {
        QImage img(side, side / 2, QImage::Format_RGB32);
        img.fill(Qt::green);
        img.setText(QStringLiteral("Thumb::URI"), QString::fromUtf8(uri));
        img.setText(QStringLiteral("Thumb::MTime"), QString::number(time));
        const QString d = QStandardPaths::writableLocation(QStandardPaths::GenericCacheLocation) + QStringLiteral("/thumbnails/") + QLatin1String(folder);
        QDir().mkpath(d);
        const QByteArray name = QUrl::fromLocalFile(path).toEncoded(QUrl::FullyEncoded);
        QVERIFY(img.save(d + QLatin1Char('/') + QString::fromLatin1(QCryptographicHash::hash(name, QCryptographicHash::Md5).toHex()) + QStringLiteral(".png")));
    }
private slots:
    void init()
    {
        QFile::remove(Shelf::listFile());
        QVERIFY(Shelf::listFile().startsWith(QDir::homePath()) && QDir::homePath().startsWith(QDir::tempPath()));
    }
    void taken()
    {
        Shelf s;
        QSignalSpy changed(&s, &Shelf::changed);
        QCOMPARE(s.add({file(QStringLiteral("a.pdf")), file(QStringLiteral("b b.mp4")), file(QStringLiteral("c.jpg"))}), QString());
        QVERIFY(s.files().isEmpty());                       // the page is shut
        s.setActive(true);
        QCOMPARE(s.files().size(), 3);
        QCOMPARE(s.files()[0].toMap()[QStringLiteral("kind")].toString(), QStringLiteral("page"));
        QCOMPARE(s.files()[1].toMap()[QStringLiteral("kind")].toString(), QStringLiteral("video"));
        QCOMPARE(s.files()[1].toMap()[QStringLiteral("name")].toString(), QStringLiteral("b b.mp4"));
        QVERIFY(s.files()[1].toMap()[QStringLiteral("url")].toString().endsWith(QStringLiteral("/b%20b.mp4")));
        QCOMPARE(s.add({file(QStringLiteral("a.pdf"))}), QString());   // it is there already
        QCOMPARE(s.files().size(), 3);
        QCOMPARE(s.add({QUrl::fromLocalFile(dir.path())}), QStringLiteral("folder"));
        QCOMPARE(s.add({QUrl(QStringLiteral("smb://server/x"))}), QStringLiteral("network"));
        QCOMPARE(s.add({QUrl(QStringLiteral("https://example.invalid/x"))}), QStringLiteral("network"));
        QCOMPARE(s.add({QUrl::fromLocalFile(in(QStringLiteral("nothing")))}), QStringLiteral("missing"));
        QVERIFY(::mkfifo(QFile::encodeName(in(QStringLiteral("pipe"))).constData(), 0600) == 0);
        QCOMPARE(s.add({QUrl::fromLocalFile(in(QStringLiteral("pipe"))), QUrl::fromLocalFile(QStringLiteral("/dev/zero"))}), QStringLiteral("unreadable"));
        QList<QUrl> many;
        for (int i = 0; i < 20; ++i) many << file(QStringLiteral("m%1").arg(i));
        QVERIFY(!s.full());
        QCOMPARE(s.add(many), QStringLiteral("full"));
        QCOMPARE(s.files().size(), 12);
        QVERIFY(s.full());
        s.remove(s.files()[0].toMap()[QStringLiteral("id")].toString());
        QCOMPARE(s.files().size(), 11);
        s.clear();
        QVERIFY(s.files().isEmpty() && changed.count() > 0);
    }
    // Spectacle gives a screenshot that was not saved as a file in /tmp/Spectacle.XXXXXX, readable only, and deletes the folder later.
    void screenshot()
    {
        const QString home = QStandardPaths::writableLocation(QStandardPaths::PicturesLocation) + QStringLiteral("/Screenshots");
        const QString first = home + QStringLiteral("/Shot 1.png"), second = home + QStringLiteral("/Shot 1 (2).png");
        QDir(home).removeRecursively();
        const auto url = [](const Shelf &s, int n) { return QUrl(s.files()[n].toMap()[QStringLiteral("url")].toString()).toLocalFile(); };
        const auto shoot = [](const QTemporaryDir &d, const char *name, const QByteArray &data) {
            QFile f(d.filePath(QLatin1String(name)));
            if (f.open(QIODevice::WriteOnly)) f.write(data);
            f.setPermissions(QFile::ReadOwner);
            return QUrl::fromLocalFile(f.fileName());
        };
        Shelf s;
        s.setActive(true);
        {
            QTemporaryDir d(QDir::tempPath() + QStringLiteral("/Spectacle.XXXXXX"));
            const QUrl shot = shoot(d, "Shot 1.png", "one");
            QCOMPARE(s.add({shot}), QStringLiteral("saved"));
            QCOMPARE(s.add({shot}), QStringLiteral("saved"));          // again: the same file, not a second copy
            QCOMPARE(s.files().size(), 1);
            QCOMPARE(url(s, 0), first);
            QCOMPARE(s.add({shoot(d, "clip.mp4", "x")}), QStringLiteral("unsaved"));
            QCOMPARE(s.files().size(), 1);
        }
        QTemporaryDir next(QDir::tempPath() + QStringLiteral("/Spectacle.XXXXXX"));
        QCOMPARE(s.add({shoot(next, "Shot 1.png", "two")}), QStringLiteral("saved"));   // another picture of that name
        s.setActive(false);
        s.setActive(true);
        QTRY_COMPARE(s.files().size(), 2);                             // Spectacle's first folder is gone
        QCOMPARE(url(s, 0), first);
        QCOMPARE(url(s, 1), second);
        QFile f(first);
        QVERIFY(f.open(QIODevice::ReadWrite));                         // theirs to change, unlike Spectacle's
        QCOMPARE(f.readAll(), QByteArray("one"));
        s.remove(s.files()[0].toMap()[QStringLiteral("id")].toString());
        QVERIFY(QFile::exists(first));                                 // off the shelf, still a file of the user
        QDir(home).removeRecursively();
        QFile block(home);                                             // no folder can be made there
        QVERIFY(block.open(QIODevice::WriteOnly));
        QCOMPARE(s.add({shoot(next, "Shot 3.png", "three")}), QStringLiteral("unsaved"));
        QVERIFY(block.remove());
    }
    void kept()
    {
        const QUrl a = file(QStringLiteral("a")), b = file(QStringLiteral("line\nbreak \"q\"")), c = file(QStringLiteral("c"));
        {
            Shelf s;
            s.add({a, b, c});
        }
        const QFileInfo info(Shelf::listFile());
        QCOMPARE(info.permissions() & (QFile::ReadGroup | QFile::ReadOther | QFile::WriteGroup | QFile::WriteOther), QFile::Permissions());
        QVERIFY(QFile::remove(a.toLocalFile()));
        Shelf s;
        s.setActive(true);
        QCOMPARE(s.files().size(), 2);
        QCOMPARE(QUrl(s.files()[0].toMap()[QStringLiteral("url")].toString()), b);
        QCOMPARE(s.files()[0].toMap()[QStringLiteral("name")].toString(), QStringLiteral("line break \"q\""));
        QFile f(Shelf::listFile());
        QVERIFY(f.open(QIODevice::ReadOnly) && !f.readAll().contains("/a\""));   // gone from the list on the disk too
        f.close();
        for (const char *bad : {"", "{}", "[1,null,\"/etc/hostname\",{\"path\":\"relative\"},{\"path\":[]},{\"when\":1}]", "not json"}) {
            QVERIFY(f.open(QIODevice::WriteOnly | QIODevice::Truncate));
            f.write(bad);
            f.close();
            Shelf t;
            t.setActive(true);
            QVERIFY(t.files().isEmpty());
        }
    }
    static QVariant of(const Shelf &s, int i, const char *what) { return s.files().value(i).toMap().value(QLatin1String(what)); }
    void whatARowTells()
    {
        const qint64 before = QDateTime::currentMSecsSinceEpoch();
        Shelf s;
        QCOMPARE(s.add({file(QStringLiteral("a.JPG")), file(QStringLiteral("table.csv")), file(QStringLiteral("b.tar.gz")), file(QStringLiteral(".hidden")),
                        file(QStringLiteral("odd.a b"))}), QString());
        s.setActive(true);
        QCOMPARE(s.files().size(), 5);
        QVERIFY(of(s, 0, "when").toLongLong() >= before && of(s, 0, "when").toLongLong() <= QDateTime::currentMSecsSinceEpoch());
        QStringList endings, previews;
        for (int i = 0; i < 5; ++i) { endings << of(s, i, "ending").toString(); previews << of(s, i, "preview").toString(); }
        QCOMPARE(endings, (QStringList{QStringLiteral(".jpg"), QStringLiteral(".csv"), QStringLiteral(".gz"), QString(), QString()}));
        QCOMPARE(previews.join(QLatin1Char(' ')), QStringLiteral("true false false false false"));
        // dropped again: it is the newest, once
        QTest::qWait(5);
        const qint64 first = of(s, 0, "when").toLongLong();
        QCOMPARE(s.add({file(QStringLiteral("a.JPG"))}), QString());
        QCOMPARE(s.files().size(), 5);
        QCOMPARE(of(s, 4, "name").toString(), QStringLiteral("a.JPG"));
        QVERIFY(of(s, 4, "when").toLongLong() > first);
        // its picture could not be made
        QSignalSpy changed(&s, &Shelf::changed);
        const QString id = of(s, 4, "id").toString();
        s.noPicture(id);
        QVERIFY(changed.isEmpty() && changed.wait(1000));   // said later, not while the page draws
        QCOMPARE(of(s, 4, "preview").toBool(), false);
        s.setActive(false);
        s.setActive(true);
        QCOMPARE(of(s, 4, "preview").toBool(), false);
        file(QStringLiteral("a.JPG"), "another version of it");
        s.setActive(false);
        s.noPicture(id);                                     // a page that shuts ends its pictures: that says nothing
        s.setActive(true);
        QCOMPARE(of(s, 4, "preview").toBool(), true);
        // the time is still there after a restart; one from the future or none at all is not known
        const qint64 kept = of(s, 4, "when").toLongLong();
        Shelf again;
        again.setActive(true);
        QCOMPARE(of(again, 4, "when").toLongLong(), kept);
        QFile f(Shelf::listFile());
        QVERIFY(f.open(QIODevice::ReadWrite));
        QByteArray all = f.readAll();
        all.replace(QByteArray::number(kept), "9e300");
        f.resize(0);
        f.write(all);
        f.close();
        Shelf odd;
        odd.setActive(true);
        QCOMPARE(odd.files().size(), 5);
        QCOMPARE(of(odd, 4, "when").toLongLong(), 0);
    }
    void hiddenFromOthers()
    {
        Shelf s;
        s.add({file(QStringLiteral("a.jpg"))});
        s.setHidden(QStringLiteral("shared"));
        s.setActive(true);
        QVERIFY(s.files().isEmpty());
        QCOMPARE(s.why(), QStringLiteral("shared"));
        s.add({file(QStringLiteral("b.jpg"))});
        QVERIFY(s.files().isEmpty());
        s.add({file(QStringLiteral("film.mp4")), file(QStringLiteral("report.pdf")), file(QStringLiteral("odd"))});
        for (const char *n : {"film.mp4", "report.pdf", "odd"}) QVERIFY(QFile::remove(in(QLatin1String(n))));
        QSignalSpy changed(&s, &Shelf::changed);
        s.setHidden({});
        QCOMPARE(s.files().size(), 2);
        QVERIFY(!changed.isEmpty() && s.why().isEmpty());
        s.setHidden(QStringLiteral("meeting"));
        QVERIFY(s.files().isEmpty());
    }
    void opened()
    {
        const QString log = in(QStringLiteral("started"));
        const QString run = file(QStringLiteral("run"), "#!/bin/sh\nprintf '%s\\n' \"$@\" > '" + log.toUtf8() + ".new'; mv '" + log.toUtf8() + ".new' '" + log.toUtf8() + "'\n").toLocalFile();
        QFile::setPermissions(run, QFile::ReadOwner | QFile::WriteOwner | QFile::ExeOwner);
        qputenv("CREST_TEST_RUN", run.toUtf8());
        QDBusConnection other = QDBusConnection::connectToBus(qEnvironmentVariable("DBUS_SESSION_BUS_ADDRESS"), QStringLiteral("files"));
        FileManager m;
        QVERIFY(other.registerObject(QStringLiteral("/org/freedesktop/FileManager1"), &m, QDBusConnection::ExportScriptableSlots)
                && other.registerService(QStringLiteral("org.freedesktop.FileManager1")));
        Shelf s;
        s.setActive(true);
        QSignalSpy away(&s, &Shelf::handedOver);
        const auto open = [&](const QUrl &u) {
            QFile::remove(log);
            m.got.clear();
            s.clear();
            s.add({u});
            return s.open(of(s, 0, "id").toString());
        };
        // with a program: the address says exactly this file, whatever it is called
        QCOMPARE(open(file(QStringLiteral("-a $(b) 100%25:12:3.csv"))), QString());
        QTRY_VERIFY(QFile::exists(log));
        QFile f(log);
        QVERIFY(f.open(QIODevice::ReadOnly));
        const QStringList said = QString::fromUtf8(f.readAll()).split(QLatin1Char('\n'), Qt::SkipEmptyParts);
        f.close();
        QCOMPARE(said.mid(0, 2), (QStringList{QStringLiteral("cmd"), QStringLiteral("kde-open")}));
        QCOMPARE(said.size(), 3);
        QVERIFY(said[2].startsWith(QStringLiteral("file:///")) && !said[2].mid(5).contains(QLatin1Char(':')) && !said[2].contains(QLatin1Char(' ')));
        QCOMPARE(QUrl(said[2]).toLocalFile(), in(QStringLiteral("-a $(b) 100%25:12:3.csv")));
        QCOMPARE(away.count(), 1);
        QVERIFY(m.got.isEmpty());
        QCOMPARE(open(file(QStringLiteral("script.py"), "#!/usr/bin/python3\n")), QString());   // text: kde-open shows it in the editor
        // a program, by its name or by what is in it: its folder
        QFile ls(QStringLiteral("/usr/bin/true"));
        QVERIFY(ls.open(QIODevice::ReadOnly));
        const QByteArray elf = ls.read(8000), starter = "[Desktop Entry]\nType=Application\nName=x\nExec=true\n", pe = "MZ" + QByteArray(58, 0) + QByteArray("\x40\0\0\0PE\0\0", 8);
        for (const auto &[name, data] : {std::pair("x.desktop", starter), {"starter", starter}, {"elf", elf}, {"photo.jpg", elf}, {"setup.exe", pe}, {"setup.msi", QByteArray("x")},
                                         {"a.AppImage", elf}, {"a.jar", QByteArray("PK\3\4")}, {"go.bat", QByteArray("echo")}, {"a.lnk", QByteArray("x")}}) {
            QTRY_VERIFY(QFile::exists(log) || !m.got.isEmpty());   // the one before is done
            const QUrl u = file(QLatin1String(name), data);
            QVERIFY2(open(u) == QLatin1String("shown"), name);
            QTRY_COMPARE(m.got, QStringList{u.toString()});
            QVERIFY(!QFile::exists(log));
        }
        s.clear();
        s.add({file(QStringLiteral("gone"))});
        QFile::remove(in(QStringLiteral("gone")));
        QCOMPARE(s.open(of(s, 0, "id").toString()), QStringLiteral("missing"));
        QVERIFY(s.files().isEmpty());
        QCOMPARE(s.open(QStringLiteral("99")), QStringLiteral("missing"));
        other.unregisterService(QStringLiteral("org.freedesktop.FileManager1"));
        QDBusConnection::disconnectFromBus(QStringLiteral("files"));
    }
    void hostileNames()
    {
        Shelf s;
        s.add({file(QStringLiteral("<img src=x>\u202egpj.exe")), file(QStringLiteral("z").repeated(240) + QStringLiteral(".exe"))});
        s.setActive(true);
        QCOMPARE(s.files()[0].toMap()[QStringLiteral("name")].toString(), QStringLiteral("<img src=x>gpj.exe"));
        const QString cut = s.files()[1].toMap()[QStringLiteral("name")].toString();
        QVERIFY(cut.size() < 170 && cut.endsWith(QStringLiteral("z.exe")) && cut.contains(QChar(0x2026)));
    }
    void theWheel()
    {
        Shelf s;
        s.add({file(QStringLiteral("--edit")), file(QStringLiteral("two"))});
        s.setActive(true);
        QSignalSpy yes(&s, &Shelf::handedOver), no(&s, &Shelf::notHandedOver);
        s.convert(s.files()[0].toMap()[QStringLiteral("id")].toString());
        QVERIFY(no.wait(6000));                              // no wheel on this bus yet
        // the wheel has a connection of its own, as a program has
        QDBusConnection other = QDBusConnection::connectToBus(qEnvironmentVariable("DBUS_SESSION_BUS_ADDRESS"), QStringLiteral("wheel"));
        Wheel w;
        QVERIFY(other.registerObject(QStringLiteral("/Wheel"), &w, QDBusConnection::ExportScriptableSlots) && other.registerService(QStringLiteral("org.nizho.Wheel")));
        s.convert(s.files()[0].toMap()[QStringLiteral("id")].toString());
        QVERIFY(yes.wait(5000));
        QCOMPARE(w.got, QStringList{in(QStringLiteral("--edit"))});
        s.convertAll();
        QVERIFY(yes.wait(5000));
        QCOMPARE(w.got.size(), 2);
        w.got.clear();
        QFile::remove(in(QStringLiteral("two")));
        s.convert(s.files()[1].toMap()[QStringLiteral("id")].toString());   // it is gone: nothing is handed over
        QCOMPARE(s.files().size(), 1);
        QTest::qWait(100);
        QVERIFY(w.got.isEmpty());
        other.unregisterService(QStringLiteral("org.nizho.Wheel"));
        QDBusConnection::disconnectFromBus(QStringLiteral("wheel"));
    }
    void kdesThumbnails()
    {
        const QString p = photo(QStringLiteral("ü (1).jpg"), 64, 32);
        const qint64 time = QFileInfo(p).lastModified().toSecsSinceEpoch();
        const QByteArray uri = QUrl::fromLocalFile(p).toEncoded(QUrl::FullyEncoded);
        QVERIFY(Pictures::thumbnail(p, 100).isNull());
        thumb(p, "large", 256, uri, time);
        thumb(p, "x-large", 512, uri, time);
        QCOMPARE(Pictures::thumbnail(p, 200).width(), 256);     // the smallest that is large enough
        QCOMPARE(Pictures::thumbnail(p, 300).width(), 512);
        QVERIFY(Pictures::thumbnail(p, 600).isNull());
        QCOMPARE(Pictures::thumbnail(p, 600, true).width(), 512);
        thumb(p, "large", 256, uri, time - 5);                  // of an older version of the file
        QVERIFY(Pictures::thumbnail(p, 200).width() == 512);
        thumb(p, "x-large", 512, "file:///somewhere/else", time);
        QVERIFY(Pictures::thumbnail(p, 200).isNull());
        thumb(p, "xx-large", 3000, uri, time);                  // larger than a thumbnail can be
        QVERIFY(Pictures::thumbnail(p, 200, true).isNull());
    }
    void pixels()
    {
        QCOMPARE(Pictures::pixels(QByteArray("P6\n1 2\n255\n") + QByteArray(6, '\1')).size(), QSize(1, 2));
        QCOMPARE(Pictures::pixels(QByteArray("P7\nWIDTH 2\nHEIGHT 1\nDEPTH 4\nMAXVAL 255\nTUPLTYPE RGB_ALPHA\nENDHDR\n") + QByteArray(8, '\1')).size(), QSize(2, 1));
        for (const QByteArray &bad : {QByteArray(), QByteArray("P6"), QByteArray("P6\n1 2\n255\n") + QByteArray(5, '\1'), QByteArray("P6\n1 2\n255\n") + QByteArray(7, '\1'),
                                      QByteArray("P6\n-1 -2\n255\n") + QByteArray(6, '\1'), QByteArray("P6\n1 2\n65535\n") + QByteArray(12, '\1'),
                                      QByteArray("P6\n99999 99999\n255\n"), QByteArray("P7\nWIDTH 2\nHEIGHT 1\nDEPTH 4\n"), QByteArray("P6\n4294967297 1\n255\nabc"),
                                      QByteArray("P7\nWIDTH 2\nHEIGHT 1\nDEPTH 9\nMAXVAL 255\nENDHDR\n") + QByteArray(18, '\1')})
            QVERIFY2(Pictures::pixels(bad).isNull(), bad.left(20).constData());
    }
    void photos()
    {
        if (!tool("python3") || !Pictures::make(photo(QStringLiteral("try.png"), 8, 8, "png"), Pictures::Photo, QSize(64, 64)).size().isValid()) QSKIP("needs bubblewrap and Pillow");
        const QImage large = Pictures::make(photo(QStringLiteral("large.jpg"), 4000, 3000), Pictures::Photo, QSize(400, 400));
        QCOMPARE(large.size(), QSize(400, 300));
        QVERIFY(blue(large.pixel(200, 20)) && red(large.pixel(200, 280)));
        QCOMPARE(Pictures::make(photo(QStringLiteral("small.png"), 30, 20, "png"), Pictures::Photo, QSize(400, 400)).size(), QSize(30, 20));   // never made larger
        // a photo the camera wrote lying on its side: with its Exif turn, the top (blue) is on the right
        const QString side = in(QStringLiteral("side.jpg"));
        QImageWriter w(side, "jpg");
        w.setTransformation(QImageIOHandler::TransformationRotate90);
        QVERIFY(w.write(QImage(photo(QStringLiteral("plain.png"), 400, 200, "png"))));
        const QImage turned = Pictures::make(side, Pictures::Photo, QSize(300, 200));
        QCOMPARE(turned.size(), QSize(100, 200));
        QVERIFY(blue(turned.pixel(90, 100)) && red(turned.pixel(10, 100)));
        // a file that is not what its name says, a broken one, one far too large when unpacked
        QVERIFY(Pictures::make(file(QStringLiteral("text.jpg"), "hello").toLocalFile(), Pictures::Photo, QSize(64, 64)).isNull());
        QFile f(in(QStringLiteral("large.jpg")));
        QVERIFY(f.open(QIODevice::ReadWrite) && f.resize(5000));
        Pictures::make(f.fileName(), Pictures::Photo, QSize(64, 64));   // no picture or a part of it, but it ends
        const QString bomb = in(QStringLiteral("bomb.png"));
        QImage one(16000, 16000, QImage::Format_Mono);
        one.fill(0);
        QVERIFY(one.save(bomb));
        QVERIFY(Pictures::make(bomb, Pictures::Photo, QSize(64, 64)).isNull());
    }
    void pagesAndVideos()
    {
        if (tool("pdftoppm")) {
            const QString p = in(QStringLiteral("report.pdf"));
            {
                QPdfWriter w(p);
                w.setPageSize(QPageSize(QPageSize::A4));
                QPainter paint(&w);
                paint.fillRect(0, 0, w.width(), w.height() / 2, Qt::blue);
            }
            const QImage page = Pictures::make(p, Pictures::Page, QSize(300, 400));
            QVERIFY2(page.height() == 400 && qAbs(page.width() - 283) <= 2, qPrintable(QStringLiteral("%1x%2").arg(page.width()).arg(page.height())));
            QVERIFY(blue(page.pixel(140, 100)));
        }
        if (tool("ffmpeg")) {
            QProcess starts;   // says which library is missing, which a preview never tells
            Box::start(starts, {QStringLiteral("--ro-bind-try"), QStringLiteral("/etc/ld.so.cache"), QStringLiteral("/etc/ld.so.cache")},
                       QStringLiteral("exec ffmpeg -version 2>&1"), 320, 5);
            QVERIFY(starts.waitForFinished(10000));
            QVERIFY2(starts.exitCode() == 0, starts.readAllStandardOutput().left(400).constData());
            for (const char *seconds : {"1", "5"}) {
                const QString p = in(QStringLiteral("v%1.mkv").arg(QLatin1String(seconds)));
                QProcess::execute(QStringLiteral("/usr/bin/ffmpeg"), {QStringLiteral("-v"), QStringLiteral("quiet"), QStringLiteral("-y"), QStringLiteral("-f"), QStringLiteral("lavfi"),
                    QStringLiteral("-i"), QStringLiteral("color=c=blue:s=1920x1080:d=") + QLatin1String(seconds), QStringLiteral("-c:v"), QStringLiteral("ffv1"), p});
                if (!QFile::exists(p)) QSKIP("this ffmpeg cannot make the test video");
                const QImage frame = Pictures::make(p, Pictures::Video, QSize(320, 320));
                QCOMPARE(frame.size(), QSize(320, 180));
                QVERIFY(blue(frame.pixel(100, 100)));
            }
        }
        // a "video" that names another file: the box holds only the one
        QFile::copy(in(QStringLiteral("v1.mkv")), in(QStringLiteral("private.mkv")));
        const QUrl list = file(QStringLiteral("list.mp4"), "ffconcat version 1.0\nfile '" + in(QStringLiteral("private.mkv")).toUtf8() + "'\n");
        QVERIFY(Pictures::make(list.toLocalFile(), Pictures::Video, QSize(64, 64)).isNull());
    }
    // As the page asks: through the QML engine, by a key of the shelf, only while it is open.
    void throughTheEngine()
    {
        const QString p = photo(QStringLiteral("shown.png"), 200, 100, "png");
        Shelf s;
        s.add({QUrl::fromLocalFile(p), file(QStringLiteral("notes.odt"))});
        QQmlEngine engine;
        engine.addImageProvider(QStringLiteral("shelf"), s.provider());
        s.setActive(true);
        const auto ask = [&](const QString &source) {
            QQmlComponent c(&engine);
            c.setData("import QtQuick\nImage { sourceSize.width: 100; sourceSize.height: 100; asynchronous: true; cache: false }", QUrl());
            QObject *o = c.create();
            o->setProperty("source", source);
            const bool settled = QTest::qWaitFor([&] { return o->property("status").toInt() == 1 || o->property("status").toInt() == 3; }, 12000);
            const int status = settled ? o->property("status").toInt() : -1;
            const QSizeF size(o->property("implicitWidth").toReal(), o->property("implicitHeight").toReal());
            delete o;
            return std::pair(status, size);
        };
        QTest::ignoreMessage(QtWarningMsg, QRegularExpression(QStringLiteral("no picture")));
        const QString source = s.files()[0].toMap()[QStringLiteral("picture")].toString();
        if (tool("python3")) {
            const auto got = ask(source);
            QCOMPARE(got.first, 1);
            QCOMPARE(got.second, QSizeF(100, 50));
        }
        QCOMPARE(ask(s.files()[1].toMap()[QStringLiteral("picture")].toString()).first, 3);   // no picture: the page shows the icon
        QTest::ignoreMessage(QtWarningMsg, QRegularExpression(QStringLiteral("no picture")));
        QCOMPARE(ask(QStringLiteral("image://shelf/%2Fetc%2Fhostname")).first, 3);
        s.setActive(false);
        QTest::ignoreMessage(QtWarningMsg, QRegularExpression(QStringLiteral("no picture")));
        QCOMPARE(ask(source).first, 3);
    }
};

int main(int argc, char **argv)
{
    QTemporaryDir home;
    qputenv("HOME", home.path().toUtf8());
    for (const char *v : {"XDG_CONFIG_HOME", "XDG_STATE_HOME", "XDG_CACHE_HOME", "XDG_DATA_HOME"}) qunsetenv(v);
    TestBus bus(home.path());
    if (!bus.up) { fprintf(stderr, "needs dbus-daemon\n"); return 1; }
    QGuiApplication app(argc, argv);
    TestShelf t;
    return QTest::qExec(&t, argc, argv);
}
#include "tst_shelf.moc"
