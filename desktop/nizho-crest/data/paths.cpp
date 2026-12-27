#include "paths.h"
#include "../media.h"
#include <QFile>
#include <cerrno>
#include <sys/stat.h>
#include <unistd.h>

QStringList Paths::refusedMounts()
{
    QFile f(QStringLiteral("/proc/self/mountinfo"));
    return f.open(QIODevice::ReadOnly) ? MediaArt::refusedMounts(f.readAll()) : QStringList{QStringLiteral("/")};
}

// realpath, one step at a time: each step is held against the mounts before the kernel is asked about it.
QString Paths::real(const QString &path, const QStringList &refused, Found *why)
{
    auto end = [why](Found f, const QString &p = {}) { if (why) *why = f; return p; };
    if (!path.startsWith(QLatin1Char('/')) || path.contains(QChar(0))) return end(Unreadable);
    QStringList todo = path.split(QLatin1Char('/'), Qt::SkipEmptyParts);
    QString at;
    int links = 0;
    while (!todo.isEmpty()) {
        const QString part = todo.takeFirst();
        if (part == QLatin1String(".")) continue;
        if (part == QLatin1String("..")) { at.truncate(qMax<qsizetype>(0, at.lastIndexOf(QLatin1Char('/')))); continue; }
        const QString next = at + QLatin1Char('/') + part;
        for (const QString &m : refused)
            if (m == QLatin1String("/") || next == m || next.startsWith(m + QLatin1Char('/'))) return end(Refused);
        const QByteArray name = QFile::encodeName(next);
        struct stat st{};
        if (::lstat(name.constData(), &st) != 0) return end(errno == ENOENT || errno == ENOTDIR ? Missing : Unreadable);
        if (!S_ISLNK(st.st_mode)) { at = next; continue; }
        char buf[4096];
        const ssize_t n = ::readlink(name.constData(), buf, sizeof buf);
        if (n <= 0 || n >= ssize_t(sizeof buf) || ++links > 16) return end(Unreadable);
        const QString target = QFile::decodeName(QByteArray(buf, n));
        if (target.startsWith(QLatin1Char('/'))) at.clear();
        todo = target.split(QLatin1Char('/'), Qt::SkipEmptyParts) + todo;
        if (todo.size() > 256) return end(Unreadable);
    }
    return end(Ok, at.isEmpty() ? QStringLiteral("/") : at);
}

QString Paths::ending(const QString &path)
{
    const QString n = path.mid(path.lastIndexOf(QLatin1Char('/')) + 1);
    const qsizetype dot = n.lastIndexOf(QLatin1Char('.'));
    const QString e = n.mid(dot + 1);
    if (dot <= 0 || e.isEmpty() || e.size() > 8 || !std::all_of(e.cbegin(), e.cend(), [](QChar c) { return c.isLetterOrNumber(); })) return {};
    return QLatin1Char('.') + e.toLower();
}
