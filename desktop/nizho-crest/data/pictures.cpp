#include "pictures.h"
#include "box.h"
#include "paths.h"
#include <QBuffer>
#include <QCryptographicHash>
#include <QElapsedTimer>
#include <QFile>
#include <QImageReader>
#include <QStandardPaths>
#include <QUrl>
#include <fcntl.h>
#include <sys/stat.h>
#include <unistd.h>

constexpr int MAX_SIDE = 1024;
constexpr int MAKE_MS = 6000;

static bool regular(const QString &path, struct stat &st)
{
    return ::lstat(QFile::encodeName(path).constData(), &st) == 0 && S_ISREG(st.st_mode);
}

Pictures::Kind Pictures::kindOf(const QString &name)
{
    for (const char *photo : {"image/jpeg", "image/png", "image/webp", "image/gif", "image/bmp", "image/tiff"})
        if (name == QLatin1String(photo)) return Photo;
    if (name == QLatin1String("application/pdf")) return Page;
    return name.startsWith(QLatin1String("video/")) ? Video : None;
}

QImage Pictures::thumbnail(const QString &path, int side, bool any)
{
    const QString root = QStandardPaths::writableLocation(QStandardPaths::GenericCacheLocation) + QStringLiteral("/thumbnails/");
    struct stat of{};
    const QString real = Paths::real(path, Paths::refusedMounts());
    if (real.isEmpty() || !regular(real, of)) return {};
    const std::pair<const char *, int> sizes[] = {{"xx-large", 1024}, {"x-large", 512}, {"large", 256}, {"normal", 128}};
    QImage best;
    for (const auto &[folder, most] : sizes) {
        if (!any && most < side) break;
        for (const QString &p : path == real ? QStringList{path} : QStringList{path, real}) {
            // KIO's own name for it (FilePreviewJob): the md5 of the address
            const QByteArray uri = QUrl::fromLocalFile(p).toEncoded(QUrl::FullyEncoded);
            QFile f(root + QLatin1String(folder) + QLatin1Char('/')
                    + QString::fromLatin1(QCryptographicHash::hash(uri, QCryptographicHash::Md5).toHex()) + QStringLiteral(".png"));
            const int fd = ::open(QFile::encodeName(f.fileName()).constData(), O_RDONLY | O_NONBLOCK | O_NOCTTY | O_CLOEXEC | O_NOFOLLOW);
            if (fd < 0) continue;
            struct stat st{};
            if (::fstat(fd, &st) != 0 || !S_ISREG(st.st_mode) || st.st_size > (8 << 20) || !f.open(fd, QIODevice::ReadOnly, QFile::AutoCloseHandle)) {
                ::close(fd);
                continue;
            }
            QImageReader reader(&f, "png");
            const QSize s = reader.size();
            if (s.isEmpty() || s.width() > MAX_SIDE || s.height() > MAX_SIDE) continue;
            const QImage img = reader.read();
            const QString size = img.text(QStringLiteral("Thumb::Size"));
            if (img.isNull() || img.text(QStringLiteral("Thumb::URI")) != QString::fromUtf8(uri)
                || img.text(QStringLiteral("Thumb::MTime")).toLongLong() != qint64(of.st_mtime)
                || (!size.isEmpty() && size.toLongLong() != qint64(of.st_size))) continue;
            if (any) return img;
            best = img;                       // a smaller one that is still large enough may follow
            break;
        }
    }
    return best;
}

