#include "clips.h"
#include "data/paths.h"
#include "media.h"
#include <QClipboard>
#include <QColor>
#include <QCryptographicHash>
#include <QDBusConnection>
#include <QDateTime>
#include <QFileInfo>
#include <QGuiApplication>
#include <QMimeData>
#include <QProcess>
#include <QRegularExpression>
#include <QSqlDatabase>
#include <QSqlQuery>
#include <QStandardPaths>
#include <QUrl>
#include <fcntl.h>
#include <sys/stat.h>
#include <unistd.h>

#ifndef CREST_COPIED
#define CREST_COPIED "/usr/libexec/nizho-copied"
#endif
#ifndef CREST_PASTE
#define CREST_PASTE "/usr/libexec/nizho-paste"
#endif

constexpr int MOST = 12;
constexpr int MAX_TEXT = 4000;                 // of an entry's text, to judge it by and show the start of
constexpr int LARGEST_COPIED = 32 << 20;        // of a picture that is held in memory
static const QString NOW = QStringLiteral("now");
constexpr qint64 LARGEST = 64 << 20;           // of what one entry may put back; a larger picture is not offered
constexpr int DB_VERSION = 3;
static const QString KLIPPER = QStringLiteral("org.kde.klipper");

QString Clips::folder()
{
    return QStandardPaths::writableLocation(QStandardPaths::GenericDataLocation) + QStringLiteral("/klipper");
}

// Both parts of a path in Klipper's folder are SHA-1 sums it made; anything else is not followed.
static bool sum(const QString &s)
{
    static const QRegularExpression hex(QStringLiteral("^[0-9a-f]{40}\\z"));
    return hex.match(s).hasMatch();
}

static int openFile(const QString &path, struct stat &st)
{
    const int fd = ::open(QFile::encodeName(path).constData(), O_RDONLY | O_NONBLOCK | O_NOCTTY | O_CLOEXEC | O_NOFOLLOW);
    if (fd >= 0 && (::fstat(fd, &st) != 0 || !S_ISREG(st.st_mode))) { ::close(fd); return -1; }
    return fd;
}

// The size a PNG says it has: the first 24 bytes, no decoding.
static QSize sizeOf(QByteArrayView b)
{
    const auto number = [&](int at) { return quint32(uchar(b[at])) << 24 | quint32(uchar(b[at + 1])) << 16 | quint32(uchar(b[at + 2])) << 8 | uchar(b[at + 3]); };
    return b.size() >= 24 && !memcmp(b.data(), "\x89PNG\r\n\x1a\n\0\0\0\rIHDR", 16) && number(16) - 1 < 65535 && number(20) - 1 < 65535
        ? QSize(int(number(16)), int(number(20))) : QSize();
}

// None for a file too large to put back.
static QSize pngSize(const QString &path)
{
    struct stat st{};
    const int fd = openFile(path, st);
    if (fd < 0) return {};
    char b[24];
    const bool ok = st.st_size <= LARGEST && ::read(fd, b, sizeof b) == ssize_t(sizeof b);
    ::close(fd);
    return ok ? sizeOf(QByteArrayView(b, sizeof b)) : QSize();
}

// "#C8553D", "#fff", "#c8553dcc" and "rgb(200, 85, 61)", as they are written in CSS
static QString colourOf(const QString &s)
{
    static const QRegularExpression hex(QStringLiteral("^#([0-9a-fA-F]{3}|[0-9a-fA-F]{6}|[0-9a-fA-F]{8})\\z"));
    static const QRegularExpression rgb(QStringLiteral("^rgb\\(\\s*(\\d{1,3})\\s*[, ]\\s*(\\d{1,3})\\s*[, ]\\s*(\\d{1,3})\\s*\\)\\z"));
    if (const auto m = hex.match(s); m.hasMatch()) {
        const QString h = m.captured(1);
        return h.size() == 8 ? QColor(QLatin1Char('#') + h.mid(6) + h.left(6)).name(QColor::HexArgb) : QColor(s).name();   // Qt puts the alpha first
    }
    if (const auto m = rgb.match(s); m.hasMatch()) {
        const int r = m.captured(1).toInt(), g = m.captured(2).toInt(), b = m.captured(3).toInt();
        if (r < 256 && g < 256 && b < 256) return QColor(r, g, b).name();
    }
    return {};
}

