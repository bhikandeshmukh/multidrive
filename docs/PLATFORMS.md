# MultiDrive on other platforms — plan

Windows is done (v0.3). This is how the same Rust code reaches Linux, macOS,
Android and iPhone, and in which order.

## Decision

- **Phones (Android + iPhone): one Flutter app.** All storage work runs in the Rust core,
  so Flutter only draws screens; the small native file-provider parts are needed either way.
- **Desktop (Windows, Linux, macOS): GPUI.** Already shipped on Windows, calls the core
  directly in Rust, light enough to stay in the tray all day.
- **Everything shares one Rust core** (`crates/core`).

## The idea: one Rust core, a native "drive" layer per platform

| Layer | Windows (today) | Linux | macOS | Android | iPhone / iPad |
|---|---|---|---|---|---|
| Storage engines (HF Xet + Hub API, Telegram MTProto, block cache, upload queue) | Rust | same | same | same (cross-compiled, `aarch64-linux-android`) | same (`aarch64-apple-ios`) |
| How files appear | WinFsp drive letter | FUSE mount (`~/MultiDrive/<name>`) | NFS mount now, File Provider later | **Storage Access Framework DocumentsProvider** (shows in the Files app and every file picker, like Google Drive) | **File Provider extension** (shows in the Files app) |
| App UI | GPUI | GPUI (same code) | GPUI (same code) | **Flutter** (one app for Android + iOS) | **Flutter** (same app) |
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
- `flutter_rust_bridge` bindings so the Flutter app calls the core from Dart, plus a
  small C ABI that the native Android / iOS file-provider pieces call.

## Linux (easiest)

1. hf-mount already has a FUSE backend; add a FUSE adapter to tg-engine (`fuser`, same shape as `fs.rs`).
2. Build the same GPUI app for Linux; tray via AppIndicator.
3. Mount under `~/MultiDrive/<label>`; start with a systemd user service.
4. CI: `ubuntu-latest` builds AppImage, .deb and .rpm.

## macOS

1. First release uses hf-mount's NFS backend (no kernel extension needed) and the same NFS idea for Telegram, so nothing extra to install.
2. Same GPUI app; tray-icon becomes a menu-bar icon; LaunchAgent for autostart.
3. Later: a File Provider extension (Finder sidebar, on-demand download badges) (Swift) that links the Rust core.
4. Needs an Apple Developer account ($99/year) for signing and notarisation, otherwise Gatekeeper blocks it.

## Mobile app: Flutter (Android + iPhone from one codebase)

`apps/mobile` is one Flutter project. Dart has the screens; Rust has all storage
logic; only the part that makes files show up in the phone's Files app is native.

```
apps/mobile/
  lib/                     Flutter UI (Dart): dashboard, login, file browser, settings
  rust/                    -> crates/core through flutter_rust_bridge
  android/.../MultiDriveProvider.kt   DocumentsProvider (Kotlin, ~300 lines)
  ios/FileProvider/                   File Provider extension (Swift)
```

### Flutter screens (shared by Android and iPhone)

- Drives dashboard (same dark theme and cards as Windows), storage bars, live speeds
- Add Hugging Face account (token + bucket check)
- Telegram login: phone → code → 2FA (the same Rust `LoginFlow`)
- File browser: grid / list, search, image and text preview, upload, download, rename, delete, share
- Activity, settings (Wi-Fi only, camera backup, offline folders)
- State: Riverpod; Rust calls are async through flutter_rust_bridge streams (live status every second)

### Android specifics

1. **DocumentsProvider** (Kotlin, inside the Flutter project): every account is a root in the
   Files app and in every app's Open / Save dialog (WhatsApp, Gallery, Office…). It calls the
   same Rust core: opening streams + caches the file, saving queues an upload.
2. **Background uploads**: `workmanager` plugin + a foreground service with a progress
   notification, so uploads continue after the app is closed.
3. **Camera / gallery backup**, "Share → MultiDrive" (share intent), offline folders.
4. Rust built with `cargo-ndk` for arm64-v8a (+ x86_64 for the emulator); `flutter build apk`.
5. CI: GitHub Actions builds a signed APK for every release; Play Store later.
6. Limits: free Telegram accounts are throttled on phones too; aggressive battery savers can
   pause background work (the app asks to be excluded).

### iPhone / iPad specifics

1. **File Provider extension** (Swift target inside `ios/`): accounts appear in the Files app
   with on-demand download, like iCloud Drive. It links the same Rust core as a static library.
2. Same Flutter app as Android.
3. iOS limits: the extension has a small memory budget (the core streams, never buffers whole
   files); long uploads continue only while iOS lets the app or extension run.
4. Needs an Apple Developer account ($99/year); TestFlight, then the App Store.

### Why not Flutter for Windows / Linux / macOS too?

The desktop app is already built in GPUI and talks to the core directly in Rust, so desktop
stays GPUI. Flutter desktop could replace it later if one UI for all five platforms matters
more than the native Rust desktop app.

## Order

| Version | Platform | Main work |
|---|---|---|
| v0.4 | core split | `crates/core`, `RemoteFs`, `SecretStore`, `flutter_rust_bridge` |
| v0.5 | Android | Flutter app, DocumentsProvider, background uploads, camera backup, APK |
| v0.6 | Linux | FUSE for Telegram, GPUI build, AppImage / .deb / .rpm |
| v0.7 | macOS | NFS mounts, menu bar, signed .dmg |
| v0.8 | iPhone / iPad | same Flutter app, File Provider extension, TestFlight |
| later | macOS | File Provider instead of NFS |
