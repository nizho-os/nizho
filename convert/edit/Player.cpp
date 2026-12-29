#include "Player.h"
#include "Boxed.h"

#include <QAudioDevice>
#include <QMediaDevices>
#include <QPainter>
#include <QQuickWindow>
#include <QSocketNotifier>

#include <cerrno>
#include <fcntl.h>
#include <unistd.h>

namespace {
constexpr int soundRate = 48000;          // two channels of 16 bits, as nizho-convert --play-sound sends them
constexpr int soundBytes = soundRate * 4;
constexpr int framesAhead = 4;
constexpr int patience = 20000;           // ms for the first data
}

Stream::Stream(const QStringList &question, QObject *parent) : QObject(parent), m_process(new QProcess(this))
{
    // A pipe of our own: QProcess would read all of it at once, and a whole film as points does not fit in memory.
    int ends[2];
    if (pipe2(ends, O_CLOEXEC) != 0) {
        m_ended = true;
        return;
    }
    m_from = ends[0];
    const int to = ends[1];
    fcntl(m_from, F_SETFL, O_NONBLOCK);
    fcntl(m_from, F_SETPIPE_SZ, 1 << 20);
    m_process->setStandardOutputFile(QProcess::nullDevice());
    m_process->setChildProcessModifier([to] { dup2(to, STDOUT_FILENO); });
    m_process->start(QStringLiteral("nizho-convert"), question, QIODevice::ReadOnly);
    m_process->waitForStarted();
    close(to);
    m_notifier = new QSocketNotifier(m_from, QSocketNotifier::Read, this);
    connect(m_notifier, &QSocketNotifier::activated, this, &Stream::arrived);
}

Stream::~Stream()
{
    if (m_from >= 0) {
        m_notifier->setEnabled(false);
        close(m_from);
    }
    // It removes its scratch folder when asked to stop; the window does not wait for that.
    m_process->disconnect();
    m_process->setParent(nullptr);
    if (m_process->state() == QProcess::NotRunning) {
        delete m_process;
        return;
    }
    connect(m_process, &QProcess::finished, m_process, &QObject::deleteLater);
    m_process->terminate();
    QTimer::singleShot(3000, m_process, &QProcess::kill);
}

qint64 Stream::read(char *to, qint64 most)
{
    if (m_ended)
        return 0;
    const qint64 n = ::read(m_from, to, size_t(most));
    if (n > 0)
        return n;
    if (n == 0 || (errno != EAGAIN && errno != EINTR)) {
        m_ended = true;
        m_notifier->setEnabled(false);
    }
    return 0;
}

void Stream::want(bool more)
{
    if (m_notifier && !m_ended)
        m_notifier->setEnabled(more);
}

QString Stream::problem() const
{
    if (m_process->error() == QProcess::FailedToStart || m_from < 0)
        return QStringLiteral("it could not be played");
    if (m_process->state() != QProcess::NotRunning && !m_process->waitForFinished(1000))
        return {};
    if (m_process->exitStatus() == QProcess::NormalExit && m_process->exitCode() == 0)
        return {};
    const QString said = QString::fromUtf8(m_process->readAllStandardError()).trimmed();
    const QString why = said.section(QLatin1Char('\n'), -1).section(QStringLiteral(": "), 1);
    return why.isEmpty() ? QStringLiteral("it could not be played") : why;
}

Player::Player(QQuickItem *parent) : QQuickPaintedItem(parent)
{
    m_tick.setTimerType(Qt::PreciseTimer);
    m_tick.setInterval(10);
    connect(&m_tick, &QTimer::timeout, this, &Player::tick);
}

Player::~Player()
{
    m_tick.stop();
}

