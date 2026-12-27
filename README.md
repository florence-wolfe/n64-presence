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

A ROM hack isn't in the catalog, but it usually keeps the game code of the game it was made from. For those it shows
the hack's own name from its header ("SM64 USAMUNE v1.94u") on the original game's box art, with no link, so a
hack is never shown as the game itself. It finds the original game from the code with libretro's Nintendo 64 database.
Homebrew and your own builds with a code of their own get the name in their header, with no art.

It shows nothing while the console is off or in the SummerCart64's menu. While another app uses the cartridge's USB
(sm64coopdx console online, sm64-online, sc64deployer), it leaves the cartridge alone, and your status stays what it
was.

## Building

`cargo build --release`. On a Mac, `packaging/macos-app.sh` then makes `dist/N64 Presence.app`.
`n64-presence --scan` prints once what the console is playing, without telling Discord.

Two game databases are built into the program, unchanged:

- `resources/mupen64plus.ini` is [mupen64plus-core](https://github.com/mupen64plus/mupen64plus-core)'s ROM
  catalog, under the GNU GPL version 2 (`resources/mupen64plus-GPL-2.0.txt`).
- `resources/libretro-nintendo-64.dat` is `metadat/no-intro/Nintendo - Nintendo 64.dat` (version 2026.11.14) from
  [libretro-database](https://github.com/libretro/libretro-database), under
  [CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/).

## License

Copyright (C) 2026 Flo Wolfe

N64 Presence is free software: you can redistribute it and/or modify it under the terms of the GNU General Public
License as published by the Free Software Foundation, either version 2 of the License, or (at your option) any later
version.

It is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of
MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE. See the GNU General Public License (`LICENSE`) for more details.
