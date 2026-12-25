#include "taskicon.h"

#include <QCache>
#include <QImage>
#include <QPainter>
#include <QQuickWindow>
#include <QSGImageNode>
#include <QSGTexture>
#include <QUrl>
#include <cmath>

TaskIcon::TaskIcon(QQuickItem *parent) : QQuickItem(parent)
{
    setFlag(ItemHasContents);
    connect(this, &TaskIcon::changed, this, [this] { m_dirty = true; update(); });
}

QIcon TaskIcon::toIcon(const QVariant &v, QString *key)
{
    if (v.metaType() == QMetaType::fromType<QIcon>()) {
        const QIcon i = v.value<QIcon>();
        if (key) *key = i.name().isEmpty() ? QStringLiteral("#%1").arg(i.cacheKey()) : i.name();
        return i;
    }
    QString s = v.toString();
    if (key) *key = s;
    if (s.isEmpty()) return QIcon();
    if (s.startsWith(QLatin1String("file:"))) s = QUrl(s).toLocalFile();
    return s.startsWith(QLatin1Char('/')) ? QIcon(s) : QIcon::fromTheme(s);
}

// Both caches are capped (least recently used goes first), so a long session with many different apps and sizes
// cannot grow them without limit.
static QCache<QString, qreal> &shareCache() { static QCache<QString, qreal> c(TaskIcon::cacheLimit()); return c; }
static QCache<QString, QImage> &imageCache() { static QCache<QString, QImage> c(TaskIcon::cacheLimit()); return c; }

int TaskIcon::cacheLimit() { return 64; }
int TaskIcon::cachedShares() const { return shareCache().size(); }
int TaskIcon::cachedImages() const { return imageCache().size(); }

qreal TaskIcon::drawnShare(const QIcon &icon, const QString &key)
{
    if (const qreal *hit = shareCache().object(key)) return *hit;
    qreal share = 1;
    if (icon.isNull()) return share;
    const int N = 400;
    const QImage img = icon.pixmap(QSize(N, N), 1.0).toImage().convertToFormat(QImage::Format_ARGB32);
    int x0 = img.width(), x1 = -1;
    for (int y = 0; y < img.height(); ++y) {
        const QRgb *row = reinterpret_cast<const QRgb *>(img.constScanLine(y));
        for (int x = 0; x < img.width(); ++x)
            if (qAlpha(row[x]) > 0) { x0 = qMin(x0, x); x1 = qMax(x1, x); }
    }
    if (x1 >= x0) share = qreal(x1 - x0 + 1) / img.width();
    if (!icon.isNull()) shareCache().insert(key, new qreal(share));
    return share;
}

qreal TaskIcon::box() const
{
    const qreal d = m_dpr > 0 ? m_dpr : 1;
    QString key;
    const QIcon icon = toIcon(m_icon, &key);
    const qreal share = drawnShare(icon, key);
    const qreal wanted = std::round(m_drawn / qMax(share, 0.05) * d) / d;
    return qMin(wanted, std::round(m_plate * d) / d);
}

void TaskIcon::geometryChange(const QRectF &n, const QRectF &o)
{
    QQuickItem::geometryChange(n, o);
    if (n.size() != o.size()) { m_dirty = true; update(); }
}

QSGNode *TaskIcon::updatePaintNode(QSGNode *old, UpdatePaintNodeData *)
{
    auto *n = static_cast<QSGImageNode *>(old);
    if (width() <= 0 || height() <= 0 || !window()) { delete n; return nullptr; }
    if (!n) {
        n = window()->createImageNode();
        n->setFiltering(QSGTexture::Nearest);
        n->setOwnsTexture(true);
        m_dirty = true;
    }
    if (m_dirty) {
        const qreal d = m_dpr > 0 ? m_dpr : 1;
        const int side = qMax(1, int(std::round(width() * d)));
        QString key;
        const QIcon icon = toIcon(m_icon, &key);
        const QString ck = QStringLiteral("%1|%2|%3").arg(key).arg(side).arg(d) + (m_tint.isValid() ? m_tint.name() : QString());
        QImage img;
        if (const QImage *hit = imageCache().object(ck)) img = *hit;
        if (img.isNull()) {
            // ratio 1: ask for exactly side x side device pixels (the default would multiply by the screen's ratio)
            if (icon.isNull()) { delete n; return nullptr; }
            img = icon.pixmap(QSize(side, side), 1.0).toImage().convertToFormat(QImage::Format_ARGB32_Premultiplied);
            if (img.width() != side || img.height() != side) img = img.scaled(side, side, Qt::IgnoreAspectRatio, Qt::SmoothTransformation);
            img.setDevicePixelRatio(1.0);
            if (m_tint.isValid()) {
                QPainter p(&img);
                p.setCompositionMode(QPainter::CompositionMode_SourceIn);
                p.fillRect(img.rect(), m_tint);
            }
            if (!icon.isNull()) imageCache().insert(ck, new QImage(img));
        }
        n->setTexture(window()->createTextureFromImage(img));
        n->setRect(QRectF(0, 0, side / d, side / d));
        m_dirty = false;
    }
    return n;
}
