// The bubblewrap box in which Crest runs every tool that reads somebody else's files (git, ffmpeg,
// pdftoppm). In it there is no network, no home folder, no session bus and no other program; it holds
// /usr and what is named in `more`, all of it read only. When Crest or the tool's time ends, all in it
// ends. There is no way to run a tool without the box: no bubblewrap, no reading.
#pragma once
#include <QProcess>
#include <QStringList>

namespace Box {
// Starts `script` with /bin/sh in the box. `more` is bubblewrap arguments (binds, --setenv, --chdir).
// The tool may use `megabytes` of memory of its own and `seconds` of processor time in each of at most
// 64 processes and threads, runs at a low priority and writes no file. Its errors are thrown away: they can hold names of files.
void start(QProcess &p, const QStringList &more, const QString &script, int megabytes, int seconds);
}
