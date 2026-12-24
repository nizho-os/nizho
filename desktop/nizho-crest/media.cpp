#include "media.h"
#include <QBuffer>
#include <QDBusArgument>
#include <QDBusConnection>
#include <QDBusConnectionInterface>
#include <QDBusObjectPath>
#include <QDBusPendingCallWatcher>
#include <QDBusPendingReply>
#include <QDBusServiceWatcher>
#include <QDir>
#include <QFileInfo>
#include <QIcon>
#include <QRegularExpression>
#include <QImageReader>
#include <QStandardPaths>
#include <QUrl>
#include <fcntl.h>
#include <sys/stat.h>
#include <unistd.h>

static const QString PREFIX = QStringLiteral("org.mpris.MediaPlayer2.");
static const QString OBJECT = QStringLiteral("/org/mpris/MediaPlayer2");
static const QString ROOT = QStringLiteral("org.mpris.MediaPlayer2");
static const QString PLAYER = QStringLiteral("org.mpris.MediaPlayer2.Player");
static const QString PROPS = QStringLiteral("org.freedesktop.DBus.Properties");

constexpr int MAX_PLAYERS = 8;
constexpr int MAX_TEXT = 200;                  // characters kept of a title or an artist
constexpr qint64 MAX_ART_BYTES = 8 << 20;
constexpr int MAX_ART_SIDE = 6000;
constexpr int GATHER_MS = 80;                  // a burst of changes becomes one update
constexpr int LINGER_MS = 30000;               // the tab stays this long after a pause

// ---- one player ----
MediaPlayer::MediaPlayer(Media *media, const QString &s) : QObject(media), service(s), m(media)
{
    auto bus = QDBusConnection::sessionBus();
    bus.connect(service, OBJECT, PROPS, QStringLiteral("PropertiesChanged"), this,
                SLOT(propertiesChanged(QString,QVariantMap,QStringList)));
    bus.connect(service, OBJECT, PLAYER, QStringLiteral("Seeked"), this, SLOT(seeked(qlonglong)));
    identity = Media::clean(service.mid(PREFIX.size()).section(QLatin1Char('.'), 0, 0));
    get(ROOT, QStringLiteral("Identity"));
    get(ROOT, QStringLiteral("DesktopEntry"));
    askAll();
}

MediaPlayer::~MediaPlayer()
{
    auto bus = QDBusConnection::sessionBus();
    bus.disconnect(service, OBJECT, PROPS, QStringLiteral("PropertiesChanged"), this,
                   SLOT(propertiesChanged(QString,QVariantMap,QStringList)));
    bus.disconnect(service, OBJECT, PLAYER, QStringLiteral("Seeked"), this, SLOT(seeked(qlonglong)));
}

void MediaPlayer::get(const QString &iface, const QString &name)
{
    QDBusMessage q = QDBusMessage::createMethodCall(service, OBJECT, PROPS, QStringLiteral("Get"));
    q << iface << name;
    auto *w = new QDBusPendingCallWatcher(QDBusConnection::sessionBus().asyncCall(q, 2000), this);
    connect(w, &QDBusPendingCallWatcher::finished, this, [this, name](QDBusPendingCallWatcher *c) {
        const QDBusPendingReply<QDBusVariant> r = *c;
        c->deleteLater();
        if (name == QLatin1String("Position")) {
            askingPosition = false;
            if (r.isError()) return;
            position = qMax<qint64>(0, r.value().variant().toLongLong());
            stamp = m->now();
            positionSeen = true;
            m->positionKnown(this);
            return;
        }
        const QString v = r.isError() ? QString() : Media::clean(r.value().variant().toString());
        if (v.isEmpty()) return;
        (name == QLatin1String("DesktopEntry") ? desktopEntry : identity) = v;
        m->touched();
    });
}

void MediaPlayer::askPosition()
{
    if (askingPosition) return;
    askingPosition = true;
    get(PLAYER, QStringLiteral("Position"));
}

