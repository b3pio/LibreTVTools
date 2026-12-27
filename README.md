<p align="center">
  <img src="branding/icon.svg" width="112" alt="Libre TV Tools logo">
</p>

<h1 align="center">Libre TV Tools</h1>

<p align="center">
  <strong>Take control of your Android TV from your computer: debloat it, speed it up, install apps and use a remote with a live picture.</strong>
</p>

<p align="center">
  <a href="https://github.com/b3pio/LibreTVTools/releases/latest"><img alt="Latest release" src="https://img.shields.io/github/v/release/b3pio/LibreTVTools?label=release"></a>
  <a href="https://github.com/b3pio/LibreTVTools/releases"><img alt="Downloads" src="https://img.shields.io/github/downloads/b3pio/LibreTVTools/total"></a>
  <a href="LICENSE"><img alt="Licence: GPL-3.0-only" src="https://img.shields.io/badge/licence-GPL--3.0--only-blue"></a>
  <br>
  <img alt="Windows and Linux desktop" src="https://img.shields.io/badge/Windows%20%C2%B7%20Linux-desktop-0078D4">
  <img alt="For Android TV, Google TV and Fire TV" src="https://img.shields.io/badge/for-Android%20TV%20%C2%B7%20Google%20TV%20%C2%B7%20Fire%20TV-3DDC84?logo=android&logoColor=white">
  <img alt="Built with Rust and Tauri" src="https://img.shields.io/badge/built%20with-Rust%20%2B%20Tauri-24C8DB?logo=tauri&logoColor=white">
  <br>
  <img alt="Root is not needed" src="https://img.shields.io/badge/root-not%20needed-brightgreen">
  <img alt="No telemetry" src="https://img.shields.io/badge/telemetry-none-brightgreen">
  <img alt="No account" src="https://img.shields.io/badge/account-none-brightgreen">
</p>

Libre TV Tools manages Android TV, Google TV and Fire TV devices over your home network or a USB cable. It
uses ADB, the debugging connection that Android already has, so the TV needs no root and no extra app. It
continues the idea of Android TV Tools 4.

<p align="center">
  <img alt="The Overview page with memory and storage on the left, and the TV's live picture and remote on the right" src="docs/screenshots/overview.png" width="900">
  <br>
  <em>What the TV is doing, with its live picture and a remote always at hand.</em>
</p>

<table>
  <tr>
    <td width="50%"><img alt="The Debloat page, which explains each preinstalled app" src="docs/screenshots/debloat.png"></td>
    <td width="50%"><img alt="The Get apps page with a list of TV apps" src="docs/screenshots/get-apps.png"></td>
  </tr>
  <tr>
    <td align="center"><em>Debloat: what each preinstalled app does, and what you lose without it.</em></td>
    <td align="center"><em>Get apps: useful TV apps, straight from their developers.</em></td>
  </tr>
  <tr>
    <td width="50%"><img alt="The Home screen page with launchers to choose from" src="docs/screenshots/home-screen.png"></td>
    <td width="50%"><img alt="The Tweaks page with settings such as private DNS" src="docs/screenshots/tweaks.png"></td>
  </tr>
  <tr>
    <td align="center"><em>Home screen: swap the one full of ads for another.</em></td>
    <td align="center"><em>Tweaks: settings the TV hides or makes hard to reach.</em></td>
  </tr>
</table>

## Features

- **Debloat.** Scans the preinstalled apps of any model, says what each one is for and whether the TV can do
  without it, and turns off or removes the ones you select. Apps you turn off can be turned on again, and
  built-in apps you remove can be put back, without their data.
- **Get apps.** A list of useful TV apps, from SmartTube and Jellyfin to IPTV players and app stores. Each one
  is downloaded from its own developer, and you can see the exact file first.
- **Remote.** Live picture, typing from your keyboard, volume, screenshots and recordings. Mirroring with
  sound uses scrcpy, and also works on TVs whose own video encoder gives no picture.
