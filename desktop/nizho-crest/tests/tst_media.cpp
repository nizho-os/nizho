// The parts of media.cpp that judge what a player sends: text, picture addresses, picture files.
#include "../media.h"
#include <QDir>
#include <QFile>
#include <QImage>
#include <QStandardPaths>
#include <QTemporaryDir>
#include <QTest>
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
private slots:
    void text()
    {
        QCOMPARE(Media::clean(QStringLiteral("a\nb\tc\u0007d")), QStringLiteral("a b c d"));
        QCOMPARE(Media::clean(QStringLiteral("x\u202egpj.exe\u2066y")), QStringLiteral("xgpj.exey"));
        QCOMPARE(Media::clean(QString(100000, QLatin1Char('a'))).size(), 200);
        const QString pairs = QStringLiteral("a") + QString::fromUcs4(U"\U0001F3B5").repeated(150);
        QVERIFY(!Media::clean(pairs).back().isHighSurrogate());
        const QString tamil = QStringLiteral("நிலா שלום مرحبا");
        QCOMPARE(Media::clean(tamil), tamil);
        QCOMPARE(Media::clean(QStringLiteral("   ")), QString());
    }
    void addresses()
    {
        const QString ok = picture(QStringLiteral("a.png"), 4, 4);
        QCOMPARE(Media::localArt(QUrl::fromLocalFile(ok).toString()), QFileInfo(ok).canonicalFilePath());
        for (const char *bad : {"", "http://example.invalid/a.png", "https://example.invalid/a.png", "data:image/png;base64,AAAA",
                                "file://host/tmp/a.png", "/tmp/a.png", "file:///etc/hostname", "file:///proc/self/environ",
                                "file:///dev/zero", "file:///tmp/../etc/hostname", "file:///tmp/%2e%2e/etc/hostname"})
            QVERIFY2(Media::localArt(QLatin1String(bad)).isEmpty(), bad);
        QVERIFY(QFile::link(QStringLiteral("/etc/hostname"), dir.filePath(QStringLiteral("link.png"))));
        QVERIFY(Media::localArt(QUrl::fromLocalFile(dir.filePath(QStringLiteral("link.png"))).toString()).isEmpty());
    }
    void icons()
    {
        qputenv("XDG_DATA_HOME", dir.path().toUtf8());
        QDir(dir.path()).mkpath(QStringLiteral("applications"));
        write(QStringLiteral("applications/a.desktop"), "[Desktop Entry]\nIcon=my-icon\n[Other]\nIcon=no\n");
        write(QStringLiteral("applications/b.desktop"), "[Desktop Entry]\nIcon=/etc/hostname\n");
        QCOMPARE(Media::iconName(QStringLiteral("a")), QStringLiteral("my-icon"));
        QCOMPARE(Media::iconName(QStringLiteral("b")), QString());
        QCOMPARE(Media::iconName(QStringLiteral("../a")), QString());
        QCOMPARE(Media::iconName(QStringLiteral("/etc/passwd")), QString());
        QCOMPARE(Media::iconName(QString()), QString());
    }
    void pictures()
    {
        const QSize box(404, 284);
        QCOMPARE(MediaArt::load(picture(QStringLiteral("big.png"), 2000, 2000), box).size(), QSize(404, 404));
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
};
QTEST_GUILESS_MAIN(TestMedia)
#include "tst_media.moc"