void MediaPlayer::askAll()
{
    if (askingAll) return;
    askingAll = true;
    QDBusMessage q = QDBusMessage::createMethodCall(service, OBJECT, PROPS, QStringLiteral("GetAll"));
    q << PLAYER;
    auto *w = new QDBusPendingCallWatcher(QDBusConnection::sessionBus().asyncCall(q, 2000), this);
    connect(w, &QDBusPendingCallWatcher::finished, this, [this](QDBusPendingCallWatcher *c) {
        const QDBusPendingReply<QVariantMap> r = *c;
        c->deleteLater();
        askingAll = false;
        if (r.isError()) return;
        apply(r.value());
        askPosition();
    });
}

void MediaPlayer::propertiesChanged(const QString &iface, const QVariantMap &changed, const QStringList &invalidated)
{
    if (iface != PLAYER) return;
    apply(changed);
    if (!invalidated.isEmpty()) askAll();
}

void MediaPlayer::seeked(qlonglong p)
{
    position = qMax<qint64>(0, p);
    stamp = m->now();
    positionSeen = true;
    m->positionKnown(this);
}

void MediaPlayer::apply(const QVariantMap &p)
{
    auto flag = [&](const char *name, bool &to) {
        const auto it = p.constFind(QLatin1String(name));
        if (it != p.constEnd() && it->metaType().id() == QMetaType::Bool) to = it->toBool();
    };
    flag("CanControl", canControl);
    flag("CanGoPrevious", canPrevious);
    flag("CanGoNext", canNext);
    flag("CanPlay", canPlay);
    flag("CanPause", canPause);

    bool newTrack = false, startedNow = false;
    if (const auto it = p.constFind(QStringLiteral("Metadata"));
        it != p.constEnd() && it->metaType().id() == qMetaTypeId<QDBusArgument>()
        && it->value<QDBusArgument>().currentSignature() == QLatin1String("a{sv}")) {
        const QVariantMap md = qdbus_cast<QVariantMap>(it->value<QDBusArgument>());
        const QString t = Media::clean(md.value(QStringLiteral("xesam:title")).toString());
        const QVariant by = md.value(QStringLiteral("xesam:artist"));
        QString a;
        if (by.metaType().id() == QMetaType::QStringList) a = Media::clean(by.toStringList().mid(0, 8).join(QStringLiteral(", ")));
        else if (by.metaType().id() == QMetaType::QString) a = Media::clean(by.toString());
        const QVariant idv = md.value(QStringLiteral("mpris:trackid"));
        const QString id = idv.metaType().id() == qMetaTypeId<QDBusObjectPath>()
            ? idv.value<QDBusObjectPath>().path().left(512) : idv.toString().left(512);
        newTrack = id != trackId || t != title;
        trackId = id;
        title = t;
        artist = a;
        length = qMax<qint64>(0, md.value(QStringLiteral("mpris:length")).toLongLong());
        artPath = Media::localArt(md.value(QStringLiteral("mpris:artUrl")).toString());
    }
    if (const auto it = p.constFind(QStringLiteral("PlaybackStatus")); it != p.constEnd()) {
        const QString s = it->toString();
        if ((s == QLatin1String("Playing") || s == QLatin1String("Paused") || s == QLatin1String("Stopped")) && s != status) {
            // keep the place reached so far before the clock stops or starts
            if (status == QLatin1String("Playing")) position += qint64((m->now() - stamp) * 1000 * rate);
            stamp = m->now();
            startedNow = s == QLatin1String("Playing");
            status = s;
            if (!startedNow) askPosition();
        }
    }
    if (const auto it = p.constFind(QStringLiteral("Rate")); it != p.constEnd()) {
        const double r = it->toDouble();
        rate = r > 0 && r <= 16 ? r : 1;
    }
    if (const auto it = p.constFind(QStringLiteral("Position")); it != p.constEnd()) {
        position = qMax<qint64>(0, it->toLongLong());
        positionSeen = true;
        stamp = m->now();
    } else if (newTrack) {
        position = 0;
        stamp = m->now();
        if (!askingAll) askPosition();
    }
    if (startedNow) { m->started(this); askPosition(); }
    m->touched();
}

