#include "shelf.h"
#include "../media.h"
#include "paths.h"
#include <QDBusConnection>
#include <QDBusMessage>
#include <QDBusPendingCallWatcher>
#include <QDBusPendingReply>
#include <QDir>
#include <QFileInfo>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QMimeDatabase>
#include <QProcess>
#include <QRegularExpression>
#include <QSaveFile>
#include <QSemaphore>
#include <QStandardPaths>
#include <memory>
#include <sys/stat.h>

#ifndef CREST_APP
#define CREST_APP "nizho-crest"
#endif
#ifndef CREST_SHELL_RUN
#define CREST_SHELL_RUN "/usr/libexec/nizho-shell-run"
#endif
#ifndef CREST_WHEEL_BUS
#define CREST_WHEEL_BUS "org.nizho.Wheel"
#endif

constexpr int WAIT_MS = 8;                    // for the disk, before the first frame; it answers in much less

Shelf::Shelf(QObject *parent) : QObject(parent), pictures(new Pictures) { disk.setMaxThreadCount(1); }

Shelf::~Shelf() { disk.waitForDone(); }

QString Shelf::listFile()
{
    return QStandardPaths::writableLocation(QStandardPaths::GenericStateLocation) + QStringLiteral("/" CREST_APP "/shelf");
}

void Shelf::load()
{
    if (loaded) return;
    loaded = true;
    QFile f(listFile());
    if (!f.open(QIODevice::ReadOnly)) return;
    const QJsonArray all = QJsonDocument::fromJson(f.read(256 << 10)).array();
    for (const QJsonValue &v : all) {
        const QString p = v[QLatin1String("path")].toString();
        const double when = v[QLatin1String("when")].toDouble();
        if (!p.startsWith(QLatin1Char('/')) || p.contains(QChar(0)) || list.size() >= MOST) continue;
        File file{QString::number(++last), p};
        if (when > 0 && when <= double(QDateTime::currentMSecsSinceEpoch())) file.when = qint64(when);
        list << file;
    }
}

void Shelf::save() const
{
    const QString folder = QFileInfo(listFile()).path();
    if (!QDir().mkpath(folder)) return;
    QFile::setPermissions(folder, QFile::ReadOwner | QFile::WriteOwner | QFile::ExeOwner);
    QJsonArray all;
    for (const File &f : list) all << QJsonObject{{QStringLiteral("path"), f.path}, {QStringLiteral("when"), f.when}};
    QSaveFile f(listFile());
    if (!f.open(QIODevice::WriteOnly)) return;
    f.setPermissions(QFile::ReadOwner | QFile::WriteOwner);
    f.write(QJsonDocument(all).toJson(QJsonDocument::Compact));
    f.commit();
}

// Its `why` is "" when it is a file Crest can show, or why not. Any thread.
Shelf::Seen Shelf::look(const QString &path, const QStringList &refused)
{
    Seen s;
    const QMimeType type = QMimeDatabase().mimeTypeForFile(path, QMimeDatabase::MatchExtension);   // the name alone
    s.mime = type.name();
    s.icon = type.iconName();
    Paths::Found found;
    const QString real = Paths::real(path, refused, &found);
    struct stat st{};
    if (found == Paths::Missing) s.why = QStringLiteral("missing");
    else if (found == Paths::Refused) s.why = QStringLiteral("network");
    else if (found != Paths::Ok || ::lstat(QFile::encodeName(real).constData(), &st) != 0) s.why = QStringLiteral("unreadable");
    else if (S_ISDIR(st.st_mode)) s.why = QStringLiteral("folder");
    else if (!S_ISREG(st.st_mode)) s.why = QStringLiteral("unreadable");   // a pipe or a device
    s.time = qint64(st.st_mtim.tv_sec) * 1000 + st.st_mtim.tv_nsec / 1000000;
    s.size = st.st_size;
    return s;
}

QHash<QString, Shelf::Seen> Shelf::lookAt(const QList<File> &files)
{
    const QStringList refused = Paths::refusedMounts();
    QHash<QString, Seen> out;
    for (const File &f : files) out.insert(f.id, look(f.path, refused));
    return out;
}

