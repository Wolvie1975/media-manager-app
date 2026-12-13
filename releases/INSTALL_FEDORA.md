# Installing Media Hub on Fedora

This guide covers installing, upgrading, and uninstalling **Media Hub** on Fedora using `media-manager-0.2.0-1.x86_64.rpm`.

## What gets installed

- `media-manager` (`/usr/bin/media-manager`) — Desktop application (appears in your app launcher as **Media Hub**)
- Desktop entry (`/usr/share/applications/io.github.wolvie1975.MediaManager.desktop`)
- Application icon (`/usr/share/icons/hicolor/scalable/apps/io.github.wolvie1975.MediaManager.svg`)

Runtime dependencies (`fontconfig`, `libwayland-client`, `libxkbcommon`, `mesa-libEGL`) are pulled in automatically by `dnf`.

## Before you install

1. **Check the RPM checksum** (run in `releases/` containing the RPM and `SHA256SUMS`):

   ```bash
   sha256sum --check --ignore-missing SHA256SUMS
   ```

   Confirm it prints `media-manager-0.2.0-1.x86_64.rpm: OK`.

2. **Check glibc version** (if installing on a different/older Fedora release):

   ```bash
   ldd --version | head -1
   ```

   If the target machine has an older glibc than the build host, `dnf` will report a `GLIBC_*` dependency error. In that case, build the RPM directly on that machine (see [Building on an older Fedora release](#building-on-an-older-fedora-release) below).

## First install

Run from the `releases/` directory (keep the `./` so `dnf` installs the local file):

```bash
sudo dnf install ./media-manager-0.2.0-1.x86_64.rpm
```

After installation, launch **Media Hub** from your application menu or run `media-manager` in a terminal.

## Upgrading or reinstalling

Close Media Hub before upgrading or reinstalling. In-progress downloads resume from their `.part` files when restarted/retried.

**Upgrade to a newer version:**

```bash
sudo dnf upgrade ./media-manager-<version>-1.x86_64.rpm
```

**Reinstall the same version:**

```bash
sudo dnf reinstall ./media-manager-0.2.0-1.x86_64.rpm
```

Your Plex URL, destination → library mappings, Plex token, SFTP sites, and logs are preserved across upgrades:

| Data | Location |
| --- | --- |
| Media Hub config & mappings | `~/.config/media-manager/config.toml` |
| Plex token | System keyring (Secret Service), service `media-manager` |
| SFTP / Ferry sites | `~/.config/ferry/config.toml` |
| SFTP passwords & host keys | System keyring (`ferry`) & `~/.config/ferry/known_hosts` |
| Logs | `~/.local/state/ferry/logs/` |

## Checking what is installed

```bash
rpm -q media-manager
```

## Uninstalling

```bash
sudo dnf remove media-manager
```

This removes the application while keeping your settings. To remove Media Hub data as well, delete `~/.config/media-manager` and remove the `media-manager` entry from your keyring (in GNOME, use **Passwords and Keys**). (Leave `~/.config/ferry` if you still use Ferry.)

## Building on an older Fedora release

```bash
sudo dnf install fontconfig-devel libxkbcommon-devel rpm-build
cargo install cargo-generate-rpm
./scripts/package.sh
sudo dnf install ./releases/media-manager-0.2.0-1.x86_64.rpm
```

## Troubleshooting

- **Media Hub does not appear in the app launcher immediately:** log out and back in, or start it from a terminal with `media-manager`.
- **FileZilla dry-run import check:** run `media-manager --import-filezilla --dry-run` in a terminal.
- **`nothing provides libm.so.6(GLIBC_...)(64bit)`:** the target machine is on an older Fedora/glibc version; build the RPM on that machine using the steps above.
