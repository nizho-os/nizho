// The cover item: which copy of a picture is used, when the next one is ready, what is kept, and that
// nothing is drawn outside its rectangle or the panel's corner.
#include "../cover.h"
#include <QPainter>
#include <QQmlComponent>
#include <QQmlContext>
#include <QQmlEngine>
#include <QQuickImageProvider>
#include <QQuickWindow>
#include <QSemaphore>
#include <QtTest>

static QSemaphore g_go;           // each picture waits for one
static std::atomic<int> g_reads{0};

class Pictures : public QQuickImageProvider
{
public:
    Pictures() : QQuickImageProvider(QQuickImageProvider::Image) {}
    QImage requestImage(const QString &id, QSize *, const QSize &box) override
    {
        g_go.acquire();
        ++g_reads;
        if (id == "none") return QImage(1, 1, QImage::Format_ARGB32_Premultiplied);
        QImage i(box, QImage::Format_RGB32);
        i.fill(QColor(id));
        return i;
    }
};

class TestCover : public QObject
{
    Q_OBJECT
    QQmlEngine engine;
    Cover *make()
    {
        auto *c = new Cover;
        QQmlEngine::setContextForObject(c, engine.rootContext());
        c->setParent(this);
        c->setR(QRectF(1, 0, 299, 259));
        c->setProperty("box", QSize(299, 260));
        return c;
    }
    static QImage draw(Cover *c)
    {
        QImage i(320, 280, QImage::Format_ARGB32_Premultiplied);
        i.fill(Qt::transparent);
        QPainter p(&i);
        c->paint(&p);
        return i;
    }
private slots:
    void initTestCase() { engine.addImageProvider("p", new Pictures); }