QImage Pictures::pixels(const QByteArray &data)
{
    int w = 0, h = 0, depth = 0;
    qsizetype at = 0;
    if (data.startsWith("P6\n")) {
        const QList<QByteArray> n = data.left(40).split('\n');
        if (n.size() < 4 || n[2] != "255") return {};
        const QList<QByteArray> wh = n[1].split(' ');
        if (wh.size() != 2) return {};
        w = wh[0].toInt();
        h = wh[1].toInt();
        depth = 3;
        at = 3 + n[1].size() + 1 + 4;
    } else if (data.startsWith("P7\n")) {
        at = data.left(200).indexOf("ENDHDR\n");
        if (at < 0) return {};
        for (const QByteArray &line : data.left(at).split('\n')) {
            if (line.startsWith("WIDTH ")) w = line.mid(6).toInt();
            else if (line.startsWith("HEIGHT ")) h = line.mid(7).toInt();
            else if (line.startsWith("DEPTH ")) depth = line.mid(6).toInt();
            else if (line.startsWith("MAXVAL ") && line != "MAXVAL 255") return {};
        }
        at += 7;
        if (depth != 4) return {};
    }
    if (w < 1 || h < 1 || w > MAX_SIDE || h > MAX_SIDE || data.size() != at + qsizetype(w) * h * depth) return {};
    return QImage(reinterpret_cast<const uchar *>(data.constData()) + at, w, h, qsizetype(w) * depth,
                  depth == 4 ? QImage::Format_RGBA8888 : QImage::Format_RGB888).convertToFormat(QImage::Format_ARGB32_Premultiplied);
}

QImage Pictures::make(const QString &path, Kind kind, const QSize &wanted, const std::function<bool()> &stop, const QByteArray &data)
{
    struct stat st{};
    const QString real = data.isEmpty() ? Paths::real(path, Paths::refusedMounts()) : QString();
    if (kind == None || (data.isEmpty() && (real.isEmpty() || !regular(real, st)))) return {};
    const QSize box = wanted.boundedTo(QSize(MAX_SIDE, MAX_SIDE)).expandedTo(QSize(16, 16));
    // Memory of the tool, in MiB: a photo of 48 megapixels, a frame of 4K video. More is no picture.
    int memory = 160;
    QStringList scripts;
    if (kind == Photo) {
        // draft() shrinks a JPEG while it is decoded, so a large photo needs little
        scripts << QStringLiteral(
            "exec python3 -I -c 'import sys, io\nfrom PIL import Image, ImageOps\n"
            "i = Image.open(%3, formats=[\"JPEG\", \"PNG\", \"WEBP\", \"GIF\", \"BMP\", \"TIFF\"])\nb = (%1, %2)\n"
            "if i.getexif().get(274, 1) > 4: b = (%2, %1)\n"
            "i.draft(None, b)\ni.thumbnail(b, reducing_gap=2.0)\ni = ImageOps.exif_transpose(i).convert(\"RGBA\")\n"
            "sys.stdout.buffer.write(b\"P7\\nWIDTH %d\\nHEIGHT %d\\nDEPTH 4\\nMAXVAL 255\\nENDHDR\\n\" % i.size + i.tobytes())'")
            .arg(box.width()).arg(box.height()).arg(data.isEmpty() ? QStringLiteral("\"/in\"") : QStringLiteral("io.BytesIO(sys.stdin.buffer.read())"));
    } else if (kind == Video) {
        memory = 320;   // ffmpeg and its libraries alone take about 180
        // the start of a video is often black, so a frame from second 3 first; short ones have none there
        for (const char *from : {"-ss 3", ""})
            scripts << QStringLiteral("ulimit -s 1024; exec ffmpeg -v quiet -nostdin -threads 1 -filter_threads 1 -filter_complex_threads 1 "
                                      "-protocol_whitelist file %1 -i /in -map 0:v:0 -frames:v 1 -vf \"scale=w='min(%2,iw)':h='min(%3,ih)':force_original_aspect_ratio=decrease\" "
                                      "-threads 1 -f image2pipe -c:v pam -pix_fmt rgba -").arg(QLatin1String(from)).arg(box.width()).arg(box.height());
    } else {
        scripts << QStringLiteral("exec pdftoppm -f 1 -l 1 -singlefile -scale-to %1 /in").arg(qMax(box.width(), box.height()));
    }
    for (const QString &script : std::as_const(scripts)) {
        QProcess p;
        QStringList with{QStringLiteral("--setenv"), QStringLiteral("MALLOC_ARENA_MAX"), QStringLiteral("1"),
                       QStringLiteral("--ro-bind-try"), QStringLiteral("/etc/fonts"), QStringLiteral("/etc/fonts"),
                       // Fedora keeps some libraries in folders that only this list names; ffmpeg does not start without it
                       QStringLiteral("--ro-bind-try"), QStringLiteral("/etc/ld.so.cache"), QStringLiteral("/etc/ld.so.cache")};
        if (data.isEmpty()) with << QStringLiteral("--ro-bind") << real << QStringLiteral("/in");
        Box::start(p, with, script, memory, MAKE_MS / 1000);
        p.write(data);
        p.closeWriteChannel();
        QByteArray out;
        QElapsedTimer t;
        t.start();
        bool enough = false;
        while (!enough && p.state() != QProcess::NotRunning && t.elapsed() < MAKE_MS && !(stop && stop())) {
            p.waitForReadyRead(50);
            out += p.readAllStandardOutput();
            enough = out.size() > MAX_SIDE * MAX_SIDE * 4 + 200;
        }
        out += p.readAllStandardOutput();
        const bool done = p.state() == QProcess::NotRunning;
        if (!done) { p.kill(); p.waitForFinished(1000); }
        if (stop && stop()) return {};
        if (const QImage img = done ? pixels(out) : QImage(); !img.isNull())
            return img.width() > box.width() || img.height() > box.height() ? img.scaled(box, Qt::KeepAspectRatio, Qt::SmoothTransformation) : img;
    }
    return {};
}

