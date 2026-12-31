#include "projects.h"
#include "../media.h"
#include "box.h"
#include "paths.h"
#include <QDateTime>
#include <QDir>
#include <QFileInfo>
#include <QSaveFile>
#include <QStandardPaths>
#include <fcntl.h>
#include <memory>
#include <sys/stat.h>
#include <unistd.h>

#ifndef CREST_APP
#define CREST_APP "nizho-crest"
#endif
#ifndef CREST_SHELL_RUN
#define CREST_SHELL_RUN "/usr/libexec/nizho-shell-run"
#endif

constexpr int SETTINGS_MS = 3000;
constexpr int STATUS_MS = 8000;
constexpr int MEMORY_MB = 160;                 // of git's own; Crest's service has 256 for all of it
constexpr qint64 MAX_INDEX = 64 << 20;
constexpr qint64 MAX_SETTINGS = 1 << 20;
constexpr qint64 MAX_ANSWER = 4 << 20;
constexpr int MAX_FILES = 999;                 // more are not counted
constexpr int MAX_COMMITS = 10000;

static bool plain(const QByteArray &s, qsizetype most = 1024)
{
    if (s.isEmpty() || s.size() > most) return false;
    for (const char c : s)
        if (uchar(c) < 0x20 || c == 0x7f) return false;
    return true;
}

static bool look(const QString &path, struct stat &st) { return ::lstat(QFile::encodeName(path).constData(), &st) == 0; }

// The start of a small file inside a repository: no link is followed, and a pipe does not hold us up.
static QByteArray start(const QString &path)
{
    const int fd = ::open(QFile::encodeName(path).constData(), O_RDONLY | O_NONBLOCK | O_NOCTTY | O_CLOEXEC | O_NOFOLLOW);
    if (fd < 0) return {};
    struct stat st{};
    QByteArray out;
    if (::fstat(fd, &st) == 0 && S_ISREG(st.st_mode)) {
        out.resize(4096);
        out.resize(qMax<ssize_t>(0, ::read(fd, out.data(), out.size())));
    }
    ::close(fd);
    return out.trimmed();
}

// ---- the user's list ----
QString Projects::listFile()
{
    return QStandardPaths::writableLocation(QStandardPaths::GenericConfigLocation) + QStringLiteral("/" CREST_APP "/projects");
}

QStringList Projects::folders()
{
    QStringList out;
    QFile f(listFile());
    if (!f.open(QIODevice::ReadOnly)) return out;
    const QList<QByteArray> lines = f.read(64 << 10).split('\n');
    for (const QByteArray &line : lines) {
        const QString p = QFile::decodeName(line);
        if (!p.startsWith(QLatin1Char('/')) || !plain(line, 4096)) continue;
        const QString clean = QDir::cleanPath(p);
        if (!out.contains(clean)) out << clean;
        if (out.size() == MOST) break;
    }
    return out;
}

static bool save(const QStringList &folders)
{
    const QString file = Projects::listFile();
    if (!QDir().mkpath(QFileInfo(file).path())) return false;
    QSaveFile f(file);
    if (!f.open(QIODevice::WriteOnly)) return false;
    for (const QString &p : folders) f.write(QFile::encodeName(p) + '\n');
    return f.commit();
}

QString Projects::add(const QUrl &url)
{
    if (!url.isLocalFile() || !url.host().isEmpty()) return QStringLiteral("network");
    const QString path = QDir::cleanPath(url.toLocalFile());
    refused = Paths::refusedMounts();
    Place place;
    const QString why = find(path, refused, place);
    if (!why.isEmpty()) return why;
    if (!plain(QFile::encodeName(place.folder), 4096)) return QStringLiteral("unreadable");
    QStringList all = folders();
    if (all.contains(place.folder)) return QStringLiteral("already");
    if (all.size() >= MOST) return QStringLiteral("full");
    all << place.folder;
    if (!save(all)) return QStringLiteral("unreadable");
    if (on) refresh();
    else emit changed();
    return {};
}

void Projects::remove(const QString &id)
{
    QStringList all = folders();
    if (!all.removeOne(id) || !save(all)) return;
    if (on) refresh();
    else emit changed();
}

