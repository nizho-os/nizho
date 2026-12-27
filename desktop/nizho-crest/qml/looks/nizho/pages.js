.pragma library
.import "Icons.js" as Icons
// The pages of the open panel, in the order of the strip. A page is one file (see Page.qml) and one entry here:
// `on` is its icon while it is open (Phosphor fill), `off` while it is not (regular). A page that is not built
// has no entry, so there is never an icon that leads nowhere.
// The places in the approved drawing (V9): home, clipboard, timer, files, projects, system, privacy.
var pages = [
    { id: "home", name: "Home", file: "MediaPage.qml", on: Icons.house, off: Icons.houseLine },
    { id: "clipboard", name: "Clipboard", file: "ClipboardPage.qml", on: Icons.clipboard, off: Icons.clipboardLine },
    { id: "timer", name: "Timer", file: "TimerPage.qml", on: Icons.timer, off: Icons.timerLine },
    { id: "files", name: "Files", file: "FilesPage.qml", on: Icons.folderSimple, off: Icons.folderSimpleLine },
    { id: "projects", name: "Projects", file: "ProjectsPage.qml", on: Icons.gitBranch, off: Icons.gitBranchLine },
    { id: "system", name: "System", file: "SystemPage.qml", on: Icons.cpu, off: Icons.cpuLine },
    { id: "privacy", name: "Privacy", file: "PrivacyPage.qml", on: Icons.shieldCheck, off: Icons.shieldCheckLine }
]