// The first lines as they are, but cleaned as `text` is: a tab is four spaces, and an indent at most 24.
static QString block(const QString &raw)
{
    QStringList out;
    qsizetype size = 0;
    for (const QStringView line : QStringView(raw).split(QLatin1Char('\n'))) {
        int indent = 0;
        for (const QChar c : line) {
            if (c == QLatin1Char(' ')) ++indent;
            else if (c == QLatin1Char('\t')) indent += 4;
            else break;
        }
        const QString words = Media::clean(line.toString(), 700);
        if (words.isEmpty() && out.isEmpty()) continue;
        out << (words.isEmpty() ? QString() : QString(qMin(indent, 24), QLatin1Char(' ')) + words);
        size += out.last().size() + 1;
        if (out.size() == 9 || size > 700) break;
    }
    while (!out.isEmpty() && out.last().isEmpty()) out.removeLast();
    QString s = out.join(QLatin1Char('\n'));
    if (s.size() > 700) {
        s.truncate(700);
        if (s.back().isHighSurrogate()) s.chop(1);
    }
    return s;
}

// A guess, only for the font: most of the lines end, start or are joined as lines of code are.
static bool likeCode(const QString &body)
{
    static const QRegularExpression sign(QStringLiteral(
        "[{};]$|\\)\\s*:?$|^\\s*(#include|#!|import |from \\w+ import|def |class |fn |func |function |const |let |var |return\\b|if ?\\(|for ?\\(|</?\\w|//|\\$ |@\\w)|\\w\\(.*\\)|[=!<>]=|=>|->|&&|\\|\\|| = |^\\s*\\w[\\w.]*\\s*[-+*/]?=\\s*\\S"));
    int lines = 0, like = 0, set = 0;
    for (const QString &l : body.split(QLatin1Char('\n'))) {
        if (l.trimmed().isEmpty()) continue;
        ++lines;
        if (l.startsWith(QLatin1String("  "))) ++set;
        if (sign.match(l).hasMatch()) ++like;
    }
    return lines > 1 ? like * 2 >= lines || (like * 3 >= lines && set * 3 >= lines)
                     : body.endsWith(QLatin1Char(';')) || body.endsWith(QLatin1Char('}')) || body.startsWith(QLatin1String("$ "));
}

Clips::Item Clips::judge(const QStringList &formats, const QString &raw, bool whole)
{
    Item i;
    const QString t = raw.trimmed();
    const bool image = std::any_of(formats.cbegin(), formats.cend(), [](const QString &f) { return f.startsWith(QLatin1String("image/")); });
    const auto addressOf = [](const QString &s) {
        const QUrl u(s, QUrl::StrictMode);
        return u.isValid() && (u.scheme() == QLatin1String("http") || u.scheme() == QLatin1String("https")) && !u.host().isEmpty() ? u : QUrl();
    };
    if (formats.contains(QLatin1String("text/uri-list")) && t.startsWith(QLatin1String("file:"))) {
        QStringList names = t.split(QLatin1Char(' '), Qt::SkipEmptyParts);
        i.kind = QStringLiteral("files");
        i.count = int(names.size());
        i.more = !whole;
        for (QString &n : names) n = QUrl(n).fileName(QUrl::FullyDecoded);
        if (names.size() == 1) i.ending = Paths::ending(names[0]);
        i.text = Media::clean(names.join(QStringLiteral(", ")));
        return i;
    }
    if (t.isEmpty()) {
        i.kind = image ? QStringLiteral("image") : QString();   // nothing to show: left out
        return i;
    }
    static const QRegularExpression space(QStringLiteral("\\s"));
    if (whole && !t.contains(space)) {
        if (QUrl u = addressOf(t); !u.isEmpty()) {
            i.kind = QStringLiteral("link");
            // The host as the network sees it, so that a look-alike in another script shows. No user name or
            // password, and nothing from "?" on. A very long one loses its front, which anybody can choose.
            const QString port = u.port() >= 0 ? QLatin1Char(':') + QString::number(u.port()) : QString();
            QString site = u.host(QUrl::FullyEncoded);
            if (site.size() > 100) site = QChar(0x2026) + site.right(99);
            i.text = Media::clean(site + port);
            if (u.path() != QLatin1String("/")) i.path = Media::clean(u.path(QUrl::PrettyDecoded));
            i.more = !i.path.isEmpty() || u.hasQuery() || u.hasFragment();
            return i;
        }
    }
    if (whole && t.size() <= 32)
        if (i.colour = colourOf(t); !i.colour.isEmpty()) {
            i.kind = QStringLiteral("colour");
            i.text = Media::clean(t);
            return i;
        }
    i.text = Media::clean(t);
    if (i.text.isEmpty()) return i;
    i.kind = QStringLiteral("text");
    i.more = !whole || t.simplified().size() > 200;   // Media::clean keeps 200
    i.body = block(raw);
    i.code = likeCode(i.body);
    return i;
}