void Projects::open(const QString &id)
{
    if (!on || !hidden.isEmpty() || !folders().contains(id)) return;
    Paths::Found found;
    const QString folder = Paths::real(id, Paths::refusedMounts(), &found);
    if (found != Paths::Ok || !QFileInfo(folder).isDir()) { refresh(); return; }
    // kde-open takes ":12" at the end of an address for a line number
    const QString address = QStringLiteral("file://") + QString::fromLatin1(QUrl::fromLocalFile(folder).toEncoded(QUrl::FullyEncoded)).mid(7).replace(QLatin1Char(':'), QLatin1String("%3A"));
    QString run = QStringLiteral(CREST_SHELL_RUN);
#ifdef CREST_TEST_HOOKS
    run = qEnvironmentVariable("CREST_TEST_RUN", run);
#endif
    if (QProcess::startDetached(run, {QStringLiteral("cmd"), QStringLiteral("kde-open"), address})) emit handedOver();
}

// ---- the page ----
Projects::Projects(QObject *parent) : QObject(parent), today(QDate::currentDate())
{
    limit.setSingleShot(true);
    disk.setMaxThreadCount(1);
}

Projects::~Projects() { stop(); disk.waitForDone(); }

void Projects::stop()
{
    limit.stop();
    ++turn;
    at = -1;
    if (!proc) return;
    QProcess *p = proc;
    proc = nullptr;
    p->disconnect(this);
    p->kill();                 // the box and all in it end with bubblewrap
    p->waitForFinished(200);
    p->deleteLater();
}

void Projects::setActive(bool a)
{
    if (a == on) return;
    on = a;
    emit activeChanged();
    if (on && hidden.isEmpty()) { refresh(); return; }
    stop();
    list.clear();
    list.squeeze();
    emit changed();
}

void Projects::setHidden(const QString &reason)
{
    if (reason == hidden) return;
    hidden = reason;
    if (on && hidden.isEmpty()) { refresh(); return; }
    stop();
    list.clear();
    emit changed();
}

void Projects::refresh()
{
    if (!on || !hidden.isEmpty()) return;
    stop();
    today = QDate::currentDate();
    refused = Paths::refusedMounts();
    const QList<Row> before = list;
    list.clear();
    for (const QString &p : folders()) {
        Row r;
        r.path = p;
        for (const Row &old : before)
            if (old.path == p) r = old;        // what was known stays until there is a new answer
        r.name = Media::clean(QFileInfo(p).fileName());
        list << r;
    }
    next();
}

QVariantList Projects::rows() const
{
    QVariantList out;
    for (const Row &r : list) {
        QVariantList d, f;
        for (const int n : r.days) d << n;
        for (const int n : r.fresh) f << n;
        out << QVariantMap{{QStringLiteral("id"), r.path}, {QStringLiteral("name"), r.name}, {QStringLiteral("state"), r.state},
                           {QStringLiteral("branch"), r.branch}, {QStringLiteral("files"), r.files}, {QStringLiteral("more"), r.more},
                           {QStringLiteral("push"), r.push}, {QStringLiteral("pull"), r.pull}, {QStringLiteral("days"), d}, {QStringLiteral("fresh"), f}};
    }
    return out;
}

QVariantList Projects::days() const
{
    QVariantList out;
    for (int i = DAYS - 1; i >= 0; --i) out << today.addDays(-i).startOfDay();
    return out;
}

void Projects::next()
{
    if (++at >= list.size()) { at = -1; emit changed(); return; }
    emit changed();
    disk.start([this, mine = turn, path = list[at].path, refused = refused] {
        Place place;
        const QString why = find(path, refused, place);
        QMetaObject::invokeMethod(this, [this, mine, why, place] {
            if (mine != turn) return;
            if (why.isEmpty()) readSettings(place);
            else end(why);
        }, Qt::QueuedConnection);
    });
}

void Projects::end(const QString &state)
{
    Row &r = list[at];
    r.state = state;
    if (state != QLatin1String("ok")) {
        r.files = r.push = r.pull = -1;
        r.more = false;
        r.days.clear();
        r.fresh.clear();
        if (state != QLatin1String("too-big")) r.branch.clear();
    }
    QMetaObject::invokeMethod(this, [this, mine = turn] { if (mine == turn) next(); }, Qt::QueuedConnection);
}

