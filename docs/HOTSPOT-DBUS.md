# The hotspot's D-Bus interface

What the hotspot row in the top bar menu and the Hotspot page in Settings call. The row is written
(`desktop/plasma-quicksettings`, `backend/Hotspot.qml`) and not offered yet: `hotspotOffered` in its `main.qml`.
A hotspot that is on shows there all the same, whichever program turned it on, with the switch to turn it off.

Session bus name `org.nizho.Hotspot`, object `/org/nizho/Hotspot`, interface `org.nizho.Hotspot1`.
The program (`nizho-shell/nizho-hotspot`) is started by the first call and leaves about five seconds
after the last one while the hotspot is off. So there is no process while it is off, and a page treats
"nobody has the name" as `off`. Do not call it from anything that is always on screen: ask the bus
whether the name has an owner, and only then for `State`.

To build a page without a Wi-Fi card: `examples/made_up.rs` offers the same interface with made-up data,
one scenario for each state (`cargo run -p nizho-hotspot --example made_up -- devices`, on a private bus only).

## Properties (all send PropertiesChanged)

| Name | Type | Values |
|---|---|---|
| `State` | s | `off`, `starting`, `on`, `stopping` |
| `OffReason` | s | why it last went off: `""`, `user`, `idle` (nobody joined for the chosen time), `sleep`, `ended` (something else ended it), `failed` |
| `LastError` | s | word of the last start that failed (table below), `""` once it is tried again |
| `Name` | s | the network name |
| `AutoOffMinutes` | u | `0` never, `5`, `10`, `30`, `60`: minutes with **no device connected** |

## Methods

| Call | Returns | Notes |
|---|---|---|
| `GetSituation()` | a{sv} | ask when a page opens, before offering the switch (below) |
| `TurnOn()` | | answers when it is on or has failed. Follow `State`: a slow start can outlast the caller's time limit |
| `TurnOff()` | | goes back to the Wi-Fi it was on before |
| `SetAutoOff(u)` | | |
| `SetName(s)`, `SetPassword(s)`, `NewPassword()` | | saved. **While on, the hotspot restarts and every device has to join again**: say so before |
| `GetPassword()` | s | for the eye button; ask only when it is pressed |
| `GetJoinCode()` | s | text for the "Scan to connect" code; only while `on`. It holds the password: never log it |
| `GetDevices()` | aa{sv} | connected now, longest first; `[]` while off. Every 3 s while a page shows it, never otherwise |
| `GetBlocked()` | aa{sv} | newest first; also while off |
| `Block(s address)` | s | `gone`: disconnected, refused when it joins again. `traffic-stopped`: nothing it sends gets through, but it is **still connected**: the page must not say "disconnected" |
| `Unblock(s address)` | s | `done`, or `after-restart`: it may be refused until the hotspot is turned off and on |
| `RenameDevice(s address, s name)` | | the user's own name, kept on this computer; `""` takes it away |

`Block` and `Unblock` usually answer within three seconds; allow 40 as the caller's time limit.

`GetSituation`: `can` (`yes`, `no-card`, `cannot-share`, `wifi-off`, `no-service`), `wifi` (the network this computer
is on and would leave, or `""`), `internet` (`cable`, `phone` on USB, `modem`, `none`), `meeting` (meeting mode is on).

A device: `address`, `ip` (`""` until it has one), `name` (`""`: show "Unnamed device"), `renamed` (b), `seconds` (u),
`stopped` (b): it is on the blocked list and the service saw its traffic being stopped on this hotspot. `false` for a device
on the blocked list means **not known** (a block that failed, one by another account, or rules that nobody renewed in time): do not say that its traffic is stopped.
A blocked one: `address`, `name`, `renamed`, `when` (t, Unix seconds; `0`: another account blocked it).
A name comes from the device itself: draw it as plain text (`Text.PlainText`).

## Errors

The name is `org.nizho.Hotspot1.Error.` and a word; the message is a sentence that can be shown as it is.

| Word | From |
|---|---|
| `NoCard`, `CannotShare`, `WifiOff`, `DidNotStart`, `NetworkService` | `TurnOn`, or a change while on |
| `BlockedList` | `TurnOn`: the blocked list could not be loaded, so the hotspot was turned off again |
| `BadName`, `BadPassword`, `BadChoice`, `BadAddress` | the value was not used |
| `NotOn` | `GetJoinCode`, `Block` |
| `NotJoined` | `Block`, `RenameDevice`: the device left meanwhile. Read the list again |
| `NotBlocked` | `Unblock`: already off the list. Read the list again |
| `ListFull` | `Block`: 64 are blocked |
| `OwnNetwork` | `Block`: the device uses the address of this computer's own router |
| `NotAllowed` | not the person at the screen |
| `Devices` | the list could not be read: not the same as "none" |
| `BlockFailed`, `UnblockFailed` | did not finish. Read both lists again: they say what is true now (`stopped` above) |
| `Settings`, `Internal` | the user's settings file, or the computer itself |

## What a page must say

- Blocking stops an address. Where the blocked list is shown: a phone can change its address and come back;
  only a new password keeps someone out.
- Never: that a block lasts for good, that someone is kept out, or that devices cannot reach each other.
