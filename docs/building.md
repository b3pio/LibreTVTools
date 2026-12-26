# Building Libre TV Tools

Everything ends up in `release`.

## Windows

Needs Rust, Node.js and pnpm.

```
pnpm install
powershell -File scripts/package.ps1
```

This makes two downloads:

- `LibreTVTools-<version>-setup.exe` installs for the current user.
- `LibreTVTools-<version>-portable.exe` runs without installing and keeps its settings, downloaded programs and browser data in a `Libre TV Tools data` folder next to it. It needs the WebView2 runtime, which Windows 10 and 11 already have.

## Linux

Needs only podman or docker, and works on any distribution:

```
scripts/linux/package.sh
```

This makes the `.deb`, `.rpm`, `.pkg.tar.zst` and `.AppImage`. All four hold the same program, built on Ubuntu 22.04 so that it also runs on older systems.

## Releases

The app updates itself from the newest GitHub release that is not a prerelease. The tag has to be the version with a `v` in front, such as `v0.2.0`, and the files need the names that the scripts give them. [update.rs](../src-tauri/crates/tvcore/src/update.rs) decides which file belongs to which copy.

## Folders

| Folder | Contents |
| --- | --- |
| `src` | Interface (React, TypeScript, Tailwind) |
| `src-tauri/src` | Tauri commands, settings and jobs |
| `src-tauri/crates/tvcore` | Everything that talks to the TV, without any interface |
| `helper` | Small Java program that runs on the TV to read app names, icons and permissions |
| `packaging/linux` | Menu entry and udev rule for the Linux packages |
| `scripts` | Packaging, and the smoke test that drives the real app |

## Tests

`cargo test -p tvcore` in `src-tauri` runs the unit tests.

The smoke test installs, removes and changes things, so point it at an emulator:

```
powershell -File scripts/launch.ps1
$env:TVTOOLS_ADB = 'C:\path\to\adb.exe'; $env:TVTOOLS_SERIAL = 'emulator-5580'
node scripts/cdp-driver.mjs scripts/smoke.mjs
```

On Linux it starts the installed app itself, through WebKitWebDriver:

```
TVTOOLS_CONFIG_DIR=$(mktemp -d) TVTOOLS_ADB=/path/to/adb TVTOOLS_SERIAL=emulator-5580 SHOTS=/tmp/shots \
  node scripts/webkit-driver.mjs scripts/smoke.mjs
```

## Updating the debloat list

`node scripts/update-uad.mjs` refreshes `uad-packages.json` from Universal Android Debloater. `tv-packages.json` is edited by hand.
