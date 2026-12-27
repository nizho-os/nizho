// The timer of the panel. The time is kept by the user's systemd as a one-time timer unit at a wall-clock time,
// so it still ends when Crest is restarted or the computer slept in between. (It does not wake the computer.)
// Here is only what the panel shows, and a small file in the session's runtime folder to find it again.
#pragma once
#include <QObject>
#include <QTimer>
#include <functional>

class Countdown : public QObject
{
    Q_OBJECT
    Q_PROPERTY(bool running READ isRunning NOTIFY changed)
    Q_PROPERTY(bool paused READ isPaused NOTIFY changed)
    Q_PROPERTY(int length READ length NOTIFY changed)     // seconds; of the timer that is set or was set last
    Q_PROPERTY(double end READ end NOTIFY changed)        // ms since 1970, while it runs
    Q_PROPERTY(bool failed READ hasFailed NOTIFY changed) // systemd did not take the last one: nothing runs
public:
    using Run = std::function<void(const QStringList &command, std::function<void(bool ok)> done)>;
    explicit Countdown(const QString &file, QObject *parent = nullptr, Run run = {});
    Q_INVOKABLE void start(int seconds);
    Q_INVOKABLE void pause();
    Q_INVOKABLE void resume();
    Q_INVOKABLE void stop();
    Q_INVOKABLE int left();       // seconds, rounded up; of a stopped timer 0
    bool isRunning() const { return state == On; }
    bool isPaused() const { return state == Held; }
    int length() const { return seconds; }
    double end() const { return double(until); }
    bool hasFailed() const { return failed; }
    static constexpr int MOST = 180 * 60;

signals:
    void changed();

private:
    enum State { Off, On, Held };
    void set(int left);
    void drop();              // ends the unit that waits
    void over();
    void load();
    void save() const;
    static QString words(int seconds);
    QString file, unit;
    Run run;
    QTimer clock;
    State state = Off;
    int seconds = 25 * 60, rest = 0;
    qint64 until = 0;
    bool failed = false;
};
