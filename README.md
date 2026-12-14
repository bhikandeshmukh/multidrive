<p align="center">
  <img src="assets/logo.svg" width="112" alt="MultiDrive logo" />
</p>

<p align="center">
  <img src="assets/header-v2.svg" width="100%" alt="MultiDrive — Hugging Face buckets and Telegram channels as Windows drives" />
</p>

<div align="center">

Mount **Hugging Face Storage Buckets** and **Telegram private channels** as real Windows drives —<br/>
**many accounts, one app, files on demand, uploads in the background.**

<br/>

<a href="https://github.com/bhikandeshmukh/multidrive/releases/latest"><img src="https://img.shields.io/github/v/release/bhikandeshmukh/multidrive?style=for-the-badge&color=ea580c&labelColor=ea580c&label=Download&logo=github" alt="Download" /></a>
<a href="https://github.com/bhikandeshmukh/multidrive/actions/workflows/build.yml"><img src="https://img.shields.io/github/actions/workflow/status/bhikandeshmukh/multidrive/build.yml?branch=main&style=for-the-badge&color=ea580c&labelColor=ea580c&label=Build&logo=githubactions&logoColor=fff7ed" alt="Build" /></a>
<img src="https://img.shields.io/badge/Windows-10%20%7C%2011-ea580c?style=for-the-badge&logo=windows&logoColor=fff7ed" alt="Windows 10 | 11" />
<img src="https://img.shields.io/badge/Rust-ea580c?style=for-the-badge&logo=rust&logoColor=white" alt="Rust" />
<img src="https://img.shields.io/badge/License-GPL--3.0-ea580c?style=for-the-badge&logoColor=fff7ed" alt="GPL-3.0" />

</div>

<img src="assets/divider-v2.svg" width="100%" alt="" />

## ⬇️ Download

<div align="center">

<a href="https://github.com/bhikandeshmukh/multidrive/releases/latest"><img src="https://img.shields.io/badge/Download%20MultiDrive%20for%20Windows-ea580c?style=for-the-badge&logo=windows&logoColor=fff7ed" alt="Download MultiDrive for Windows" height="42" /></a>

`MultiDrive-Setup-x64.exe` (installer), `multidrive.exe` (single file) or `MultiDrive-windows-x64.zip` (portable) · Windows 10 / 11 (Home, Pro, Enterprise) · 64-bit

</div>