void Shelf::take(const QHash<QString, Seen> &seen)
{
    const qsizetype gone = list.removeIf([&](const File &f) {
        const QString why = seen.value(f.id).why;
        return why == QLatin1String("missing") || why == QLatin1String("folder");
    });
    for (File &f : list) {
        const auto s = seen.constFind(f.id);
        if (s == seen.cend()) continue;
        if (s->time != f.time || s->size != f.size) f.bad = false;
        f.time = s->time;
        f.size = s->size;
        f.mime = s->mime;
        f.icon = s->icon;
    }
    if (gone) save();
}

void Shelf::setActive(bool a)
{
    if (a == on) return;
    on = a;
    update();
    emit activeChanged();
}

void Shelf::setHidden(const QString &reason)
{
    if (reason == hidden) return;
    hidden = reason;
    update();
}

// The files are looked at again each time a page opens. The panel waits a moment for the answer, so that
// it is in the first frame, and goes on without it when a disk is slow.
void Shelf::update()
{
    ++turn;
    if (on) load();
    if (!wanted()) { shown = false; publish(); return; }
    struct Answer { QHash<QString, Seen> seen; QSemaphore there; };
    auto answer = std::make_shared<Answer>();
    disk.start([this, answer, files = list, mine = turn] {
        answer->seen = lookAt(files);
        answer->there.release();
        QMetaObject::invokeMethod(this, [this, answer, mine] {
            if (mine != turn) return;
            take(answer->seen);
            shown = true;
            publish();
        }, Qt::QueuedConnection);
    });
    if (answer->there.tryAcquire(1, WAIT_MS)) {
        ++turn;                      // the queued one is not needed
        take(answer->seen);
        shown = true;
    }
    publish();
}

// The pictures that may be asked for are the ones on the shelf, and only while a page is open.
void Shelf::publish()
{
    QHash<QString, Pictures::Source> sources;
    if (shown)
        for (const File &f : std::as_const(list))
            sources.insert(QStringLiteral("%1-%2").arg(f.id).arg(f.time), {f.path, Pictures::kindOf(f.mime), true});
    pictures->set(sources);
    emit changed();
}

// Cleaned; the end of a long name is what tells the kind of file, so the middle goes.
static QString shownName(const QString &path)
{
    const QString n = path.mid(path.lastIndexOf(QLatin1Char('/')) + 1);
    if (n.size() <= 160) return Media::clean(n);
    return Media::clean(n.left(120)) + QChar(0x2026) + Media::clean(n.right(32));
}

static QString kindOf(const QString &mime)
{
    return mime.startsWith(QLatin1String("image/")) ? QStringLiteral("picture") : mime.startsWith(QLatin1String("video/")) ? QStringLiteral("video")
        : mime.startsWith(QLatin1String("audio/")) ? QStringLiteral("sound") : mime == QLatin1String("application/pdf") ? QStringLiteral("page") : QStringLiteral("other");
}

QVariantList Shelf::files() const
{
    QVariantList out;
    if (!shown) return out;
    for (const File &f : list) {
        const QString &name = f.mime;
        out << QVariantMap{{QStringLiteral("id"), f.id}, {QStringLiteral("name"), shownName(f.path)}, {QStringLiteral("kind"), kindOf(name)},
                           {QStringLiteral("icon"), f.icon}, {QStringLiteral("ending"), Paths::ending(f.path)}, {QStringLiteral("when"), f.when},
                           {QStringLiteral("preview"), !f.bad && Pictures::kindOf(name) != Pictures::None},
                           {QStringLiteral("picture"), QStringLiteral("image://shelf/%1-%2").arg(f.id).arg(f.time)},
                           {QStringLiteral("url"), QString::fromLatin1(QUrl::fromLocalFile(f.path).toEncoded(QUrl::FullyEncoded))}};
    }
    return out;
}