void Player::toggle(qreal a, qreal b)
{
    if (m_playing) {
        finish(true);
        return;
    }
    a = qMax<qreal>(0, a);
    if (b >= 0 && b - a < 0.05)
        return;   // nothing to play
    m_from = m_position = a;
    m_to = b;
    m_error.clear();
    m_sound.clear();
    m_soundUsed = m_filled = m_framesTaken = 0;
    m_head.clear();
    m_frameSize = QSize();
    m_frames.clear();
    m_running = false;
    const QString from = QString::number(a, 'f', 3), length = QString::number(b < 0 ? 0 : b - a, 'f', 3);
    m_soundStream = std::make_unique<Stream>(QStringList{QStringLiteral("--play-sound"), m_file, from, length}, nullptr);
    connect(m_soundStream.get(), &Stream::arrived, this, &Player::readSound);
    if (m_video) {
        // As many points as the screen shows, not more.
        const QSizeF shown = size() * (window() ? window()->effectiveDevicePixelRatio() : 1);
        m_frameStream = std::make_unique<Stream>(QStringList{QStringLiteral("--play-frames"), m_file, from, length,
                                                             QString::number(qBound(16, qRound(shown.width()), 1280)),
                                                             QString::number(qBound(16, qRound(shown.height()), 720))}, nullptr);
        connect(m_frameStream.get(), &Stream::arrived, this, &Player::readFrames);
    }
    m_playing = true;
    m_since.start();
    m_tick.start();
    Q_EMIT errorChanged();
    Q_EMIT positionChanged();
    Q_EMIT playingChanged();
}

void Player::readSound()
{
    char part[1 << 16];
    while (m_sound.size() < soundBytes) {
        const qint64 n = m_soundStream->read(part, sizeof part);
        if (n <= 0)
            break;
        m_sound.append(part, n);
    }
    m_soundStream->want(m_sound.size() < soundBytes);
}

void Player::readFrames()
{
    while (m_frameSize.isEmpty()) {   // "nizho-frames W H FRAMES-IN-1000-SECONDS"
        char c;
        if (m_frameStream->read(&c, 1) != 1)
            return;
        if (c != '\n' && m_head.size() < 64) {
            m_head += c;
            continue;
        }
        static const QRegularExpression form(QStringLiteral("^nizho-frames ([1-9]\\d{0,3}) ([1-9]\\d{0,3}) ([1-9]\\d{0,5})\\z"));
        const auto said = form.match(QString::fromLatin1(m_head));
        const QSize size(said.captured(1).toInt(), said.captured(2).toInt());
        m_rate = said.captured(3).toInt() / 1000.0;
        if (!said.hasMatch() || size.width() > 1280 || size.height() > 1280 || m_rate < 1 || m_rate > 240) {
            QMetaObject::invokeMethod(this, [this] { finish(true, QStringLiteral("it could not be played")); }, Qt::QueuedConnection);
            m_frameStream->want(false);
            return;
        }
        m_frameSize = size;
    }
    while (m_frames.size() < framesAhead) {
        if (m_filling.size() != m_frameSize || !m_filling.isDetached())
            m_filling = QImage(m_frameSize, QImage::Format_RGB32);
        const qint64 n = m_frameStream->read(reinterpret_cast<char *>(m_filling.bits()) + m_filled, m_filling.sizeInBytes() - m_filled);
        if (n <= 0)
            break;
        m_filled += n;
        if (m_filled == m_filling.sizeInBytes()) {
            m_frames.enqueue(std::exchange(m_filling, QImage()));
            m_filled = 0;
        }
    }
    m_frameStream->want(m_frames.size() < framesAhead);
}

void Player::startSound()
{
    const QAudioDevice device = m_sound.isEmpty() ? QAudioDevice() : QMediaDevices::defaultAudioOutput();
    if (device.isNull())
        return;
    QAudioFormat format;
    format.setSampleRate(soundRate);
    format.setChannelCount(2);
    format.setSampleFormat(QAudioFormat::Int16);
    m_sink = std::make_unique<QAudioSink>(device, format);
    m_sink->setBufferSize(soundBytes / 8);
    m_card = m_sink->start();
    if (m_sink->error() != QtAudio::NoError) {
        m_sink.reset();
        m_card = nullptr;
    }
}

