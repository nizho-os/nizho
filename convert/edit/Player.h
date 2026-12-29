// Plays the file being edited, so a trim, a cut or a part to bleep can be heard (and, for a video, seen) before
// anything is saved. ffmpeg decodes the file in nizho-convert's sandbox, the sound and the picture each in a program
// of its own; what arrives here are plain sound samples and plain points of a size that nizho-convert named before
// the file was opened. So there is nothing to decode in this process, and nothing is started until Play is pressed.
#pragma once

#include <QAudioSink>
#include <QElapsedTimer>
#include <QImage>
#include <QProcess>
#include <QQueue>
#include <QQuickPaintedItem>
#include <QTimer>

#include <memory>

class QSocketNotifier;

// One answer of nizho-convert that goes on for a while, read only as fast as it is used.
class Stream : public QObject
{
    Q_OBJECT
public:
    explicit Stream(const QStringList &question, QObject *parent);
    ~Stream() override;
    qint64 read(char *to, qint64 most);   // what is there now; 0 when nothing is
    void want(bool more);                 // more: arrived() is sent when there is something to read
    bool ended() const { return m_ended; }
    QString problem() const;              // why it ended, when that was not at the end of the file

Q_SIGNALS:
    void arrived();

private:
    QProcess *m_process;
    QSocketNotifier *m_notifier = nullptr;
    int m_from = -1;
    bool m_ended = false;
};

class Player : public QQuickPaintedItem
{
    Q_OBJECT
    Q_PROPERTY(QString file MEMBER m_file)
    Q_PROPERTY(bool video MEMBER m_video)
    Q_PROPERTY(bool playing READ playing NOTIFY playingChanged)
    Q_PROPERTY(qreal position READ position NOTIFY positionChanged)   // seconds
    Q_PROPERTY(QString error READ error NOTIFY errorChanged)          // why the last play failed
    Q_PROPERTY(bool showing READ showing NOTIFY showingChanged)       // it has a picture of its own to show

public:
    explicit Player(QQuickItem *parent = nullptr);
    ~Player() override;
    // Play from a to b (seconds; b = -1 plays to the end), or stop if already playing.
    Q_INVOKABLE void toggle(qreal a, qreal b);
    bool playing() const { return m_playing; }
    qreal position() const { return m_position; }
    QString error() const { return m_error; }
    bool showing() const { return !m_image.isNull(); }
    QImage image() const { return m_image; }
    void paint(QPainter *painter) override;

Q_SIGNALS:
    void playingChanged();
    void positionChanged();
    void errorChanged();
    void showingChanged();

private:
    void readSound();
    void readFrames();
    void tick();
    void startSound();
    void finish(bool atOnce, const QString &error = {});

    QString m_file;
    bool m_video = false;
    bool m_playing = false;
    qreal m_position = 0, m_from = 0, m_to = -1;
    QString m_error;

    std::unique_ptr<Stream> m_soundStream, m_frameStream;
    QByteArray m_sound;               // samples that wait for the sound card
    std::unique_ptr<QAudioSink> m_sink;
    QIODevice *m_card = nullptr;      // null: no sound card, the clock alone goes on
    qint64 m_soundUsed = 0;           // bytes

    QByteArray m_head;                // the line that names the size of the frames
    QImage m_filling;                 // the frame being read
    qint64 m_filled = 0;
    QSize m_frameSize;
    qreal m_rate = 0;                 // frames a second
    qint64 m_framesTaken = 0;
    QQueue<QImage> m_frames;
    QImage m_image;

    QTimer m_tick;
    QElapsedTimer m_since;            // since the last tick, or since Play until the first data is there
    bool m_running = false;           // the clock goes
};