// A screenshot that was not saved is dragged out of Spectacle as a file in a folder of its own in the folder for
// temporary files. The next screenshot or a restart takes that folder away.
static bool passing(const QString &path)
{
    static const QRegularExpression folder(QStringLiteral("^Spectacle\\.[^/]{6}/"));
    const QString temp = QDir::tempPath() + QLatin1Char('/');
    return path.startsWith(temp) && folder.match(path.mid(temp.size())).hasMatch();
}

static bool same(const QString &a, const QString &b)
{
    QFile x(a), y(b);
    return x.size() == y.size() && x.open(QIODevice::ReadOnly) && y.open(QIODevice::ReadOnly) && x.readAll() == y.readAll();
}

// Copies it to where Spectacle saves by itself, and says where it is; nothing when that did not work.
static QString keep(const QString &path)
{
    const QDir to(QStandardPaths::writableLocation(QStandardPaths::PicturesLocation) + QStringLiteral("/Screenshots"));
    if (!to.mkpath(QStringLiteral("."))) return {};
    const QFileInfo from(path);
    for (int n = 1; n < 100; ++n) {
        const QString p = to.filePath(n == 1 ? from.fileName() : QStringLiteral("%1 (%2).%3").arg(from.completeBaseName(), QString::number(n), from.suffix()));
        if (QFile::copy(path, p)) {
            QFile::setPermissions(p, QFile::ReadOwner | QFile::WriteOwner);   // Spectacle's own is only readable
            return p;
        }
        if (!QFileInfo::exists(p)) return {};                                 // the disk is full, for one
        if (same(path, p)) return p;                                          // dropped again
    }
    return {};
}

QString Shelf::add(const QList<QUrl> &urls)
{
    load();
    take(lookAt(list));
    const QStringList refused = Paths::refusedMounts();
    QString why;
    bool more = false, saved = false;
    const auto again = [&](const QString &path) {
        const auto there = std::find_if(list.cbegin(), list.cend(), [&](const File &f) { return f.path == path; });
        if (there == list.cend()) return false;
        list.move(there - list.cbegin(), list.size() - 1);
        list.last().when = QDateTime::currentMSecsSinceEpoch();
        return more = true;
    };
    for (const QUrl &u : urls) {
        QString path = u.isLocalFile() && u.host().isEmpty() ? QDir::cleanPath(u.toLocalFile()) : QString();
        if (again(path)) continue;
        Seen s = path.isEmpty() ? Seen{QStringLiteral("network")} : look(path, refused);
        QString no = s.why;
        if (no.isEmpty() && list.size() >= MOST) no = QStringLiteral("full");
        if (no.isEmpty() && passing(path)) {
            path = kindOf(s.mime) == QLatin1String("picture") ? keep(path) : QString();   // a recording can be too large to wait for
            if (path.isEmpty()) no = QStringLiteral("unsaved");
            else {
                saved = true;
                if (again(path)) continue;
                s = look(path, refused);
                no = s.why;
            }
        }
        if (!no.isEmpty()) {
            why = no;
            if (no == QLatin1String("full")) break;
            continue;
        }
        list << File{QString::number(++last), path, QDateTime::currentMSecsSinceEpoch(), s.time, s.size, s.mime, s.icon};
        more = true;
    }
    if (more) save();
    publish();
    return why.isEmpty() && saved ? QStringLiteral("saved") : why;
}

void Shelf::remove(const QString &id)
{
    load();
    if (list.removeIf([&](const File &f) { return f.id == id; }) == 0) return;
    save();
    publish();
}

void Shelf::clear()
{
    load();
    if (list.isEmpty()) return;
    list.clear();
    save();
    publish();
}

