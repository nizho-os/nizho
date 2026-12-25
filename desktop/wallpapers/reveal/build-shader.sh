#!/bin/sh
# Compile reveal.frag for Qt's graphics backends (qsb is in qt6-shadertools). The result is committed,
# so the image needs no shader tools.
cd "$(dirname "$0")" && exec "${QSB:-/usr/lib/qt6/bin/qsb}" --glsl "100 es,120,150" -o reveal.frag.qsb reveal.frag
