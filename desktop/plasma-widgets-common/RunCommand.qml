// Runs a command through nizho-shell-run and reports its exit code and output. The command starts with the
// helper's mode: "app <desktop-id>", "cmd <program>" or "read <seconds> <command>". Without the helper, what a
// program prints stays in plasmashell's memory until the program ends.
//
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import org.kde.plasma.plasma5support as P5Support

Item {
    id: runner

    readonly property string shellRun: "/usr/libexec/nizho-shell-run "
    property var pending: ({})

    function run(cmd, done) {
        // A unique tail keeps two identical commands from sharing one source.
        var src = cmd + " # " + Date.now() + Math.random()
        pending[shellRun + src] = done
        source.connectSource(shellRun + src)
    }

    P5Support.DataSource {
        id: source
        engine: "executable"
        onNewData: (name, data) => {
            var done = runner.pending[name]
            delete runner.pending[name]
            disconnectSource(name)
            if (done)
                done(data["exit code"], String(data["stdout"] || ""))
        }
    }
}
