# MultiDrive

Copyright (C) 2026 Bhikan Deshmukh (https://github.com/bhikandeshmukh)

MultiDrive is free software: you can redistribute it and/or modify it under
the terms of the GNU General Public License as published by the Free Software
Foundation, either version 3 of the License, or (at your option) any later
version. See LICENSE.

This program is distributed in the hope that it will be useful, but WITHOUT
ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS
FOR A PARTICULAR PURPOSE.

Credit: if you share MultiDrive or a modified version, keep this notice and
the copyright line above (GPL-3.0 section 4 and 5 require keeping copyright
and license notices), and state that you changed it.

## Third-party components

These parts keep their own licenses:

| Component | Location | License |
| --- | --- | --- |
| hf-mount (Hugging Face), with MultiDrive changes | `crates/hf-mount` | Apache-2.0 (`crates/hf-mount/LICENSE`) |
| nfsserve fork | `vendor/nfsserve` | see its license file |
| winfsp-sys / winfsp-rs | `vendor/winfsp-sys`, crates.io | GPL-3.0 |
| WinFsp driver (installer shipped unmodified) | `winfsp.msi` in releases | GPLv3 with FLOSS exception, (c) Bill Zissimopoulos |
| grammers (Telegram client) | crates.io | MIT / Apache-2.0 |
| GPUI (gpui-pre) and GPUI Kit (gpui-kit, gpui-component, Lucide icons) | crates.io | Apache-2.0 (Lucide: ISC) |
| tray-icon / muda | crates.io | MIT / Apache-2.0 |
| rustyfiles — the whole file manager in `explorer/` (MultiDrive Explorer, limited to MultiDrive drives), and the interface design of the main app | https://github.com/gelenmedya/rustyfiles | MIT, Copyright (c) 2026 Özer Güzel (gelenmedya); license in explorer/LICENSE |
