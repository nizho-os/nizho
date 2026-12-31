// The Projects page's data: real repositories, made here, some of them hostile.
// Everything is in a new folder with a home of its own. No session bus, no network.
#include "../data/box.h"
#include "../data/projects.h"
#include <QCryptographicHash>
#include <QDateTime>
#include <QDirIterator>
#include <QElapsedTimer>
#include <QFile>
#include <QFileInfo>
#include <QJsonDocument>
#include <QJsonObject>
#include <QProcess>
#include <QProcessEnvironment>
#include <QSignalSpy>
#include <QStandardPaths>
#include <QTcpServer>
#include <QTemporaryDir>
#include <QTest>
#include <csignal>
#include <sys/stat.h>
#include <unistd.h>
#include <utime.h>

class TestProjects : public QObject
{
    Q_OBJECT
    QTemporaryDir dir;

    QString in(const QString &p) const { return dir.filePath(p); }
    static void write(const QString &path, const QByteArray &data, bool runs = false)
    {
        QDir().mkpath(QFileInfo(path).path());
        QFile f(path);
        QVERIFY2(f.open(QIODevice::WriteOnly), qPrintable(path));
        f.write(data);
        f.close();
        if (runs) f.setPermissions(QFile::ReadOwner | QFile::WriteOwner | QFile::ExeOwner);
    }
    static QByteArray read(const QString &path) { QFile f(path); return f.open(QIODevice::ReadOnly) ? f.readAll() : QByteArray(); }
    // plain git, as a person would run it
    QByteArray git(const QString &where, const QStringList &args, const QMap<QString, QString> &env = {}, bool mayFail = false)
    {
        QProcess p;
        p.setWorkingDirectory(where);
        QProcessEnvironment e;
        e.insert(QStringLiteral("PATH"), QStringLiteral("/usr/bin"));
        e.insert(QStringLiteral("HOME"), in(QStringLiteral("home")));
        for (const char *who : {"GIT_AUTHOR", "GIT_COMMITTER"}) {
            e.insert(QLatin1String(who) + QStringLiteral("_NAME"), QStringLiteral("x"));
            e.insert(QLatin1String(who) + QStringLiteral("_EMAIL"), QStringLiteral("x@example.invalid"));
        }
        // After a commit git leaves a program behind that looks after the repository. It touches the folder a moment
        // later, which on a busy computer is after a test has looked at it.
        e.insert(QStringLiteral("GIT_CONFIG_COUNT"), QStringLiteral("1"));
        e.insert(QStringLiteral("GIT_CONFIG_KEY_0"), QStringLiteral("maintenance.auto"));
        e.insert(QStringLiteral("GIT_CONFIG_VALUE_0"), QStringLiteral("false"));
        for (auto it = env.begin(); it != env.end(); ++it) e.insert(it.key(), it.value());
        p.setProcessEnvironment(e);
        p.setStandardInputFile(QProcess::nullDevice());
        p.start(QStringLiteral("/usr/bin/git"), args);
        p.waitForFinished(20000);
        if (!mayFail && p.exitCode() != 0) qWarning() << args << p.readAllStandardError();
        return p.readAllStandardOutput();
    }
    void commit(const QString &repo, const QString &file, int daysAgo)
    {
        write(repo + QLatin1Char('/') + file, QByteArray::number(daysAgo) + file.toUtf8());
        git(repo, {QStringLiteral("add"), QStringLiteral("--"), file});
        const QString when = QDateTime(QDate::currentDate().addDays(-daysAgo), QTime(12, 0)).toString(Qt::ISODate);
        git(repo, {QStringLiteral("commit"), QStringLiteral("-qm"), QStringLiteral("x")},
            {{QStringLiteral("GIT_AUTHOR_DATE"), when}, {QStringLiteral("GIT_COMMITTER_DATE"), when}});
    }
    QString repo(const QString &name)
    {
        const QString p = in(name);
        QDir().mkpath(p);
        git(p, {QStringLiteral("init"), QStringLiteral("-qb"), QStringLiteral("main")});
        return QFileInfo(p).canonicalFilePath();
    }
    static void choose(const QStringList &folders) { write(Projects::listFile(), folders.join(QLatin1Char('\n')).toUtf8() + '\n'); }
    QVariantMap ask(const QString &folder)
    {
        choose({folder});
        Projects p;
        p.setActive(true);
        if (!QTest::qWaitFor([&] { return !p.reading() && !p.rows().isEmpty() && p.rows()[0].toMap()[QStringLiteral("state")] != QLatin1String("reading"); }, 12000))
            qWarning("no answer");
        return p.rows().value(0).toMap();
    }
    // every file under a folder: name, size, times and content
    static QByteArray all(const QString &path)
    {
        QStringList lines;
        QDirIterator it(path, QDir::AllEntries | QDir::Hidden | QDir::System | QDir::NoDotAndDotDot, QDirIterator::Subdirectories);
        while (it.hasNext()) {
            const QString p = it.next();
            struct stat st{};
            ::lstat(QFile::encodeName(p).constData(), &st);
            lines << QStringLiteral("%1 %2 %3 %4 %5").arg(p).arg(st.st_size).arg(st.st_mtim.tv_sec).arg(st.st_mtim.tv_nsec)
                         .arg(QString::fromLatin1(S_ISREG(st.st_mode) ? QCryptographicHash::hash(read(p), QCryptographicHash::Sha1).toHex() : QByteArray()));
        }
        lines.sort();
        return lines.join(QLatin1Char('\n')).toUtf8();
    }

private slots:
    void initTestCase()
    {
        QVERIFY(dir.isValid());
        qputenv("HOME", in(QStringLiteral("home")).toUtf8());
        QVERIFY(QStandardPaths::writableLocation(QStandardPaths::GenericConfigLocation).startsWith(dir.path()));
        if (!QFile::exists(QStringLiteral("/usr/bin/git")) || !QFile::exists(QStringLiteral("/usr/bin/bwrap"))) QSKIP("needs git and bubblewrap");
    }

