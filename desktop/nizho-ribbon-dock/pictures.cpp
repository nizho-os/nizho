#include "pictures.h"
#include <QFile>
#include <QHash>
#include <QPainter>
#include <QSvgRenderer>
#include <png.h>

// Phosphor icons (MIT): caret-left-bold, caret-right-bold, square, check-square-fill.
static const QHash<QString, const char *> &glyphs()
{
    static const QHash<QString, const char *> g{
        {QStringLiteral("caret-right"), "M184.49,136.49l-80,80a12,12,0,0,1-17-17L159,128,87.51,56.49a12,12,0,1,1,17-17l80,80A12,12,0,0,1,184.49,136.49Z"},
        {QStringLiteral("caret-left"), "M168.49,199.51a12,12,0,0,1-17,17l-80-80a12,12,0,0,1,0-17l80-80a12,12,0,0,1,17,17L97,128Z"},
        {QStringLiteral("box"), "M208,32H48A16,16,0,0,0,32,48V208a16,16,0,0,0,16,16H208a16,16,0,0,0,16-16V48A16,16,0,0,0,208,32Zm0,176H48V48H208V208Z"},
        {QStringLiteral("box-checked"), "M208,32H48A16,16,0,0,0,32,48V208a16,16,0,0,0,16,16H208a16,16,0,0,0,16-16V48A16,16,0,0,0,208,32Zm-34.34,77.66-56,56a8,8,0,0,1-11.32,0l-24-24a8,8,0,0,1,11.32-11.32L112,148.69l50.34-50.35a8,8,0,0,1,11.32,11.32Z"},
    };
    return g;
}

QImage Pictures::readPng(const QString &path)
{
    QFile f(path);
    if (!f.open(QIODevice::ReadOnly)) return {};
    const QByteArray data = f.readAll();
    png_image png{};
    png.version = PNG_IMAGE_VERSION;
    if (!png_image_begin_read_from_memory(&png, data.constData(), size_t(data.size()))) return {};
    png.format = PNG_FORMAT_RGBA;
    QImage img(int(png.width), int(png.height), QImage::Format_RGBA8888);
    if (img.isNull() || !png_image_finish_read(&png, nullptr, img.bits(), png_int_32(img.bytesPerLine()), nullptr)) {
        png_image_free(&png);
        return {};
    }
    return img;
}

QImage Pictures::requestImage(const QString &id, QSize *size, const QSize &requested)
{
    QImage img;
    if (const char *path = glyphs().value(id.section(QLatin1Char('/'), 0, 0))) {
        const QByteArray svg = "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 256 256\"><path fill=\"#"
            + id.section(QLatin1Char('/'), 1).toLatin1() + "\" d=\"" + path + "\"/></svg>";
        img = QImage(requested.isValid() ? requested : QSize(16, 16), QImage::Format_ARGB32_Premultiplied);
        img.fill(Qt::transparent);
        QPainter p(&img);
        QSvgRenderer(svg).render(&p, QRectF(QPointF(0, 0), QSizeF(img.size())));
    } else {
        img = readPng(m_dir + QLatin1Char('/') + id + QStringLiteral(".png")).convertToFormat(QImage::Format_ARGB32);
        if (!img.isNull() && requested.isValid() && !requested.isEmpty()) img = img.scaled(requested, Qt::IgnoreAspectRatio, Qt::SmoothTransformation);
    }
    if (size) *size = img.size();
    return img;
}
