# N64 Presence

Shows what your Nintendo 64 is playing as your Discord status ("Playing Super Mario 64", with box art), when the
game runs from a [SummerCart64](https://github.com/Polprzewodnikowy/SummerCart64) plugged into your computer's
USB. It sits in the menu bar on a Mac and in the taskbar's tray on Windows.

## Setup

1. Plug the SummerCart64's USB into the computer, and have Discord's desktop app running.
2. Open N64 Presence.
   - **Mac:** unzip it and move *N64 Presence.app* to Applications. The first time, right-click it and choose
     **Open** (it isn't signed by Apple).
   - **Windows:** run *n64-presence-windows-x64.exe*. If SmartScreen stops it, click **More info**, then **Run anyway**.
3. Box art and IGDB links are optional. Without them you get the game's name only. To get them:
   1. Make a Twitch app at [dev.twitch.tv/console](https://dev.twitch.tv/console) (your Twitch account needs
      two-factor authentication). Use any name, set the OAuth Redirect URL to `http://localhost`, and set Client Type to
      **Confidential**.
   2. Click **New Secret**.
   3. In N64 Presence's menu, choose **Open Settings File** and paste the app's client ID and secret in. They're
      picked up within a few seconds.

To have it start with your computer: on a Mac, add it in System Settings, General, Login Items. On Windows, put a
shortcut to it in the folder that `Win+R`, `shell:startup` opens.

## How it knows the game

Every 5 seconds it reads the header of the ROM the console is running from the cartridge's memory, read-only.
It identifies the ROM by the checksums in that header, using mupen64plus's ROM catalog. Then it looks the game up
on IGDB among Nintendo 64 games. It uses IGDB's art and link only if the names are at least 80% alike, and never if
their numbers differ (Mario Party 2 isn't Mario Party 3).

Some ROMs aren't in the catalog: ROM hacks, homebrew, your own builds. For those it shows the name in the ROM's
header, with no art, so a hack is never shown as the game it was made from.

It shows nothing while the console is off or in the SummerCart64's menu. While another app uses the cartridge's USB
(sm64coopdx console online, sm64-online, sc64deployer), it leaves the cartridge alone, and your status stays what it
was.

## Building

`cargo build --release`. On a Mac, `packaging/macos-app.sh` then makes `dist/N64 Presence.app`.
`n64-presence --scan` prints once what the console is playing, without telling Discord.

`resources/mupen64plus.ini` is mupen64plus-core's ROM catalog, built into the program. It's under the GNU GPL
version 2 (`resources/mupen64plus-GPL-2.0.txt`).