Clips::Clips(QObject *parent) : QObject(parent), pictures(new Pictures)
{
#ifdef CREST_TEST_HOOKS
    copiedProgram = qEnvironmentVariable("CREST_TEST_COPIED", QStringLiteral(CREST_COPIED));
    pasteProgram = qEnvironmentVariable("CREST_TEST_PASTE", QStringLiteral(CREST_PASTE));
#endif
    gather.setSingleShot(true);
    // Klipper tells before it has written the new entry, so the reading waits a moment.
    gather.setInterval(150);
    connect(&gather, &QTimer::timeout, this, &Clips::read);
    keyboard.setSingleShot(true);
    keyboard.setInterval(1000);
    connect(&keyboard, &QTimer::timeout, this, [this] { pasting = false; });
    connect(qGuiApp, &QGuiApplication::focusWindowChanged, this, &Clips::press);
}

Clips::~Clips() { letGo(); }

void Clips::setActive(bool a)
{
    if (a == on) return;
    on = a;
    owed = true;
    emit activeChanged();
    update();
}

void Clips::setHomeOpen(bool a)
{
    if (a == home) return;
    home = a;
    owed = homeAllowed;
    emit homeOpenChanged();
    update();
}

void Clips::setHomeAllowed(bool a)
{
    if (a == homeAllowed) return;
    homeAllowed = a;
    owed = home;
    update();
}

void Clips::setHidden(const QString &reason)
{
    if (reason == hidden) return;
    hidden = reason;
    update();
}

void Clips::update()
{
    auto bus = QDBusConnection::sessionBus();
    if (wanted() != listening) {
        listening = !listening;
        if (listening) bus.connect(KLIPPER, QStringLiteral("/klipper"), QStringLiteral("org.kde.klipper.klipper"), QStringLiteral("clipboardHistoryUpdated"), this, SLOT(moved()));
        else bus.disconnect(KLIPPER, QStringLiteral("/klipper"), QStringLiteral("org.kde.klipper.klipper"), QStringLiteral("clipboardHistoryUpdated"), this, SLOT(moved()));
    }
    again = 0;
    if (wanted()) read();
    else { gather.stop(); letGo(); show({}, true); }
}

// What there is now; it says so only if that is something else than before, or if somebody else may see it (owed):
// the page that opens finds the list that Home has read already.
void Clips::show(const QList<Item> &fromHistory, bool ok)
{
    history = fromHistory;
    QList<Item> now = history;
    // the picture on the clipboard comes first, unless the history has the same one
    if (!copied.isEmpty() && std::none_of(now.cbegin(), now.cend(), [&](const Item &i) { return i.file.endsWith(QLatin1String(copiedSum)); })) {
        Item i;
        i.id = NOW;
        i.kind = QStringLiteral("image");
        i.size = sizeOf(copied);
        i.file = QString::fromLatin1(copiedSum);            // no path: what tells it from the next one
        now.prepend(i);
        if (now.size() > MOST) now.removeLast();
    }
    const bool same = now == list && ok == readable && said == hidden;
    list = now;
    readable = ok;
    said = hidden;
    QHash<QString, Pictures::Source> sources;
    for (const Item &i : now)
        if (i.id == NOW) sources.insert(i.file, {QString(), Pictures::Photo, false, copied});
        else if (!i.file.isEmpty()) sources.insert(i.id, {i.file, Pictures::Photo, false});
    pictures->set(sources);
    if (same && !owed) return;
    owed = false;
    emit changed();
}

