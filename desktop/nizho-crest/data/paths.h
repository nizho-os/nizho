// Following a path without hanging: a network or FUSE mount whose server is gone holds up whoever
// asks about it, so nothing at or below such a mount is ever asked about.
#pragma once
#include <QString>
#include <QStringList>

namespace Paths {
enum Found {
    Ok,
    Missing,      // it, or a folder on the way, is not there
    Refused,      // it is on a network or FUSE mount
    Unreadable    // anything else: no permission, too many links
};
// the mounts nothing is asked below, as they are now
QStringList refusedMounts();
// The real path, with every link followed, or nothing and why.
QString real(const QString &path, const QStringList &refused, Found *why = nullptr);
// ".csv" and the like, in small letters, or nothing; from the name alone
QString ending(const QString &name);
}