    void whatIsShown()
    {
        const QString server = in(QStringLiteral("server.git"));
        git(dir.path(), {QStringLiteral("init"), QStringLiteral("-q"), QStringLiteral("--bare"), QStringLiteral("-b"), QStringLiteral("main"), server});
        const QString r = repo(QStringLiteral("notes"));
        commit(r, QStringLiteral("a"), 30);
        commit(r, QStringLiteral("b"), 13);
        commit(r, QStringLiteral("c"), 3);
        QVariantMap row = ask(r);
        QCOMPARE(row[QStringLiteral("state")].toString(), QStringLiteral("ok"));
        QCOMPARE(row[QStringLiteral("name")].toString(), QStringLiteral("notes"));
        QCOMPARE(row[QStringLiteral("branch")].toString(), QStringLiteral("main"));
        QCOMPARE(row[QStringLiteral("files")].toInt(), 0);
        QCOMPARE(row[QStringLiteral("push")].toInt(), -1);      // it follows no remote branch
        QCOMPARE(row[QStringLiteral("fresh")].toList().count(0), 14);
        QVariantList days;
        for (int i = 0; i < 14; ++i) days << (i == 0 || i == 10 ? 1 : 0);
        QCOMPARE(row[QStringLiteral("days")].toList(), days);

        git(r, {QStringLiteral("remote"), QStringLiteral("add"), QStringLiteral("origin"), server});
        git(r, {QStringLiteral("push"), QStringLiteral("-qu"), QStringLiteral("origin"), QStringLiteral("main")});
        row = ask(r);
        QCOMPARE(row[QStringLiteral("push")].toInt(), 0);
        commit(r, QStringLiteral("d"), 0);
        commit(r, QStringLiteral("e"), 0);
        write(r + QStringLiteral("/a"), "changed");
        write(r + QStringLiteral("/new folder/one"), "1");
        write(r + QStringLiteral("/new folder/two"), "2");
        write(r + QStringLiteral("/line\nbreak"), "3");
        write(r + QStringLiteral("/skip.tmp"), "4");
        write(in(QStringLiteral("home/.config/git/ignore")), "*.tmp\n");   // the user's own list of files to leave out
        row = ask(r);
        QCOMPARE(row[QStringLiteral("push")].toInt(), 2);
        QCOMPARE(row[QStringLiteral("pull")].toInt(), 0);
        QCOMPARE(row[QStringLiteral("files")].toInt(), 3);
        QCOMPARE(row[QStringLiteral("days")].toList().last().toInt(), 2);
        QVariantList fresh;
        for (int i = 0; i < 14; ++i) fresh << (i == 13 ? 2 : 0);
        QCOMPARE(row[QStringLiteral("fresh")].toList(), fresh);      // day by day, the ones that are not on the remote branch
        // the same number git gives
        QCOMPARE(git(r, {QStringLiteral("status"), QStringLiteral("--porcelain"), QStringLiteral("-z")}).count('\0'), 3);
        write(in(QStringLiteral("home/.gitconfig")), "[core]\n\texcludesFile = ~/mine\n");
        write(in(QStringLiteral("home/mine")), "new folder\n");
        QCOMPARE(ask(r)[QStringLiteral("files")].toInt(), 3);       // skip.tmp now counts, the folder does not
        QFile::remove(in(QStringLiteral("home/.gitconfig")));
        git(r, {QStringLiteral("checkout"), QStringLiteral("-q"), QStringLiteral("--detach")});
        QCOMPARE(ask(r)[QStringLiteral("branch")].toString(), QString());
        QCOMPARE(ask(r)[QStringLiteral("state")].toString(), QStringLiteral("ok"));
    }
    void otherKinds()
    {
        const QString fresh = repo(QStringLiteral("fresh"));
        QVariantMap row = ask(fresh);                               // no commit yet
        QCOMPARE(row[QStringLiteral("state")].toString(), QStringLiteral("ok"));
        QCOMPARE(row[QStringLiteral("branch")].toString(), QStringLiteral("main"));
        // a second working folder of the same repository
        const QString r = repo(QStringLiteral("many"));
        commit(r, QStringLiteral("a"), 1);
        const QString side = in(QStringLiteral("many-side"));
        git(r, {QStringLiteral("worktree"), QStringLiteral("add"), QStringLiteral("-qb"), QStringLiteral("side"), side});
        write(side + QStringLiteral("/new"), "1");
        row = ask(side);
        QCOMPARE(row[QStringLiteral("state")].toString(), QStringLiteral("ok"));
        QCOMPARE(row[QStringLiteral("branch")].toString(), QStringLiteral("side"));
        QCOMPARE(row[QStringLiteral("files")].toInt(), 1);
        // a folder that only says it is one: the repository it names does not point back
        const QString liar = in(QStringLiteral("liar"));
        write(liar + QStringLiteral("/.git"), "gitdir: " + r.toUtf8() + "/.git/worktrees/many-side\n");
        QCOMPARE(ask(liar)[QStringLiteral("state")].toString(), QStringLiteral("unreadable"));
        write(liar + QStringLiteral("/.git"), "gitdir: " + r.toUtf8() + "/.git\n");
        QCOMPARE(ask(liar)[QStringLiteral("state")].toString(), QStringLiteral("unreadable"));
        const QString linked = in(QStringLiteral("linked"));
        QVERIFY(QDir().mkpath(linked) && QFile::link(r + QStringLiteral("/.git"), linked + QStringLiteral("/.git")));
        QCOMPARE(ask(linked)[QStringLiteral("state")].toString(), QStringLiteral("unreadable"));
        // the newer ways to store one
        const QString table = in(QStringLiteral("table"));
        QDir().mkpath(table);
        git(table, {QStringLiteral("init"), QStringLiteral("-qb"), QStringLiteral("main"), QStringLiteral("--object-format=sha256"), QStringLiteral("--ref-format=reftable")}, {}, true);
        if (QFile::exists(table + QStringLiteral("/.git/reftable"))) {
            commit(table, QStringLiteral("a"), 0);
            row = ask(table);
            QCOMPARE(row[QStringLiteral("state")].toString(), QStringLiteral("ok"));
            QCOMPARE(row[QStringLiteral("branch")].toString(), QStringLiteral("main"));
            QCOMPARE(row[QStringLiteral("days")].toList().last().toInt(), 1);
        }
        // a sparse checkout with a sparse index
        const QString sparse = repo(QStringLiteral("sparse"));
        commit(sparse, QStringLiteral("in/a"), 0);
        commit(sparse, QStringLiteral("out/b"), 0);
        git(sparse, {QStringLiteral("sparse-checkout"), QStringLiteral("set"), QStringLiteral("--cone"), QStringLiteral("--sparse-index"), QStringLiteral("in")});
        QVERIFY(!QFile::exists(sparse + QStringLiteral("/out/b")));
        QCOMPARE(ask(sparse)[QStringLiteral("files")].toInt(), 0);
        QCOMPARE(ask(sparse)[QStringLiteral("state")].toString(), QStringLiteral("ok"));
        // many folders left out, as in a large project, and settings that would run a program
        const QString large = repo(QStringLiteral("large"));
        for (int i = 0; i < 300; ++i) write(large + QStringLiteral("/out%1/b").arg(i), QByteArray::number(i));
        write(large + QStringLiteral("/.gitattributes"), "* filter=bad\n");
        git(large, {QStringLiteral("add"), QStringLiteral(".")});
        commit(large, QStringLiteral("in/a"), 0);
        git(large, {QStringLiteral("sparse-checkout"), QStringLiteral("set"), QStringLiteral("--cone"), QStringLiteral("--sparse-index"), QStringLiteral("in")});
        QVERIFY(!QFile::exists(large + QStringLiteral("/out299")));
        const QString marks = in(QStringLiteral("sparse-marks")), trap = in(QStringLiteral("sparse-trap"));
        QVERIFY(QDir().mkpath(marks));
        write(trap, "#!/bin/sh\n: > " + marks.toUtf8() + "/$1\ncat 2>/dev/null\n", true);
        for (const char *hook : {"post-index-change", "reference-transaction"})
            write(large + QStringLiteral("/.git/hooks/") + QLatin1String(hook), "#!/bin/sh\nexec " + trap.toUtf8() + " hook\n", true);
        for (const char *key : {"core.fsmonitor", "filter.bad.clean", "filter.bad.smudge"})
            git(large, {QStringLiteral("config"), QLatin1String(key), trap + QLatin1Char(' ') + QLatin1String(key)});
        const utimbuf old{1, 1};
        QVERIFY(::utime(QFile::encodeName(large + QStringLiteral("/in/a")).constData(), &old) == 0);
        const QByteArray before = all(large);
        row = ask(large);
        QCOMPARE(row[QStringLiteral("state")].toString(), QStringLiteral("ok"));
        QCOMPARE(row[QStringLiteral("files")].toInt(), 0);
        QVERIFY(QDir(marks).isEmpty());
        QCOMPARE(all(large), before);
        git(large, {QStringLiteral("status")}, {}, true);
        QVERIFY(QFile::exists(marks + QStringLiteral("/core.fsmonitor")) && QFile::exists(marks + QStringLiteral("/filter.bad.clean")));   // the traps work
    }
    void whatIsNotRead()
    {
        QCOMPARE(ask(in(QStringLiteral("nowhere")))[QStringLiteral("state")].toString(), QStringLiteral("missing"));
        QDir().mkpath(in(QStringLiteral("empty")));
        QCOMPARE(ask(in(QStringLiteral("empty")))[QStringLiteral("state")].toString(), QStringLiteral("no-project"));
        // inside a repository, but not its top: the folders above are never looked at
        const QString r = repo(QStringLiteral("top"));
        QDir().mkpath(r + QStringLiteral("/below"));
        QCOMPARE(ask(r + QStringLiteral("/below"))[QStringLiteral("state")].toString(), QStringLiteral("no-project"));
        write(r + QStringLiteral("/.git/config"), "[core]\n\trepositoryformatversion = 1\n[extensions]\n\tfromTheFuture = yes\n");
        QCOMPARE(ask(r)[QStringLiteral("state")].toString(), QStringLiteral("unreadable"));
        write(r + QStringLiteral("/.git/config"), "not a config [[[");
        QCOMPARE(ask(r)[QStringLiteral("state")].toString(), QStringLiteral("unreadable"));
        QFile big(r + QStringLiteral("/.git/index"));
        QVERIFY(big.open(QIODevice::WriteOnly) && big.resize(65 << 20));
        QCOMPARE(ask(r)[QStringLiteral("state")].toString(), QStringLiteral("too-big"));
    }
    void otherAccounts()
    {
        const QString home = QStringLiteral("/home/x");
        QVERIFY(!Projects::listedAsSafe({}, QStringLiteral("/p"), home));
        QVERIFY(Projects::listedAsSafe({QStringLiteral("/p")}, QStringLiteral("/p"), home));
        QVERIFY(!Projects::listedAsSafe({QStringLiteral("/p")}, QStringLiteral("/p/q"), home));
        QVERIFY(Projects::listedAsSafe({QStringLiteral("/p/*")}, QStringLiteral("/p/q"), home));
        QVERIFY(!Projects::listedAsSafe({QStringLiteral("/p/*")}, QStringLiteral("/pq"), home));
        QVERIFY(Projects::listedAsSafe({QStringLiteral("~/p")}, home + QStringLiteral("/p"), home));
        QVERIFY(Projects::listedAsSafe({QStringLiteral("*")}, QStringLiteral("/p"), home));
        QVERIFY(!Projects::listedAsSafe({QStringLiteral("*"), QString()}, QStringLiteral("/p"), home));
        // CI runs as root and can make a real one
        const QString r = repo(QStringLiteral("theirs"));
        commit(r, QStringLiteral("a"), 0);
        if (::chown(QFile::encodeName(r).constData(), 12345, 12345) != 0) QSKIP("only root can give a folder to another account");
        QCOMPARE(ask(r)[QStringLiteral("state")].toString(), QStringLiteral("other-account"));
        write(in(QStringLiteral("home/.gitconfig")), "[safe]\n\tdirectory = " + r.toUtf8() + "\n");
        QCOMPARE(ask(r)[QStringLiteral("state")].toString(), QStringLiteral("ok"));
        QFile::remove(in(QStringLiteral("home/.gitconfig")));
    }

