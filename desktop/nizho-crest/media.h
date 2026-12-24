// Crest media: what is playing, over MPRIS on the session bus. No look in here.
// Every string and address a player sends is treated as hostile: text is cut and cleaned (and the
// QML shows it as plain text), pictures come only from local files in a few places, are limited in
// size and are never fetched from the network.
// No timer runs while nothing changes: two single-shot timers gather a burst of changes into one
// update, and keep the tab for a while after a pause.
#pragma once
#include <QDBusMessage>
#include <QElapsedTimer>
#include <QMap>
#include <QMutex>
#include <QObject>
#include <QQuickImageProvider>
#include <QStringList>
#include <QTimer>
#include <QVariantMap>

class Media;

// One player's state, as last heard.
class MediaPlayer : public QObject
{
    Q_OBJECT
public:
    MediaPlayer(Media *media, const QString &service);
    ~MediaPlayer() override;
    const QString service;
    QString identity, desktopEntry, status, title, artist, trackId, artPath;
    qint64 length = 0, position = 0;   // microseconds
    qint64 stamp = 0;                  // when `position` was true, ms on the media clock
    double rate = 1;
    // false until the player says otherwise: a control shows only for what it reports
    bool canControl = false, canPrevious = false, canNext = false, canPlay = false, canPause = false;
    bool positionSeen = false;          // it has told its place at least once
    quint64 lastPlayed = 0;            // order of the last time it started to play; 0 never
    bool askingAll = false, askingPosition = false;
    void askAll();
    void askPosition();
private slots:
    void propertiesChanged(const QString &iface, const QVariantMap &changed, const QStringList &invalidated);
    void seeked(qlonglong position);
private:
    void apply(const QVariantMap &p);
    void get(const QString &iface, const QString &name);
    Media *m;
};

// The picture of the current track, decoded on Qt's image thread.
class MediaArt : public QQuickImageProvider
{
public:
    MediaArt();
    void set(const QString &path);
    void setIcon(const QImage &icon);
    QImage requestImage(const QString &id, QSize *size, const QSize &requested) override;
    // the picture at `path`, at most `box` large; null when it is not one Crest may show
    static QImage load(const QString &path, const QSize &box);
private:
    QMutex mutex;
    QString path;
    QImage icon;
};

class Media : public QObject
{
    Q_OBJECT
    Q_PROPERTY(bool live READ live NOTIFY liveChanged)
    Q_PROPERTY(bool available READ available NOTIFY changed)
    Q_PROPERTY(bool playing READ playing NOTIFY changed)
    Q_PROPERTY(QString title READ title NOTIFY changed)
    Q_PROPERTY(QString artist READ artist NOTIFY changed)
    Q_PROPERTY(QString art READ art NOTIFY changed)
    Q_PROPERTY(QString icon READ icon NOTIFY changed)
    Q_PROPERTY(double length READ length NOTIFY changed)
    Q_PROPERTY(bool hasPosition READ hasPosition NOTIFY positionChanged)
    Q_PROPERTY(bool canPrevious READ canPrevious NOTIFY changed)
    Q_PROPERTY(bool canNext READ canNext NOTIFY changed)
    Q_PROPERTY(bool canToggle READ canToggle NOTIFY changed)
    Q_PROPERTY(QVariantList players READ players NOTIFY changed)
    Q_PROPERTY(int revision READ revision NOTIFY positionChanged)
public:
    explicit Media(QObject *parent = nullptr);
    void start();
    MediaArt *artProvider() const { return provider; }   // the QML engine takes it over

    bool live() const { return isLive; }
    bool available() const { return cur() != nullptr; }
    bool playing() const;
    QString title() const;
    QString artist() const;
    QString art() const { return artUrl; }
    QString icon() const { return iconUrl; }
    double length() const;
    bool hasPosition() const;
    bool canPrevious() const;
    bool canNext() const;
    bool canToggle() const;
    QVariantList players() const;
    int revision() const { return rev; }

    // microseconds, worked out from the last answer and the rate
    Q_INVOKABLE double position() const;
    Q_INVOKABLE void refreshPosition();
    Q_INVOKABLE void toggle();
    Q_INVOKABLE void previous();
    Q_INVOKABLE void next();
    Q_INVOKABLE void select(const QString &service);

    // used by MediaPlayer
    qint64 now() const { return clock.elapsed(); }
    void touched();                        // something in a player changed
    void started(MediaPlayer *p);          // it began to play
    void positionKnown(MediaPlayer *p);

    static QString clean(const QString &s);
    static QString localArt(const QString &url);
    static QString iconName(const QString &desktopEntry);

signals:
    void changed();
    void liveChanged();
    void positionChanged();

private slots:
    void ownerChanged(const QString &name, const QString &oldOwner, const QString &newOwner);

private:
    void add(const QString &service);
    void remove(const QString &service);
    void publish();
    MediaPlayer *cur() const { return byName.value(current, nullptr); }
    void call(const char *method);

    QMap<QString, MediaPlayer *> byName;
    QString current, chosen, artUrl, artPath, iconUrl, iconEntry;
    MediaArt *provider;
    QElapsedTimer clock;
    QTimer gather, linger;
    quint64 order = 0;
    int rev = 0, artSerial = 0, iconSerial = 0;
    bool isLive = false, wasPlaying = false;
};
