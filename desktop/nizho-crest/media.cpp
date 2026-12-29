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
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QMap>
#include <QStandardPaths>
#include <QThread>
#include <QUrl>
#include <fcntl.h>
#include <sys/stat.h>
#include <unistd.h>

static const QString PREFIX = QStringLiteral("org.mpris.MediaPlayer2.");
static const QString OBJECT = QStringLiteral("/org/mpris/MediaPlayer2");
static const QString ROOT = QStringLiteral("org.mpris.MediaPlayer2");
static const QString PLAYER = QStringLiteral("org.mpris.MediaPlayer2.Player");
static const QString PROPS = QStringLiteral("org.freedesktop.DBus.Properties");
// The privacy dots: `Captures` lists what uses camera, microphone and screen (PipeWire).
#ifndef CREST_PRIVACY_BUS
#define CREST_PRIVACY_BUS "org.nizho.PrivacyIndicator"
#define CREST_PRIVACY_PATH "/org/nizho/PrivacyIndicator"
#endif
static const QString PRIVACY = QStringLiteral(CREST_PRIVACY_BUS);
static const QString PRIVACY_PATH = QStringLiteral(CREST_PRIVACY_PATH);

constexpr int MAX_PLAYERS = 8;                 // offered in the switch
constexpr int MAX_WATCHED = 64;                // listened to: any of them can be the one that plays
constexpr int MAX_TEXT = 200;                  // characters kept of a title or an artist
constexpr qint64 MAX_ART_BYTES = 8 << 20;
// A PNG is decoded whole before it is made smaller: 3000 a side is 34 MiB for a moment (6000 was
// 137). The tile is 404 x 284 px, 1212 x 852 at 300 %, so nothing that is shown is lost.
constexpr int MAX_ART_SIDE = 3000;
constexpr int ART_GAP_MS = 1000;               // a new picture at most once a second
constexpr qint64 MAX_TIME_US = 100LL * 24 * 3600 * 1000000;   // 100 days: places beyond are cut
constexpr qint64 MAX_LENGTH_US = 24LL * 3600 * 1000000;       // lengths beyond are none
constexpr int MAX_CAPTURES_TEXT = 256 << 10, MAX_HISTORY_TEXT = 512 << 10;
// Dots that are there but gave no answer are asked again after 5, 15 and 45 seconds, then no more
// until they send something. Nothing is asked while they have answered.
constexpr int DOTS_RETRY_MS[] = {5000, 15000, 45000};

// A player can send any number as a place or a length; adding to one near the largest would overflow.
qint64 Media::time(qlonglong us) { return qBound<qint64>(0, us, MAX_TIME_US); }
qint64 Media::lengthOf(qlonglong us) { return us > 0 && us <= MAX_LENGTH_US ? us : 0; }
static qint64 timeOf(qlonglong us) { return Media::time(us); }
// A player can have its name on the bus a moment before it answers (Firefox does). What it said then is
// lost, and it only sends what changes later, so it is asked again this often and then no more.
constexpr int PLAYER_RETRY_MS[] = {500, 2000, 5000};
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
            position = timeOf(r.value().variant().toLongLong());
            stamp = m->now();
            positionSeen = true;
            m->positionKnown(this);
            return;
        }
        const QString v = r.isError() ? QString() : Media::clean(r.value().variant().toString());
        if (v.isEmpty()) return;
        if (name == QLatin1String("DesktopEntry")) setEntry(v);
        else identity = v;
        m->touched();
    });
}

