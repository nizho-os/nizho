#!/bin/bash
# greenboot runs this after a required check failed. If the version on trial is the one that runs, note that a check
# failed, so that Nizho can tell a broken version from a start that was only cut off, by an empty battery for example
# (system/nizho-upgrade). It decides nothing about this start, and greenboot does not wait long for it.
# Of the 25 seconds, the status unit may take ten before bootc is asked from here.
# First: if this is the start after GRUB gave up, greenboot must find GRUB's note as GRUB left it (system/nizho-fallback-guard).
/usr/bin/timeout -k 5 10 /usr/libexec/nizho-fallback-guard back || true
/usr/bin/timeout -k 5 25 /usr/libexec/nizho-upgrade record-bad || true
