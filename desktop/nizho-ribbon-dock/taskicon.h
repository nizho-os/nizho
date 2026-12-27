// TaskIcon: one app icon on the device grid. It renders the icon at device size, finds its opaque
// bounding box and sizes the item so the drawn part is `drawn` px wide (capped at `plate`), so icons with
// different margins look equally big. The result is one image node with Nearest filtering.
#pragma once
#include <QColor>
#include <QIcon>
#include <QQuickItem>
#include <QVariant>

class TaskIcon : public QQuickItem
{
    Q_OBJECT
    // A QIcon (the tasks model's decoration), or a theme icon name, or an absolute path / file URL.
    Q_PROPERTY(QVariant icon MEMBER m_icon NOTIFY changed)
    Q_PROPERTY(qreal drawn MEMBER m_drawn NOTIFY changed)   // wanted drawn width, logical px (42 * size factor)
    Q_PROPERTY(qreal plate MEMBER m_plate NOTIFY changed)   // the item's largest side, logical px
    // One colour for the whole icon (menu symbols, so they show on both palettes); not set: the icon's own colours.
    Q_PROPERTY(QColor tint MEMBER m_tint NOTIFY changed)
    Q_PROPERTY(qreal dpr MEMBER m_dpr NOTIFY changed)
    Q_PROPERTY(qreal box READ box NOTIFY changed)           // the item's side, logical px, on the device grid
public:
    explicit TaskIcon(QQuickItem *parent = nullptr);
    qreal box() const;
    static int cacheLimit();                       // entries kept in each of the two caches
    Q_INVOKABLE int cachedShares() const;          // test hooks: how many entries each cache holds now
    Q_INVOKABLE int cachedImages() const;
    // The share of the rendered square that the opaque part covers horizontally (0..1).
    static qreal drawnShare(const QIcon &icon, const QString &key);
    static QIcon toIcon(const QVariant &v, QString *key);
signals:
    void changed();
protected:
    QSGNode *updatePaintNode(QSGNode *old, UpdatePaintNodeData *) override;
    void geometryChange(const QRectF &n, const QRectF &o) override;
private:
    QVariant m_icon;
    QColor m_tint;
    qreal m_drawn = 42, m_plate = 52, m_dpr = 1;
    bool m_dirty = true;
};
