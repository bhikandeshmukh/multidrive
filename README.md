# MultiDrive

Hugging Face Storage Buckets and Telegram channels as Windows drives, with
any number of accounts (one drive letter each). Works on every Windows 10/11
edition through the WinFsp driver.

Copyright (C) 2026 Bhikan Deshmukh. Licensed under GPL-3.0-or-later (see
LICENSE and NOTICE.md).

## Status

Phase 1 (engines + multi-account core + CLI) is in place. Coming next:
GPUI tray popup and settings/login window, then a file browser window.

## Layout

| Path | What |
| --- | --- |
| `crates/app` | `multidrive.exe`: accounts, DPAPI secrets, supervisor, CLI (GUI next) |
| `crates/hf-mount` | Hugging Face hf-mount with a WinFsp backend, live status and storage quota |
| `crates/tg-engine` | Telegram engine: channel storage, block cache, uploader, WinFsp adapter |
| `vendor/winfsp-sys` | winfsp-sys patched for MinGW cross-builds |
| `vendor/nfsserve` | nfsserve fork (NFS backend of hf-mount) |

## Commands (until the GUI lands)

```
multidrive add-hf          add a Hugging Face account
multidrive add-tg          add a Telegram account (logs in)
multidrive list            accounts and state
multidrive start | stop    all drives
multidrive enable|disable|remove <id>
multidrive migrate         import HF Drive and TG Drive setups
```

## Build

Windows (MSVC): `cargo build --release -p multidrive`

Linux cross-build (MinGW; WinFsp DLL is then linked directly, so
`winfsp-x64.dll` must sit next to the exe):

```
export CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER=x86_64-w64-mingw32-gcc
cargo build --release -p multidrive --target x86_64-pc-windows-gnu
```