// Where a folder keeps its git data. Only the folder itself is looked at, never the ones above it.
QString Projects::find(const QString &path, const QStringList &refused, Place &place)
{
    Paths::Found found;
    place.folder = Paths::real(path, refused, &found);
    if (found != Paths::Ok)
        return found == Paths::Missing ? QStringLiteral("missing") : found == Paths::Refused ? QStringLiteral("network") : QStringLiteral("unreadable");
    struct stat dir{}, git{};
    if (!look(place.folder, dir) || !S_ISDIR(dir.st_mode)) return QStringLiteral("missing");
    const QString own = (place.folder == QLatin1String("/") ? QString() : place.folder) + QStringLiteral("/.git");
    const QString real = Paths::real(own, refused, &found);
    if (found == Paths::Missing) return QStringLiteral("no-project");
    if (found == Paths::Refused) return QStringLiteral("network");
    // a .git that is a link leads to a repository that did not agree to it
    if (found != Paths::Ok || real != own || !look(own, git)) return QStringLiteral("unreadable");
    const uid_t me = ::geteuid();
    place.foreign = dir.st_uid != me || git.st_uid != me;
    if (S_ISDIR(git.st_mode)) {
        place.common = own;
    } else if (S_ISREG(git.st_mode)) {
        // A second working folder of one repository (`git worktree add`): .git is a file that names
        // PLACE/.git/worktrees/NAME. Anyone can write such a file into a download, so it counts only
        // when the repository it names points back at this folder.
        const QByteArray text = start(own);
        if (!text.startsWith("gitdir: ")) return QStringLiteral("unreadable");
        const QString named = QDir::cleanPath(QDir(place.folder).absoluteFilePath(QFile::decodeName(text.mid(8))));
        const QString data = Paths::real(named, refused, &found);
        if (found == Paths::Refused) return QStringLiteral("network");
        const QString mark = QStringLiteral("/worktrees/");
        const qsizetype cut = data.lastIndexOf(mark);
        if (found != Paths::Ok || cut <= 0 || data.indexOf(QLatin1Char('/'), cut + mark.size()) >= 0) return QStringLiteral("unreadable");
        const QString back = QDir::cleanPath(QDir(data).absoluteFilePath(QFile::decodeName(start(data + QStringLiteral("/gitdir")))));
        if (Paths::real(back, refused) != own) return QStringLiteral("unreadable");
        place.common = data.left(cut);
        place.inside = data.mid(cut);
        struct stat st{};
        place.foreign = place.foreign || !look(data, st) || st.st_uid != me || !look(place.common, st) || st.st_uid != me;
    } else {
        return QStringLiteral("unreadable");
    }
    struct stat st{};
    if (!look(place.common + QStringLiteral("/config"), st)) return QStringLiteral("no-project");
    if (!S_ISREG(st.st_mode) || st.st_size > MAX_SETTINGS) return QStringLiteral("unreadable");
    if (look(place.common + place.inside + QStringLiteral("/index"), st) && st.st_size > MAX_INDEX) return QStringLiteral("too-big");
    place.head = start(place.common + place.inside + QStringLiteral("/HEAD"));
    return {};
}

// Runs a script in the box and gives its answer. One at a time.
void Projects::run(const QStringList &more, const QString &script, const QByteArray &input, int ms,
                   std::function<void(const QByteArray &, int, bool)> done)
{
    auto *p = new QProcess(this);
    proc = p;
    auto out = std::make_shared<QByteArray>();
    auto finish = [this, p, out, done](int code, bool slow) {
        if (proc != p) return;
        limit.stop();
        limit.disconnect();
        proc = nullptr;
        p->disconnect(this);
        if (p->state() != QProcess::NotRunning) { p->kill(); p->waitForFinished(200); }
        p->deleteLater();
        done(*out, code, slow);
    };
    connect(p, &QProcess::readyReadStandardOutput, this, [p, out, finish] {
        *out += p->readAllStandardOutput();
        if (out->size() > MAX_ANSWER) finish(0, false);   // what is here is enough to say "more"
    });
    connect(p, &QProcess::finished, this, [p, out, finish](int code, QProcess::ExitStatus how) {
        *out += p->readAllStandardOutput();
        finish(how == QProcess::NormalExit ? code : -1, false);
    });
    connect(p, &QProcess::errorOccurred, this, [finish](QProcess::ProcessError e) { if (e == QProcess::FailedToStart) finish(-1, false); });
    limit.disconnect();
    connect(&limit, &QTimer::timeout, this, [finish] { finish(-1, true); });
    limit.start(ms);
    Box::start(*p, more, script, MEMORY_MB, ms / 1000 + 1);
    if (proc != p) return;     // it could not start
    p->write(input);
    p->closeWriteChannel();
}