    void copies_are_halved_down_to_the_tab()
    {
        QImage i(600, 520, QImage::Format_RGB32);
        i.fill(Qt::red);
        const auto l = Cover::levels(i);
        QCOMPARE(l.size(), 5);   // 600 300 150 75 37
        QCOMPARE(Cover::levelFor(l, 600).width(), 600);
        QCOMPARE(Cover::levelFor(l, 299).width(), 300);
        QCOMPARE(Cover::levelFor(l, 22).width(), 37);
        QCOMPARE(Cover::levelFor(l, 5000).width(), 600);
        QVERIFY(Cover::levels(QImage(1, 1, QImage::Format_RGB32)).isEmpty());
        QVERIFY(Cover::levels(QImage()).isEmpty());
    }
    void a_new_picture_shows_only_when_asked()
    {
        auto *c = make();
        QVERIFY(c->ready());
        c->setNext("image://p/red");
        QVERIFY(!c->ready());
        g_go.release();
        QTRY_VERIFY(c->ready());
        QVERIFY(!c->pictured());
        c->show();
        QVERIFY(c->pictured());
        QCOMPARE(draw(c).pixelColor(150, 100), QColor("red"));
        // the next one over it: half way both are seen, at the end only the new one
        c->setNext("image://p/blue");
        g_go.release();
        QTRY_VERIFY(c->ready());
        QCOMPARE(draw(c).pixelColor(150, 100), QColor("red"));
        c->show();
        c->setK(0);
        QCOMPARE(draw(c).pixelColor(150, 100), QColor("red"));
        c->setK(0.5);
        const QColor mid = draw(c).pixelColor(150, 100);
        QVERIFY(qAbs(mid.red() - 128) < 3 && qAbs(mid.blue() - 128) < 3 && mid.alpha() == 255);
        c->setK(1);
        QCOMPARE(draw(c).pixelColor(150, 100), QColor("blue"));
    }
    // the scale of the screen goes up while a song shows: the picture is read again, and stays there meanwhile
    void a_larger_box_reads_it_again()
    {
        auto *c = make();
        const int before = g_reads;
        c->setNext("image://p/red"); g_go.release();
        QTRY_VERIFY(c->ready());
        c->show();
        const auto wide = [c] { return Cover::levelFor(c->now(), 5000).width(); };
        QCOMPARE(wide(), 299);
        c->setBox(QSize(598, 520));
        QVERIFY(c->ready() && c->pictured()); QCOMPARE(draw(c).pixelColor(150, 100), QColor("red"));
        g_go.release();
        QTRY_COMPARE(wide(), 598); QCOMPARE(draw(c).pixelColor(150, 100), QColor("red"));
        QCOMPARE(g_reads.load(), before + 2);
        c->setBox(QSize(299, 260));      // smaller: what is there is good enough
        QTest::qWait(30); QCOMPARE(g_reads.load(), before + 2);
    }
    void a_picture_that_comes_too_late_is_thrown_away()
    {
        auto *c = make();
        const int before = g_reads;
        c->setNext("image://p/red");
        c->clear();                       // titles hidden while it is read
        QVERIFY(c->ready() && c->next().isEmpty());
        g_go.release();
        QTRY_COMPARE(g_reads.load(), before + 1);
        QTest::qWait(30);
        c->show();
        QVERIFY(!c->pictured());
        c->setNext("image://p/red");
        c->setNext("image://p/blue");     // and one that another took the place of
        g_go.release(2);
        QTRY_VERIFY(c->ready());
        QTest::qWait(30);
        c->show();
        QCOMPARE(draw(c).pixelColor(150, 100), QColor("blue"));
    }
    void clear_keeps_nothing()
    {
        auto *c = make();
        c->setNext("image://p/red"); g_go.release();
        QTRY_VERIFY(c->ready());
        c->show(); c->clear();
        QVERIFY(!c->pictured());
        QCOMPARE(draw(c).pixelColor(150, 100).alpha(), 0);
    }
    void no_picture_and_no_address()
    {
        auto *c = make();
        c->setNext("image://p/none"); g_go.release();
        QTRY_VERIFY(c->ready());
        c->show();
        QVERIFY(!c->pictured());
        for (const char *bad : {"http://example.invalid/a.png", "file:///etc/passwd", "image://nobody/x", "x"}) {
            c->setNext(bad);
            QVERIFY2(c->ready(), bad);    // answered at once: nothing is read
            c->show();
            QVERIFY2(!c->pictured(), bad);
        }
    }
    void nothing_outside_the_panel()
    {
        auto *c = make();
        c->setNext("image://p/red"); g_go.release();
        QTRY_VERIFY(c->ready());
        c->show();
        c->setProperty("corner", QPointF(1, 259));
        c->setCut(25);
        const QImage i = draw(c);
        QCOMPARE(i.pixelColor(2, 257).alpha(), 0);         // the panel's corner
        QCOMPARE(i.pixelColor(2, 200), QColor("red"));
        QCOMPARE(i.pixelColor(290, 257), QColor("red"));   // the other lower corner is inside
        for (int y = 0; y < 280; ++y)
            for (int x = 0; x < 320; ++x)
                if (x < 1 || x >= 300 || y >= 259) QCOMPARE(i.pixelColor(x, y).alpha(), 0);
    }
    // An icon that is clipped away is not on the screen; one that is not, is where it should be, sharp and whole.
    void icons_stay_inside_their_clip()
    {
        QQuickWindow w;
        w.resize(80, 40);
        w.setColor(Qt::white);
        QQmlComponent c(&engine);
        c.setData("import QtQuick; import Crest; Item { width: 80; height: 40\n"
                  "Item { width: 40; height: 40; clip: true; PathIcon { x: 50; y: 10; width: 20; height: 20; color: 'black'; path: 'M0,0H256V256H0Z' }\n"
                  "PathIcon { x: 30; y: 10; width: 20; height: 20; color: 'red'; path: 'M0,0H256V256H0Z' } } }", QUrl());
        auto *o = qobject_cast<QQuickItem *>(c.create());
        QVERIFY2(o, qPrintable(c.errorString()));
        o->setParentItem(w.contentItem());
        w.show();
        QVERIFY(QTest::qWaitForWindowExposed(&w));
        const QImage i = w.grabWindow();
        const qreal k = i.width() / 80.0;
        auto at = [&](int x, int y) { return i.pixelColor(int((x + 0.5) * k), int((y + 0.5) * k)); };
        for (int y = 0; y < 40; ++y)
            for (int x = 0; x < 80; ++x)
                QCOMPARE(at(x, y), QColor(x >= 30 && x < 40 && y >= 10 && y < 30 ? "red" : "white"));
        delete o;
    }
};
int main(int argc, char **argv)
{
    QQuickWindow::setGraphicsApi(QSGRendererInterface::Software);   // what Crest starts with
    QGuiApplication app(argc, argv);
    qmlRegisterType<PathIcon>("Crest", 1, 0, "PathIcon");
    TestCover t;
    return QTest::qExec(&t, argc, argv);
}
#include "tst_cover.moc"