// ---- text and pictures from players ----
QString Media::clean(const QString &s)
{
    QString out;
    for (const QChar c : s.left(MAX_TEXT * 4)) {
        const ushort u = c.unicode();
        // direction overrides and isolates could turn the rest of the line around
        if ((u >= 0x202a && u <= 0x202e) || (u >= 0x2066 && u <= 0x2069)) continue;
        out += c.category() == QChar::Other_Control || u == 0x2028 || u == 0x2029 ? QLatin1Char(' ') : c;
    }
    out = out.simplified();
    if (out.size() > MAX_TEXT) {
        out.truncate(MAX_TEXT);
        if (out.back().isHighSurrogate()) out.chop(1);
    }
    return out;
}

// The real path of a file:// picture inside a place a player may use, or nothing.
QString Media::localArt(const QString &url)
{
    if (url.size() > 4096) return {};
    const QUrl u(url, QUrl::StrictMode);
    if (u.scheme() != QLatin1String("file") || !(u.host().isEmpty() || u.host() == QLatin1String("localhost"))) return {};
    const QString real = QFileInfo(u.path(QUrl::FullyDecoded)).canonicalFilePath();   // links are followed first
    if (real.isEmpty()) return {};
    const QString home = QDir::homePath();
    QStringList roots{QStringLiteral("/tmp"),
                      QStandardPaths::writableLocation(QStandardPaths::RuntimeLocation),
                      QStandardPaths::writableLocation(QStandardPaths::GenericCacheLocation),
                      QStandardPaths::writableLocation(QStandardPaths::GenericDataLocation),
                      QStandardPaths::writableLocation(QStandardPaths::MusicLocation),
                      home + QStringLiteral("/.var/app"), home + QStringLiteral("/.mozilla"),
                      home + QStringLiteral("/.config")};
    for (const QString &root : std::as_const(roots)) {
        const QString r = QFileInfo(root).canonicalFilePath();
        // a folder that is the home folder or "/" (an unset user directory) would open everything
        if (r.isEmpty() || r == QLatin1String("/") || r == QFileInfo(home).canonicalFilePath()) continue;
        if (real.startsWith(r + QLatin1Char('/'))) return real;
    }
    return {};
}

// The icon name of the installed application a player says it is: its desktop file is looked up by
// a name with no path in it, and only an icon name (never a file) is taken from it.
QString Media::iconName(const QString &entry)
{
    static const QRegularExpression plain(QStringLiteral("^[A-Za-z0-9_][A-Za-z0-9._-]{0,199}$"));
    if (!plain.match(entry).hasMatch()) return {};
    QFile f(QStandardPaths::locate(QStandardPaths::ApplicationsLocation, entry + QStringLiteral(".desktop")));
    if (f.fileName().isEmpty() || !f.open(QIODevice::ReadOnly)) return {};
    bool inEntry = false;
    for (int lines = 0; lines < 2000 && !f.atEnd(); ++lines) {
        const QByteArray line = f.readLine(4096).trimmed();
        if (line.startsWith('[')) inEntry = line == "[Desktop Entry]";
        else if (inEntry && line.startsWith("Icon=")) {
            const QString name = QString::fromUtf8(line.mid(5));
            return plain.match(name).hasMatch() ? name : QString();
        }
    }
    return {};
}

MediaArt::MediaArt() : QQuickImageProvider(QQuickImageProvider::Image, QQmlImageProviderBase::ForceAsynchronousImageLoading) {}

void MediaArt::set(const QString &p)
{
    QMutexLocker lock(&mutex);
    path = p;
}

void MediaArt::setIcon(const QImage &i)
{
    QMutexLocker lock(&mutex);
    icon = i;
}

