// What was copied, for the Clipboard page and, if it is switched on, for Home: read from the clipboard
// history that KDE already keeps. No look in here.
//
// Read, never written: ~/.local/share/klipper/history3.sqlite and the files beside it, as Klipper of
// Plasma 6.8 stores them (db_version 3; another version shows nothing). Crest keeps no copy, writes
// nothing to a disk or a log, and lets go of all of it when the page is shut.
//
// The history has no copied pictures, unless a program asks for it (KDE's screenshots do), because KDE does
// not write them to the disk. So the picture that is on the clipboard now is fetched by nizho-copied while a
// page asks, held in memory only, and let go with the page. An older one is not there any more.
//
// Passwords: when a password manager marks what it copies (x-kde-passwordManagerHint = secret), Klipper
// itself keeps it out of the history, so there is nothing here to show. Crest leaves out any entry that
// carries the mark in another way. What an app copies without the mark cannot be told apart.
//
// Nothing is given out while `hidden` is set: setHidden() gets the reason from the media service's rule
// (something records or shares the screen, or nobody can tell) or "meeting". It starts as hidden.
// It works only while `active` is set (the page is open), or while Home is open and the user switched it on
// there (HomeClipboard=true, off without it; Host reads that and calls setHomeAllowed). Otherwise the history
// is not even opened.
#pragma once
#include "data/pictures.h"
#include <QObject>
#include <QTimer>
#include <QVariantList>

class QProcess;

class Clips : public QObject
{
    Q_OBJECT
    Q_PROPERTY(bool active READ active WRITE setActive NOTIFY activeChanged)
    // One map per entry, newest first, at most 12:
    //   id       for paste()
    //   kind     "image", "link", "colour", "files" or "text"
    //   text     cleaned, at most 200 characters, to show as plain text: a colour as it was written, the
    //            names of files, for a link the site alone, as the network knows it. Where it does not fit,
    //            cut a site from the front (Text.ElideLeft): its end says whose it is
    //   body     for text, its first nine lines with their breaks and indents, at most 700 characters
    //   code     for text, whether it looks like code, to draw it with a fixed width
    //   ending   for one file, ".pdf" and the like, or nothing
    //   path     for a link, what follows the site, or empty; nothing from "?" or "#" on, which can hold keys
    //   more     the text goes on after what is here
    //   when     when it was copied or last used (milliseconds, for a Date); 0 for a picture that is only on
    //            the clipboard, because nobody wrote it down
    //   colour   for a colour, to draw it with
    //   picture  for an image, an address for Image.source (with cache: false)
    //   width, height   for an image, its size in pixels, known before it is drawn
    //   count    for files, how many
    Q_PROPERTY(QVariantList items READ items NOTIFY changed)
    // "" when items is all there is. "shared", "off", "unread" (as Media.hiddenWhy) or "meeting" while
    // nothing is given out; "none" when there is no history Crest can read.
    Q_PROPERTY(QString why READ why NOTIFY changed)
    Q_PROPERTY(bool homeOpen READ homeOpen WRITE setHomeOpen NOTIFY homeOpenChanged)
    Q_PROPERTY(QVariantMap last READ last NOTIFY changed)   // the newest entry, a map as above, or an empty one
public:
    explicit Clips(QObject *parent = nullptr);
    ~Clips() override;

    bool active() const { return on; }
    void setActive(bool a);
    bool homeOpen() const { return home; }
    void setHomeOpen(bool a);
    void setHomeAllowed(bool a);
    QVariantList items() const;
    QVariantMap last() const;
    QString why() const { return hidden.isEmpty() ? (readable ? QString() : QStringLiteral("none")) : hidden; }
    void setHidden(const QString &reason);     // "" to give out again
    // the QML engine takes it over: addImageProvider("clip", provider())
    Pictures *provider() const { return pictures; }

    // Puts the entry on the clipboard and says picked(), so that the panel closes. When the window below has
    // the keyboard again, nizho-paste presses the keys there.
    Q_INVOKABLE void paste(const QString &id);

    struct Item {
        QString id, kind, text, body, path, ending, colour, file;
        bool more = false, code = false;
        double when = 0;
        int count = 0;
        QSize size;
        bool operator==(const Item &) const = default;
    };
    // What an entry is, from its formats and the start of its text; `whole`: that is all of the text.
    static Item judge(const QStringList &formats, const QString &text, bool whole);
    static QString folder();                   // where Klipper keeps it
#ifdef CREST_TEST_HOOKS
    QString pasteProgram, copiedProgram;
#endif

signals:
    void activeChanged();
    void homeOpenChanged();
    void changed();
    void picked();

private slots:
    void moved() { if (wanted()) gather.start(); }   // Klipper says that its history changed

private:
    bool wanted() const { return hidden.isEmpty() && (on || (home && homeAllowed)); }
    void update();
    void read();
    void press();
    void fetch();
    void letGo();
    void show(const QList<Item> &now, bool ok);
    static QVariantMap map(const Item &i);

    bool on = false, home = false, homeAllowed = false, readable = true, listening = false;
    bool owed = false;       // items or last can be seen, or no longer, since changed() was last sent
    int again = 0;
    QString hidden = QStringLiteral("off"), said = QStringLiteral("off");
    QList<Item> list, history;
    QProcess *fetching = nullptr;
    QByteArray copied, copiedSum;           // the picture on the clipboard, when all of it is here
    QTimer gather, keyboard;
    bool pasting = false;
    Pictures *pictures;
};
