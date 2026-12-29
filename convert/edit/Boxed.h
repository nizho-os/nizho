// What nizho-convert shows of a file. The window opens nobody's file with a picture or video library: a program in
// nizho-convert's sandbox does, and only plain points come back over a pipe, so there is nothing here to decode.
// The program in the box may have been taken over by the file, so what it says about itself is checked first.
#pragma once

#include <QImage>
#include <QProcess>
#include <QRegularExpression>

namespace Boxed {

struct Picture {
    QImage image;     // null when there is none
    QSize original;   // the picture's real size, upright: the size the tools work in
};

constexpr qint64 mostPoints = 1 << 26;   // as PREVIEW_POINTS in nizho-convert

inline void stop(QProcess &p)
{
    if (p.state() == QProcess::NotRunning)
        return;
    p.terminate();                    // it then removes its scratch folder
    if (!p.waitForFinished(3000)) {
        p.kill();
        p.waitForFinished(3000);
    }
}

// "nizho-picture W H ORIGINAL-W ORIGINAL-H", then W x H points of four bytes.
inline Picture picture(const QStringList &question, int msecs = 180000)
{
    QProcess p;
    p.setStandardErrorFile(QProcess::nullDevice());
    p.start(QStringLiteral("nizho-convert"), question, QIODevice::ReadOnly);
    Picture got;
    const auto none = [&p] {
        stop(p);
        return Picture{};
    };
    while (!p.canReadLine() && p.bytesAvailable() < 64)
        if (!p.waitForReadyRead(msecs))
            return none();
    static const QRegularExpression form(QStringLiteral("^nizho-picture ([1-9]\\d{0,5}) ([1-9]\\d{0,5}) ([1-9]\\d{0,5}) ([1-9]\\d{0,5})\\n\\z"));
    const auto said = form.match(QString::fromLatin1(p.readLine(64)));
    if (!said.hasMatch())
        return none();
    const QSize size(said.captured(1).toInt(), said.captured(2).toInt());
    got.original = QSize(said.captured(3).toInt(), said.captured(4).toInt());
    if (qint64(size.width()) * size.height() > mostPoints || size.width() > got.original.width()
        || size.height() > got.original.height())
        return none();
    got.image = QImage(size, QImage::Format_ARGB32_Premultiplied);
    if (got.image.isNull())
        return none();
    char *at = reinterpret_cast<char *>(got.image.bits());
    qint64 left = got.image.sizeInBytes();
    while (left > 0) {
        const qint64 n = p.read(at, left);
        if (n < 0 || (n == 0 && !p.waitForReadyRead(msecs)))
            return none();
        at += n;
        left -= n;
    }
    if (p.bytesAvailable() > 0)
        return none();
    p.closeReadChannel(QProcess::StandardOutput);   // whatever else it says is dropped, not kept in memory
    if (!p.waitForFinished(msecs) || p.exitStatus() != QProcess::NormalExit || p.exitCode() != 0)
        return none();
    return got;
}

}
