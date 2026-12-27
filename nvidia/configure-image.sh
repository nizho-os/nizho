#!/bin/bash
# Containerfile.nvidia, final stage, after the signed modules and the files below are in place:
# module index and services.
set -euo pipefail
kver=$(rpm -q --qf '%{VERSION}-%{RELEASE}.%{ARCH}\n' kernel-core)
depmod "$kver"
# suspend/resume skip themselves when the open module's kernel notifiers are on (RPM Fusion's
# ExecCondition); powerd ends quietly on a computer without Dynamic Boost.
systemctl enable nvidia-suspend.service nvidia-resume.service nvidia-powerd.service \
    switcheroo-control.service nvidia-cdi-refresh.service nvidia-cdi-refresh.path
# Keeps the card awake; a laptop should be able to power it off.
systemctl disable nvidia-persistenced.service
systemctl --global enable nizho-nvidia-flatpak.timer
# VLC's logo stays out of this image until VideoLAN has answered; the app stays in the list.
python3 -I "$(dirname "${BASH_SOURCE[0]}")/plain-first-apps.py" /usr/share/nizho