// First the settings, as text: the repository's own, and the user's for safe.directory and the list
// of files to leave out. `git config --file` reads one file and runs nothing.
void Projects::readSettings(const Place &place)
{
    const QString home = QDir::homePath();
    const QStringList more{QStringLiteral("--ro-bind"), place.common + QStringLiteral("/config"), QStringLiteral("/c/1"),
                           QStringLiteral("--ro-bind-try"), QStringLiteral("/etc/gitconfig"), QStringLiteral("/c/2"),
                           QStringLiteral("--ro-bind-try"), QStandardPaths::writableLocation(QStandardPaths::GenericConfigLocation) + QStringLiteral("/git/config"), QStringLiteral("/c/3"),
                           QStringLiteral("--ro-bind-try"), home + QStringLiteral("/.gitconfig"), QStringLiteral("/c/4"),
                           QStringLiteral("--setenv"), QStringLiteral("GIT_CONFIG_NOSYSTEM"), QStringLiteral("1"),
                           QStringLiteral("--chdir"), QStringLiteral("/c")};
    run(more, QStringLiteral("exec </dev/null; git config --file 1 --no-includes -z --list || exit 3; printf '\\0'; "
                             "for f in 2 3 4; do [ -f $f ] && git config --file $f --no-includes -z --list; done; exit 0"),
        {}, SETTINGS_MS, [this, place, home](const QByteArray &out, int code, bool slow) {
            const qsizetype cut = out.startsWith('\0') ? 0 : out.indexOf(QByteArrayView("\0\0", 2));
            if (code != 0 || slow || cut < 0) { end(slow ? QStringLiteral("too-big") : QStringLiteral("unreadable")); return; }
            QStringList safe;
            QString excludes = QStandardPaths::writableLocation(QStandardPaths::GenericConfigLocation) + QStringLiteral("/git/ignore");
            for (const QByteArray &entry : out.mid(cut + (cut ? 2 : 1)).split('\0')) {
                const qsizetype nl = entry.indexOf('\n');
                const QByteArray key = entry.left(nl), value = nl < 0 ? QByteArray() : entry.mid(nl + 1);
                if (key == "safe.directory") safe << QFile::decodeName(value);
                else if (key == "core.excludesfile") excludes = QFile::decodeName(value);
            }
            if (place.foreign && !listedAsSafe(safe, place.folder, home)) { end(QStringLiteral("other-account")); return; }
            if (excludes.startsWith(QLatin1String("~/"))) excludes = home + excludes.mid(1);
            struct stat st{};
            excludes = Paths::real(excludes, refused);
            if (excludes.isEmpty() || !look(excludes, st) || !S_ISREG(st.st_mode) || st.st_size > MAX_SETTINGS) excludes.clear();
            const QByteArray settings = settingsFor(out.left(cut ? cut + 1 : 0), place.head, !excludes.isEmpty());
            if (settings.isEmpty()) { end(QStringLiteral("unreadable")); return; }
            readStatus(place, settings, excludes);
        });
}

bool Projects::listedAsSafe(const QStringList &values, const QString &folder, const QString &home)
{
    bool safe = false;
    for (QString v : values) {
        if (v.isEmpty()) { safe = false; continue; }   // an empty value starts the list again
        if (v.startsWith(QLatin1String("~/"))) v = home + v.mid(1);
        if (v == QLatin1String("*")) safe = true;
        else if (v.endsWith(QLatin1String("/*"))) safe = safe || folder.startsWith(v.chopped(1));
        else safe = safe || QDir::cleanPath(v) == folder;
    }
    return safe;
}

static QByteArray quoted(QByteArray v) { return '"' + v.replace('\\', "\\\\").replace('"', "\\\"") + '"'; }

