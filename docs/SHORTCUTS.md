# Keyboard shortcuts

The same list opens inside Nizho with **Meta + /** (Meta is the Windows or Super key). KDE's own shortcuts
can be changed in System Settings › Shortcuts.

"Pressed" means the key was pressed for real in a booted VM on 2026-11-01 and the result was seen to be what is written here, unless the row says otherwise.
It has not been tried on real hardware.

| Keys | What it does | Checked |
|---|---|---|
| Meta + / | Open this list | Pressed |
| Meta + C | Show or hide Crest, while Crest is on (Settings › Desktop) | Not pressed in a VM yet; pressed in a hidden session with KWin 6.7.4 (2026-12-29) |
| Meta + Alt + C | Format wheel: drag a file onto a format to convert it | Pressed (the wheel opens and waits for a file) |
| Meta + Alt + E | Edit wheel: drag a file onto crop, rotate and more | Pressed (the wheel opens and waits for a file) |
| Meta + Alt + T | Phone Transfer: choose a file to send to a phone | Not pressed yet |
| Meta + Alt + D | Move the keyboard to the dock. Only with the Ribbon Dock, which new accounts start with (Settings › Appearance › Dock), and not in the list inside Nizho | Not pressed yet |
| Meta | Open the app launcher | Pressed |
| Alt + F1 | Open the app launcher | Pressed |
| Ctrl + Alt + T | Open a terminal | Pressed |
| Alt + Tab | Switch between windows | Pressed |
| Alt + ` | Switch between windows of the same app | Not pressed yet |
| Meta + W | Overview of all windows and desktops | Pressed |
| Meta + D | Peek at the desktop | Pressed |
| Meta + PgUp / PgDn | Maximise / minimise the window | Pressed |
| Alt + F4 | Close the window | Pressed |
| Meta + ← / → | Tile the window on the left or right half | Pressed |
| Meta + ↑ / ↓ | Tile the window up or down. From a half it goes to a corner, and the other arrow undoes it | Pressed |
| Meta + T | Edit the tile layout | Pressed |
| Ctrl + F1, F2 | Go to desktop 1 or 2 | Pressed (F2 confirmed in the overview; F1 not checked separately) |
| Ctrl + F3 | Go to desktop 3 | Not pressed yet |
| Meta + Ctrl + → | Go to the next desktop | Pressed |
| Meta + Ctrl + ← | Go to the previous desktop | Pressed, but its result was not checked |
| Meta + Ctrl + Shift + ← / → | Move the window to the previous or next desktop | Not pressed yet |
| Meta + G | Show all desktops as a grid | Pressed |
| Meta + V | Clipboard history, at the pointer; pick an item to paste it | Pressed in ArkaOS, not yet in Nizho |
| Meta + L | Lock the screen | Pressed |
| Ctrl + Alt + Del | Log out, restart or shut down | Pressed (the dialog shows Sleep, Restart, Shut Down, Log Out, Cancel) |

An account that ran Crest before it had a key gets Meta + C once, at the first start of this version. A key you chose
yourself stays, and if another program already has Meta + C, Crest goes without a key.

New accounts start with three desktops. The wheel keys open a ring that waits for a file: start dragging a file, then
move it over the ring. To use a file without dragging, right-click it and choose Convert with the format wheel or
Edit with the edit wheel.

## Touchpad gestures

Every gesture below was run with made-up swipes in a KWin 6.7.4 without a screen (Nizho has 6.8.4). On a real touchpad,
only an older version was tried, on one laptop: three fingers up and down did not follow the hand there yet.

| Gesture | What it does until you change it | Whose |
|---|---|---|
| Three fingers up | Overview of all windows and desktops. It moves with your hand | Nizho's KWin plugin, moved by KWin |
| Three fingers down | If the overview is open, close it: that moves with your hand. Otherwise show the desktop, at once | Nizho's KWin plugin |
| Three fingers left / right | Go to the next / previous desktop. The desktops move with your hand | KWin's own |
| Four fingers up | Overview of all windows and desktops. It moves with your hand | KWin's own |
| Four fingers down | Show all desktops as a grid. It moves with your hand | KWin's own |
| Four fingers left / right | Go to the next / previous desktop. The desktops move with your hand | KWin's own |

With more than one row of desktops, three fingers up and down change the row instead, as KWin does.

Settings › Devices › Touchpad gives each of the eight swipes another action, with ready-made sets (Switch apps, Volume
and media, Off). A swipe changed to Show all windows or Desktop grid moves with your hand, whichever way it goes, and you
can pull it back before you lift your fingers. Every other changed swipe happens once, as soon as its direction is clear,
and cannot be pulled back. The actions are:

| Action | How it works |
|---|---|
| Show all windows, Desktop grid, Next and Previous desktop | The same as Meta + W, Meta + G and Meta + Ctrl + → / ← |
| Show the desktop | The same as Meta + D. If the overview is open, it closes that, with your hand, and leaves the windows as they were |
| Maximise | Maximises the window; on a maximised window it goes back |
| Minimise | Minimises the window |
| Next app, Previous app | Goes through the open windows of this desktop in the order they were opened. This is not the order of Alt + Tab |
| Open the launcher | The same as Meta |
| Volume up, Volume down | One step for each swipe, as the volume keys |
| Play or pause, Next and Previous track | As the media keys; without a player nothing happens |
| Nothing | The swipe does nothing |

The swipes need a touchpad that reports three or four fingers. A touchpad that reports two shows only what it can do.
On the lock screen and on the sign-in screen they do nothing.
