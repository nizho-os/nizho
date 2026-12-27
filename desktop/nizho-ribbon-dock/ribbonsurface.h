// RibbonSurface: paints the dock's flat shapes into one image, on whole device pixels.
// Shapes arrive as painter rows (Ribbon.painterRows: M, L, C, Z). The 2 px edge lines are clipped to
// their shape by compositing in temporary images, never by a clip path, so every edge is exactly
// `stroke` wide on the inside. It repaints only when a property, the size or the pixel ratio changes.
#pragma once
#include <QColor>
#include <QPainter>
#include <QPainterPath>
#include <QQuickItem>
#include <QVariantList>

#ifdef RIBBON_TEST_HOOKS
#include <QString>
#include <QVector>
QVector<double> &ribbonRenderMs();
QVector<qint64> &ribbonRenderPx();
QString ribbonRenderStats();   // test builds: how long the software paints took
#endif

class RibbonSurface : public QQuickItem
{
    Q_OBJECT
    Q_PROPERTY(QVariantList outline MEMBER m_outline NOTIFY changed)
    Q_PROPERTY(QVariantList lobe MEMBER m_lobe NOTIFY changed)
    Q_PROPERTY(QVariantList fold MEMBER m_fold NOTIFY changed)
    Q_PROPERTY(QVariantList pillShape MEMBER m_pillShape NOTIFY changed)
    Q_PROPERTY(QVariantList pillRim MEMBER m_pillRim NOTIFY changed)
    // caps: the caret ends of a scrolling strip, [x, w, "#rrggbb"], filled over the pill and kept inside its shape
    Q_PROPERTY(QVariantList caps MEMBER m_caps NOTIFY changed)
    // marks: small rounded rectangles painted last, [x, y, w, h, radius, "#rrggbb"] in logical px on the device grid
    Q_PROPERTY(QVariantList marks MEMBER m_marks NOTIFY changed)
    Q_PROPERTY(QColor surf MEMBER m_surf NOTIFY changed)
    Q_PROPERTY(QColor edge MEMBER m_edge NOTIFY changed)
    Q_PROPERTY(QColor lobeColor MEMBER m_lobeColor NOTIFY changed)
    Q_PROPERTY(QColor foldColor MEMBER m_foldColor NOTIFY changed)
    Q_PROPERTY(QColor pillColor MEMBER m_pillColor NOTIFY changed)
    Q_PROPERTY(QColor pillEdge MEMBER m_pillEdge NOTIFY changed)
    Q_PROPERTY(qreal stroke MEMBER m_stroke NOTIFY changed)
    Q_PROPERTY(qreal dpr MEMBER m_dpr NOTIFY changed)
public:
    explicit RibbonSurface(QQuickItem *parent = nullptr);
    // rows: [["M", x, y], ["L", x, y], ["C", x1, y1, x2, y2, x, y], ["Z"]]
    static QPainterPath pathFromRows(const QVariantList &rows);
signals:
    void changed();
protected:
    QSGNode *updatePaintNode(QSGNode *old, UpdatePaintNodeData *) override;
    void geometryChange(const QRectF &n, const QRectF &o) override;
private:
    QImage render(QPoint *origin = nullptr) const;
    void paintMarks(QPainter &p) const;
    QVariantList m_marks, m_caps;
    QVariantList m_outline, m_lobe, m_fold, m_pillShape, m_pillRim;
    QColor m_surf, m_edge, m_lobeColor, m_foldColor, m_pillColor, m_pillEdge;
    qreal m_stroke = 2, m_dpr = 1;
    bool m_dirty = true;
};
