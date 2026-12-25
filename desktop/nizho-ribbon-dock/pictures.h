#pragma once
#include <QQuickImageProvider>

// The dock's own pictures: image://dock/mark-dark, mark-light, and image://dock/<glyph>/<rrggbb> for the few drawn icons.
// Qt's general image reader loads every image format plugin on the computer (about 25, with video codecs behind them) to
// find one for a PNG or an SVG without a file name. Reading these two kinds directly keeps all of them out of the dock.
class Pictures : public QQuickImageProvider
{
public:
    explicit Pictures(const QString &assetsDir) : QQuickImageProvider(QQuickImageProvider::Image), m_dir(assetsDir) {}
    QImage requestImage(const QString &id, QSize *size, const QSize &requested) override;
    static QImage readPng(const QString &path);

private:
    QString m_dir;
};
