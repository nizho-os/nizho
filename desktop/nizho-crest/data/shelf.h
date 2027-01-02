// Crest's Files page: a shelf of at most 12 files the user dropped there; Home shows the newest ones.
// No look in here.
//
// Kept: the files' paths and when they were dropped, in ~/.local/state/<CREST_APP>/shelf (readable only by the user), so they are
// still there after a restart. The files are not copied, opened or changed, except a screenshot that was not
// saved yet: Spectacle deletes that one, so a copy goes to Pictures/Screenshots and stays there. A file that is gone
// leaves the shelf when the page is opened or the file is used; the same goes for one on a drive that
// was pulled out. Files on network drives are not taken.
// Files are looked at only while `active` is set, or when something is dropped. That is
// done on another thread: a disk that has to wake up does not hold up the panel.
#pragma once
#include "pictures.h"
#include <QObject>
#include <QThreadPool>
#include <QUrl>
#include <QVariantList>

class Shelf : public QObject
{
    Q_OBJECT
    Q_PROPERTY(bool active READ active WRITE setActive NOTIFY activeChanged)
    // One map per file, the newest last; empty while neither page is open. A file dropped again is the newest:
    //   id       for the calls below
    //   name     the file's name, cleaned; a long one is cut in the middle: show it as plain text
    //   ending   ".csv" and the like, or nothing: the name's own, whatever was cut from it
    //   when     when it was dropped (milliseconds, for a Date); 0 when that is not known
    //   preview  whether to ask for its picture: not for kinds that have none, nor after noPicture()
    //   kind     "picture", "video", "sound", "page" or "other"
    //   icon     the icon theme's name for this kind of file, for when there is no picture
    //   picture  an address for Image.source (ask for the size it is drawn at, with cache: false); its
    //            status is Image.Error when there is none
    //   url      the file's address, for dragging it out
    Q_PROPERTY(QVariantList files READ files NOTIFY changed)
    // "" when files is all there is. "shared", "off", "unread" (as Media.hiddenWhy) or "meeting" while
    // nothing is given out; "looking" while a slow disk has not answered yet.
    Q_PROPERTY(QString why READ why NOTIFY changed)
    Q_PROPERTY(bool full READ full NOTIFY changed)
public:
    explicit Shelf(QObject *parent = nullptr);
    ~Shelf() override;

    bool active() const { return on; }
    void setActive(bool a);
    void setHidden(const QString &reason);     // "" to give out again
    QString why() const { return hidden.isEmpty() && wanted() && !shown ? QStringLiteral("looking") : hidden; }
    QVariantList files() const;
    bool full() const { return list.size() >= MOST; }
    // the QML engine takes it over: addImageProvider("shelf", provider())
    Pictures *provider() const { return pictures; }

    // Gives "" when all were taken, or why one was not: "full", "folder", "network", "missing",
    // "unreadable", "unsaved" (Spectacle still has to save it, and no copy could be made). The others are taken
    // all the same; one that is there already is not taken twice. "saved": all were taken, and a screenshot
    // that was not saved yet now lies in Pictures/Screenshots.
    Q_INVOKABLE QString add(const QList<QUrl> &urls);
    Q_INVOKABLE void remove(const QString &id);
    Q_INVOKABLE void clear();
    // Opens a file with the program for its kind: "", or "missing", "network" or "unreadable". One that is a
    // program itself is never started: its folder opens with the file selected, and the answer is "shown".
    Q_INVOKABLE QString open(const QString &id);
    // The page got Image.Error for it: `preview` is false from now on, until the file changes.
    Q_INVOKABLE void noPicture(const QString &id);
    // Hands one file, or all of them, to the format wheel, which opens at the pointer.
    Q_INVOKABLE void convert(const QString &id);
    Q_INVOKABLE void convertAll();

    static constexpr int MOST = 12;
    static QString listFile();
    static bool program(const QString &path);   // by its name or by what is in it

signals:
    void activeChanged();
    void changed();
    void handedOver();       // the wheel or a program has the files: the panel can close
    void notHandedOver();    // the wheel did not answer

private:
    struct File {
        QString id, path;
        qint64 when = 0, time = 0, size = 0;
        QString mime = {}, icon = {};
        bool bad = false;     // it has no picture, whatever its name says
    };
    struct Seen { QString why, mime = {}, icon = {}; qint64 time = 0, size = 0; };
    static Seen look(const QString &path, const QStringList &refused);
    static QHash<QString, Seen> lookAt(const QList<File> &files);
    bool wanted() const { return hidden.isEmpty() && on; }
    void update();
    void take(const QHash<QString, Seen> &seen);   // what is gone leaves
    void load();
    void save() const;
    void publish();
    void hand(const QStringList &paths);

    bool on = false, loaded = false, shown = false;
    QString hidden;
    int last = 0, turn = 0;
    QList<File> list;
    Pictures *pictures;
    QThreadPool disk;
};