// KDE decides by the name and by what is in the file; so does this, and either is enough.
bool Shelf::program(const QString &path)
{
    const QMimeDatabase types;
    for (const auto how : {QMimeDatabase::MatchExtension, QMimeDatabase::MatchContent, QMimeDatabase::MatchDefault}) {
        const QMimeType t = types.mimeTypeForFile(path, how);
        for (const char *starts : {"application/x-desktop", "application/x-sharedlib", "application/vnd.microsoft.portable-executable", "application/x-ms-dos-executable",
                                   "application/x-msdownload", "application/x-msi", "application/x-bat", "application/x-ms-shortcut", "application/x-java-archive",
                                   "application/x-iso9660-appimage", "application/vnd.appimage", "application/vnd.squashfs"})
            if (t.inherits(QLatin1String(starts))) return true;
        // A script that is known as plain text opens in the editor; kde-open never runs one. Shell scripts are
        // not marked as plain text everywhere, and then some versions of KDE refuse them.
        if (t.inherits(QStringLiteral("application/x-executable")) && !t.inherits(QStringLiteral("text/plain"))) return true;
    }
    return false;
}

QString Shelf::open(const QString &id)
{
    load();
    const auto f = std::find_if(list.cbegin(), list.cend(), [&](const File &x) { return x.id == id; });
    if (f == list.cend()) return QStringLiteral("missing");
    const QString path = f->path, why = look(path, Paths::refusedMounts()).why;
    if (!why.isEmpty()) {
        if (why == QLatin1String("missing") || why == QLatin1String("folder")) { list.erase(f); save(); publish(); }
        return why == QLatin1String("folder") ? QStringLiteral("missing") : why;
    }
    QString address = QString::fromLatin1(QUrl::fromLocalFile(path).toEncoded(QUrl::FullyEncoded));
    if (program(path)) {
        QDBusMessage m = QDBusMessage::createMethodCall(QStringLiteral("org.freedesktop.FileManager1"), QStringLiteral("/org/freedesktop/FileManager1"),
                                                        QStringLiteral("org.freedesktop.FileManager1"), QStringLiteral("ShowItems"));
        m << QStringList{address} << QString();
        QDBusConnection::sessionBus().asyncCall(m);
        emit handedOver();
        return QStringLiteral("shown");
    }
    // kde-open takes ":12" at the end of an address for a line number
    address = QStringLiteral("file://") + address.mid(7).replace(QLatin1Char(':'), QLatin1String("%3A"));
    QString run = QStringLiteral(CREST_SHELL_RUN);
#ifdef CREST_TEST_HOOKS
    run = qEnvironmentVariable("CREST_TEST_RUN", run);
#endif
    if (!QProcess::startDetached(run, {QStringLiteral("cmd"), QStringLiteral("kde-open"), address})) return QStringLiteral("unreadable");
    emit handedOver();
    return {};
}

void Shelf::noPicture(const QString &id)
{
    if (!shown) return;              // a page that shuts ends its pictures too
    for (File &f : list)
        if (f.id == id && !f.bad) {
            f.bad = true;
            QMetaObject::invokeMethod(this, &Shelf::changed, Qt::QueuedConnection);   // the page is in the middle of drawing it
        }
}

void Shelf::convert(const QString &id)
{
    load();
    take(lookAt(list));
    QStringList paths;
    for (const File &f : std::as_const(list))
        if (f.id == id) paths << f.path;
    hand(paths);
}

void Shelf::convertAll()
{
    load();
    take(lookAt(list));
    QStringList paths;
    for (const File &f : std::as_const(list)) paths << f.path;
    hand(paths);
}

void Shelf::hand(const QStringList &paths)
{
    publish();                       // one that is gone was taken off
    if (paths.isEmpty()) return;
    QDBusMessage m = QDBusMessage::createMethodCall(QStringLiteral(CREST_WHEEL_BUS), QStringLiteral("/Wheel"),
                                                    QStringLiteral(CREST_WHEEL_BUS), QStringLiteral("ShowFiles"));
    m << paths;
    auto *w = new QDBusPendingCallWatcher(QDBusConnection::sessionBus().asyncCall(m, 5000), this);   // the bus starts the wheel if it is not there
    connect(w, &QDBusPendingCallWatcher::finished, this, [this](QDBusPendingCallWatcher *c) {
        const QDBusPendingReply<> r = *c;
        c->deleteLater();
        if (r.isError()) emit notHandedOver();
        else emit handedOver();
    });
}