1. Download **MultiDrive-Setup-x64.exe** from the [latest release](https://github.com/bhikandeshmukh/multidrive/releases/latest) and run it (no admin needed).
2. MultiDrive opens. Click **Hugging Face** or **Telegram** and fill in the form — Telegram login (phone → code → password) happens right in the app.
3. Approve one UAC prompt to install the WinFsp driver (first time only). Your drive appears in File Explorer and a MultiDrive icon sits in the tray.

> SmartScreen may warn because the exe is not code-signed: **More info → Run anyway**.

<img src="assets/divider-v2.svg" width="100%" alt="" />

## 🖥️ Screenshots

<p align="center">
  <img src="docs/screenshots/drives.png" width="49%" alt="Drives page" />
  <img src="docs/screenshots/files.png" width="49%" alt="File browser" />
</p>

<img src="assets/divider-v2.svg" width="100%" alt="" />

## ✨ Features

| | |
|---|---|
| 🗂️ **Real drives** | Every account is its own drive letter (`U:`, `V:`, `T:` …) in File Explorer — open, edit, copy, rename, delete like a local disk. |
| 👥 **Many accounts** | 2, 3, 4 … Hugging Face and Telegram accounts side by side, each in its own process, so one problem never takes the others down. |
| ⚡ **Files on demand** | Nothing is downloaded until you open it; only the bytes you read are fetched, then cached locally. |
| ☁️ **Background uploads** | Copies finish at disk speed; uploads run afterwards and resume after a restart. |
| 📊 **Live status** | Exact pending files, upload progress, live upload/download speed and real storage usage per account. |
| 🔐 **Secrets stay local** | HF tokens and Telegram keys are encrypted with Windows DPAPI for your user only. No `.env` files. |
| 🧩 **Every Windows edition** | Uses the WinFsp driver, so Windows Home works too (no NFS, no admin after setup). |
| 🔁 **Auto start** | Drives come back at every login; crashed mounts restart by themselves. |
| 🖥️ **Desktop app** | Tray icon with a Google Drive style status panel, a Drives dashboard, a file browser (search, preview, upload, download, rename, delete), activity logs and settings — built with GPUI. |

<img src="assets/divider-v2.svg" width="100%" alt="" />

## ⚖️ Hugging Face or Telegram?

| | 🤗 Hugging Face | ✈️ Telegram |
|---|---|---|
| **Best for** | Daily work: Excel, documents, images you edit | Archives: backups, videos, raw photo shoots |
| **Speed** | Fast: range reads + read-ahead, dedup on upload | Slower on free accounts (Telegram throttles non-Premium) |
| **Editing big files** | Only changed chunks upload (Xet dedup) | Whole file re-uploads |
| **Free storage** | 100 GB private | No fixed limit |
| **File size limit** | Practically none | 2 GB per piece (split automatically into 512 MB parts) |
| **Risk** | Official API | Automated use is a grey area of Telegram's terms — use a separate account |

<img src="assets/divider-v2.svg" width="100%" alt="" />

## 🧠 How it works

```mermaid
%%{init: {'theme':'base','themeVariables':{'primaryColor':'#fff7ed','primaryTextColor':'#7c2d12','primaryBorderColor':'#ea580c','lineColor':'#ea580c','secondaryColor':'#ffedd5','tertiaryColor':'#fed7aa','clusterBkg':'#ffedd5','clusterBorder':'#fdba74','fontFamily':'Segoe UI, Arial, sans-serif'}}}%%
flowchart LR
    E[File Explorer] -->|WinFsp| M1[multidrive mount hf-work<br/>U:]
    E -->|WinFsp| M2[multidrive mount tg-archive<br/>T:]
    S[multidrive server<br/>supervisor] --> M1
    S --> M2
    M1 -->|Xet / Hub API| HF[(Hugging Face<br/>bucket)]
    M2 -->|MTProto| TG[(Telegram<br/>private channel)]
    M1 --> C1[(local cache)]
    M2 --> C2[(local cache)]
```

- **`multidrive server`** starts at login and keeps one mount process per enabled account running.
- **Hugging Face accounts** run [hf-mount](https://github.com/huggingface/hf-mount) with a new WinFsp backend, live status and real quota reporting.
- **Telegram accounts** store each file as documents in a private channel; the folder tree is one pinned, gzipped index that is edited in place, so rename and move are instant.

<img src="assets/divider-v2.svg" width="100%" alt="" />

## 🛠️ Commands

| Command | What it does |
|---|---|
| `multidrive` | Open the app (tray + window) |
| `multidrive --tray` | Start in the tray only (used at Windows sign-in) |
| `multidrive start-cli` | Start all enabled drives from a console |
| `multidrive shutdown` | Close the app and stop all drives (used by the installer) |
| `multidrive add-hf` | Add a Hugging Face account (bucket + write token) |
| `multidrive add-tg` | Add a Telegram account (API ID/hash from [my.telegram.org](https://my.telegram.org), then phone login) |
| `multidrive list` | Accounts, drive letters, state, storage used |
| `multidrive enable \| disable <id>` | Mount or unmount one account |
| `multidrive remove <id>` | Remove an account (remote files stay untouched) |
| `multidrive stop` | Finish pending uploads, then unmount everything |
| `multidrive migrate` | Import the earlier HF Drive / TG Drive setups |

Data lives in `%LOCALAPPDATA%\MultiDrive` — `accounts.json`, one folder per account (cache, logs, status), and `logs\server.log`.

<img src="assets/divider-v2.svg" width="100%" alt="" />

## 🗺️ Roadmap

- [x] Hugging Face engine on WinFsp (every Windows edition)
- [x] Telegram engine (channel storage, block cache, background uploader)
- [x] Multi-account core, DPAPI secrets, supervisor, migration
- [x] Windows CI builds and releases
- [x] Tray popup with live activity, Google Drive style (GPUI)
- [x] Settings window: add / edit / remove accounts, Telegram login form
- [x] File browser window: list and grid, search, preview, upload / download, rename, delete
- [x] Installer (`MultiDrive-Setup-x64.exe`) with upgrade and uninstall
- [ ] Code signing (needs a paid certificate; until then SmartScreen shows a warning)
- [ ] Shared Rust core with `flutter_rust_bridge` bindings (v0.4)
- [x] 🤖 Android app 0.1 — Flutter, Hugging Face drives: browse, search, open, share, rename, move, delete ([APK](https://github.com/bhikandeshmukh/multidrive/releases?q=android))
- [ ] 🤖 Android — uploads and Telegram through the Rust core, Files-app integration (DocumentsProvider), camera backup
- [ ] 🐧 Linux — FUSE mounts, same GPUI app, AppImage / .deb / .rpm (v0.6)
- [ ] 🍎 macOS — NFS mounts, menu-bar icon, signed .dmg; File Provider later (v0.7)
- [ ] 📱 iPhone / iPad — same Flutter app, Files-app integration (File Provider), TestFlight (v0.8)

Phones use one Flutter app, desktops use GPUI, and both run the same Rust core.
Full plan: [docs/PLATFORMS.md](docs/PLATFORMS.md)

<img src="assets/divider-v2.svg" width="100%" alt="" />

## 🧰 Build from source

```powershell
# Windows (MSVC)
cargo build --release -p multidrive
```

```bash
# Linux → Windows cross-build (MinGW; winfsp-x64.dll must then sit next to the exe)
export CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER=x86_64-w64-mingw32-gcc
cargo build --release -p multidrive --target x86_64-pc-windows-gnu
cargo test -p tg-engine
```

| Path | What |
|---|---|
| `crates/app` | `multidrive.exe` — GPUI desktop app (`src/gui`), accounts, DPAPI secrets, supervisor, CLI |
| `installer/` | Inno Setup script for `MultiDrive-Setup-x64.exe` |
| `crates/hf-mount` | Hugging Face hf-mount + WinFsp backend, live status, storage quota |
| `crates/tg-engine` | Telegram engine — index, block cache, uploader, WinFsp adapter |
| `vendor/` | Patched `winfsp-sys` (MinGW builds) and `nfsserve` |

<img src="assets/divider-v2.svg" width="100%" alt="" />

## 📜 License & credits

**Copyright © 2026 [Bhikan Deshmukh](https://github.com/bhikandeshmukh).** MultiDrive is free software under the
[GNU GPL v3.0 or later](LICENSE). If you share it or a modified version, keep the copyright notice and the credit in [NOTICE.md](NOTICE.md).

Built on [hf-mount](https://github.com/huggingface/hf-mount) (Apache-2.0, Hugging Face), [WinFsp](https://github.com/winfsp/winfsp) (GPLv3 + FLOSS exception, Bill Zissimopoulos), [winfsp-rs](https://github.com/SnowflakePowered/winfsp-rs), [grammers](https://github.com/Lonami/grammers), [GPUI](https://github.com/zed-industries/zed) / [GPUI Kit](https://github.com/longbridge/gpui-kit) and [tray-icon](https://github.com/tauri-apps/tray-icon). The window design follows [rustyfiles](https://github.com/gelenmedya/rustyfiles) by Özer Güzel (MIT).

<p align="center">
  <img src="assets/footer-v2.svg" width="100%" alt="Thanks for visiting" />
</p>
