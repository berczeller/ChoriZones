# Third-party notices

ChoriZones bundles the following third-party work. Each item keeps its own license.

## Sausage icon

The app icon is based on the "sausage" icon from [Pixicons](https://www.pixicons.io/icons/sausage), made by POC studio and released under the MIT License:

```
Copyright (c) POC studio

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

## Rust crates

The exe is built from these crates and their dependencies, almost all dual-licensed under MIT or Apache-2.0. `cargo tree` lists the full set.

| Crate | License | Source |
|---|---|---|
| windows | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| eframe, egui | MIT OR Apache-2.0 | https://github.com/emilk/egui |
| pixel-ui | MIT | https://github.com/berczeller/pixel-ui |
| raw-window-handle | MIT OR Apache-2.0 OR Zlib | https://github.com/rust-windowing/raw-window-handle |
| serde, serde_json | MIT OR Apache-2.0 | https://github.com/serde-rs |
| sha2 | MIT OR Apache-2.0 | https://github.com/RustCrypto/hashes |
| png (build only) | MIT OR Apache-2.0 | https://github.com/image-rs/image-png |

## Embedded fonts

ChoriZones embeds two pixel fonts in the executable. Their license texts are in `res/fonts/`.

| Font | Copyright | License |
|---|---|---|
| [Jersey 15](https://github.com/scfried/soft-type-jersey) | 2023 The Soft Type Project Authors | SIL Open Font License 1.1 |
| [Departure Mono](https://github.com/rektdeckard/departure-mono) | 2022–2024 Helena Zhang | SIL Open Font License 1.1 |

egui's default fonts are embedded too, as fallbacks:

| Font | License |
|---|---|
| Ubuntu Light | Ubuntu Font Licence 1.0 |
| Hack | MIT (Bitstream Vera derived) |
| Noto Emoji | SIL Open Font License 1.1 |
| emoji-icon-font | MIT |

The license texts ship with the [epaint_default_fonts](https://github.com/emilk/egui/tree/master/crates/epaint_default_fonts) crate.
