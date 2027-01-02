# Nizho Dock (Crystal Dock settings)

This is the Classic dock: [Crystal Dock](https://github.com/dangvd/crystal-dock),
started at login as the user service `nizho-crystal-dock.service`. New accounts
start with the Ribbon Dock (`desktop/nizho-ribbon-dock/`); accounts from before
that keep this one. Settings > Appearance > Dock switches between them; `nizho-dock-switch` does the work, and
each dock keeps its own settings. Plasma panels can't draw outside
their own strip, so a Plasma widget can't grow icons above the dock the way the
macOS Dock does; Crystal Dock is its own Wayland layer-shell window and can.

New accounts get these settings in `/etc/skel/.config/crystal-dock/KDE/`, and a
copy in `generic/`, which Crystal Dock reads when `XDG_CURRENT_DESKTOP` is unset
(without it, its first-run window appears with the Version Checker ticked):

- `panel_1.conf`: the first apps and the Trash; Intelligent Auto Hide (the dock
  gets out of the way only when a window covers it). The Version Checker, which
  asks api.github.com for new releases, is off.
- `appearance.conf`: the Flat 2D style, a small dot under running apps,
  icons from 48 px growing to 80 px under the pointer. These are the dark
  colours; `nizho-apply-look` switches the background, border and dots with
  the Light/Dark look.

The image builds Fedora's own crystal-dock source package with
`nizho-look.patch` (`build-rpm.sh`, in the Containerfile's dock-builder
stage). For the Flat 2D style the patch:

- asks KWin to blur what is behind the dock, inside its rounded background
  only (KWin skips blur on software rendering, as in a VM without 3D);
- draws the app name in a small rounded label instead of large outlined text;
- adds a divider before Trash, rounds the corners more and draws a 1 px
  border in `borderColor`.

If Fedora updates crystal-dock and a patch no longer applies, the image has
Fedora's own dock without any of them, and says so
([docs/LEFT-OUT-PARTS.md](../../docs/LEFT-OUT-PARTS.md)).

`nizho-menu.patch` gives the dock a short right-click menu in the look of the
Ribbon Dock. On an app: Open new window, Remove from dock (or Keep in dock) and
Close. On the Trash: Open and Empty Trash, which asks first in the same place.
On both: Hide dock automatically, and Dock settings, which opens Settings ›
Appearance › Dock with Bottom, Left and Right and three sizes. Crystal Dock's other
settings are not offered: its own styles beside Flat 2D, more panels, the top of the
screen, colours, and icons for Wi-Fi, volume, battery, keyboard layout and clock,
which the top bar has. An account that used them gets the dock as it is designed
at its next start, once, and keeps its apps (`nizho-dock-start`). Another style
is added in `kOfferedStyles` (`src/model/multi_dock_model.h`).

`nizho-one-dock.patch` shows the same dock on every screen: one `panel_1.conf`,
and a dock that comes and goes with its screen.

`nizho-fit.patch` keeps the dock inside its screen: with more icons than there is
room for, they get smaller, only as much as needed. At the left or right side the
name of an icon stands next to it. A dock that hides also hides when it starts.

`nizho-metal.patch` adds a second style, Metal: a bar of dark emerald liquid metal,
the same in Light and Dark, with the sizes and places of Flat 2D (`src/view/metal.cc`).
The bar and the icons are drawn once for the pixels of the screen and then copied;
while the icons grow, only the middle of the bar is stretched. Icons that are dark
themselves (Terminal, Trash) get a fine light line. The style is `panelStyle` in
`appearance.conf` (2 Flat, 8 Metal, anything else is shown as Flat), and the dock
follows a change of it while it runs. With a colour scheme named "High Contrast"
it shows Flat and keeps the choice.

`nizho-sharp.patch` makes the icons of Flat 2D for the pixels of the screen when the scale
is not 100 %. Before, they were enlarged, and their edges had steps. At 100 % nothing changes.

The service brings the dock back when it crashes or is closed, up to five starts
in a minute (`nizho-crystal-dock.service`).

`nizho-discovery.patch` fixes three things in how the dock finds apps:

- it watches the nearest existing parent of an application folder that does not
  exist yet (the Flatpak export folder before the first Flatpak install), so a
  later install is noticed;
- after the list of apps reloads, the dock matches its launchers and open
  windows again, so an icon that was not found earlier is looked up again;
- a window with no launcher and no icon of its own gets the theme's generic
  application icon, not an empty picture.

A change made inside an existing `.desktop` file, without creating or
renaming a file, is not noticed until the next reload.

`nizho-scopes.patch` starts each app in a systemd scope of its own. Started
directly, an app stayed in the dock's control group: System Monitor added its
memory to "Nizho Dock", and once the Light/Dark switch had restarted the dock
as a service, the next switch closed every app opened from it.

`nizho-windows.patch` changes a click on an app with two or more windows: KWin
shows them all with their titles, minimized ones too, and a click picks one
(Escape closes the view). Before, each click went to the next window, and the
last one minimized them all. The mouse wheel and Ctrl+click still go through
them one by one, and that is also what a click does when KWin's window view is
turned off.

`nizho-starting.patch` replaces the launch bounce: with `bouncingLauncherIcon=false`
(set in `appearance.conf`), the icon of an app that is starting is dimmed to half and
the running dot lights, until the app's window opens or 3 seconds pass.

`nizho-screens.patch` keeps the dock when the scale, the size or the number of
screens changes. The dock hides when a window lies over its place, and it also
counted windows that are in neither the taskbar nor the switcher. Xwayland Video
Bridge keeps an invisible one, and KWin moved it over the dock on such a change.
The dock now leaves those windows out, and it takes over the new size of its
screen. When its own screen goes away it moves to one that is left (before, the
program ended), and it goes back when that screen returns. With
`nizho-one-dock.patch` each screen has its own dock instead.

The dock shows the windows of the current desktop only (`currentDesktopTasksOnly`),
so a click on desktop 2 opens the app there instead of jumping to its window on
desktop 1. An account that had chosen all desktops earlier keeps that.

It also fixes how the dock is drawn when its icons change under a resting pointer
(a desktop switch with the keyboard, for example): the row started in the wrong
place until the pointer moved, because the first icon never got a position in a
dock without an application menu or pager.