void Player::tick()
{
    readSound();
    if (m_frameStream)
        readFrames();
    if (!m_playing)
        return;
    const bool soundOver = m_soundStream->ended() && m_sound.isEmpty();
    const bool framesOver = !m_frameStream || (m_frameStream->ended() && m_frames.isEmpty());
    if (!m_running) {
        const bool soundReady = m_soundStream->ended() || m_sound.size() >= soundBytes / 10;
        const bool framesReady = !m_frameStream || m_frameStream->ended() || !m_frames.isEmpty();
        if (soundOver && framesOver) {   // neither gave anything
            QString why = m_frameStream ? m_frameStream->problem() : QString();
            if (why.isEmpty())
                why = m_soundStream->problem();
            finish(true, why.isEmpty() ? QStringLiteral("it could not be played") : why);
        } else if (soundReady && framesReady) {
            startSound();
            m_running = true;
            m_since.start();
        } else if (m_since.elapsed() > patience) {
            finish(true, QStringLiteral("it took too long and was stopped"));
        }
        return;
    }

    // The sound card takes what it has room for; without one the samples go with the clock.
    qreal now = m_position + m_since.nsecsElapsed() / 1e9;
    m_since.start();
    qint64 give = m_card ? m_sink->bytesFree() : qint64((now - m_from) * soundRate) * 4 - m_soundUsed;
    give = qMin(give, qint64(m_sound.size())) & ~qint64(3);
    if (give > 0) {
        if (m_card)
            give = qMax<qint64>(0, m_card->write(m_sound.constData(), give));
        m_sound.remove(0, give);
        m_soundUsed += give;
    }
    // The clock waits for a slow decoder: for the sound, or for the picture when there is no sound.
    if (!m_soundStream->ended() || !m_sound.isEmpty())
        now = qMin(now, m_from + qreal(m_soundUsed) / soundBytes);
    else if (!framesOver)
        now = qMin(now, m_from + (m_framesTaken + m_frames.size()) / m_rate);
    now = qMax(now, m_position);

    bool fresh = false;
    while (!m_frames.isEmpty() && m_from + m_framesTaken / m_rate <= now) {
        const bool had = showing();
        m_image = m_frames.dequeue();
        ++m_framesTaken;
        fresh = true;
        if (!had)
            Q_EMIT showingChanged();
    }
    if (fresh)
        update();
    m_position = m_to >= 0 ? qMin(now, m_to) : now;
    Q_EMIT positionChanged();
    if (m_to >= 0 && now >= m_to)
        finish(false);
    else if (soundOver && framesOver && now >= m_from + qMax(qreal(m_soundUsed) / soundBytes, m_framesTaken / qMax<qreal>(1, m_rate)))
        finish(false, m_frameStream && !m_frameStream->problem().isEmpty() ? m_frameStream->problem()
                      : m_frameStream ? QString() : m_soundStream->problem());
}

void Player::finish(bool atOnce, const QString &error)
{
    if (!m_playing)
        return;
    m_tick.stop();
    if (m_sink) {
        if (atOnce)
            m_sink->reset();   // what the card still holds is not played
        else
            m_sink->stop();
        m_card = nullptr;
        m_sink.reset();
    }
    m_soundStream.reset();
    m_frameStream.reset();
    m_frames.clear();
    m_filling = QImage();
    m_sound.clear();
    m_playing = false;
    m_error = error;
    Q_EMIT errorChanged();
    Q_EMIT playingChanged();
}

void Player::paint(QPainter *painter)
{
    if (m_image.isNull())
        return;
    const QSizeF fitted = QSizeF(m_image.size()).scaled(size(), Qt::KeepAspectRatio);
    painter->setRenderHint(QPainter::SmoothPixmapTransform);
    painter->drawImage(QRectF(QPointF((width() - fitted.width()) / 2, (height() - fitted.height()) / 2), fitted), m_image);
}
