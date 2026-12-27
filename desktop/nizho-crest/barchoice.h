// The number in the name of a choice about the top bar (plasma-statuspill, BarChoice.js): the time now, or
// one more than the highest in the folder when the clock is behind that. A choice made while the clock
// was ahead must not outrank the next one. Numbers more than a day ahead are not counted, as in the bar.
#pragma once
#include <QRegularExpression>
#include <QStringList>

inline qint64 barNumber(const QStringList &names, qint64 now)
{
    static const QRegularExpression made(QStringLiteral("^(?:all|screen)-(\\d{13})-"));
    qint64 next = now;
    for (const QString &name : names) {
        const auto m = made.match(name);
        if (!m.hasMatch()) continue;
        const qint64 n = m.captured(1).toLongLong();
        if (n <= now + 86400000 && n >= next) next = n + 1;
    }
    return next;
}
