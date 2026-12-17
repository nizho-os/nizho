// KWin notices when a program stops answering. Pass its process number to nizho-unstick, which frees a
// browser whose graphics process is stuck and leaves every other program alone.
function watch(w) {
    w.unresponsiveChanged.connect(function () {
        if (w.unresponsive && w.pid > 0) {
            callDBus("org.freedesktop.systemd1", "/org/freedesktop/systemd1", "org.freedesktop.systemd1.Manager",
                     "StartUnit", "nizho-unstick@" + w.pid + ".service", "fail");
        }
    });
}

workspace.windowList().forEach(watch);
workspace.windowAdded.connect(watch);