QImage Pictures::picture(const Source &s, const QSize &box, const std::function<bool()> &stop)
{
    QImage img;
    if (s.thumbnails) img = thumbnail(s.path, qMax(box.width(), box.height()));
    if (img.isNull()) img = make(s.path, s.kind, box, stop, s.data);
    if (img.isNull() && s.thumbnails && !(stop && stop())) img = thumbnail(s.path, 0, true);
    if (img.width() > box.width() || img.height() > box.height()) img = img.scaled(box, Qt::KeepAspectRatio, Qt::SmoothTransformation);
    return img;
}

namespace {
class Response : public QQuickImageResponse, public QRunnable
{
public:
    Response(const Pictures::Source &s, const QSize &b, const std::atomic<int> &t) : source(s), box(b), turn(t), mine(t) { setAutoDelete(false); }
    QQuickTextureFactory *textureFactory() const override { return QQuickTextureFactory::textureFactoryForImage(image); }
    QString errorString() const override { return image.isNull() ? QStringLiteral("no picture") : QString(); }
    void cancel() override { cancelled = true; }
    void run() override
    {
        const auto stop = [this] { return cancelled || turn != mine; };
        if (!stop()) image = Pictures::picture(source, box, stop);
        if (stop()) image = QImage();
        emit finished();
    }
    const Pictures::Source source;
    const QSize box;
    const std::atomic<int> &turn;
    const int mine;
    std::atomic<bool> cancelled{false};
    QImage image;
};
}

Pictures::Pictures()
{
    pool.setMaxThreadCount(1);
    pool.setExpiryTimeout(1000);
}

Pictures::~Pictures()
{
    ++turn;
    pool.waitForDone();
}

void Pictures::set(const QHash<QString, Source> &sources)
{
    QMutexLocker lock(&mutex);
    known = sources;
    if (known.isEmpty()) ++turn;
}

QQuickImageResponse *Pictures::requestImageResponse(const QString &key, const QSize &size)
{
    QMutexLocker lock(&mutex);
    // a page asks for the size it draws; one side alone is the longer one it can have
    const QSize box(size.width() > 0 ? size.width() : MAX_SIDE, size.height() > 0 ? size.height() : MAX_SIDE);
    auto *r = new Response(known.value(key), size.width() > 0 || size.height() > 0 ? box.boundedTo(QSize(MAX_SIDE, MAX_SIDE)) : QSize(512, 512), turn);
    pool.start(r);
    return r;
}
