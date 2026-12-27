#include "ribbonsurface.h"

#include <QPainter>
#include <QQuickWindow>
#include <QSGImageNode>
#include <QSGTexture>
#include <cmath>
#ifdef RIBBON_TEST_HOOKS
#include <QElapsedTimer>
#include <algorithm>
#include <QString>
#include <QVector>
#endif

RibbonSurface::RibbonSurface(QQuickItem *parent) : QQuickItem(parent)
{
    setFlag(ItemHasContents);
    connect(this, &RibbonSurface::changed, this, [this] { m_dirty = true; update(); });
}

void RibbonSurface::geometryChange(const QRectF &n, const QRectF &o)
{
    QQuickItem::geometryChange(n, o);
    if (n.size() != o.size()) { m_dirty = true; update(); }
}

QPainterPath RibbonSurface::pathFromRows(const QVariantList &rows)
{
    QPainterPath p;
    for (const QVariant &rv : rows) {
        const QVariantList r = rv.toList();
        if (r.isEmpty()) continue;
        const QString t = r.at(0).toString();
        auto d = [&r](int i) { return r.at(i).toDouble(); };
        if (t == QLatin1String("M") && r.size() >= 3) p.moveTo(d(1), d(2));
        else if (t == QLatin1String("L") && r.size() >= 3) p.lineTo(d(1), d(2));
        else if (t == QLatin1String("C") && r.size() >= 7) p.cubicTo(d(1), d(2), d(3), d(4), d(5), d(6));
        else if (t == QLatin1String("Z")) p.closeSubpath();
    }
    p.setFillRule(Qt::WindingFill);
    return p;
}

static QImage layer(const QImage &like)
{
    QImage i(like.size(), QImage::Format_ARGB32_Premultiplied);
    i.setDevicePixelRatio(like.devicePixelRatio());
    i.fill(Qt::transparent);
    return i;
}

// DestinationIn changes only the pixels a primitive covers, so the shape is drawn into a full-size mask
// image first, and the whole mask is composited: everything outside the shape becomes transparent.
static void keepInside(QImage &img, const QPainterPath &shape)
{
    QImage mask = layer(img);
    {
        QPainter m(&mask);
        m.setRenderHint(QPainter::Antialiasing);
        m.fillPath(shape, Qt::black);
    }
    QPainter p(&img);
    p.setCompositionMode(QPainter::CompositionMode_DestinationIn);
    p.drawImage(QPointF(0, 0), mask);
}

static void cutOut(QImage &img, const QPainterPath &shape)
{
    QPainter p(&img);
    p.setRenderHint(QPainter::Antialiasing);
    p.setCompositionMode(QPainter::CompositionMode_DestinationOut);
    p.fillPath(shape, Qt::black);
}

// Only the box around the drawn shape is painted (a screen-wide image cost 9 to 13 ms per repaint on the 2880x1800 panel;
// the box costs 2 to 3 ms). `origin` is the box's top left in device pixels; it is a whole device pixel, so the shape
// keeps its sub-pixel edge exactly as in a full-size image.
#ifdef RIBBON_TEST_HOOKS
QVector<double> &ribbonRenderMs() { static QVector<double> v; return v; }
QVector<qint64> &ribbonRenderPx() { static QVector<qint64> v; return v; }
QString ribbonRenderStats()
{
    QVector<double> v = ribbonRenderMs();
    if (v.isEmpty()) return QStringLiteral("none");
    std::sort(v.begin(), v.end());
    qint64 px = 0; for (qint64 p : ribbonRenderPx()) px = std::max(px, p);
    return QStringLiteral("n=%1 median=%2ms max=%3ms biggest=%4px").arg(v.size()).arg(v[v.size() / 2], 0, 'f', 2).arg(v.last(), 0, 'f', 2).arg(px);
}
#endif

