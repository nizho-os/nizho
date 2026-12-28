// Asked once by nizho-screen-saver before the saver shows: is any window on this desktop full
// screen, on any monitor, and which window has the keyboard?
let fullScreen = false;
for (const w of workspace.windowList()) {
    if (w.fullScreen && !w.minimized
            && (w.onAllDesktops || w.desktops.indexOf(workspace.currentDesktop) >= 0)
            && (w.activities.length === 0 || w.activities.indexOf(workspace.currentActivity) >= 0)) {
        fullScreen = true;
    }
}
const active = workspace.activeWindow ? String(workspace.activeWindow.internalId) : "";
callDBus("org.nizho.ScreenSaver.Saver", "/org/nizho/ScreenSaver", "org.nizho.ScreenSaver.Probe", "Report", fullScreen, active);