// nizho-copied writes the picture on the clipboard, if there is one, and ends when something else is copied. So it runs as long as a page asks, and costs nothing while it waits.
void Clips::fetch()
{
    if (fetching) return;
    fetching = new QProcess(this);
    fetching->setStandardErrorFile(QProcess::nullDevice());
    auto *p = fetching;
    auto *got = new QByteArray;
    connect(p, &QObject::destroyed, [got] { delete got; });
    connect(p, &QProcess::readyReadStandardOutput, this, [this, p, got] {
        *got += p->readAllStandardOutput();
        if (got->size() > LARGEST_COPIED) { letGo(); return; }      // not shown: half a picture is none
        if (sizeOf(*got).isEmpty() || !got->endsWith(QByteArrayView("\0\0\0\0IEND\xAE\x42\x60\x82", 12))) return;      // not all of it yet
        copied = *got;
        copiedSum = QCryptographicHash::hash(copied, QCryptographicHash::Sha1).toHex();
        show(history, readable);
    });
    connect(p, &QProcess::finished, this, [this](int code, QProcess::ExitStatus how) {
        const bool another = code == 0 && how == QProcess::NormalExit;
        letGo();
        show(history, readable);
        if (another) gather.start();                    // read() fetches again
    });
#ifdef CREST_TEST_HOOKS
    p->start(copiedProgram, {});
#else
    p->start(QStringLiteral(CREST_COPIED), {});
#endif
    p->closeWriteChannel();
}

void Clips::letGo()
{
    copied.clear();
    copiedSum.clear();
    if (!fetching) return;
    fetching->disconnect(this);
    if (fetching->state() != QProcess::NotRunning) {
        fetching->kill();
        fetching->waitForFinished(200);
    }
    std::exchange(fetching, nullptr)->deleteLater();
}

// A connection to the history that cannot write: neither the file nor SQLite's shared memory beside it.
namespace {
class History
{
public:
    History()
    {
        struct stat st{};
        const QString file = Clips::folder() + QStringLiteral("/history3.sqlite");
        if (::lstat(QFile::encodeName(file).constData(), &st) != 0 || !S_ISREG(st.st_mode)) return;
        QSqlDatabase db = QSqlDatabase::addDatabase(QStringLiteral("QSQLITE"), NAME);
        db.setDatabaseName(QStringLiteral("file:") + QString::fromLatin1(QUrl::toPercentEncoding(file, "/")) + QStringLiteral("?mode=ro&readonly_shm=1"));
        db.setConnectOptions(QStringLiteral("QSQLITE_OPEN_READONLY;QSQLITE_OPEN_URI;QSQLITE_BUSY_TIMEOUT=100"));
        if (!db.open()) return;
        QSqlQuery q(db);
        ok = q.exec(QStringLiteral("SELECT db_version FROM version")) && q.next() && q.value(0).toInt() == DB_VERSION;
    }
    ~History()
    {
        if (!QSqlDatabase::contains(NAME)) return;
        QSqlDatabase::database(NAME, false).close();
        QSqlDatabase::removeDatabase(NAME);
    }
    QSqlQuery query() const { return QSqlQuery(QSqlDatabase::database(NAME, false)); }
    bool ok = false;
private:
    static inline const QString NAME = QStringLiteral("crest-clips");
};
}

void Clips::read()
{
    if (!wanted()) return;
    QList<Item> now;
    bool ok = false, late = false;
    {
        const History history;
        if (history.ok) {
            QSqlQuery q = history.query();
            q.setForwardOnly(true);
            ok = q.exec(QStringLiteral(
                "SELECT uuid, COALESCE(last_used_time, added_time), mimetypes, substr(text, 1, %1), length(text), "
                "(SELECT data_uuid FROM aux WHERE aux.uuid = main.uuid AND aux.mimetype = 'image/png') "
                "FROM main ORDER BY last_used_time DESC, added_time DESC LIMIT %2").arg(MAX_TEXT).arg(MOST));
            while (ok && q.next()) {
                const QString id = q.value(0).toString();
                const QStringList formats = q.value(2).toString().left(8192).split(QLatin1Char(','));
                if (!sum(id) || formats.contains(QLatin1String("x-kde-passwordManagerHint"), Qt::CaseInsensitive)) continue;
                Item i = judge(formats, q.value(3).toString(), q.value(4).toLongLong() <= MAX_TEXT);
                if (i.kind.isEmpty()) continue;
                i.id = id;
                i.when = qBound(0.0, q.value(1).toDouble(), 1e11) * 1000;
                if (i.kind == QLatin1String("image")) {
                    const QString data = q.value(5).toString();
                    if (!sum(data)) continue;
                    i.file = folder() + QStringLiteral("/data/") + id + QLatin1Char('/') + data;
                    i.size = pngSize(i.file);
                    if (i.size.isEmpty()) { late = true; continue; }   // Klipper writes the picture after the entry
                }
                now << i;
            }
        }
    }
    show(now, ok);
    fetch();
    if (late && again < 3) { ++again; gather.start(); }
    else if (!late) again = 0;
}

