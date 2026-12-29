// Crest media: what is playing, over MPRIS on the session bus. No look in here.
// Every string and address a player sends is treated as hostile: text is cut and cleaned (and the
// QML shows it as plain text), pictures come only from local files in a few places, are limited in
// size and number, and are never fetched from the network or read from a network or FUSE mount.
// A picture's path is followed and read only on Qt's image thread, never on the thread that draws.
// Title, artist, picture, app icon and player names are given out only while the privacy dots are
// there, have a reading, and report no screen capture. Not known counts as shared.
// No timer runs while nothing changes: two single-shot timers gather a burst of changes into one
// update, and keep the tab for a while after a pause.
#pragma once
#include <QDBusMessage>
#include <QDBusServiceWatcher>
#include <QElapsedTimer>
#include <QMap>
#include <QMutex>
#include <QObject>
#include <QQuickImageProvider>
#include <QStringList>
#include <QTimer>
#include <QVariantMap>
#include <atomic>
#include <functional>

class Media;

// One player's state, as last heard.
class MediaPlayer : public QObject
{
    Q_OBJECT
public:
    MediaPlayer(Media *media, const QString &service);
    ~MediaPlayer() override;
    const QString service;
    QString identity, desktopEntry, status, title, artist, trackId;
    QString appName;                   // of the installed app `desktopEntry` names, or nothing
    void setEntry(const QString &entry);
    // The installed app's own name goes before what the player calls itself.
    QString name() const { return appName.isEmpty() ? identity : appName; }
    QString artUrl;                    // the picture's address as the player sent it; nothing is done with it here
    qint64 length = 0, position = 0;   // microseconds; length 0: none, or none to believe
    qint64 stamp = 0;                  // when `position` was true, ms on the media clock
    double rate = 1;
    // false until the player says otherwise: a control shows only for what it reports
    bool canControl = false, canPrevious = false, canNext = false, canPlay = false, canPause = false, canSeek = false, trackIsPath = false;
    bool positionSeen = false;          // it has told its place at least once
    quint64 lastPlayed = 0;            // order of the last time it started to play; 0 never
    bool askingAll = false, askingPosition = false;
    int retries = 0;                   // questions repeated because the player gave no answer
    void askAll();
    void askPosition();
public slots:
    void seeked(qlonglong position);
private slots:
    void propertiesChanged(const QString &iface, const QVariantMap &changed, const QStringList &invalidated);
private:
    void apply(const QVariantMap &p);
    void get(const QString &iface, const QString &name);
    Media *m;
};

// The picture of the current track. Everything that touches a file (following the path, reading,
// decoding) happens in requestImage, on Qt's image thread: a path that hangs holds up pictures
// only. One picture is read at most once a second and once per address, however many items show it.
class MediaArt : public QQuickImageProvider
{
public:
    MediaArt();
    void set(const QString &url, int serial);   // any thread; no file is touched
    void setIcon(const QImage &icon);
    QImage requestImage(const QString &id, QSize *size, const QSize &requested) override;

    // Text only, no file is touched: the path in a file:// address of this machine, or nothing.
    static QString localPath(const QString &url);
    // The mount points Crest never reads below (network and FUSE file systems, automounts that
    // are not mounted yet), from the text of /proc/self/mountinfo.
    static QStringList refusedMounts(const QByteArray &mountinfo);
    // The real path of `path` when it lies in a place a player may use, or nothing. Links are
    // followed one step at a time, and nothing at or below a refused mount is ever asked about.
    static QString resolve(const QString &path, const QStringList &refused);
    // the picture at `path`, at most `box` large; null when it is not one Crest may show
    static QImage load(const QString &path, const QSize &box, bool *whole = nullptr);

    static std::atomic<int> fileWork;                    // how often a path was followed (tests)
    std::function<void(bool, QSize, double)> onRead;     // trace: a picture was read (shown?, size, ms)
private:
    QMutex mutex;        // url, serial, icon
    QString url;
    int serial = 0;
    QImage icon;
    QMutex reading;      // the rest: one read at a time
    QString cachedFor;
    QSize cachedBox;
    QImage cached;
    bool cachedWhole = false;
    QElapsedTimer lastRead;
};

class Media : public QObject
{
    Q_OBJECT
    Q_PROPERTY(bool live READ live NOTIFY liveChanged)
    Q_PROPERTY(bool hidden READ hidden NOTIFY changed)
    Q_PROPERTY(QString hiddenWhy READ hiddenWhy NOTIFY changed)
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
    Q_PROPERTY(bool canSeek READ canSeek NOTIFY changed)
    Q_PROPERTY(bool canToggle READ canToggle NOTIFY changed)
    Q_PROPERTY(QVariantList players READ players NOTIFY changed)
    Q_PROPERTY(int revision READ revision NOTIFY positionChanged)
    Q_PROPERTY(int captureKinds READ captureKinds NOTIFY dotsMoved)
    // what the dots remember of camera, microphone and screen: see usesFrom()
    Q_PROPERTY(QVariantMap uses READ uses NOTIFY usesChanged)
public:
    explicit Media(QObject *parent = nullptr);
    void start();
    MediaArt *artProvider() const { return provider; }   // the QML engine takes it over

