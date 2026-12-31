// Crest's Projects page: what the folders the user chose have to commit and to push. No look in here.
//
// The folders: one real path per line in ~/.config/<CREST_APP>/projects, at most 12. Settings writes
// that file (or add() and remove() here do); a folder that is not in it is never looked at.
//
// A repository is treated as hostile, because its own settings can name programs for git to run. So
//   git runs only in the box (box.h): no network, no home folder, nothing it can write to;
//   it never sees the repository's settings: they are read as plain text by `git config --file`, and
//   the box shows git a new file with the few harmless ones (how files are stored, which branch it
//   follows). Hooks, filters, file monitors, outside diff programs, addresses and credentials are gone;
//   a .git/commondir that names another folder is not followed;
//   nothing is fetched, the index is not refreshed, submodules are not entered;
//   there is a limit on time, memory, answer and index size;
//   a repository of another account counts only when the user's git lists it in safe.directory.
//
// It works only while `active` is set (Crest is open, on any page: Home shows one project): it reads once
// then, and again on refresh(). Closing ends a running git and drops the answers. No timer runs at rest.
// Folders are looked at on another thread: a disk that has to wake up does not hold up the panel.
#pragma once
#include <QDate>
#include <QObject>
#include <QProcess>
#include <QThreadPool>
#include <QTimer>
#include <QUrl>
#include <QVariantList>
#include <functional>

class Projects : public QObject
{
    Q_OBJECT
    Q_PROPERTY(bool active READ active WRITE setActive NOTIFY activeChanged)
    // One map per folder, in the user's order:
    //   id      the folder's path (for remove(); it is not cleaned, never show it)
    //   name    the folder's name, cleaned: show it as plain text
    //   state   "reading"        no answer yet
    //           "ok"             all below is known
    //           "missing"        the folder is not there (moved, deleted, drive not plugged in)
    //           "no-project"     there is no git repository in it
    //           "network"        it is on a network drive, which Crest does not read
    //           "other-account"  another account owns it, and git's safe.directory does not list it
    //           "too-big"        git was not done after 8 seconds, or the index is over 64 MiB
    //           "unreadable"     git could not make sense of it, or git is not there
    //   branch  the branch's name, cleaned; empty when none is checked out
    //   files   files to commit: changed, new or in conflict; a new folder counts as one. -1 not known
    //   more    there are more than `files`: the count stopped
    //   push    commits the branch has and its remote branch had the last time this computer asked;
    //           -1 when the branch follows none
    //   pull    the same the other way round
    //   days    commits on the branch for each entry of `days`, whoever made them
    //   fresh   how many of them `push` counts: they are not on the remote branch
    Q_PROPERTY(QVariantList rows READ rows NOTIFY changed)
    Q_PROPERTY(QVariantList days READ days NOTIFY changed)   // the last 14 days as dates, today last
    // "" when rows is all there is. "shared", "off", "unread" (as Media.hiddenWhy) or "meeting" while
    // nothing is given out and nothing is read.
    Q_PROPERTY(QString why READ why NOTIFY changed)
    Q_PROPERTY(bool reading READ reading NOTIFY changed)
    Q_PROPERTY(bool full READ full NOTIFY changed)
public:
    explicit Projects(QObject *parent = nullptr);
    ~Projects() override;

    bool active() const { return on; }
    void setActive(bool a);
    QString why() const { return hidden; }
    void setHidden(const QString &reason);     // "" to give out again
    QVariantList rows() const;
    QVariantList days() const;
    bool reading() const { return at >= 0; }
    bool full() const { return folders().size() >= MOST; }

    Q_INVOKABLE void refresh();
    // The place where folders are chosen calls these. add() gives "" or why not:
    // "full", "already", or a state from above.
    Q_INVOKABLE QString add(const QUrl &folder);
    Q_INVOKABLE void remove(const QString &id);
    // Opens the folder in the file manager. Only one of the list, and only while the page is open.
    Q_INVOKABLE void open(const QString &id);

    static constexpr int MOST = 12;
    static constexpr int DAYS = 14;
    static QString listFile();
    static QStringList folders();   // what is in the file, without lines that are no absolute path

    // The settings git is shown, from the repository's own ones (`git config -z --list`), or nothing
    // when they need something Crest does not know. `head` is the text of the HEAD file.
    static QByteArray settingsFor(const QByteArray &list, const QByteArray &head, bool excludes);
    // git's own rule for a folder of another account, on the values of safe.directory
    static bool listedAsSafe(const QStringList &values, const QString &folder, const QString &home);

signals:
    void activeChanged();
    void changed();
    void handedOver();       // the folder opens: the panel can close

private:
    struct Row {
        QString path, name, state = QStringLiteral("reading"), branch;
        int files = -1, push = -1, pull = -1;
        bool more = false;
        QList<int> days, fresh;
    };
    struct Place {            // where the folder in hand keeps its git data
        QString folder;       // real path
        QString common;       // the .git folder
        QString inside;       // "" or "/worktrees/NAME" below it
        bool foreign = false;
        QByteArray head;
    };
    void next();
    static QString find(const QString &path, const QStringList &refused, Place &place);   // "" or a state; any thread
    void readSettings(const Place &place);
    void readStatus(const Place &place, const QByteArray &settings, const QString &excludes);
    void run(const QStringList &more, const QString &script, const QByteArray &input, int ms,
             std::function<void(const QByteArray &out, int code, bool slow)> done);
    void end(const QString &state);
    void stop();

    bool on = false;
    QString hidden;
    int at = -1;              // the row being read
    int turn = 0;             // goes up when an answer on its way is no longer wanted
    QList<Row> list;
    QDate today;
    QStringList refused;
    QProcess *proc = nullptr;
    QTimer limit;
    QThreadPool disk;
};
