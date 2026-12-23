# Will my app run on Nizho?

Nizho is Fedora with KDE Plasma and a read-only system. That settles some questions and leaves
others open. This page says which is which. It describes what we know, not a promise that your
particular app works.

## What the read-only system changes

- Apps come from Flathub through App Library or `nizho install`. `.deb` packages do not install, and Nizho
  does not install AppImage files. Opening either shows a short explanation with a button that searches
  App Library. Windows
  programs (`.exe`, `.msi`) are not installed on the system either; see Windows programs below.
- Other packages go into the developer container (`nizho-dev add`). `nizho-dev system-add` adds one to the system
  itself: it asks for an administrator password and can stop updates if the package conflicts with them. Try a
  Flatpak app first. See [Installing software](INSTALLING-SOFTWARE.md).
- A browser extension that talks to a password manager on the computer may not be able to reach it.
  Nizho's Firefox runs in a sandbox that hides most of your home folder and the desktop's services, and a
  Flatpak browser has a similar limit. We have not tested any password manager.

## Things people ask about

- **Microsoft Office.** The Office desktop apps do not run on Linux. Macros (VBA) written for them
  do not carry over. What exists on Nizho:
  - LibreOffice opens and saves Word, Excel and PowerPoint formats. The image also installs
    Carlito (a stand-in for Calibri), Caladea (Cambria) and the Liberation fonts (Arial, Times New
    Roman, Courier New). These fonts are built to match the originals' letter widths, so lines and
    pages break in the same places more often. Microsoft's own fonts are not included.
  - ONLYOFFICE Desktop Editors is on the `nizho install` list. It is a separate program with its own
    document engine, so it may handle some .docx files differently from LibreOffice. We have not
    compared the two ourselves.
  - Microsoft 365 in the browser has not been tested by us. To send a file to someone who uses Word,
    choose Save As and pick .docx, .xlsx or .pptx in LibreOffice.
  - Complex documents can still look different, for example tracked changes, embedded objects and
    unusual fonts. Check an important file before you rely on it.
- **Adobe apps.** There is no Linux version of Photoshop, Illustrator, InDesign, Lightroom or
  Premiere. `nizho install` lists GIMP, Krita, Inkscape, Scribus, darktable and Kdenlive as stand-ins. They are
  different programs with their own file handling. Files from Adobe apps may not open, or may open
  with parts missing. Ask for an export (PDF, SVG, PNG, TIFF) from whoever made the file.
- **Games.** Many Windows games run through Steam's Proton. Some games with kernel-level
  anti-cheat do not run at all, and this changes from game to game. Check ProtonDB or
  areweanticheatyet.com for the title before you move. Nizho has not been tested with games.
- **NVIDIA graphics.** Nizho uses the open driver. The proprietary NVIDIA driver is not included
  yet, so performance and power use on NVIDIA cards will be lower and CUDA is not available.
- **Printers, Wi-Fi, Bluetooth, sleep.** These depend on your hardware. Nizho has booted on one real
  laptop and has no list of tested machines yet. Try it from a USB stick before you install.
- **Video and audio formats.** Fedora's media libraries leave out some patented formats. If a file
  does not play, tell us which format it was.
- **Command-line tools.** Toolbx gives you a Fedora container for command-line tools. The developer container (`nizho-dev`) holds compilers and languages, and `dnf install` in a terminal goes there. Both share your home folder and are not a sandbox. Not yet tested in a VM, see [Installing software](INSTALLING-SOFTWARE.md).
- **Databases, Docker and Dev Containers.** `nizho-dev database` runs PostgreSQL, MariaDB or Redis in a
  container. `nizho-dev containers` makes `docker` answer through Podman and connects VS Code in the developer
  container to it. Files and images made for Docker do not all work unchanged. Not yet tested on Nizho.
- **Arduino and ESP32.** USB serial ports open for the person logged in. No board has been tried.
- **Debuggers, profilers and kernel modules.** Attaching to a running program needs `sudo`, `perf` is limited
  and unsigned kernel modules do not load. See [Installing software](INSTALLING-SOFTWARE.md#debugging-and-kernel-limits).

If an app you need is not on this page, assume it is untested.

## Windows programs

- **Opening a .exe or .msi.** If Bottles (`com.usebottles.bottles` on Flathub) is installed, the
  file opens in Bottles, where you choose which bottle (Windows environment) to use. If Bottles is
  not installed, Nizho shows a dialog that explains this and offers to show Bottles in App Library.
  Nothing is installed for you. The first time Bottles starts, it downloads the Windows parts it
  needs, so open the file again after that.
- **Other Windows files.** Files ending in .dll, .sys, .efi, .ocx, .cpl, .drv or .scr are parts of
  Windows programs, not programs. They cannot be opened on their own.
- **Many programs run, not all.** Games with anti-cheat, programs that install drivers and programs
  that need parts of the Windows kernel generally do not run. To check one program, search the
  Wine AppDB (appdb.winehq.org) or, for games, ProtonDB (protondb.com). Nizho has no list of its own.
- **Permissions.** Bottles runs as a Flatpak with wide permissions (all devices, X11, developer
  features). Nizho does not treat that as a security boundary, and Wine does not make a program
  safe. Do not run a program you would not run on Windows.
- **Changing the choice.** In Dolphin, right-click the file, choose Open With, pick another
  program and tick Remember. Or use System Settings, Default Applications. Your choice
  replaces Nizho's default.
- Tested: in a VM on a test build of the USB stick image, 5 December 2026. Bottles 67.7
  installed from the App Library. Opening the 64-bit putty.exe from Dolphin showed KDE's "launch
  this file?" question, then Bottles asked which bottle to use, and PuTTY opened. The first time,
  Bottles runs its own setup (it downloads Wine) and needs a bottle before it can run anything; a
  program opened during that setup is not run, so open it again afterwards. Not tested: other
  programs, .msi installers, real hardware.

## What was checked for the Office fonts

- Fedora 44's package index lists google-carlito-fonts 1.103 (SIL OFL 1.1, 2.7 MB installed),
  google-crosextra-caladea-fonts 1.002 (Apache 2.0, 0.26 MB) and the three Liberation packages
  (2.1.5, SIL OFL 1.1, 1.2 to 1.7 MB each).
- In that index, libreoffice-core requires Caladea, Carlito and Liberation. If LibreOffice is
  in the image, they were probably already there. We did not boot the image to confirm which packages
  come with the KDE group, so the Containerfile now names them explicitly.
- Measured on a development machine, not in the Nizho image: a generated .docx with 12 Calibri and
  12 Cambria paragraphs, converted to PDF with LibreOffice 26.2.5. Without Carlito and Caladea it
  used Noto Sans and Noto Serif and came out at 12 pages. With them it used Carlito and Caladea
  and came out at 10 pages. The change shows the substitute fonts have different widths. We did
  not have real Calibri to compare against, so we did not measure how close 10 pages is to what Word
  produces.
- Not tested: real Word documents, spreadsheets, ONLYOFFICE's .docx output, and the new `nizho install`
  entries on a running Nizho.