QImage MediaArt::load(const QString &file, const QSize &box)
{
    // O_NONBLOCK: a pipe put where the picture should be must not stop the thread
    const int fd = ::open(QFile::encodeName(file).constData(), O_RDONLY | O_NONBLOCK | O_NOCTTY | O_CLOEXEC | O_NOFOLLOW);
    if (fd < 0) return {};
    struct stat st{};
    QByteArray data;
    if (::fstat(fd, &st) == 0 && S_ISREG(st.st_mode) && st.st_size > 0 && st.st_size <= MAX_ART_BYTES) {
        data.resize(st.st_size);
        qint64 got = 0;
        while (got < data.size()) {
            const ssize_t n = ::read(fd, data.data() + got, data.size() - got);
            if (n <= 0) break;
            got += n;
        }
        data.truncate(got);
    }
    ::close(fd);
    // the kind is read from the first bytes: no other picture reader (SVG among them) is tried
    const char *format = data.startsWith("\x89PNG\r\n\x1a\n") ? "png"
                       : data.startsWith("\xff\xd8\xff") ? "jpeg"
                       : data.startsWith("RIFF") && data.mid(8, 4) == "WEBP" ? "webp" : nullptr;
    if (!format) return {};
    QBuffer buf(&data);
    QImageReader reader(&buf, format);
    reader.setAutoDetectImageFormat(false);
    const QSize s = reader.size();
    if (!s.isValid() || s.width() > MAX_ART_SIDE || s.height() > MAX_ART_SIDE) return {};
    // large enough to fill the box, never enlarged
    const QSize fill = s.scaled(box, Qt::KeepAspectRatioByExpanding);
    if (fill.width() < s.width()) reader.setScaledSize(fill.boundedTo(QSize(2048, 2048)));
    return reader.read();
}

QImage MediaArt::requestImage(const QString &id, QSize *size, const QSize &requested)
{
    QString file;
    QImage img;
    {
        QMutexLocker lock(&mutex);
        if (id.startsWith(QLatin1String("icon/"))) img = icon;
        else file = path;
    }
    if (!file.isEmpty()) img = load(file, requested.isValid() ? requested : QSize(808, 568));
    if (img.isNull()) img = QImage(1, 1, QImage::Format_ARGB32_Premultiplied), img.fill(0);   // the page reads 1x1 as none
    if (size) *size = img.size();
    return img;
}

// ---- the players together ----
Media::Media(QObject *parent) : QObject(parent), provider(new MediaArt)
{
    clock.start();
    gather.setSingleShot(true);
    gather.setInterval(GATHER_MS);
    connect(&gather, &QTimer::timeout, this, &Media::publish);
    linger.setSingleShot(true);
    linger.setInterval(LINGER_MS);
#ifdef CREST_TEST_HOOKS
    // test builds only: the live test cannot wait half a minute
    if (qEnvironmentVariableIsSet("CREST_LINGER_MS")) linger.setInterval(qEnvironmentVariableIntValue("CREST_LINGER_MS"));
#endif
    connect(&linger, &QTimer::timeout, this, &Media::publish);
}

void Media::start()
{
    auto bus = QDBusConnection::sessionBus();
    if (!bus.interface()) return;
    // a trailing * watches the whole namespace
    auto *watch = new QDBusServiceWatcher(PREFIX.chopped(1) + QStringLiteral("*"), bus, QDBusServiceWatcher::WatchForOwnerChange, this);
    connect(watch, &QDBusServiceWatcher::serviceOwnerChanged, this, &Media::ownerChanged);
    const QStringList names = bus.interface()->registeredServiceNames().value();
    for (const QString &n : names)
        if (n.startsWith(PREFIX)) add(n);
}

void Media::ownerChanged(const QString &name, const QString &, const QString &newOwner)
{
    if (!name.startsWith(PREFIX)) return;
    remove(name);
    if (!newOwner.isEmpty()) add(name);
}

void Media::add(const QString &service)
{
    if (byName.contains(service) || byName.size() >= MAX_PLAYERS) return;
    byName.insert(service, new MediaPlayer(this, service));
}

void Media::remove(const QString &service)
{
    MediaPlayer *p = byName.take(service);
    if (!p) return;
    if (service == chosen) chosen.clear();
    if (service == current) { current.clear(); wasPlaying = false; linger.stop(); }   // gone: no waiting
    delete p;
    publish();
}

void Media::touched()
{
    if (!gather.isActive()) gather.start();
}

void Media::started(MediaPlayer *p)
{
    p->lastPlayed = ++order;
    chosen.clear();   // the newest one to play is what the person listens to
}

void Media::positionKnown(MediaPlayer *p)
{
    if (p->service != current) return;
    ++rev;
    emit positionChanged();
}