QByteArray Projects::settingsFor(const QByteArray &text, const QByteArray &head, bool excludes)
{
    QList<std::pair<QByteArray, QByteArray>> all;
    for (const QByteArray &entry : text.split('\0')) {
        if (entry.isEmpty()) continue;
        const qsizetype nl = entry.indexOf('\n');
        all.append({entry.left(nl), nl < 0 ? QByteArray("true") : entry.mid(nl + 1)});   // a key alone means yes
    }
    auto last = [&all](const QByteArray &key) {
        QByteArray v;
        for (const auto &[k, value] : all) if (k == key) v = value;
        return v;
    };
    auto yes = [](const QByteArray &v) { const QByteArray l = v.toLower(); return l == "true" || l == "yes" || l == "on" || l == "1"; };

    QByteArray format = last("core.repositoryformatversion");
    if (format.isEmpty()) format = "0";
    if (format != "0" && format != "1") return {};
    QByteArray out = "[core]\n\trepositoryformatversion = " + format + "\n\tbare = false\n";
    // how the files lie on this disk: without these, all of them would look changed on some drives
    for (const char *key : {"filemode", "symlinks", "ignorecase", "precomposeunicode", "trustctime"})
        if (const QByteArray v = last(QByteArray("core.") + key); !v.isEmpty()) out += '\t' + QByteArray(key) + " = " + (yes(v) ? "true\n" : "false\n");
    if (const QByteArray v = last("core.autocrlf").toLower(); !v.isEmpty()) out += "\tautocrlf = " + QByteArray(v == "input" ? "input\n" : yes(v) ? "true\n" : "false\n");
    if (const QByteArray v = last("core.eol").toLower(); v == "lf" || v == "crlf" || v == "native") out += "\teol = " + v + '\n';
    if (last("core.checkstat").toLower() == "minimal") out += "\tcheckstat = minimal\n";
    // nothing git could run, and small windows onto large files
    out += "\tfsmonitor = false\n\thookspath = /dev/null\n\tattributesfile = /dev/null\n\tpager = cat\n\tuntrackedcache = keep\n"
           "\texcludesfile = " + QByteArray(excludes ? "/x" : "/dev/null") + "\n"
           "\tpreloadindex = false\n\tpackedgitwindowsize = 8m\n\tpackedgitlimit = 64m\n\tdeltabasecachelimit = 8m\n\tbigfilethreshold = 1m\n"
           "[index]\n\tthreads = 1\n[pack]\n\tthreads = 1\n";

    // How the repository itself is stored. One git would refuse is refused here too.
    QByteArray extensions;
    for (const auto &[key, value] : all) {
        if (!key.startsWith("extensions.") || format == "0") continue;
        const QByteArray name = key.mid(11);
        if (name == "objectformat" && (value == "sha1" || value == "sha256")) extensions += "\tobjectformat = " + value + '\n';
        else if (name == "refstorage" && (value == "files" || value == "reftable")) extensions += "\trefstorage = " + value + '\n';
        else if (name != "worktreeconfig" && name != "partialclone" && name != "preciousobjects" && name != "relativeworktrees"
                 && name != "submodulepathconfig" && name != "noop") return {};
    }
    if (!extensions.isEmpty()) out += "[extensions]\n" + extensions;

    // Which remote branch this branch follows. Its address is left out, so there is nothing to connect to.
    if (head.startsWith("ref: refs/heads/")) {
        QByteArrayList branches{head.mid(16)};
        if (branches[0] == ".invalid") {          // the newer kind of storage keeps the name elsewhere
            branches.clear();
            for (const auto &[key, value] : all)
                if (key.startsWith("branch.") && key.endsWith(".merge") && branches.size() < 200) branches << key.mid(7, key.size() - 13);
        }
        QByteArrayList remotes;
        for (const QByteArray &branch : branches) {
            const QByteArray remote = last("branch." + branch + ".remote"), merge = last("branch." + branch + ".merge");
            if (!plain(branch) || !plain(remote) || !plain(merge) || remote == "." || !merge.startsWith("refs/heads/")) continue;
            out += "[branch " + quoted(branch) + "]\n\tremote = " + quoted(remote) + "\n\tmerge = " + quoted(merge) + '\n';
            if (!remotes.contains(remote)) remotes << remote;
        }
        for (const QByteArray &remote : remotes) {
            out += "[remote " + quoted(remote) + "]\n";
            int n = 0;
            for (const auto &[key, value] : all)
                if (key == "remote." + remote + ".fetch" && plain(value) && ++n <= 32) out += "\tfetch = " + quoted(value) + '\n';
        }
    }
    return out.size() <= (256 << 10) ? out : QByteArray();
}

