#include "cover.h"
#include <QPainter>
#include <QPainterPath>
#include <QQmlEngine>
#include <QQuickImageProvider>
#include <QQuickWindow>
#include <QThreadPool>
#include <QUrl>
#include <QtMath>

QByteArray PathIcon::svg(const QString &path, const QColor &color)
{
    return QStringLiteral("<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 256 256'><path fill='%1' d='%2'/></svg>").arg(color.name(), path).toUtf8();
}
void PathIcon::setPath(const QString &path)
{
    if (path == m_path) return;
    m_path = path;
    read();
}
void PathIcon::setColor(const QColor &color)
{
    if (color == m_color) return;
    m_color = color;
    read();
}
void PathIcon::setBox(const QSizeF &box)
{
    if (box == m_box) return;
    m_box = box;
    emit changed();
    update();
}
void PathIcon::read()
{
    if (!m_path.isEmpty()) m_svg.load(svg(m_path, m_color));
    emit changed();
    update();
}
void PathIcon::paint(QPainter *p)
{
    if (m_path.isEmpty() || !m_svg.isValid()) return;
    p->setRenderHint(QPainter::Antialiasing);
    m_svg.render(p, m_box.isEmpty() ? boundingRect() : QRectF(QPointF(), m_box));
}

Cover::Cover(QQuickItem *parent) : QQuickPaintedItem(parent) {}

Cover::Levels Cover::levels(QImage img)
{
    Levels l;
    if (img.isNull() || (img.width() <= 1 && img.height() <= 1)) return l;   // 1x1: the provider has none
    img = img.convertToFormat(img.hasAlphaChannel() ? QImage::Format_ARGB32_Premultiplied : QImage::Format_RGB32);
    l << img;
    while (qMin(l.last().width(), l.last().height()) > 40)
        l << l.last().scaled(l.last().width() / 2, l.last().height() / 2, Qt::IgnoreAspectRatio, Qt::SmoothTransformation);
    return l;
}

const QImage &Cover::levelFor(const Levels &l, qreal devicePx)
{
    int n = 0;
    while (n + 1 < l.size() && l[n + 1].width() >= devicePx) ++n;
    return l[n];
}

void Cover::load(const QString &address, bool forIcon)
{
    const quint64 serial = forIcon ? ++m_iconSerial : ++m_serial;
    const QUrl url(address);
    QQmlEngine *engine = qmlEngine(this);
    QQmlImageProviderBase *base = engine && url.scheme() == QLatin1String("image") ? engine->imageProvider(url.host()) : nullptr;
    if (!base || base->imageType() != QQmlImageProviderBase::Image) { arrived(serial, forIcon, {}); return; }
    auto *provider = static_cast<QQuickImageProvider *>(base);
    const QString id = url.path().mid(1);
    const QSize box = m_box.isEmpty() ? QSize(300, 260) : m_box;
    // The engine owns the provider and outlives the windows; the item may go first.
    QThreadPool::globalInstance()->start([provider, id, box, serial, forIcon, self = QPointer<Cover>(this)] {
        QSize size;
        const Levels l = levels(provider->requestImage(id, &size, box));
        QMetaObject::invokeMethod(qGuiApp, [self, serial, forIcon, l] { if (self) self->arrived(serial, forIcon, l); }, Qt::QueuedConnection);
    });
}

void Cover::arrived(quint64 serial, bool forIcon, const Levels &l)
{
    if (serial != (forIcon ? m_iconSerial : m_serial)) return;   // another one is wanted by now, or none
    if (forIcon) { m_iconImg = l; update(); return; }
    if (m_ready) {     // the same picture again, for a larger box
        if (l.isEmpty()) return;
        if (m_nowIs == m_next && !m_now.isEmpty()) { m_now = l; update(); }
        m_loaded = l;
        return;
    }
    m_loaded = l;
    m_ready = true;
    emit readyChanged();
}

void Cover::setNext(const QString &address)
{
    if (address == m_next) return;
    m_next = address;
    m_loaded.clear();
    const bool was = m_ready;
    m_ready = address.isEmpty();
    if (was != m_ready) emit readyChanged();
    if (address.isEmpty()) ++m_serial;
    else load(address, false);
    emit nextChanged();
}