QImage RibbonSurface::render(QPoint *origin) const
{
    const qreal dpr = m_dpr > 0 ? m_dpr : 1;
    const int pw = std::max(1, int(std::ceil(width() * dpr - 1e-6))), ph = std::max(1, int(std::ceil(height() * dpr - 1e-6)));
    QPainterPath outline = pathFromRows(m_outline), lobe = pathFromRows(m_lobe),
                 fold = pathFromRows(m_fold), pill = pathFromRows(m_pillShape), rim = pathFromRows(m_pillRim);
    QRectF box = outline.boundingRect();
    if (outline.isEmpty()) {
        box = QRectF();
        for (const QVariant &mv : m_marks) {
            const QVariantList m = mv.toList();
            if (m.size() < 6) continue;
            box = box.united(QRectF(m.at(0).toDouble(), m.at(1).toDouble(), m.at(2).toDouble(), m.at(3).toDouble()));
        }
    }
    const int pad = 2;
    const int ox = std::clamp(int(std::floor(box.left() * dpr)) - pad, 0, pw - 1), oy = std::clamp(int(std::floor(box.top() * dpr)) - pad, 0, ph - 1);
    const int ex = std::clamp(int(std::ceil(box.right() * dpr)) + pad, ox + 1, pw), ey = std::clamp(int(std::ceil(box.bottom() * dpr)) + pad, oy + 1, ph);
    if (origin) *origin = QPoint(ox, oy);
    const QPointF shift(-ox / dpr, -oy / dpr);
    outline.translate(shift); lobe.translate(shift); fold.translate(shift); pill.translate(shift); rim.translate(shift);
    const qreal cw = (ex - ox) / dpr;   // the box's width in logical px
    QImage main(ex - ox, ey - oy, QImage::Format_ARGB32_Premultiplied);
    main.setDevicePixelRatio(dpr);
    main.fill(Qt::transparent);
    QPen edgePen(m_edge, m_stroke, Qt::SolidLine, Qt::FlatCap, Qt::MiterJoin);

    QPainter mp(&main);
    mp.setRenderHint(QPainter::Antialiasing);
    mp.translate(shift);   // marks are painted in window coordinates
    if (outline.isEmpty()) {   // a marks-only instance (indicators above the icons)
        paintMarks(mp);
        mp.end();
        return main;
    }
    mp.resetTransform();
    // (a) the dock surface
    mp.fillPath(outline, m_surf);
    // (b) the lobe, then the outline's edge, all kept inside the outline
    {
        QImage t = layer(main);
        QPainter p(&t);
        p.setRenderHint(QPainter::Antialiasing);
        p.fillPath(lobe, m_lobeColor);
        p.setPen(edgePen);
        p.setBrush(Qt::NoBrush);
        p.drawPath(outline);
        p.end();
        keepInside(t, outline);
        mp.drawImage(QPointF(0, 0), t);
    }
    // (c) the apps pill and its rim, the rim kept inside the pill
    mp.fillPath(pill, m_pillColor);
    for (const QVariant &cv : m_caps) {
        const QVariantList cap = cv.toList();
        if (cap.size() < 3) continue;
        QPainterPath strip;
        strip.addRect(QRectF(cap.at(0).toDouble() + shift.x(), pill.boundingRect().top(), cap.at(1).toDouble(), pill.boundingRect().height()));
        mp.fillPath(pill.intersected(strip), QColor(cap.at(2).toString()));
    }
    {
        QImage t = layer(main);
        QPainter p(&t);
        p.setRenderHint(QPainter::Antialiasing);
        p.setPen(QPen(m_pillEdge, m_stroke, Qt::SolidLine, Qt::FlatCap, Qt::MiterJoin));
        p.setBrush(Qt::NoBrush);
        p.drawPath(pill);   // the pill's closed outline: the curved left side and the bottom rim are one line
        p.end();
        keepInside(t, pill);
        mp.drawImage(QPointF(0, 0), t);
    }
    // (d) the fold: inside the outline, outside the lobe
    {
        QImage t = layer(main);
        QPainter p(&t);
        p.setRenderHint(QPainter::Antialiasing);
        p.setPen(QPen(m_foldColor, m_stroke, Qt::SolidLine, Qt::FlatCap, Qt::MiterJoin));
        p.setBrush(Qt::NoBrush);
        p.drawPath(fold);
        p.end();
        keepInside(t, outline);
        // The fold stops at the pill's top edge; below it the pill's own outline (same colour) is the line.
        {
            QPainterPath keep;
            keep.addRect(QRectF(-100, -1000, cw + 200, pill.boundingRect().top() + 1000));
            keepInside(t, keep);
        }
        cutOut(t, lobe);
        mp.drawImage(QPointF(0, 0), t);
    }
    mp.translate(shift);
    paintMarks(mp);
    mp.end();
    return main;
}

void RibbonSurface::paintMarks(QPainter &p) const
{
    for (const QVariant &mv : m_marks) {
        const QVariantList m = mv.toList();
        if (m.size() < 6) continue;
        QPainterPath path;
        const qreal r = m.at(4).toDouble();
        path.addRoundedRect(QRectF(m.at(0).toDouble(), m.at(1).toDouble(), m.at(2).toDouble(), m.at(3).toDouble()), r, r);
        p.fillPath(path, QColor(m.at(5).toString()));
    }
}

QSGNode *RibbonSurface::updatePaintNode(QSGNode *old, UpdatePaintNodeData *)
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
        QPoint o;
#ifdef RIBBON_TEST_HOOKS
        QElapsedTimer et; et.start();
#endif
        const QImage img = render(&o);
#ifdef RIBBON_TEST_HOOKS
        ribbonRenderMs().append(et.nsecsElapsed() / 1e6);
        ribbonRenderPx().append(qint64(img.width()) * img.height());
#endif
        n->setTexture(window()->createTextureFromImage(img));
        const qreal dpr = m_dpr > 0 ? m_dpr : 1;
        n->setRect(QRectF(o.x() / dpr, o.y() / dpr, img.width() / dpr, img.height() / dpr));
        m_dirty = false;
    }
    return n;
}