    bool live() const { return isLive; }
    // Title, artist, picture, icon and player names are empty while this is set. Why:
    //   "shared"  the dots report that something records or shares the screen, or did a moment ago
    //   "off"     the dots are not there (switched off, not started yet, or gone): nobody can tell
    //   "unread"  the dots are there but have no reading (no answer, or their State is not "ok")
    // and "" when nothing is hidden. It starts as "off": nothing is named before the dots have spoken.
    bool hidden() const { return !why.isEmpty(); }
    QString hiddenWhy() const { return why; }
    // The rule itself, from what is known of the dots.
    static QString whyHidden(bool there, bool answered, const QString &state, bool capture);
    // what the privacy dots' `Captures` text means; anything that cannot be read counts as shared
    static bool sharedFrom(const QString &captures);
    // how many of camera, microphone and screen it names: that many dots are drawn
    static int kindsFrom(const QString &captures);
    int captureKinds() const { return dotsKinds; }
    // The dots' `History` text as {since, uses: [{kind, name, own, icon, from, to}], unchecked: [{from, to}]}, times in
    // seconds since 1970, `to` 0 while it lasts, `own` when the program gave the name itself. Without `names`: neither
    // name nor icon. Empty for a text that cannot be read, or before the dots have looked.
    static QVariantMap usesFrom(const QString &history, bool names);
    QVariantMap uses() const { return usesFrom(dotsHistory, why.isEmpty()); }
    // Has this screen Nizho's own top bar, shown or hidden? As the dots say (property `Bars`).
    bool barOn(const QString &screen) const { return dotsBars.contains(screen); }
    // Does the dots' plate hang at the top middle of this screen? As the dots say (property `Middle`).
    bool dotsInMiddle(const QString &screen) const { return dotsKinds > 0 && dotsMiddle.contains(screen); }
#ifdef CREST_TEST_HOOKS
    void testShow(const QString &title, const QString &artist, const QString &artUrl);   // a player without a bus
    void testPlayer(const QString &who, const QString &status);        // one that came over the bus, and what it does
    void testDots(bool there, bool answered, const QString &state, const QString &captures);   // dots without a bus
    void testCalm(int ms) { calmMs = ms; }
    void testDotsSignal(const QVariantMap &changed) { privacyChanged(QStringLiteral(CREST_PRIVACY_BUS), changed, {}); }
#endif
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
    bool canSeek() const;
    QVariantList players() const;
    int revision() const { return rev; }

    // microseconds, worked out from the last answer and the rate
    Q_INVOKABLE double position() const;
    Q_INVOKABLE void refreshPosition();
    Q_INVOKABLE void toggle();
    Q_INVOKABLE void previous();
    Q_INVOKABLE void next();
    Q_INVOKABLE void seek(double to);   // microseconds from the start
    Q_INVOKABLE void select(const QString &service);

    // used by MediaPlayer
    qint64 now() const { return clock.elapsed(); }
    void touched();                        // something in a player changed
    void started(MediaPlayer *p);          // it began to play
    void positionKnown(MediaPlayer *p);

    static QString clean(const QString &s, int most = 200);
    static qint64 time(qlonglong microseconds);   // a place, kept between 0 and 100 days
    static qint64 lengthOf(qlonglong microseconds);   // 0 above 24 hours: some players give a live stream a length of years
    static QString iconName(const QString &desktopEntry);
    static QString appName(const QString &desktopEntry);
    static bool isHidden(const QString &desktopEntry);   // not in the launcher

signals:
    void changed();
    void liveChanged();
    void positionChanged();
    void usesChanged();
    void dotsMoved();   // captureKinds() or dotsInMiddle() may have changed

private slots:
    void ownerChanged(const QString &name, const QString &oldOwner, const QString &newOwner);
    void privacyChanged(const QString &iface, const QVariantMap &changed, const QStringList &invalidated);

private:
    void add(const QString &service);
    void remove(const QString &service);
    void publish();
    MediaPlayer *cur() const { return byName.value(current, nullptr); }
    void call(const char *method);
    void askDots();
    void judge();
    void heardDots(const QVariantMap &props, bool all);

    QMap<QString, MediaPlayer *> byName;
    QString current, chosen, artUrl, artSource, iconUrl, iconEntry;
    MediaArt *provider;
    QElapsedTimer clock, artClock;
    QTimer gather, linger, artWait, dotsRetry, calm;
    int dotsRetries = 0;
    quint64 order = 0;
    int rev = 0, artSerial = 0, iconSerial = 0;
    bool isLive = false, wasPlaying = false;
    // the privacy dots, as last heard
    QString dotsHistory;
    bool dotsThere = false, dotsAnswered = false, dotsCapture = true, askingDots = false, askDotsAgain = false;
    bool sawShare = false;   // a share was seen and has not been over for `calmMs` yet
    int calmMs = 5000;
    QString dotsState;
    QStringList dotsMiddle, dotsBars;
    int dotsKinds = 0;
    QString why = QStringLiteral("off");
};