void MediaPlayer::setEntry(const QString &entry)
{
    desktopEntry = entry;
    appName = Media::appName(entry);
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
        if (r.isError()) {
            if (retries < int(std::size(PLAYER_RETRY_MS)))
                QTimer::singleShot(PLAYER_RETRY_MS[retries++], this, [this] {
                    get(ROOT, QStringLiteral("Identity"));
                    get(ROOT, QStringLiteral("DesktopEntry"));
                    askAll();
                });
            return;
        }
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
    position = timeOf(p);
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
    flag("CanSeek", canSeek);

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
        trackIsPath = idv.metaType().id() == qMetaTypeId<QDBusObjectPath>() && id.startsWith(QLatin1Char('/')) && id.size() < 512
            && id != QLatin1String("/org/mpris/MediaPlayer2/TrackList/NoTrack");
        title = t;
        artist = a;
        length = Media::lengthOf(md.value(QStringLiteral("mpris:length")).toLongLong());
        // kept as text: the path is followed on the image thread, when the picture is asked for
        const QString pic = md.value(QStringLiteral("mpris:artUrl")).toString();
        artUrl = pic.size() <= 4096 ? pic : QString();
    }
    if (const auto it = p.constFind(QStringLiteral("PlaybackStatus")); it != p.constEnd()) {
        const QString s = it->toString();
        if ((s == QLatin1String("Playing") || s == QLatin1String("Paused") || s == QLatin1String("Stopped")) && s != status) {
            // keep the place reached so far before the clock stops or starts
            if (status == QLatin1String("Playing")) position = timeOf(position + qint64(qMin<double>((m->now() - stamp) * 1000.0 * rate, MAX_TIME_US)));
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
        position = timeOf(it->toLongLong());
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
QString Media::clean(const QString &s, int most)
{
    QString out;
    const QString in = s.left(qsizetype(most) * 4);
    for (qsizetype i = 0; i < in.size(); ++i) {
        const QChar c = in[i];
        const ushort u = c.unicode();
        // marks that turn the rest of the line around or cannot be seen: the same list as plain_text
        // in nizho-shell-common
        if ((u >= 0x202a && u <= 0x202e) || (u >= 0x2060 && u <= 0x206f) || u == 0x061c || u == 0x200b || u == 0x200e
            || u == 0x200f || u == 0xfeff || u == 0x00ad || u == 0x115f || u == 0x1160 || u == 0x3164 || u == 0xffa0
            || (u >= 0xfff9 && u <= 0xfffc)) continue;
        if (u == 0xdb40 && i + 1 < in.size() && in[i + 1].unicode() >= 0xdc00 && in[i + 1].unicode() <= 0xdc7f) { ++i; continue; }   // U+E0000 to U+E007F
        out += c.category() == QChar::Other_Control || u == 0x2028 || u == 0x2029 || u == 0x2800 ? QLatin1Char(' ') : c;
    }
    out = out.simplified();
    if (out.size() > most) {
        out.truncate(most);
        if (out.back().isHighSurrogate()) out.chop(1);
    }
    return out;
}

// Text only: the path in a file:// address of this machine. No file is touched.
QString MediaArt::localPath(const QString &url)
{
    if (url.isEmpty() || url.size() > 4096) return {};
    const QUrl u(url, QUrl::StrictMode);
    if (u.scheme() != QLatin1String("file") || !(u.host().isEmpty() || u.host() == QLatin1String("localhost"))) return {};
    const QString path = u.path(QUrl::FullyDecoded);
    return path.startsWith(QLatin1Char('/')) && !path.contains(QChar(0)) ? path : QString();
}

// A file system that can stop answering (a server that is gone) or that another program serves
// (FUSE: network folders opened in Dolphin, GVfs, the document portal, sshfs).
static bool fileSystemRefused(const QByteArray &type)
{
    static const char *const network[] = {"nfs", "nfs4", "cifs", "smb3", "smbfs", "9p", "ceph", "afs", "ncpfs", "ncp", "coda",
                                          "davfs", "glusterfs", "lustre", "gfs2", "ocfs2", "beegfs", "pvfs2", "orangefs",
                                          "autofs"};
    if (type.startsWith("fuse")) return true;
    for (const char *n : network)
        if (type == n) return true;
    return false;
}

QStringList MediaArt::refusedMounts(const QByteArray &mountinfo)
{
    // "36 35 98:0 /root /mount/point options ... - type source options"; a later mount on the same
    // point hides the earlier one (an automount that is mounted is its real file system)
    QMap<QString, bool> at;
    for (const QByteArray &line : mountinfo.split('\n')) {
        const int dash = line.indexOf(" - ");
        const QList<QByteArray> f = line.left(qMax(0, dash)).split(' ');
        if (dash < 0 || f.size() < 5) continue;
        QByteArray point = f[4], type = line.mid(dash + 3).split(' ').value(0);
        for (int i = 0; i + 3 < point.size(); ++i)   // \040 and the like
            if (point[i] == '\\') {
                bool ok = false;
                const int c = point.mid(i + 1, 3).toInt(&ok, 8);
                if (ok) point.replace(i, 4, QByteArray(1, char(c)));
            }
        at[QFile::decodeName(point)] = fileSystemRefused(type);
    }
    QStringList out;
    for (auto it = at.cbegin(); it != at.cend(); ++it)
        if (it.value()) out << it.key();
    return out;
}

std::atomic<int> MediaArt::fileWork{0};

QString MediaArt::resolve(const QString &path, const QStringList &refused)
{
    ++fileWork;
    if (!path.startsWith(QLatin1Char('/'))) return {};
    const QString runtime = QStandardPaths::writableLocation(QStandardPaths::RuntimeLocation);
    auto below = [](const QString &p, const QString &dir) {
        return p == dir || dir == QLatin1String("/") || p.startsWith(dir + QLatin1Char('/'));
    };
    auto barred = [&](const QString &p) {
        for (const QString &m : refused)
            if (below(p, m)) return true;
        // where those folders are mounted, also when they are not mounted at this moment
        if (!runtime.isEmpty() && p.startsWith(runtime + QLatin1Char('/'))) {
            const QString first = p.mid(runtime.size() + 1).section(QLatin1Char('/'), 0, 0);
            return first == QLatin1String("doc") || first == QLatin1String("gvfs") || first.startsWith(QLatin1String("kio-fuse"));
        }
        return false;
    };
    // realpath, one step at a time: each step is checked before the kernel is asked about it
    auto real = [&](const QString &in) -> QString {
        QStringList todo = in.split(QLatin1Char('/'), Qt::SkipEmptyParts);
        QString at;
        int links = 0;
        while (!todo.isEmpty()) {
            const QString part = todo.takeFirst();
            if (part == QLatin1String(".")) continue;
            if (part == QLatin1String("..")) { at.truncate(qMax(0, at.lastIndexOf(QLatin1Char('/')))); continue; }
            const QString next = at + QLatin1Char('/') + part;
            if (barred(next)) return {};
            const QByteArray name = QFile::encodeName(next);
            struct stat st{};
            if (::lstat(name.constData(), &st) != 0) return {};
            if (!S_ISLNK(st.st_mode)) { at = next; continue; }
            char buf[4096];
            const ssize_t n = ::readlink(name.constData(), buf, sizeof buf);
            if (n <= 0 || n >= ssize_t(sizeof buf) || ++links > 16) return {};
            const QString target = QFile::decodeName(QByteArray(buf, n));
            if (target.startsWith(QLatin1Char('/'))) at.clear();
            todo = target.split(QLatin1Char('/'), Qt::SkipEmptyParts) + todo;
            if (todo.size() > 256) return {};
        }
        return at;
    };
    const QString home = QDir::homePath(), realHome = real(home);
    QString file = real(path);
    // Nizho's Firefox gives the path it sees inside its sandbox, where ~/.mozilla is this folder of the home.
    const QString inside = home + QStringLiteral("/.mozilla/firefox/firefox-mpris/");
    if (file.isEmpty() && path.startsWith(inside))
        file = real(home + QStringLiteral("/.local/share/nizho/firefox-profile/firefox/firefox-mpris/") + path.mid(inside.size()));
    if (file.isEmpty()) return {};
    const QStringList roots{QStringLiteral("/tmp"), runtime,
                            QStandardPaths::writableLocation(QStandardPaths::GenericCacheLocation),
                            QStandardPaths::writableLocation(QStandardPaths::GenericDataLocation),
                            QStandardPaths::writableLocation(QStandardPaths::MusicLocation),
                            home + QStringLiteral("/.var/app"), home + QStringLiteral("/.mozilla"),
                            home + QStringLiteral("/.config")};
    for (const QString &root : roots) {
        const QString r = root.isEmpty() ? QString() : real(root);
        // a folder that is the home folder or "/" (an unset user directory) would open everything
        if (r.isEmpty() || r == realHome) continue;
        if (file.startsWith(r + QLatin1Char('/'))) return file;
    }
    return {};
}

static bool plainName(const QString &s)
{
    static const QRegularExpression plain(QStringLiteral("^[A-Za-z0-9_][A-Za-z0-9._-]{0,199}$"));
    return plain.match(s).hasMatch();
}

// One line of the desktop file of the installed application a player says it is: the file is looked
// up by a name with no path in it.
static QString fromDesktopFile(const QString &entry, const QByteArray &key)
{
    if (!plainName(entry)) return {};
    QString path = QStandardPaths::locate(QStandardPaths::ApplicationsLocation, entry + QStringLiteral(".desktop"));
    // Firefox calls itself "firefox", and its desktop file in the image has the longer name.
    if (path.isEmpty() && entry == QLatin1String("firefox"))
        path = QStandardPaths::locate(QStandardPaths::ApplicationsLocation, QStringLiteral("org.mozilla.firefox.desktop"));
    QFile f(path);
    if (f.fileName().isEmpty() || !f.open(QIODevice::ReadOnly)) return {};
    bool inEntry = false;
    for (int lines = 0; lines < 2000 && !f.atEnd(); ++lines) {
        const QByteArray line = f.readLine(4096).trimmed();
        if (line.startsWith('[')) inEntry = line == "[Desktop Entry]";
        else if (inEntry && line.startsWith(key + '=')) return QString::fromUtf8(line.mid(key.size() + 1));
    }
    return {};
}

// Only an icon name is taken, never a file.
QString Media::iconName(const QString &entry)
{
    const QString name = fromDesktopFile(entry, "Icon");
    return plainName(name) ? name : QString();
}

bool Media::isHidden(const QString &entry) { return fromDesktopFile(entry, "NoDisplay") == QLatin1String("true"); }
QString Media::appName(const QString &entry) { return clean(fromDesktopFile(entry, "Name")); }

MediaArt::MediaArt() : QQuickImageProvider(QQuickImageProvider::Image, QQmlImageProviderBase::ForceAsynchronousImageLoading) {}

void MediaArt::set(const QString &u, int n)
{
    QMutexLocker lock(&mutex);
    url = u;
    serial = n;
}

void MediaArt::setIcon(const QImage &i)
{
    QMutexLocker lock(&mutex);
    icon = i;
}

QImage MediaArt::load(const QString &file, const QSize &box, bool *whole)
{
    if (whole) *whole = false;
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
    else if (whole) *whole = true;
    return reader.read();
}

QImage MediaArt::requestImage(const QString &id, QSize *size, const QSize &requested)
{
    QString address;
    QImage img;
    bool current = false;
    {
        QMutexLocker lock(&mutex);
        if (id.startsWith(QLatin1String("icon/"))) img = icon;
        else if (id == QString::number(serial)) { address = url; current = true; }
    }
    if (current && !address.isEmpty()) {
        const QSize box = requested.isValid() ? requested : QSize(808, 568);
        QMutexLocker one(&reading);
        const bool have = cachedFor == id && (cachedWhole || cached.isNull()
                                              || (cachedBox.width() >= box.width() && cachedBox.height() >= box.height()));
        if (!have) {
            // one picture a second at most, whoever asks and however often the address changes
            if (lastRead.isValid() && lastRead.elapsed() < ART_GAP_MS) QThread::msleep(ART_GAP_MS - lastRead.elapsed());
            {
                QMutexLocker lock(&mutex);
                if (id != QString::number(serial)) current = false;   // replaced while waiting: nothing is read
            }
            if (current) {
                lastRead.start();
                QFile mounts(QStringLiteral("/proc/self/mountinfo"));
                const QStringList refused = refusedMounts(mounts.open(QIODevice::ReadOnly) ? mounts.readAll() : QByteArray());
                const QString file = resolve(localPath(address), refused);
                cached = file.isEmpty() ? QImage() : load(file, box, &cachedWhole);
                cachedFor = id;
                cachedBox = box;
                if (onRead) onRead(!cached.isNull(), cached.size(), lastRead.nsecsElapsed() / 1e6);
            }
        }
        if (current) {
            img = cached;
            const QSize fill = img.size().scaled(box, Qt::KeepAspectRatioByExpanding);
            if (!img.isNull() && fill.width() < img.width()) img = img.scaled(fill, Qt::IgnoreAspectRatio, Qt::SmoothTransformation);
        }
    }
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
    artWait.setSingleShot(true);
    connect(&artWait, &QTimer::timeout, this, &Media::publish);
    calm.setSingleShot(true);
    connect(&calm, &QTimer::timeout, this, [this] { sawShare = false; judge(); });
    dotsRetry.setSingleShot(true);
    connect(&dotsRetry, &QTimer::timeout, this, [this] { if (dotsThere && !dotsAnswered) askDots(); });
}

void Media::start()
{
    auto bus = QDBusConnection::sessionBus();
    if (!bus.interface()) return;
    // a trailing * watches the whole namespace
    auto *watch = new QDBusServiceWatcher(PREFIX.chopped(1) + QStringLiteral("*"), bus, QDBusServiceWatcher::WatchForOwnerChange, this);
    connect(watch, &QDBusServiceWatcher::serviceOwnerChanged, this, &Media::ownerChanged);
    // The privacy dots tell when the screen is recorded or shared. Their change signal and the
    // coming and going of their name are listened to; nothing is asked again and again. Until they
    // are there and have a reading nobody can tell, and that counts as shared: dots that crash
    // during a share, or are still starting after sign-in, must not put a title on the screen.
    bus.connect(PRIVACY, PRIVACY_PATH, PROPS, QStringLiteral("PropertiesChanged"), this,
                SLOT(privacyChanged(QString,QVariantMap,QStringList)));
    auto *dots = new QDBusServiceWatcher(PRIVACY, bus, QDBusServiceWatcher::WatchForOwnerChange, this);
    connect(dots, &QDBusServiceWatcher::serviceOwnerChanged, this, [this](const QString &, const QString &, const QString &owner) {
        dotsThere = !owner.isEmpty();
        dotsAnswered = false;   // what was heard came from the dots before
        dotsState.clear();
        dotsCapture = true;
        dotsRetries = 0;
        dotsRetry.stop();
        heardDots({}, true);
        judge();
        if (dotsThere) askDots();
    });
    const QStringList names = bus.interface()->registeredServiceNames().value();
    if (names.contains(PRIVACY)) { dotsThere = true; judge(); askDots(); }
    for (const QString &n : names)
        if (n.startsWith(PREFIX)) add(n);
}

bool Media::sharedFrom(const QString &captures)
{
    if (captures.size() > MAX_CAPTURES_TEXT) return true;
    const QJsonDocument doc = QJsonDocument::fromJson(captures.toUtf8());
    if (!doc.isArray()) return true;
    const QJsonArray list = doc.array();
    for (const QJsonValue &v : list)
        if (!v.isObject() || v.toObject().value(QLatin1String("kind")).toString() == QLatin1String("screen")) return true;
    return false;
}

int Media::kindsFrom(const QString &captures)
{
    if (captures.size() > MAX_CAPTURES_TEXT) return 0;
    bool seen[3] = {};
    const QJsonArray list = QJsonDocument::fromJson(captures.toUtf8()).array();
    for (const QJsonValue &v : list) {
        const QString kind = v.toObject().value(QLatin1String("kind")).toString();
        seen[0] |= kind == QLatin1String("camera");
        seen[1] |= kind == QLatin1String("microphone");
        seen[2] |= kind == QLatin1String("screen");
    }
    return seen[0] + seen[1] + seen[2];
}

QVariantMap Media::usesFrom(const QString &history, bool names)
{
    if (history.size() > MAX_HISTORY_TEXT) return {};
    const QJsonObject all = QJsonDocument::fromJson(history.toUtf8()).object();
    const auto time = [](const QJsonValue &v) { const double t = v.toDouble(-1); return t >= 0 && t < 1e11 ? t : -1; };
    const double since = time(all.value(QLatin1String("since")));
    if (since <= 0) return {};
    QVariantList uses, gaps;
    for (const QJsonValue &v : all.value(QLatin1String("uses")).toArray()) {
        const QJsonObject o = v.toObject();
        const QString kind = o.value(QLatin1String("kind")).toString();
        const double from = time(o.value(QLatin1String("from"))), to = time(o.value(QLatin1String("to")));
        if ((kind != QLatin1String("camera") && kind != QLatin1String("microphone") && kind != QLatin1String("screen")) || from <= 0 || to < 0 || (to > 0 && to < from)) continue;
        QVariantMap u{{QStringLiteral("kind"), kind}, {QStringLiteral("from"), from}, {QStringLiteral("to"), to}, {QStringLiteral("name"), QString()}, {QStringLiteral("icon"), QString()}, {QStringLiteral("own"), false}};
        if (names) {
            const QString id = o.value(QLatin1String("app_id")).toString(), program = o.value(QLatin1String("path")).toString().section(QLatin1Char('/'), -1);
            const QString name = clean(o.value(QLatin1String("name")).toString());
            QString picture = iconName(id);
            if (picture.isEmpty()) picture = iconName(program);
            u[QStringLiteral("name")] = !name.isEmpty() ? name : clean(id);
            u[QStringLiteral("icon")] = picture;
            u[QStringLiteral("own")] = o.value(QLatin1String("source")).toString() == QLatin1String("app");
        }
        uses.append(u);
    }
    for (const QJsonValue &v : all.value(QLatin1String("unchecked")).toArray()) {
        const double from = time(v.toArray().at(0)), to = time(v.toArray().at(1));
        if (from > 0 && (to == 0 || to >= from)) gaps.append(QVariantMap{{QStringLiteral("from"), from}, {QStringLiteral("to"), to}});
    }
    return {{QStringLiteral("since"), since}, {QStringLiteral("uses"), uses}, {QStringLiteral("unchecked"), gaps}};
}

// Where the dots are drawn and how many. Only for keeping clear of them: what may be named is judge()'s work.
void Media::heardDots(const QVariantMap &props, bool all)
{
    const int kinds = dotsKinds;
    const QStringList middle = dotsMiddle, bars = dotsBars;
    if (all || props.contains(QStringLiteral("Captures"))) dotsKinds = kindsFrom(props.value(QStringLiteral("Captures")).toString());
    if (all || props.contains(QStringLiteral("Middle"))) dotsMiddle = props.value(QStringLiteral("Middle")).toStringList();
    if (all || props.contains(QStringLiteral("Bars"))) dotsBars = props.value(QStringLiteral("Bars")).toStringList();
    if (all || props.contains(QStringLiteral("History"))) {
        const QString now = props.value(QStringLiteral("History")).toString();
        if (now != dotsHistory) { dotsHistory = now; emit usesChanged(); }
    }
    if (kinds != dotsKinds || middle != dotsMiddle || bars != dotsBars) emit dotsMoved();
}

QString Media::whyHidden(bool there, bool answered, const QString &state, bool capture)
{
    if (!there) return QStringLiteral("off");
    if (!answered || state != QLatin1String("ok")) return QStringLiteral("unread");
    return capture ? QStringLiteral("shared") : QString();
}

void Media::judge()
{
    QString now = whyHidden(dotsThere, dotsAnswered, dotsState, dotsCapture);
    // Between the "share your screen" question, which records the screen for its previews, and the share
    // itself the dots report nothing for a moment. So a share counts for a while after it was last seen.
    if (now == QLatin1String("shared")) {
        sawShare = true;
        calm.stop();
    } else if (now.isEmpty() && sawShare) {
        if (!calm.isActive()) calm.start(calmMs);
        now = QStringLiteral("shared");
    } else {
        calm.stop();   // dots that went away during the wait: it starts anew when they are back
    }
    if (now == why) return;
    why = now;
    publish();
    emit usesChanged();   // names come or go
}

void Media::askDots()
{
    // one question at a time; dots that came anew while one is open are asked again when it ends
    if (askingDots) { askDotsAgain = true; return; }
    askingDots = true;
    QDBusMessage q = QDBusMessage::createMethodCall(PRIVACY, PRIVACY_PATH, PROPS, QStringLiteral("GetAll"));
    q << PRIVACY;
    auto *w = new QDBusPendingCallWatcher(QDBusConnection::sessionBus().asyncCall(q, 2000), this);
    connect(w, &QDBusPendingCallWatcher::finished, this, [this](QDBusPendingCallWatcher *c) {
        const QDBusPendingReply<QVariantMap> r = *c;
        c->deleteLater();
        askingDots = false;
        if (askDotsAgain) { askDotsAgain = false; if (dotsThere) askDots(); return; }   // that answer may be the old dots'
        if (!dotsThere) return;
        if (r.isError()) {
            // no answer from dots that are there (a slow sign-in): still not known, and asked again later
            if (dotsRetries < int(std::size(DOTS_RETRY_MS))) dotsRetry.start(DOTS_RETRY_MS[dotsRetries++]);
            return;
        }
        dotsRetries = 0;
        dotsRetry.stop();
        const QVariantMap all = r.value();
        const QVariant list = all.value(QStringLiteral("Captures"));
        dotsAnswered = true;
        dotsState = all.value(QStringLiteral("State")).toString();
        dotsCapture = list.metaType().id() != QMetaType::QString || sharedFrom(list.toString());
        heardDots(all, true);
        judge();
    });
}

void Media::privacyChanged(const QString &iface, const QVariantMap &changed, const QStringList &invalidated)
{
    if (iface != PRIVACY) return;
    // The dots send `State` and `Captures` as two messages. A new State with the list from before
    // (from "unknown" to "ok" while the screen is already shared) would name the track until the
    // second message came. So a State that changed counts as no answer, and both are asked anew.
    if (const auto it = changed.constFind(QStringLiteral("State")); it != changed.constEnd() && it->toString() != dotsState) {
        dotsState = it->toString();
        dotsAnswered = false;
    }
    if (const auto it = changed.constFind(QStringLiteral("Captures")); it != changed.constEnd())
        dotsCapture = it->metaType().id() != QMetaType::QString || sharedFrom(it->toString());
    heardDots(changed, false);
    // anything from dots that have not answered (or whose answer no longer counts) is a reason to ask
    if (!dotsAnswered || !invalidated.isEmpty()) askDots();
    judge();
}

#ifdef CREST_TEST_HOOKS
void Media::testShow(const QString &title, const QString &artist, const QString &artUrl)
{
    const QString name = PREFIX + QStringLiteral("test");
    MediaPlayer *p = byName.value(name, nullptr);
    if (!p) byName.insert(name, p = new MediaPlayer(this, name));
    p->title = clean(title);
    p->artist = clean(artist);
    p->artUrl = artUrl;
    p->status = QStringLiteral("Playing");
    publish();
}

void Media::testPlayer(const QString &who, const QString &status)
{
    const QString name = PREFIX + who;
    add(name);
    if (MediaPlayer *p = byName.value(name, nullptr)) {
        if (status == QLatin1String("Playing") && p->status != status) started(p);
        p->status = status;
        p->identity = who;
        publish();
    }
}

void Media::testDots(bool there, bool answered, const QString &state, const QString &captures)
{
    dotsThere = there;
    dotsAnswered = answered;
    dotsState = state;
    dotsCapture = sharedFrom(captures);
    heardDots({{QStringLiteral("Captures"), captures}, {QStringLiteral("Middle"), QStringList{QStringLiteral("Test-1")}}}, true);
    judge();
}
#endif

void Media::ownerChanged(const QString &name, const QString &, const QString &newOwner)
{
    if (!name.startsWith(PREFIX)) return;
    remove(name);
    if (!newOwner.isEmpty()) add(name);
}

void Media::add(const QString &service)
{
    if (byName.contains(service) || byName.size() >= MAX_WATCHED) return;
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

    // The picture: only the address of a file on this machine goes on (told from the text alone; the
    // image thread follows the path), none while titles are hidden, and a new one at most once
    // a second. Until that second is over no picture is shown, never the old one under a new title.
    QString pic = best && !hidden() ? best->artUrl : QString();
    if (MediaArt::localPath(pic).isEmpty()) pic.clear();
    if (pic != artSource) {
        if (!pic.isEmpty() && artClock.isValid() && artClock.elapsed() < ART_GAP_MS) {
            if (!artSource.isEmpty()) {
                artSource.clear();
                artUrl.clear();
                provider->set(QString(), ++artSerial);
            }
            if (!artWait.isActive()) artWait.start(ART_GAP_MS - int(artClock.elapsed()));
        } else {
            artWait.stop();
            artSource = pic;
            provider->set(pic, ++artSerial);
            artUrl = pic.isEmpty() ? QString() : QStringLiteral("image://media-art/%1").arg(artSerial);
            if (!pic.isEmpty()) artClock.start();
        }
    }
    const bool l = isPlaying || linger.isActive();
    const bool turned = l != isLive;
    isLive = l;
    // the player's own icon stands in for a missing picture (drawn here: themes are for this thread)
    const QString entry = best && !hidden() ? best->desktopEntry : QString();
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
    return !p || hidden() ? QString() : p->title.isEmpty() ? p->name() : p->title;
}
QString Media::artist() const { return cur() && !hidden() ? cur()->artist : QString(); }
double Media::length() const { return cur() ? double(cur()->length) : 0; }
bool Media::hasPosition() const { return cur() && cur()->positionSeen; }
bool Media::canPrevious() const { return cur() && cur()->canControl && cur()->canPrevious; }
bool Media::canNext() const { return cur() && cur()->canControl && cur()->canNext; }
bool Media::canSeek() const { return cur() && cur()->canControl && cur()->canSeek && cur()->length > 0; }
bool Media::canToggle() const { return cur() && cur()->canControl && (playing() ? cur()->canPause : cur()->canPlay); }

QVariantList Media::players() const
{
    QList<const MediaPlayer *> there;
    for (const MediaPlayer *p : std::as_const(byName))
        if (p->status == QLatin1String("Playing") || p->status == QLatin1String("Paused")) there << p;
    if (there.size() > MAX_PLAYERS) {
        // too many for the switch: the one shown, then those that play, then the latest to have played
        QList<const MediaPlayer *> first = there;
        const auto rank = [&](const MediaPlayer *p) {
            return std::make_tuple(p->service == current, p->status == QLatin1String("Playing"), p->lastPlayed);
        };
        std::stable_sort(first.begin(), first.end(), [&](const MediaPlayer *a, const MediaPlayer *b) { return rank(a) > rank(b); });
        first.resize(MAX_PLAYERS);
        there.removeIf([&](const MediaPlayer *p) { return !first.contains(p); });
    }
    QVariantList out;
    for (const MediaPlayer *p : std::as_const(there))
        // a player's name is its own claim ("Elisa", or any app): not given out while titles are hidden
        out << QVariantMap{{QStringLiteral("service"), p->service}, {QStringLiteral("name"), hidden() ? QString() : p->name()},
                           {QStringLiteral("current"), p->service == current}};
    return out;
}

double Media::position() const
{
    const MediaPlayer *p = cur();
    if (!p) return 0;
    const double at = qMin<double>(MAX_TIME_US, p->position + (playing() ? (now() - p->stamp) * 1000.0 * p->rate : 0));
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
void Media::seek(double to)
{
    if (!canSeek() || !(to >= 0)) return;
    MediaPlayer *p = cur();
    const qint64 at = qint64(qMin(to, double(p->length)));
    // SetPosition names the song, so a player that has gone on to the next one ignores it. It needs a proper track id;
    // without one it is a step from where the song is now.
    QDBusMessage m = QDBusMessage::createMethodCall(p->service, OBJECT, PLAYER, p->trackIsPath ? QStringLiteral("SetPosition") : QStringLiteral("Seek"));
    if (p->trackIsPath) m << QVariant::fromValue(QDBusObjectPath(p->trackId)) << qlonglong(at);
    else m << qlonglong(at - qint64(position()));
    QDBusConnection::sessionBus().asyncCall(m, 2000);
    // shown there at once; what the player says (Seeked, or its answer a moment later) counts
    p->seeked(at);
    QTimer::singleShot(600, p, [p] { p->askPosition(); });
}

void Media::select(const QString &service)
{
    if (!byName.contains(service)) return;
    chosen = service;
    publish();
}
