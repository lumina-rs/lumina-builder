# Third-Party Notices

`lumina-builder` itself (all Rust source code, Studio themes, code generator, and documentation) is dual-licensed under the **MIT License** ([LICENSE-MIT](LICENSE-MIT)) or **Apache License, Version 2.0** ([LICENSE-APACHE](LICENSE-APACHE)), at your option.

This file documents third-party assets bundled in this repository and published crate.

---

## 1. Bundled Material Icons (`src/icons/material/*.svg`) — Apache License, Version 2.0

The 40 filled Material-style SVG icons in `src/icons/material/` are sourced from **Google Material Icons** (<https://github.com/google/material-design-icons>), licensed under the **Apache License, Version 2.0** (full license text in [LICENSE-APACHE](LICENSE-APACHE)):

> Copyright Google LLC
>
> Licensed under the Apache License, Version 2.0 (the "License"); you may not use these files except in compliance with the License. You may obtain a copy of the License at <http://www.apache.org/licenses/LICENSE-2.0>.

When Lumina Builder exports a project that uses `material:*` icons, it copies the referenced SVGs into the exported project's `assets/icons/` directory and includes the Google Material Icons Apache-2.0 notice in the exported crate's root `THIRD_PARTY_NOTICES.md`.

---

## 2. Builder Chrome & Bundled Lucide/Feather Icons (`src/icons/*.svg`)

Several 24×24 stroked SVG icons in `src/icons/` (as well as the `lucide:*` icon browser set re-exported from `lumina-ui`) are derived from **Feather Icons** (MIT License) and **Lucide Icons** (ISC License).

When Lumina Builder exports a project that uses `lucide:*` icons, it copies the referenced SVGs into the exported project's `assets/icons/` directory and includes the Feather MIT and Lucide ISC notices in the exported crate's root `THIRD_PARTY_NOTICES.md`.

### Feather Icons (MIT License)

```text
The MIT License (MIT)

Copyright (c) 2013-2017 Cole Bemis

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

### Lucide Icons (ISC License)

```text
ISC License

Copyright (c) for portions of Lucide are held by Cole Bemis 2013-2022 as part of Feather (MIT). All other copyright (c) for Lucide are held by Lucide Contributors 2022.

Permission to use, copy, modify, and/or distribute this software for any
purpose with or without fee is hereby granted, provided that the above
copyright notice and this permission notice appear in all copies.

THE SOFTWARE IS PROVIDED "AS IS" AND THE AUTHOR DISCLAIMS ALL WARRANTIES
WITH REGARD TO THIS SOFTWARE INCLUDING ALL IMPLIED WARRANTIES OF
MERCHANTABILITY AND FITNESS. IN NO EVENT SHALL THE AUTHOR BE LIABLE FOR
ANY SPECIAL, DIRECT, INDIRECT, OR CONSEQUENTIAL DAMAGES OR ANY DAMAGES
WHATSOEVER RESULTING FROM LOSS OF USE, DATA OR PROFITS, WHETHER IN AN
ACTION OF CONTRACT, NEGLIGENCE OR OTHER TORTIOUS ACTION, ARISING OUT OF
OR IN CONNECTION WITH THE USE OR PERFORMANCE OF THIS SOFTWARE.
```

---

## 3. Transitive Bundled Font — Inter (SIL Open Font License 1.1)

Compiled `lumina-builder` binaries (desktop and WebAssembly) embed the **Inter** font family (`Copyright (c) 2016 The Inter Project Authors`, SIL Open Font License 1.1) via `lumina-engine`'s `default-fonts` feature. See `lumina`'s `THIRD_PARTY_NOTICES.md` and `fonts/Inter-LICENSE.txt` for the full SIL OFL 1.1 text. Every standalone crate exported by Lumina Builder also receives a root `THIRD_PARTY_NOTICES.md` containing Inter's copyright notice and full SIL OFL 1.1 text alongside any referenced bundled icon notices.

---

## 4. Rust Crate Dependencies

Direct and transitive Rust crate dependencies are verified in CI via `cargo-deny` (`deny.toml`).