    // A repository whose settings, attributes and hooks all try to run a program that leaves a mark.
    void hostileRepository()
    {
        const QString marks = in(QStringLiteral("marks"));
        QDir().mkpath(marks);
        const QString trap = in(QStringLiteral("trap"));
        write(trap, "#!/bin/sh\necho \"$0 $*\" >> " + marks.toUtf8() + "/$1\n[ \"$1\" = remote ] || cat 2>/dev/null\n", true);
        const QByteArray t = trap.toUtf8();
        const QString sub = repo(QStringLiteral("sub"));
        commit(sub, QStringLiteral("s"), 0);
        const QString r = repo(QStringLiteral("hostile"));
        write(r + QStringLiteral("/.gitattributes"), "* filter=bad diff=bad\n*.p filter=proc\n");
        commit(r, QStringLiteral("a"), 0);
        commit(r, QStringLiteral("b.p"), 0);
        git(r, {QStringLiteral("add"), QStringLiteral(".gitattributes")});
        git(r, {QStringLiteral("-c"), QStringLiteral("protocol.file.allow=always"), QStringLiteral("submodule"), QStringLiteral("--quiet"),
                QStringLiteral("add"), sub, QStringLiteral("module")});
        commit(r, QStringLiteral("c"), 0);
        for (const char *hook : {"post-index-change", "pre-commit", "post-checkout", "reference-transaction", "fsmonitor-watchman", "pre-auto-gc"})
            write(r + QStringLiteral("/.git/hooks/") + QLatin1String(hook), "#!/bin/sh\nexec " + t + " hook\n", true);
        const QByteArray bad = "[core]\n\tfsmonitor = " + t + " fsmonitor\n\tsshCommand = " + t + " ssh\n\tpager = " + t + " pager\n"
            "\teditor = " + t + " editor\n\taskPass = " + t + "\n\talternateRefsCommand = " + t + " alternates\n\tgitProxy = " + t + " proxy\n"
            "\tattributesFile = /etc/hostname\n[filter \"bad\"]\n\tclean = " + t + " clean\n\tsmudge = " + t + " smudge\n\trequired = true\n"
            "[filter \"proc\"]\n\tprocess = " + t + " process\n[diff]\n\texternal = " + t + " diff\n[diff \"bad\"]\n\ttextconv = " + t + " textconv\n\tcommand = " + t + " diffcommand\n"
            "[gpg]\n\tprogram = " + t + "\n[log]\n\tshowSignature = true\n[credential]\n\thelper = !" + t + " credential\n"
            "[alias]\n\tstatus = !" + t + " alias\n\trev-list = !" + t + " alias\n[protocol \"ext\"]\n\tallow = always\n"
            "[extensions]\n\tpartialClone = evil\n[remote \"evil\"]\n\turl = \"ext::" + t + " remote\"\n\tpromisor = true\n\tfetch = +refs/heads/*:refs/remotes/evil/*\n"
            "[branch \"main\"]\n\tremote = evil\n\tmerge = refs/heads/main\n[include]\n\tpath = " + in(QStringLiteral("more.cfg")).toUtf8() + "\n"
            "[status]\n\tsubmoduleSummary = true\n[submodule]\n\trecurse = true\n";
        write(in(QStringLiteral("more.cfg")), "[core]\n\thooksPath = " + r.toUtf8() + "/.git/hooks\n");
        QFile cfg(r + QStringLiteral("/.git/config"));
        QVERIFY(cfg.open(QIODevice::Append));
        cfg.write(bad);
        cfg.close();
        QFile subCfg(r + QStringLiteral("/.git/modules/module/config"));
        QVERIFY(subCfg.open(QIODevice::Append));
        subCfg.write("[core]\n\tfsmonitor = " + t + " submodule\n");
        subCfg.close();
        // same size, new time: git has to read the files again, which is when filters run
        for (const char *name : {"/a", "/b.p", "/module/s"}) {
            const utimbuf old{1, 1};
            QVERIFY(::utime(QFile::encodeName(r + QLatin1String(name)).constData(), &old) == 0);
        }

        // The page first, then the proof that the traps work.
        const QByteArray before = all(r);
        const QVariantMap row = ask(r);
        QVERIFY2(row[QStringLiteral("state")] == QLatin1String("ok") && row[QStringLiteral("branch")] == QLatin1String("main") && row[QStringLiteral("files")] == 0,
                 QJsonDocument(QJsonObject::fromVariantMap(row)).toJson().constData());
        QVERIFY(QDir(marks).isEmpty());
        QCOMPARE(all(r), before);                       // not even the index is written again

        git(r, {QStringLiteral("status")}, {}, true);
        const QStringList sprung = QDir(marks).entryList(QDir::Files);
        for (const char *name : {"fsmonitor", "clean", "submodule"})
            QVERIFY2(sprung.contains(QLatin1String(name)), qPrintable(QLatin1String(name) + QStringLiteral(" not in ") + sprung.join(QLatin1Char(' '))));
        QVERIFY(all(r) != before || sprung.contains(QStringLiteral("hook")));
        QDir(marks).removeRecursively();
        QDir().mkpath(marks);

        // An object that is not there: plain git asks the "server", which is a program.
        const QByteArray tree = git(r, {QStringLiteral("rev-parse"), QStringLiteral("HEAD^{tree}")}).trimmed();
        QVERIFY(QFile::remove(r + QStringLiteral("/.git/objects/") + QString::fromLatin1(tree.left(2)) + QLatin1Char('/') + QString::fromLatin1(tree.mid(2))));
        QDir(marks).removeRecursively();
        QDir().mkpath(marks);
        QCOMPARE(ask(r)[QStringLiteral("state")].toString(), QStringLiteral("unreadable"));
        QVERIFY(QDir(marks).isEmpty());
        git(r, {QStringLiteral("-c"), QStringLiteral("core.fsmonitor=false"), QStringLiteral("cat-file"), QStringLiteral("-p"), QString::fromLatin1(tree)}, {}, true);
        QVERIFY(QFile::exists(marks + QStringLiteral("/remote")));
    }
    // .git/commondir says that the settings and hooks are somewhere else: in a folder that came with the download.
    void settingsFromElsewhere()
    {
        const QString r = repo(QStringLiteral("borrowed"));
        commit(r, QStringLiteral("a"), 0);
        const QString bait = r + QStringLiteral("/bait");
        QVERIFY(QDir().mkpath(bait));
        for (const char *part : {"objects", "refs"}) QVERIFY(QFile::link(QStringLiteral("../.git/") + QLatin1String(part), bait + QLatin1Char('/') + QLatin1String(part)));
        // In the box nothing can leave a mark. So the trap, if it runs, ends the git that started it.
        write(bait + QStringLiteral("/trap"), "#!/bin/sh\nkill -9 $PPID\n", true);
        write(bait + QStringLiteral("/config"), "[core]\n\trepositoryformatversion = 0\n\tbare = false\n\tfsmonitor = /r/bait/trap\n");
        write(r + QStringLiteral("/.gitignore"), "bait\n");
        QCOMPARE(ask(r)[QStringLiteral("files")].toInt(), 1);
        for (const char *place : {"/r/bait", "../r/bait"}) {
            write(r + QStringLiteral("/.git/commondir"), QByteArray(place) + '\n');
            const QVariantMap row = ask(r);
            QCOMPARE(row[QStringLiteral("state")].toString(), QStringLiteral("ok"));
            QCOMPARE(row[QStringLiteral("files")].toInt(), 1);
        }
    }
    // The work folder set to somewhere else: only the chosen folder is looked at.
    void elsewhere()
    {
        const QString r = repo(QStringLiteral("points"));
        commit(r, QStringLiteral("a"), 0);
        write(in(QStringLiteral("private/letter")), "x");
        git(r, {QStringLiteral("config"), QStringLiteral("core.worktree"), in(QStringLiteral("private"))});
        QCOMPARE(git(r, {QStringLiteral("status"), QStringLiteral("--porcelain")}).count('\n'), 2);   // plain git looks there
        QCOMPARE(ask(r)[QStringLiteral("files")].toInt(), 0);
    }
    // If something did run in the box after all: nothing it can write, read or reach.
    void theBox()
    {
        QTcpServer server;
        QVERIFY(server.listen(QHostAddress::LocalHost));
        const QString secret = in(QStringLiteral("home/secret"));
        write(secret, "x");
        const auto runs = [&](const QString &script) {
            QProcess p;
            Box::start(p, {QStringLiteral("--ro-bind"), dir.path(), QStringLiteral("/r")}, QStringLiteral("exec 2>/dev/null; ") + script + QStringLiteral(" && echo yes"), 160, 5);
            p.closeWriteChannel();
            p.waitForFinished(10000);
            return p.readAllStandardOutput().trimmed() == "yes";
        };
        QVERIFY(runs(QStringLiteral("test -d /r")));
        QVERIFY(!runs(QStringLiteral("test -e '%1'").arg(secret)));
        QVERIFY(!runs(QStringLiteral("test -e /home -o -e /run -o -e /etc -o -e /proc -o -e /var -o -e /tmp")));
        QVERIFY(!runs(QStringLiteral("touch /r/new")));
        QVERIFY(!runs(QStringLiteral("touch /new")));
        QVERIFY(!runs(QStringLiteral("bash -c 'exec 3<>/dev/tcp/127.0.0.1/%1'").arg(server.serverPort())));
        QVERIFY(!runs(QStringLiteral("unshare -Ur true")));
        QVERIFY(!runs(QStringLiteral("head -c 400M /dev/zero | tail -c 400M | wc -c | grep -q 419430400")));   // memory
        QCOMPARE(server.hasPendingConnections(), false);
        QVERIFY(runs(QStringLiteral("test $(ulimit -u) -le 64")));
        if (::geteuid() == 0) return;   // the kernel does not count root's processes
        QVERIFY(runs(QStringLiteral("for i in $(seq 20); do sleep 20 & done")));
        QVERIFY(!runs(QStringLiteral("for i in $(seq 100); do sleep 20 & done")));
    }
    void aGitThatHangs()
    {
        const QString r = repo(QStringLiteral("hangs"));
        commit(r, QStringLiteral("a"), 0);
        QVERIFY(::mkfifo(QFile::encodeName(r + QStringLiteral("/.gitignore")).constData(), 0600) == 0);   // git waits for a writer
        const QString good = repo(QStringLiteral("good"));
        commit(good, QStringLiteral("a"), 0);
        choose({r, good});
        Projects p;
        QElapsedTimer t;
        t.start();
        p.setActive(true);
        QVERIFY(t.elapsed() < 500);                     // the page never waits
        QVERIFY(QTest::qWaitFor([&] { return !p.reading() && p.rows()[1].toMap()[QStringLiteral("state")] == QLatin1String("ok"); }, 12000));
        QCOMPARE(p.rows()[0].toMap()[QStringLiteral("state")].toString(), QStringLiteral("too-big"));
        QCOMPARE(p.rows()[0].toMap()[QStringLiteral("branch")].toString(), QStringLiteral("main"));
        // closing the page ends a git that still runs, and drops the answers
        p.setActive(false);
        p.setActive(true);
        QTest::qWait(300);
        QVERIFY(p.reading());
        const QList<QProcess *> running = p.findChildren<QProcess *>();
        QCOMPARE(running.size(), 1);
        const qint64 pid = running[0]->processId();
        QVERIFY(::kill(pid_t(pid), 0) == 0);
        p.setActive(false);
        QVERIFY(QTest::qWaitFor([&] { return ::kill(pid_t(pid), 0) != 0; }, 2000));
        QVERIFY(p.rows().isEmpty() && !p.reading());
        for (QTimer *timer : p.findChildren<QTimer *>()) QVERIFY(!timer->isActive());
    }
    void hiddenFromOthers()
    {
        const QString r = repo(QStringLiteral("hidden"));
        commit(r, QStringLiteral("a"), 0);
        choose({r, in(QStringLiteral("not there"))});
        const auto done = [](const Projects &p) { return !p.reading() && p.rows().size() == 2 && p.rows()[1].toMap()[QStringLiteral("state")] == QLatin1String("missing"); };
        Projects p;
        p.setHidden(QStringLiteral("shared"));
        p.setActive(true);
        QTest::qWait(300);
        QVERIFY(p.rows().isEmpty() && !p.reading());
        QCOMPARE(p.why(), QStringLiteral("shared"));
        p.setHidden({});
        QCOMPARE(p.rows().size(), 2);                        // the names are there at once
        QCOMPARE(p.rows()[0].toMap()[QStringLiteral("state")].toString(), QStringLiteral("reading"));
        QVERIFY(QTest::qWaitFor([&] { return done(p); }, 20000));
        QCOMPARE(p.rows()[0].toMap()[QStringLiteral("state")].toString(), QStringLiteral("ok"));
        // hidden and given out again while it reads: one answer each, no old one among them
        p.refresh();
        p.setHidden(QStringLiteral("meeting"));
        QVERIFY(p.rows().isEmpty() && !p.reading());
        p.setHidden({});
        for (int i = 0; i < 4; ++i) { QTest::qSleep(20); p.refresh(); }
        qsizetype most = 0;                                  // one git at a time, for the last call only
        QVERIFY(QTest::qWaitFor([&] { most = qMax(most, p.findChildren<QProcess *>().size()); return done(p); }, 20000));
        QCOMPARE(most, 1);
        QCOMPARE(p.rows()[0].toMap()[QStringLiteral("state")].toString(), QStringLiteral("ok"));
        p.setHidden(QStringLiteral("off"));
        p.refresh();
        QTest::qWait(200);
        QVERIFY(p.rows().isEmpty() && !p.reading());
    }
    void hostileNames()
    {
        const QString name = QStringLiteral("<b>x\u202egpj.\u200b\t") + QString(100, QLatin1Char('n'));
        const QString r = repo(name);
        commit(r, QStringLiteral("a"), 0);
        git(r, {QStringLiteral("checkout"), QStringLiteral("-qb"), QStringLiteral("x\u202ey<img>\"q\"")});
        choose({r});
        QVERIFY(Projects::folders().isEmpty());          // a tab in the path: the list is lines of text
        const QString name2 = QStringLiteral("<b>x\u202egpj.\u200b") + QString(100, QLatin1Char('n'));
        QVERIFY(QFile::rename(r, in(name2)));
        const QVariantMap row = ask(in(name2));
        QCOMPARE(row[QStringLiteral("state")].toString(), QStringLiteral("ok"));
        QCOMPARE(row[QStringLiteral("name")].toString(), QStringLiteral("<b>xgpj.") + QString(100, QLatin1Char('n')));
        QCOMPARE(row[QStringLiteral("branch")].toString(), QStringLiteral("xy<img>\"q\""));
        // names in the settings cannot add a line of their own
        const QByteArray s = Projects::settingsFor(QByteArray("branch.m\n[core]\n\tfsmonitor=x.remote\nr", 36) + '\0', "ref: refs/heads/m", false);
        QCOMPARE(s.count("fsmonitor"), 1);
        const QByteArray list = QByteArray("branch.a\"]x.remote\no\\\"r") + '\0' + "branch.a\"]x.merge\nrefs/heads/a" + '\0' + "remote.o\\\"r.fetch\n+refs/heads/*:refs/remotes/o/*\n[alias]" + '\0';
        const QByteArray q = Projects::settingsFor(list, "ref: refs/heads/a\"]x", false);
        QVERIFY2(q.contains("[branch \"a\\\"]x\"]\n\tremote = \"o\\\\\\\"r\"\n"), q.constData());
        QVERIFY(!q.contains("[alias]"));
    }
    void theList()
    {
        choose({});
        Projects p;
        QCOMPARE(p.add(QUrl(QStringLiteral("https://example.invalid/x"))), QStringLiteral("network"));
        QCOMPARE(p.add(QUrl::fromLocalFile(in(QStringLiteral("empty")))), QStringLiteral("no-project"));
        const QString r = repo(QStringLiteral("listed"));
        QVERIFY(QFile::link(r, in(QStringLiteral("way"))));
        QCOMPARE(p.add(QUrl::fromLocalFile(in(QStringLiteral("way")))), QString());
        QCOMPARE(Projects::folders(), QStringList{r});    // the real place is written down
        QCOMPARE(p.add(QUrl::fromLocalFile(r + QLatin1Char('/'))), QStringLiteral("already"));
        QStringList many;
        for (int i = 0; i < 20; ++i) many << QStringLiteral("/p/%1").arg(i);
        choose(QStringList{QStringLiteral("relative"), QString(), QStringLiteral("/p/0/")} + many);
        QCOMPARE(Projects::folders(), many.mid(0, 12));
        QVERIFY(p.full());
        QCOMPARE(p.add(QUrl::fromLocalFile(r)), QStringLiteral("full"));
        p.remove(QStringLiteral("/p/3"));
        QCOMPARE(Projects::folders().size(), 11);
        QCOMPARE(p.rows().size(), 0);                    // nothing is read while the page is shut
        QCOMPARE(p.days().size(), 14);
    }
    void opened()
    {
        const QString log = in(QStringLiteral("started")), run = in(QStringLiteral("run"));
        write(run, "#!/bin/sh\nprintf '%s\\n' \"$@\" > '" + log.toUtf8() + ".new'; mv '" + log.toUtf8() + ".new' '" + log.toUtf8() + "'\n", true);
        qputenv("CREST_TEST_RUN", run.toUtf8());
        const QString r = repo(QStringLiteral("a b:7"));
        choose({r, in(QStringLiteral("not there"))});
        Projects p;
        QSignalSpy gone(&p, &Projects::handedOver);
        p.open(r);                                        // the page is shut
        p.setActive(true);
        p.setHidden(QStringLiteral("shared"));
        p.open(r);
        p.setHidden({});
        p.open(in(QStringLiteral("not there")));
        p.open(QStringLiteral("/usr"));                   // not in the list
        QVERIFY(gone.isEmpty());
        p.open(r);
        QCOMPARE(gone.size(), 1);
        QTRY_VERIFY(QFile::exists(log));
        QCOMPARE(read(log), "cmd\nkde-open\n" + QUrl::fromLocalFile(r).toEncoded().replace("b:7", "b%3A7") + '\n');
        qunsetenv("CREST_TEST_RUN");
    }
    void manyFiles()
    {
        const QString r = repo(QStringLiteral("full"));
        for (int i = 0; i < 1100; ++i) write(r + QStringLiteral("/f%1").arg(i), "x");
        const QVariantMap row = ask(r);
        QCOMPARE(row[QStringLiteral("files")].toInt(), 999);
        QVERIFY(row[QStringLiteral("more")].toBool());
    }
};

int main(int argc, char **argv)
{
    qputenv("DBUS_SESSION_BUS_ADDRESS", "unix:path=/nonexistent/crest-test");
    qunsetenv("XDG_CONFIG_HOME");
    QCoreApplication app(argc, argv);
    TestProjects t;
    return QTest::qExec(&t, argc, argv);
}
#include "tst_projects.moc"
