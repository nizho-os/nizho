// The cover in Crest: one picture that grows from the tab into the panel, drawn into any rectangle, with the
// panel's own lower left corner cut out of it (Qt's software renderer cannot clip a picture to a curve).
// Without a picture it is a tile with the player's icon, or a note. QML: `import Crest`, `Cover {}`, and `PathIcon {}`.
#pragma once
#include <QImage>
#include <QList>
#include <QPointer>
#include <QQuickPaintedItem>
#include <QSvgRenderer>

// One SVG path (256 x 256) in one colour. Not a QML Shape: Qt's software renderer (6.11) draws a Shape that lies
// wholly outside its clip as if there were none, so an icon would stand beside the panel while it opens.
class PathIcon : public QQuickPaintedItem
{
    Q_OBJECT
    Q_PROPERTY(QString path MEMBER m_path WRITE setPath NOTIFY changed)
    Q_PROPERTY(QColor color MEMBER m_color WRITE setColor NOTIFY changed)
    Q_PROPERTY(QSizeF box MEMBER m_box WRITE setBox NOTIFY changed)   // the path fills this much of the item; empty: all of it

public:
    explicit PathIcon(QQuickItem *parent = nullptr) : QQuickPaintedItem(parent) {}
    void setPath(const QString &path);
    void setColor(const QColor &color);
    void setBox(const QSizeF &box);
    void paint(QPainter *p) override;
    static QByteArray svg(const QString &path, const QColor &color);

signals:
    void changed();

private:
    void read();
    QString m_path;
    QColor m_color;
    QSizeF m_box;
    QSvgRenderer m_svg;
};

class Cover : public QQuickPaintedItem
{
    Q_OBJECT
    // the picture wanted next, an image:// address. It is read off the GUI thread, once, at `box` px, and
    // stays unseen until show(). "" = none: ready at once.
    Q_PROPERTY(QString next READ next WRITE setNext NOTIFY nextChanged)
    Q_PROPERTY(bool ready READ ready NOTIFY readyChanged)
    Q_PROPERTY(bool pictured READ pictured NOTIFY shownChanged)
    Q_PROPERTY(QString icon READ icon WRITE setIcon NOTIFY iconChanged)
    Q_PROPERTY(QString note MEMBER m_note WRITE setNote)              // an SVG path, 256 x 256
    Q_PROPERTY(QSize box MEMBER m_box WRITE setBox)
    Q_PROPERTY(QRectF r MEMBER m_r WRITE setR)                        // where, in this item
    Q_PROPERTY(QPointF corner MEMBER m_corner WRITE setCorner)        // the panel's lower left corner, and its curve
    Q_PROPERTY(qreal cut MEMBER m_cut WRITE setCut)
    Q_PROPERTY(qreal k MEMBER m_k WRITE setK)                         // 0 the one before .. 1 the one now
    Q_PROPERTY(qreal shift MEMBER m_shift WRITE setShift)             // the new one is this far to the side
    Q_PROPERTY(QColor tile MEMBER m_tile WRITE setTile)
    Q_PROPERTY(qreal tileShown MEMBER m_tileShown WRITE setTileShown) // 0 in the tab: the icon stands alone
    Q_PROPERTY(QColor ink MEMBER m_ink WRITE setInk)
    Q_PROPERTY(qreal iconSize MEMBER m_iconSize WRITE setIconSize)
    Q_PROPERTY(qreal noteSize MEMBER m_noteSize WRITE setNoteSize)
public:
    explicit Cover(QQuickItem *parent = nullptr);
    void paint(QPainter *p) override;

    QString next() const { return m_next; }
    void setNext(const QString &address);
    bool ready() const { return m_ready; }
    bool pictured() const { return !m_now.isEmpty(); }
    QString icon() const { return m_icon; }
    void setIcon(const QString &address);
    void setNote(const QString &path);
    void setR(const QRectF &v) { set(m_r, v); }
    void setCorner(const QPointF &v) { set(m_corner, v); }
    void setCut(qreal v) { set(m_cut, v); }
    void setK(qreal v);
    void setShift(qreal v) { set(m_shift, v); }
    void setTile(const QColor &v) { set(m_tile, v); }
    void setTileShown(qreal v) { set(m_tileShown, v); }
    void setInk(const QColor &v);
    void setIconSize(qreal v) { set(m_iconSize, v); }
    void setBox(const QSize &v);
    void setNoteSize(qreal v) { set(m_noteSize, v); }

    // the picture that was loaded takes the place of the one shown, which stays below it until k is 1
    Q_INVOKABLE void show();
    // nothing of any picture is kept, and one on its way is thrown away
    Q_INVOKABLE void clear();

    // the picture halved again and again, so a small cover is as clean as a large one
    using Levels = QList<QImage>;
    static Levels levels(QImage img);
    static const QImage &levelFor(const Levels &l, qreal devicePx);
    const Levels &now() const { return m_now; }

signals:
    void nextChanged();
    void readyChanged();
    void shownChanged();
    void iconChanged();

private:
    template<typename T> void set(T &to, const T &v) { if (to != v) { to = v; update(); } }
    void load(const QString &address, bool forIcon);
    void arrived(quint64 serial, bool forIcon, const Levels &l);
    void picture(QPainter *p, const Levels &l, const QRectF &to, qreal opacity, qreal dx, const QPainterPath &inside) const;
    void face(QPainter *p, const Levels &l, qreal opacity, qreal dx, const QPainterPath &inside);

    QString m_next, m_nowIs, m_icon, m_note;
    bool m_ready = true, m_hadBefore = false;
    Levels m_loaded, m_now, m_before, m_iconImg;
    quint64 m_serial = 0, m_iconSerial = 0;
    QSize m_box;
    QRectF m_r;
    QPointF m_corner;
    qreal m_cut = 0, m_k = 1, m_shift = 0, m_tileShown = 0, m_iconSize = 22, m_noteSize = 20;
    QColor m_tile, m_ink;
    QSvgRenderer m_noteSvg;
};
