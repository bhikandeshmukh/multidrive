# MultiDrive on other platforms — plan

Windows is done (v0.3). This is how the same Rust code reaches Linux, macOS,
Android and iPhone, and in which order.

## The idea: one Rust core, a native "drive" layer per platform

| Layer | Windows (today) | Linux | macOS | Android | iPhone / iPad |
|---|---|---|---|---|---|
| Storage engines (HF Xet + Hub API, Telegram MTProto, block cache, upload queue) | Rust | same | same | same (cross-compiled, `aarch64-linux-android`) | same (`aarch64-apple-ios`) |
| How files appear | WinFsp drive letter | FUSE mount (`~/MultiDrive/<name>`) | NFS mount now, File Provider later | **Storage Access Framework DocumentsProvider** (shows in the Files app and every file picker, like Google Drive) | **File Provider extension** (shows in the Files app) |
| App UI | GPUI | GPUI (same code) | GPUI (same code) | Kotlin + Jetpack Compose | SwiftUI |
| Tray / menu bar | tray-icon | tray-icon (AppIndicator) | tray-icon (menu bar) | persistent notification | — |
| Secrets | DPAPI | Secret Service (`keyring` crate) | Keychain | Android Keystore | Keychain |
| Background work | supervisor process + Run key | systemd user service | LaunchAgent | WorkManager + foreground service | background tasks while the extension runs |
| Package | Setup.exe / exe / zip | AppImage + .deb + .rpm | .dmg (notarised) | APK (GitHub) → Play Store | TestFlight → App Store |

## Step 0 — split the core (needed by every platform)

Create `crates/core` with everything that is not Windows-specific:

- `accounts`, `status`, `ops`, supervisor logic (from `crates/app`)
- a `SecretStore` trait (DPAPI / Keychain / Secret Service / Android Keystore)
- a `RemoteFs` trait that both engines implement without any kernel file system:
  `list(dir)`, `stat(path)`, `read(path, offset, len)`, `write_file(path, local_file)`,
  `mkdir`, `rename`, `delete`, `pending_uploads()`, `events()`
  (hf-mount's `VirtualFs` and tg-engine's `Store` already do this internally;
  the WinFsp adapters become thin wrappers over the trait)
- `uniffi` bindings so Kotlin and Swift can call the core directly.

## Linux (easiest)

1. hf-mount already has a FUSE backend; add a FUSE adapter to tg-engine (`fuser`, same shape as `fs.rs`).
2. Build the same GPUI app for Linux; tray via AppIndicator.
3. Mount under `~/MultiDrive/<label>`; start with a systemd user service.
4. CI: `ubuntu-latest` builds AppImage, .deb and .rpm.

## macOS

1. First release uses hf-mount's NFS backend (no kernel extension needed) and the same NFS idea for Telegram, so nothing extra to install.
2. Same GPUI app; tray-icon becomes a menu-bar icon; LaunchAgent for autostart.
3. Later: a File Provider extension (Finder sidebar, on-demand download badges) built on the `uniffi` core.
4. Needs an Apple Developer account ($99/year) for signing and notarisation, otherwise Gatekeeper blocks it.

## Android

Android cannot mount a drive like Windows does without root, so MultiDrive plugs into
Android's own storage system instead:

1. **DocumentsProvider** (Kotlin): each account is a "root" in the Files app, in
   Save / Open dialogs of every app (WhatsApp, Gallery, Office…). Opening a file
   streams it through the Rust core and caches it; saving a file queues an upload.
2. **App UI** (Jetpack Compose, MultiDrive dark theme): drives dashboard, add Hugging
   Face account, Telegram login (phone → code → 2FA, same `LoginFlow`), file browser
   with grid / list / search / preview, activity, settings.
3. **Background uploads**: WorkManager jobs + a foreground service with a progress
   notification, so uploads survive the app being closed and Android's battery limits.
4. **Phone features**: camera / gallery auto-backup to a chosen drive, "Share → MultiDrive"
   to upload from any app, "Make available offline" for folders, Wi-Fi-only uploads.
5. **Rust on Android**: build the core with `cargo-ndk` for arm64-v8a (and x86_64 for
   the emulator), call it through `uniffi` (Kotlin bindings), ship as one APK.
6. CI: GitHub Actions builds a signed APK for every release; Play Store later.
7. Limits to know: Telegram throttles free accounts the same way on phones; very
   large files stream in parts; Android may pause background work on aggressive
   battery savers (the app asks to be excluded).

## iPhone / iPad

1. **File Provider extension** (Swift): each account appears in the Files app with
   on-demand download, like iCloud Drive.
2. SwiftUI app with the same screens as Android; Rust core through `uniffi` Swift bindings.
3. iOS limits: extensions have a small memory budget (the core must stream, not buffer
   whole files) and long uploads only continue while iOS lets the app or extension run.
4. Needs the Apple Developer account; distributed through TestFlight, then the App Store.

## Order

| Version | Platform | Main work |
|---|---|---|
| v0.4 | core split | `crates/core`, `RemoteFs`, `SecretStore`, `uniffi` |
| v0.5 | Linux | FUSE for Telegram, GPUI build, AppImage / .deb / .rpm |
| v0.6 | macOS | NFS mounts, menu bar, signed .dmg |
| v0.7 | Android | DocumentsProvider, Compose app, uploads, camera backup, APK |
| v0.8 | iPhone / iPad | File Provider, SwiftUI app, TestFlight |
| later | macOS | File Provider instead of NFS |