void Media::publish()
{
    gather.stop();
    // the chosen one, else the latest to start among the playing, else among the paused
    MediaPlayer *best = byName.value(chosen, nullptr);
    if (best && best->status == QLatin1String("Stopped")) best = nullptr;
    if (!best)
        for (MediaPlayer *p : std::as_const(byName)) {
            if (p->status != QLatin1String("Playing") && p->status != QLatin1String("Paused")) continue;
            const bool pp = p->status == QLatin1String("Playing");
            const bool bp = best && best->status == QLatin1String("Playing");
            if (!best || (pp && !bp) || (pp == bp && p->lastPlayed > best->lastPlayed)) best = p;
        }
    const QString was = current;
    current = best ? best->service : QString();
    if (current != was && best) best->askPosition();

    // the tab: while it plays, and for a while after a pause
    const bool isPlaying = playing();
    if (isPlaying || !best || best->status != QLatin1String("Paused")) linger.stop();
    else if (wasPlaying) linger.start();
    wasPlaying = isPlaying;

    const QString pic = best ? best->artPath : QString();
    if (pic != artPath) {
        artPath = pic;
        provider->set(pic);
        artUrl = pic.isEmpty() ? QString() : QStringLiteral("image://media-art/%1").arg(++artSerial);
    }
    const bool l = isPlaying || linger.isActive();
    const bool turned = l != isLive;
    isLive = l;
    // the player's own icon stands in for a missing picture (drawn here: themes are for this thread)
    const QString entry = best ? best->desktopEntry : QString();
    if (entry != iconEntry) {
        iconEntry = entry;
        const QString name = iconName(entry);
        const QImage img = name.isEmpty() ? QImage() : QIcon::fromTheme(name).pixmap(QSize(256, 256), 1.0).toImage();
        provider->setIcon(img);
        iconUrl = img.isNull() ? QString() : QStringLiteral("image://media-art/icon/%1").arg(++iconSerial);
    }

    emit changed();
    ++rev;
    emit positionChanged();
    if (turned) emit liveChanged();
}

bool Media::playing() const { return cur() && cur()->status == QLatin1String("Playing"); }
QString Media::title() const
{
    const MediaPlayer *p = cur();
    return !p ? QString() : p->title.isEmpty() ? p->identity : p->title;
}
QString Media::artist() const { return cur() ? cur()->artist : QString(); }
double Media::length() const { return cur() ? double(cur()->length) : 0; }
bool Media::hasPosition() const { return cur() && cur()->positionSeen; }
bool Media::canPrevious() const { return cur() && cur()->canControl && cur()->canPrevious; }
bool Media::canNext() const { return cur() && cur()->canControl && cur()->canNext; }
bool Media::canToggle() const { return cur() && cur()->canControl && (playing() ? cur()->canPause : cur()->canPlay); }

QVariantList Media::players() const
{
    QVariantList out;
    for (const MediaPlayer *p : std::as_const(byName))
        if (p->status == QLatin1String("Playing") || p->status == QLatin1String("Paused"))
            out << QVariantMap{{QStringLiteral("service"), p->service}, {QStringLiteral("name"), p->identity},
                               {QStringLiteral("current"), p->service == current}};
    return out;
}

double Media::position() const
{
    const MediaPlayer *p = cur();
    if (!p) return 0;
    double at = p->position + (playing() ? (now() - p->stamp) * 1000.0 * p->rate : 0);
    return p->length > 0 ? qMin(at, double(p->length)) : at;
}

void Media::refreshPosition() { if (cur()) cur()->askPosition(); }

void Media::call(const char *method)
{
    if (current.isEmpty()) return;
    QDBusConnection::sessionBus().asyncCall(QDBusMessage::createMethodCall(current, OBJECT, PLAYER, QLatin1String(method)), 2000);
}
void Media::toggle() { if (canToggle()) call("PlayPause"); }
void Media::previous() { if (canPrevious()) call("Previous"); }
void Media::next() { if (canNext()) call("Next"); }

void Media::select(const QString &service)
{
    if (!byName.contains(service)) return;
    chosen = service;
    publish();
}