// The screen's scale went up, or the panel is on a sharper screen now: what was read is too small for it.
void Cover::setBox(const QSize &v)
{
    if (v == m_box) return;
    const bool larger = v.width() > m_box.width() || v.height() > m_box.height();
    m_box = v;
    if (!larger) return;
    if (!m_next.isEmpty()) load(m_next, false);
    if (!m_icon.isEmpty()) load(m_icon, true);
}

void Cover::setIcon(const QString &address)
{
    if (address == m_icon) return;
    m_icon = address;
    if (address.isEmpty()) { ++m_iconSerial; m_iconImg.clear(); update(); }   // the name of the app is in it: gone at once
    else load(address, true);
    emit iconChanged();
}

void Cover::setNote(const QString &path)
{
    if (path == m_note) return;
    m_note = path;
    m_noteSvg.load(PathIcon::svg(path, m_ink));
    update();
}

void Cover::setInk(const QColor &v)
{
    if (v == m_ink) return;
    m_ink = v;
    const QString path = m_note;
    m_note.clear();
    setNote(path);
}

void Cover::setK(qreal v)
{
    if (v >= 1 && !m_before.isEmpty()) m_before.clear();   // nothing is seen of it any more
    if (v >= 1) m_hadBefore = false;
    set(m_k, v);
}

void Cover::show()
{
    m_before = m_now;
    m_hadBefore = true;
    m_now = m_loaded;
    m_nowIs = m_next;
    update();
    emit shownChanged();
}

void Cover::clear()
{
    ++m_serial;
    m_next.clear();
    m_loaded.clear(); m_now.clear(); m_before.clear();
    m_hadBefore = false;
    m_ready = true;
    update();
    emit nextChanged();
    emit readyChanged();
    emit shownChanged();
}

// filled like Image.PreserveAspectCrop
void Cover::picture(QPainter *p, const Levels &l, const QRectF &to, qreal opacity, qreal dx, const QPainterPath &inside) const
{
    const qreal dpr = window() ? window()->effectiveDevicePixelRatio() : 1;
    const qreal aspect = qreal(l[0].width()) / l[0].height();
    const QImage &i = levelFor(l, qMax(to.width(), to.height() * aspect) * dpr);
    const qreal s = qMax(to.width() / i.width(), to.height() / i.height());
    QTransform t;
    t.translate(to.center().x() - i.width() * s / 2 + dx, to.center().y() - i.height() * s / 2);
    t.scale(s, s);
    QBrush br(i);
    br.setTransform(t);
    p->setOpacity(opacity);
    p->fillPath(inside, br);
}

void Cover::face(QPainter *p, const Levels &l, qreal opacity, qreal dx, const QPainterPath &inside)
{
    if (opacity <= 0) return;
    if (!l.isEmpty()) { picture(p, l, m_r, opacity, dx, inside); return; }
    if (m_tileShown > 0) {
        p->setOpacity(opacity * m_tileShown);
        p->fillPath(inside, m_tile);
    }
    const qreal size = m_iconImg.isEmpty() ? m_noteSize : m_iconSize;
    const QRectF at(m_r.center().x() - size / 2 + dx, m_r.center().y() - size / 2, size, size);
    if (!m_iconImg.isEmpty()) {
        QPainterPath all;
        all.addRect(at);
        picture(p, m_iconImg, at, opacity, 0, all);
    } else if (m_noteSvg.isValid()) {
        p->setOpacity(opacity);
        m_noteSvg.render(p, at);
    }
}

void Cover::paint(QPainter *p)
{
    p->setRenderHints(QPainter::Antialiasing | QPainter::SmoothPixmapTransform);
    QPainterPath inside;
    inside.addRect(m_r);
    if (m_r.left() < m_corner.x() + m_cut && m_r.bottom() > m_corner.y() - m_cut) {
        // left and below the panel's corner there is no panel: the same curve as in Contour.js
        const qreal far = 1e4;
        QPainterPath panel;
        panel.moveTo(m_corner.x(), -far);
        panel.lineTo(m_corner.x(), m_corner.y() - m_cut);
        panel.quadTo(m_corner, QPointF(m_corner.x() + m_cut, m_corner.y()));
        panel.lineTo(far, m_corner.y());
        panel.lineTo(far, -far);
        panel.closeSubpath();
        inside = inside.intersected(panel);
    }
    if (m_k < 1 && m_hadBefore) face(p, m_before, 1, 0, inside);
    face(p, m_now, m_hadBefore ? m_k : 1, m_shift, inside);
}
