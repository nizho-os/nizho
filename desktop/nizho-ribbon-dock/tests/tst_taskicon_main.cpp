#include <QtQuickTest>
#include <QQmlContext>
#include <QQmlEngine>
#include <QQuickWindow>
#include "../pictures.h"
#include "../taskicon.h"

class Setup : public QObject
{
    Q_OBJECT
public slots:
    void applicationAvailable() { QQuickWindow::setGraphicsApi(QSGRendererInterface::Software); }   // as in the dock
    void qmlEngineAvailable(QQmlEngine *e)
    {
        qmlRegisterType<TaskIcon>("Nizho.Ribbon", 1, 0, "TaskIcon");
        e->addImageProvider(QStringLiteral("dock"), new Pictures(QStringLiteral(QUICK_TEST_SOURCE_DIR "/../assets")));
        e->rootContext()->setContextProperty(QStringLiteral("IconsDir"), QString::fromUtf8(qgetenv("RIBBON_ICONS_DIR")));
    }
};
QUICK_TEST_MAIN_WITH_SETUP(tst_taskicon, Setup)
#include "tst_taskicon_main.moc"
