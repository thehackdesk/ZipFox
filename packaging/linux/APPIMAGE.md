# ZipFox AppImage

An AppImage is a single portable file: download it, make it executable,
run it. Nothing is installed and no root access is needed.

## For users

```bash
chmod +x ZipFox-linux-x86_64.AppImage
./ZipFox-linux-x86_64.AppImage              # desktop app
./ZipFox-linux-x86_64.AppImage archive.zip  # open an archive
./ZipFox-linux-x86_64.AppImage list archive.zip
```

AppImages need FUSE to mount themselves. On systems without it, extract
and run instead:

```bash
./ZipFox-linux-x86_64.AppImage --appimage-extract
./squashfs-root/AppRun
```

To get a launcher entry and file associations, prefer the per-user
installer in the tarball (`install.sh`), or use a desktop integration
helper such as AppImageLauncher or Gear Lever.

## For maintainers

Build the binary, then assemble the AppImage:

```bash
cargo build --release
./packaging/linux/build-appimage.sh
```

`build-appimage.sh` needs `appimagetool` on `PATH` (or
`APPIMAGETOOL=/path/to/appimagetool`). It is deliberately not downloaded
automatically. The script assembles this AppDir layout:

```text
ZipFox.AppDir/
  AppRun                      entry point, execs usr/bin/zipfox
  zipfox.desktop              launcher entry (Icon=zipfox)
  zipfox.png                  icon at the root, plus .DirIcon symlink
  usr/bin/zipfox              the binary
  usr/share/applications/zipfox.desktop
  usr/share/icons/hicolor/256x256/apps/zipfox.png
  usr/share/icons/hicolor/scalable/apps/zipfox.svg
```

Notes:

- Build on the oldest glibc you want to support; the binary runs on that
  version and newer. Building on a current distribution can raise the
  minimum.
- The binary must not depend on libraries outside the AppDir beyond the
  usual system set (libc, libm, libdl, libpthread). Check with
  `ldd target/release/zipfox` before publishing.
- Keep the desktop file name, `Icon=zipfox` and the root `zipfox.png` in
  sync, or desktop integration tools will show a generic icon.
