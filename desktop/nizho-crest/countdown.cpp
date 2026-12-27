#include "countdown.h"
#include <QDateTime>
#include <QDir>
#include <QFile>
#include <QFileInfo>
#include <QJsonDocument>
#include <QJsonObject>
#include <QLocale>
#include <QProcess>
#include <QRegularExpression>
#include <QSaveFile>

static qint64 nowMs() { return QDateTime::currentMSecsSinceEpoch(); }

Countdown::Countdown(const QString &file, QObject *parent, Run r) : QObject(parent), file(file), run(std::move(r))
{
    if (!run)
        run = [this](const QStringList &command, std::function<void(bool)> done) {
            auto *p = new QProcess(this);
            p->setStandardOutputFile(QProcess::nullDevice());
            p->setStandardErrorFile(QProcess::nullDevice());
            connect(p, &QProcess::finished, this, [p, done](int code, QProcess::ExitStatus how) { p->deleteLater(); done(how == QProcess::NormalExit && code == 0); });
            connect(p, &QProcess::errorOccurred, this, [p, done](QProcess::ProcessError e) { if (e == QProcess::FailedToStart) { p->deleteLater(); done(false); } });
            p->start(command.first(), command.mid(1));
        };
    clock.setSingleShot(true);
    clock.setTimerType(Qt::PreciseTimer);
    connect(&clock, &QTimer::timeout, this, &Countdown::left);
    load();
}

QString Countdown::words(int s)
{
    if (s % 60) return QStringLiteral("%1 min %2 s").arg(s / 60).arg(s % 60);
    return s == 60 ? QStringLiteral("1 minute") : QStringLiteral("%1 minutes").arg(s / 60);
}

void Countdown::start(int s)
{
    if (s < 1 || s > MOST) return;
    seconds = s;
    set(s);
}

// Set for `left` seconds from now. The new unit first, then the old one goes: they have names of their own.
void Countdown::set(int left)
{
    const QString old = unit;
    until = (nowMs() / 1000 + left) * 1000;    // systemd counts in whole seconds: up to one less, never more
    static qint64 last = 0;                    // two in one millisecond: with one name, stopping the old would stop the new
    last = qMax(last + 1, nowMs());
    unit = QStringLiteral("nizho-crest-timer-%1").arg(last);
    state = On;
    failed = false;
    const QString mine = unit;
    run({QStringLiteral(CREST_SYSTEMD_RUN), QStringLiteral("--user"), QStringLiteral("--quiet"), QStringLiteral("--collect"), QStringLiteral("--unit=") + unit,
         QStringLiteral("--description=Timer"), QStringLiteral("--on-calendar=@%1").arg(until / 1000), QStringLiteral("--timer-property=AccuracySec=100ms"),
         QStringLiteral(CREST_TIMER_DONE), words(seconds), QLocale().toString(QDateTime::fromMSecsSinceEpoch(until).time(), QLocale::ShortFormat)},
        [this, mine](bool ok) {
            if (ok || unit != mine) return;
            unit.clear();
            state = Off; failed = true;
            clock.stop();
            save();
            emit changed();
        });
    if (!old.isEmpty()) run({QStringLiteral(CREST_SYSTEMCTL), QStringLiteral("--user"), QStringLiteral("--quiet"), QStringLiteral("stop"), old + QStringLiteral(".timer")}, [](bool) {});
    clock.start(int(until - nowMs()) + 20);
    save();
    emit changed();
}

void Countdown::drop()
{
    clock.stop();
    if (!unit.isEmpty()) run({QStringLiteral(CREST_SYSTEMCTL), QStringLiteral("--user"), QStringLiteral("--quiet"), QStringLiteral("stop"), unit + QStringLiteral(".timer")}, [](bool) {});
    unit.clear();
}

void Countdown::pause()
{
    const int l = left();
    if (state != On) return;       // it was over in this moment
    rest = l;
    drop();
    state = Held;
    save();
    emit changed();
}

void Countdown::resume()
{
    if (state == Held) set(rest);
}

void Countdown::stop()
{
    if (state == Off && !failed) return;
    drop();
    state = Off; failed = false;
    save();
    emit changed();
}

int Countdown::left()
{
    if (state == Held) return rest;
    if (state == Off) return 0;
    const qint64 ms = until - nowMs();
    if (ms > 0) {
        // the clock of the computer was set back, or a wait that began before a sleep
        if (!clock.isActive()) clock.start(int(qMin<qint64>(ms, MOST * 1000)) + 20);
        return int((ms + 999) / 1000);
    }
    over();
    return 0;
}

void Countdown::over()
{
    clock.stop();
    unit.clear();                  // it has done its work, or does so now
    state = Off;
    save();
    emit changed();
}

void Countdown::save() const
{
    if (state == Off) { QFile::remove(file); return; }
    QDir().mkpath(QFileInfo(file).path());
    QSaveFile f(file);
    if (!f.open(QIODevice::WriteOnly)) return;
    f.write(QJsonDocument(QJsonObject{{QStringLiteral("length"), seconds}, {QStringLiteral("unit"), unit},
                                      {QStringLiteral("end"), state == On ? double(until) : 0.0}, {QStringLiteral("left"), state == Held ? rest : 0}}).toJson(QJsonDocument::Compact));
    f.setPermissions(QFile::ReadOwner | QFile::WriteOwner);
    f.commit();
}

void Countdown::load()
{
    QFile f(file);
    if (!f.open(QIODevice::ReadOnly)) return;
    const QJsonObject o = QJsonDocument::fromJson(f.read(4096)).object();
    const int l = o.value(QLatin1String("length")).toInt(), held = o.value(QLatin1String("left")).toInt();
    const qint64 e = qint64(o.value(QLatin1String("end")).toDouble());
    const QString u = o.value(QLatin1String("unit")).toString();
    if (l < 1 || l > MOST) return;
    seconds = l;
    static const QRegularExpression ours(QStringLiteral("^nizho-crest-timer-[0-9]{1,16}$"));
    if (held > 0 && held <= l) {
        state = Held; rest = held;
    } else if (e > nowMs() && e <= nowMs() + (l + 1) * 1000LL && ours.match(u).hasMatch()) {
        state = On; until = e; unit = u;
        left();
        // is it still waiting? If somebody ended it, nothing would come: then nothing is shown.
        run({QStringLiteral(CREST_SYSTEMCTL), QStringLiteral("--user"), QStringLiteral("--quiet"), QStringLiteral("is-active"), u + QStringLiteral(".timer")},
            [this, u](bool ok) { if (!ok && unit == u && state == On) over(); });
    }
}
