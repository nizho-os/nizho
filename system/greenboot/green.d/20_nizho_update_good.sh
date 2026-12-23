#!/bin/bash
# greenboot runs this after a start passed its required checks: the version that
# started is good, so it is no longer watched as a possibly failing update
# (system/nizho-upgrade). A failure here changes nothing about the start.
/usr/libexec/nizho-upgrade record-good || true