- **Home screen.** Install another launcher, make it the default, and switch the built-in one off or on.
- **Speed up.** Animation speed, freezing background apps, how many apps stay in memory, clearing caches,
  trimming storage and recompiling apps.
- **Tweaks.** Private DNS that blocks ads, density, text size, screensaver, sleep and more. Risky ones undo
  themselves unless you confirm them. For a soundbar that jumps to full volume after standby, there is eARC
  Volume.
- **Apps.** Install, update, open, stop, switch off and uninstall. Change permissions and special access per app.
- **Backups** of installed apps, and putting them back. App data is not included, because Android does not
  give it to ADB. Backups made by Android TV Tools 4 can be restored too.
- **Files.** Copy to and from the TV, move, rename, delete, and open on the TV.
- **Connect** by IP address, network search, pairing code or USB cable. "Go wireless" moves a USB device to
  the network.
- **Advanced.** Shell and ADB commands, and the TV's live log.
- **Updates itself.** Looks on GitHub for a newer version when it starts, and installs it when you agree. You
  can turn that check off in Settings.

## Install

Download the newest version from the [Releases page](https://github.com/b3pio/LibreTVTools/releases/latest):

| System | File | How |
| --- | --- | --- |
| Windows 10 and 11 | `LibreTVTools-<version>-setup.exe` | Run it. It installs for the current user |
| Windows, without installing | `LibreTVTools-<version>-portable.exe` | Run it |
| Debian 12, Ubuntu 22.04, Mint 21 and newer | `libre-tv-tools_<version>_amd64.deb` | `sudo apt install ./libre-tv-tools_<version>_amd64.deb` |
| Fedora | `libre-tv-tools-<version>-1.x86_64.rpm` | `sudo dnf install ./libre-tv-tools-<version>-1.x86_64.rpm` |
| openSUSE | the same `.rpm` | `sudo zypper install --allow-unsigned-rpm ./libre-tv-tools-<version>-1.x86_64.rpm` |
| Arch, Manjaro, EndeavourOS | `libre-tv-tools-<version>-1-x86_64.pkg.tar.zst` | `sudo pacman -U libre-tv-tools-<version>-1-x86_64.pkg.tar.zst` |
| Other Linux systems | `libre-tv-tools_<version>_amd64.AppImage` | `chmod +x` it and run it |

The Linux downloads are for 64-bit Intel and AMD computers. The Windows files are not signed, so Windows may
ask whether you want to run them.

<details>
<summary><strong>Linux: USB cable and AppImage</strong></summary>

Linux only lets you use a device on a USB cable after a udev rule allows it. The deb, rpm and pacman packages
install that rule. The AppImage cannot, so run this once, plug the device in again and press Connect:

```
echo 'SUBSYSTEM=="usb", ENV{DEVTYPE}=="usb_device", ENV{ID_USB_INTERFACES}=="*:ff4201:*", TAG+="uaccess"' | sudo tee /etc/udev/rules.d/70-libre-tv-tools.rules
```

TVs on the network need no rule.

The AppImage brings its own copy of WebKitGTK, but uses the graphics libraries of your desktop (`libEGL`,
`libGLESv2` and `libwayland-client`). Only very small systems lack those.

</details>

## Connect your TV

1. On the TV, open **Settings > System > About** and press OK on **Android TV OS build** (or **Build**) seven
   times. This shows the Developer options. On some devices, About is under **Device Preferences**.
2. In **Developer options**, turn on **USB debugging** or **Wireless debugging**.
3. In Libre TV Tools, search the network or type the TV's IP address. For Wireless debugging, use the pairing
   code the TV shows.
4. The TV asks whether to allow this computer. Choose **Always allow**.

Turn debugging off again when you no longer need it. Some devices do that by themselves at every restart.

## How Debloat judges an app

| Heading | Meaning |
| --- | --- |
| Safe | Most people never notice that it is gone: ads, tracking, shop demos, tests and leftovers from the setup |
| Your choice | The TV works without it, but it does something you may use. The page says what you lose |
| Leave on | The TV, its remote or other apps need it. It cannot be selected |
| Unknown | None of the lists has it, so there is no advice |

Nothing is selected for you, and what the TV uses right now always stays on: the home screen, keyboard, web
engine and accessibility services.

<details>
<summary><strong>Where the advice comes from, and how to undo it by hand</strong></summary>

The first of these that knows the app decides:

1. What the TV uses right now.
2. [tv-packages.json](src-tauri/crates/tvcore/assets/tv-packages.json), written for this program with the help
   of nearly 600 published lists for separate TV models.
3. [uad-packages.json](src-tauri/crates/tvcore/assets/uad-packages.json), the list of Universal Android
   Debloater. It was made for phones, so its texts are marked UAD.

Both actions can be undone on the page, under Off, or by hand:

| Action | Command | Undo |
| --- | --- | --- |
| Turn off, keeps the app's data | `adb shell pm disable-user --user 0 <package>` | `adb shell pm enable <package>` |
| Remove a built-in app, deletes its data | `adb shell pm uninstall --user 0 <package>` | `adb shell cmd package install-existing --user 0 <package>` |

An app that came from a store is really uninstalled by Remove, and has to be installed again.

</details>

## Switching off the default home screen

The Home screen page does this for you and shows the commands it uses. It refuses to switch off the only home
screen, and undoes the change if the new one does not take over.

<details>
<summary><strong>Which launchers it covers, and doing it by hand</strong></summary>

It covers these launchers, and any other home app that is built into the device:

| Device | Package |
| --- | --- |
| Google TV | `com.google.android.apps.tv.launcherx` |
| Android TV | `com.google.android.tvlauncher` |
| LineageOS (Catapult) | `org.lineageos.tv.launcher` |

By hand, with another launcher already installed:

```
adb shell pm disable-user --user 0 org.lineageos.tv.launcher
adb shell pm enable org.lineageos.tv.launcher
```

On Google TV, also switch off `com.google.android.tungsten.setupwraith`, which otherwise brings the launcher
back.

</details>

## Where downloads come from

Nothing is downloaded until you ask for it. "Checksum" means the file is compared with the SHA-256 that GitHub
publishes for it. The others rely on HTTPS alone.

<details>
<summary><strong>Every app and its source</strong></summary>

| App | Source | Checksum |
| --- | --- | --- |
| SmartTube, SmartTube beta | [yuliskov/SmartTube](https://github.com/yuliskov/SmartTube) | Yes |
| SmartTube bridges | [yuliskov/SmartTube](https://github.com/yuliskov/SmartTube) | No |
| Jellyfin | [jellyfin/jellyfin-androidtv](https://github.com/jellyfin/jellyfin-androidtv) | Yes |
| M3UAndroid | [oxyroid/M3UAndroid](https://github.com/oxyroid/M3UAndroid) | No |
| JonbobTV | [jonboblevy.itch.io/jonbobtv](https://jonboblevy.itch.io/jonbobtv) | No |
| OwnTV | [ahXN00/OwnTV](https://github.com/ahXN00/OwnTV) | Yes |
| StreamVault | [Davidona/StreamVault-IPTV](https://github.com/Davidona/StreamVault-IPTV) | Yes |
| Projectivy Launcher | [spocky/miproja1](https://github.com/spocky/miproja1) | Yes |
| LTvLauncher | [leanbitlab-org/LtvLauncher](https://github.com/leanbitlab-org/LtvLauncher) | Yes |
| L2TvLauncher | [LeanBitLab/L2TvLauncher](https://github.com/LeanBitLab/L2TvLauncher) | Yes |
| Arc Launcher | [meddouribadis/arclauncher](https://github.com/meddouribadis/arclauncher) | Yes |
| Monet Launcher | [Klevico/Monet-Launcher](https://github.com/Klevico/Monet-Launcher) | Yes |
| AT4K Launcher | [avadhesh18/at4k](https://github.com/avadhesh18/at4k) | Yes |
| FLauncher (maintained fork) | [osrosal/flauncher](https://github.com/osrosal/flauncher) | Yes |
| Salsa TV | [OsamaSalsa/Salsa-TV-Launcher](https://github.com/OsamaSalsa/Salsa-TV-Launcher) | Yes |
| Aerial Views | [theothernt/AerialViews](https://github.com/theothernt/AerialViews) | Yes |
| eARC Volume | [nbrideau/EARC-Volume-Manager](https://github.com/nbrideau/EARC-Volume-Manager) | Yes |
| AdGuard for Android TV | [AdguardTeam/AdguardForAndroid](https://github.com/AdguardTeam/AdguardForAndroid) | Yes |
| Obtainium | [ImranR98/Obtainium](https://github.com/ImranR98/Obtainium) | Yes |
| Flicky | [mlm-games/flicky](https://github.com/mlm-games/flicky) | Yes |
| Fluffy | [mlm-games/Fluffy](https://github.com/mlm-games/Fluffy) | Yes |
| Aurora Store, developer build | [AuroraOSS/AuroraStore](https://gitlab.com/AuroraOSS/AuroraStore) on GitLab | No |
| Shizuku | [RikkaApps/Shizuku](https://github.com/RikkaApps/Shizuku) | No |
| Canta | [samolego/Canta](https://github.com/samolego/Canta) | Yes |
| Permission Manager X | [mirfatif/PermissionManagerX](https://github.com/mirfatif/PermissionManagerX) | Yes |
| Aurora Store (F-Droid build) | [f-droid.org](https://f-droid.org) | No |
| TiviMate, Kodi, Stremio, Wiseplay, MagCaster IPTV, Button Mapper, File Manager +, Swift Backup | Play Store page, opened on the TV | Play Store |

- Aurora Store is listed twice: the F-Droid build and the developer build are signed with different keys, so
  one cannot update the other.
- App stores and Fluffy are also allowed to install apps when they are installed, because most TVs have no
  screen for that. eARC Volume is allowed to show its volume bar over other apps.

The list lives in [catalog.json](src-tauri/crates/tvcore/assets/catalog.json).

</details>

| Program for the computer | Source | Checksum |
| --- | --- | --- |
| ADB | [Google platform-tools](https://developer.android.com/tools/releases/platform-tools) (dl.google.com) | No |
| scrcpy | [Genymobile/scrcpy](https://github.com/Genymobile/scrcpy) | Yes |
| Updates of Libre TV Tools | [b3pio/LibreTVTools](https://github.com/b3pio/LibreTVTools) | Yes |

## Building it yourself

See [docs/building.md](docs/building.md) for the Windows and Linux builds, the folders and the tests.

## Credits

- Inspired by Android TV Tools 4 by bernarbernuli and Flakie's ADB GUI by Paul Jones aka Flakie.
- [TvToolsPro](https://github.com/deekshith0509/TvToolsPro), for the ideas of special access, the live log and
  now playing. No code was copied from it.
- [Universal Android Debloater Next Generation](https://github.com/Universal-Debloater-Alliance/universal-android-debloater-next-generation)
  (GPL-3.0), for the descriptions of phone apps in Debloat.
- [cleanyourtv](https://github.com/Gathin23/cleanyourtv), [cleanmytv](https://github.com/wingedpanther/cleanmytv)
  and [TVSlim](https://github.com/jolabs40/TVSlim), which show what people turn off on hundreds of TV models,
  and what broke. No text was copied from them.

## Licence

Copyright (C) 2026 the Libre TV Tools authors.

Libre TV Tools is free software: you can share and change it under the terms of the
[GNU General Public License, version 3](LICENSE). It comes without any warranty. The programs it downloads for
you, such as ADB and scrcpy, have their own licences.
