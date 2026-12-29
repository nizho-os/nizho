#include "box.h"
#include <sys/resource.h>

void Box::start(QProcess &p, const QStringList &more, const QString &script, int megabytes, int seconds)
{
    p.setProgram(QStringLiteral("/usr/bin/bwrap"));
    p.setArguments(QStringList{
        QStringLiteral("--unshare-all"), QStringLiteral("--unshare-user"), QStringLiteral("--disable-userns"),
        QStringLiteral("--cap-drop"), QStringLiteral("ALL"), QStringLiteral("--die-with-parent"), QStringLiteral("--new-session"),
        QStringLiteral("--clearenv"), QStringLiteral("--setenv"), QStringLiteral("PATH"), QStringLiteral("/usr/bin"),
        QStringLiteral("--setenv"), QStringLiteral("LC_ALL"), QStringLiteral("C.UTF-8"),
        QStringLiteral("--ro-bind"), QStringLiteral("/usr"), QStringLiteral("/usr"),
        QStringLiteral("--symlink"), QStringLiteral("usr/bin"), QStringLiteral("/bin"),
        QStringLiteral("--symlink"), QStringLiteral("usr/lib"), QStringLiteral("/lib"),
        QStringLiteral("--symlink"), QStringLiteral("usr/lib64"), QStringLiteral("/lib64"),
        QStringLiteral("--dev"), QStringLiteral("/dev")}
        + more + QStringList{QStringLiteral("--remount-ro"), QStringLiteral("/"), QStringLiteral("--"),
                             QStringLiteral("/bin/sh"), QStringLiteral("-c"),
                             // Set in the box: outside it, the limit would count all the person has running.
                             QStringLiteral("ulimit -u 64 || exit 1\n") + script});
    p.setStandardErrorFile(QProcess::nullDevice());
    const rlim_t bytes = rlim_t(megabytes) << 20, cpu = rlim_t(seconds);
    p.setChildProcessModifier([bytes, cpu] {
        const rlimit data{bytes, bytes}, time{cpu, cpu}, file{1 << 20, 1 << 20}, none{0, 0};
        ::setrlimit(RLIMIT_DATA, &data);
        ::setrlimit(RLIMIT_CPU, &time);
        ::setrlimit(RLIMIT_FSIZE, &file);   // the box itself writes the small file it hands in
        ::setrlimit(RLIMIT_CORE, &none);
        ::setpriority(PRIO_PROCESS, 0, 10);
    });
    p.start();
}