void Projects::readStatus(const Place &place, const QByteArray &settings, const QString &excludes)
{
    QStringList more{QStringLiteral("--ro-bind"), place.folder, QStringLiteral("/r"),
                     QStringLiteral("--ro-bind"), place.common, QStringLiteral("/g"),
                     QStringLiteral("--ro-bind-data"), QStringLiteral("0"), QStringLiteral("/g/config"),
                     // git 2.98 wants to write objects while it reads a sparse index: into memory, gone with the box.
                     // 16 MiB are enough for 3000 folders that are left out; with more the project is "unreadable".
                     QStringLiteral("--size"), QStringLiteral("16777216"), QStringLiteral("--tmpfs"), QStringLiteral("/o")};
    if (!excludes.isEmpty()) more << QStringLiteral("--ro-bind") << excludes << QStringLiteral("/x");
    const std::pair<const char *, QString> env[] = {
        // Said here, or git believes the file .git/commondir and takes settings and hooks from the folder it names.
        {"GIT_COMMON_DIR", QStringLiteral("/g")},
        {"GIT_DIR", QStringLiteral("/g") + place.inside}, {"GIT_WORK_TREE", QStringLiteral("/r")},
        {"GIT_OBJECT_DIRECTORY", QStringLiteral("/o")}, {"GIT_ALTERNATE_OBJECT_DIRECTORIES", QStringLiteral("/g/objects")},
        {"GIT_CONFIG_NOSYSTEM", QStringLiteral("1")}, {"GIT_CONFIG_GLOBAL", QStringLiteral("/dev/null")}, {"GIT_ATTR_NOSYSTEM", QStringLiteral("1")},
        {"GIT_OPTIONAL_LOCKS", QStringLiteral("0")}, {"GIT_NO_LAZY_FETCH", QStringLiteral("1")}, {"GIT_NO_REPLACE_OBJECTS", QStringLiteral("1")},
        {"GIT_ALLOW_PROTOCOL", QStringLiteral("none")}, {"GIT_TERMINAL_PROMPT", QStringLiteral("0")}, {"GIT_PAGER", QStringLiteral("cat")}};
    for (const auto &[name, value] : env) more << QStringLiteral("--setenv") << QLatin1String(name) << value;
    more << QStringLiteral("--chdir") << QStringLiteral("/r");
    // The commits come first, all and then those that are not on the remote branch: their lines are only
    // digits and letters, so after the second empty byte all is the state, whatever a file is called.
    const QString script = QStringLiteral(
        "exec </dev/null; git rev-list --timestamp --since=@%1 --max-count=%2 HEAD --; printf '\\0'; "
        "git rev-list --timestamp --since=@%1 --max-count=%2 '@{upstream}..HEAD' --; printf '\\0'; "
        "exec git status --porcelain=v2 --branch -z --untracked-files=normal --ignore-submodules=all --no-renames")
        .arg(today.addDays(1 - DAYS).startOfDay().toSecsSinceEpoch()).arg(MAX_COMMITS);

    run(more, script, settings, STATUS_MS, [this, place](const QByteArray &out, int code, bool slow) {
        Row &r = list[at];
        r.branch = Media::clean(place.head.startsWith("ref: refs/heads/") && !place.head.endsWith("/.invalid") ? QString::fromUtf8(place.head.mid(16)) : QString());
        const qsizetype first = out.indexOf('\0'), cut = first < 0 ? -1 : out.indexOf('\0', first + 1);
        if (slow) { end(QStringLiteral("too-big")); return; }
        if (code != 0 || cut < 0) { end(QStringLiteral("unreadable")); return; }
        const auto perDay = [this](const QByteArray &lines) {
            QList<int> n(DAYS, 0);
            for (const QByteArray &line : lines.split('\n')) {
                const qint64 when = line.left(line.indexOf(' ')).toLongLong();
                const qint64 ago = when > 0 ? QDateTime::fromSecsSinceEpoch(when).date().daysTo(today) : -1;
                if (ago >= 0 && ago < DAYS) ++n[DAYS - 1 - ago];
            }
            return n;
        };
        r.days = perDay(out.left(first));
        r.fresh = perDay(out.mid(first + 1, cut - first - 1));
        r.files = 0;
        r.push = r.pull = -1;
        r.more = false;
        for (qsizetype i = cut + 1; i < out.size();) {
            const qsizetype stop = out.indexOf('\0', i);
            const QByteArrayView entry = QByteArrayView(out).sliced(i, (stop < 0 ? out.size() : stop) - i);
            i += entry.size() + 1;
            if (entry.startsWith("# branch.head ")) {
                const QString name = QString::fromUtf8(entry.sliced(14));
                r.branch = name == QLatin1String("(detached)") ? QString() : Media::clean(name);
            } else if (entry.startsWith("# branch.ab ")) {
                const QList<QByteArray> n = entry.sliced(12).toByteArray().split(' ');
                if (n.size() == 2) { r.push = n[0].mid(1).toInt(); r.pull = n[1].mid(1).toInt(); }
            } else if (!entry.isEmpty() && entry[0] != '#') {
                if (r.files == MAX_FILES) { r.more = true; break; }
                ++r.files;
            }
        }
        end(QStringLiteral("ok"));
    });
}
