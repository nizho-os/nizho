// Small pictures of files, for the Files and Clipboard pages. Crest itself never decodes the files:
//   first the thumbnail KDE already made (~/.cache/thumbnails), if it is of this version of the file;
//   else a tool makes one in the box (box.h), which holds only that one file, and hands back plain
//   pixels: Pillow for photos, ffmpeg for one frame of a video, pdftoppm for a first page.
// Nothing is written: a picture made here lives as long as the page shows it.
// One is made at a time, on a thread of its own that ends when there is nothing to do.
#pragma once
#include <QHash>
#include <QImage>
#include <QMutex>
#include <QQuickAsyncImageProvider>
#include <QThreadPool>
#include <atomic>
#include <functional>

class Pictures : public QQuickAsyncImageProvider
{
public:
    enum Kind { None, Photo, Video, Page };   // None: only a thumbnail that is already there
    struct Source {
        QString path;
        Kind kind = None;
        bool thumbnails = true;               // whether KDE may have one
        QByteArray data = {};                 // the file itself, instead of a path
    };
    Pictures();
    ~Pictures() override;
    // What may be asked for. An address holds a key of this, never a path. Empty ends what is running.
    void set(const QHash<QString, Source> &sources);
    QQuickImageResponse *requestImageResponse(const QString &key, const QSize &size) override;

    static Kind kindOf(const QString &mimeName);
    // KDE's thumbnail of the file, at least `side` px long (or, with any, the largest there is)
    static QImage thumbnail(const QString &path, int side, bool any = false);
    static QImage make(const QString &path, Kind kind, const QSize &box, const std::function<bool()> &stop = {}, const QByteArray &data = {});
    // the pixels a tool handed back (PAM or PPM, 8 bits), or nothing
    static QImage pixels(const QByteArray &data);
    static QImage picture(const Source &source, const QSize &box, const std::function<bool()> &stop = {});

private:
    QMutex mutex;
    QHash<QString, Source> known;
    std::atomic<int> turn{0};                 // goes up when what is running is no longer wanted
    QThreadPool pool;
};