QVariantMap Clips::map(const Item &i)
{
    QVariantMap m{{QStringLiteral("id"), i.id}, {QStringLiteral("kind"), i.kind}, {QStringLiteral("text"), i.text},
                  {QStringLiteral("more"), i.more}, {QStringLiteral("when"), i.when}};
    if (i.kind == QLatin1String("text")) { m.insert(QStringLiteral("body"), i.body); m.insert(QStringLiteral("code"), i.code); }
    if (!i.ending.isEmpty()) m.insert(QStringLiteral("ending"), i.ending);
    if (!i.path.isEmpty()) m.insert(QStringLiteral("path"), i.path);
    if (!i.colour.isEmpty()) m.insert(QStringLiteral("colour"), i.colour);
    if (i.count) m.insert(QStringLiteral("count"), i.count);
    if (!i.file.isEmpty()) {
        m.insert(QStringLiteral("picture"), QStringLiteral("image://clip/") + (i.id == NOW ? i.file : i.id));
        m.insert(QStringLiteral("width"), i.size.width());
        m.insert(QStringLiteral("height"), i.size.height());
    }
    return m;
}

QVariantList Clips::items() const
{
    QVariantList out;
    if (on && hidden.isEmpty())
        for (const Item &i : list) out << map(i);
    return out;
}

QVariantMap Clips::last() const
{
    return home && homeAllowed && hidden.isEmpty() && !list.isEmpty() ? map(list.first()) : QVariantMap();
}

void Clips::paste(const QString &id)
{
    if (!wanted() || (id != NOW && !sum(id)) || (id == NOW && copied.isEmpty())) return;
    auto data = std::make_unique<QMimeData>();
    if (id != NOW) {
        const History history;
        if (!history.ok) return;
        QSqlQuery q = history.query();
        q.prepare(QStringLiteral("SELECT mimetype, data_uuid FROM aux WHERE uuid = ?"));
        q.addBindValue(id);
        if (!q.exec()) return;
        qint64 all = 0;
        for (int n = 0; n < 50 && q.next(); ++n) {
            const QString format = q.value(0).toString(), name = q.value(1).toString();
            if (format.isEmpty() || !sum(name)) continue;
            struct stat st{};
            const int fd = openFile(folder() + QStringLiteral("/data/") + id + QLatin1Char('/') + name, st);
            if (fd < 0) continue;
            QFile f;
            if (!f.open(fd, QIODevice::ReadOnly, QFile::AutoCloseHandle)) { ::close(fd); continue; }
            all += st.st_size;
            if (all > LARGEST) continue;
            data->setData(format, f.readAll());
        }
        if (!data->hasText() && !data->hasFormat(QStringLiteral("image/png"))) {   // its files are gone, or never were
            q.prepare(QStringLiteral("SELECT text FROM main WHERE uuid = ?"));
            q.addBindValue(id);
            if (q.exec() && q.next() && !q.value(0).toString().isEmpty()) data->setText(q.value(0).toString());
        }
    }
    if (id != NOW && data->formats().isEmpty()) { read(); return; }      // it left the history in the meantime: nothing is pasted
    // Crest offers it until something else is copied; that needs the keyboard, so it comes before picked().
    // Klipper sees an entry it has and moves it to the front.
    if (id != NOW) QGuiApplication::clipboard()->setMimeData(data.release());      // that one is there, in full
    emit picked();
    // The keys are for the window below, so they wait until the panel has given the keyboard back. If it
    // does not, none are pressed; the entry is on the clipboard all the same.
    pasting = true;
    keyboard.start();
    press();
}

void Clips::press()
{
    if (!pasting || QGuiApplication::focusWindow()) return;
    pasting = false;
    keyboard.stop();
#ifdef CREST_TEST_HOOKS
    QProcess::startDetached(pasteProgram, {QStringLiteral("--there")});
#else
    QProcess::startDetached(QStringLiteral(CREST_PASTE), {QStringLiteral("--there")});
#endif
}
