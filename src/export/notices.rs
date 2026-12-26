//! Third-party license notice generation (`THIRD_PARTY_NOTICES.md`) for
//! exported standalone Cargo crates.
//!
//! Every exported crate depends on `lumina-ui` with default features
//! (`lumina-engine/default-fonts`), which embeds the **Inter** font family
//! (SIL Open Font License 1.1) into compiled binaries. When bundled `lucide:*`
//! or `material:*` SVG icons are also exported under `assets/icons/`, their
//! license notices are included in the same file.

/// Relative path of the generated third-party attribution file at the root of
/// an exported crate.
pub const THIRD_PARTY_NOTICES_REL_PATH: &str = "THIRD_PARTY_NOTICES.md";

const INTER_OFL_1_1_TEXT: &str = r#"Copyright (c) 2016 The Inter Project Authors (https://github.com/rsms/inter)

This Font Software is licensed under the SIL Open Font License, Version 1.1.
This license is copied below, and is also available with a FAQ at:
http://scripts.sil.org/OFL

-----------------------------------------------------------
SIL OPEN FONT LICENSE Version 1.1 - 26 February 2007
-----------------------------------------------------------

PREAMBLE
The goals of the Open Font License (OFL) are to stimulate worldwide
development of collaborative font projects, to support the font creation
efforts of academic and linguistic communities, and to provide a free and
open framework in which fonts may be shared and improved in partnership
with others.

The OFL allows the licensed fonts to be used, studied, modified and
redistributed freely as long as they are not sold by themselves. The
fonts, including any derivative works, can be bundled, embedded,
redistributed and/or sold with any software provided that any reserved
names are not used by derivative works. The fonts and derivatives,
however, cannot be released under any other type of license. The
requirement for fonts to remain under this license does not apply
to any document created using the fonts or their derivatives.

DEFINITIONS
"Font Software" refers to the set of files released by the Copyright
Holder(s) under this license and clearly marked as such. This may
include source files, build scripts and documentation.

"Reserved Font Name" refers to any names specified as such after the
copyright statement(s).

"Original Version" refers to the collection of Font Software components as
distributed by the Copyright Holder(s).

"Modified Version" refers to any derivative made by adding to, deleting,
or substituting -- in part or in whole -- any of the components of the
Original Version, by changing formats or by porting the Font Software to a
new environment.

"Author" refers to any designer, engineer, programmer, technical
writer or other person who contributed to the Font Software.

PERMISSION AND CONDITIONS
Permission is hereby granted, free of charge, to any person obtaining
a copy of the Font Software, to use, study, copy, merge, embed, modify,
redistribute, and sell modified and unmodified copies of the Font
Software, subject to the following conditions:

1) Neither the Font Software nor any of its individual components,
in Original or Modified Versions, may be sold by itself.

2) Original or Modified Versions of the Font Software may be bundled,
redistributed and/or sold with any software, provided that each copy
contains the above copyright notice and this license. These can be
included either as stand-alone text files, human-readable headers or
in the appropriate machine-readable metadata fields within text or
binary files as long as those fields can be easily viewed by the user.

3) No Modified Version of the Font Software may use the Reserved Font
Name(s) unless explicit written permission is granted by the corresponding
Copyright Holder. This restriction only applies to the primary font name as
presented to the users.

4) The name(s) of the Copyright Holder(s) or the Author(s) of the Font
Software shall not be used to promote, endorse or advertise any
Modified Version, except to acknowledge the contribution(s) of the
Copyright Holder(s) and the Author(s) or with their explicit written
permission.

5) The Font Software, modified or unmodified, in part or in whole,
must be distributed entirely under this license, and must not be
distributed under any other license. The requirement for fonts to
remain under this license does not apply to any document created
using the fonts or their derivatives.

TERMINATION
This license becomes null and void if any of the above conditions are
not met.

DISCLAIMER
THE FONT SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND,
EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO ANY WARRANTIES OF
MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT
OF COPYRIGHT, PATENT, TRADEMARK, OR OTHER RIGHT. IN NO EVENT SHALL THE
COPYRIGHT HOLDER BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY,
INCLUDING ANY GENERAL, SPECIAL, INDIRECT, OR CONSEQUENTIAL DAMAGES OR ANY
DAMAGES WHATSOEVER RESULTING FROM LOSS OF USE, DATA OR PROFITS, WHETHER
IN AN ACTION OF CONTRACT, NEGLIGENCE OR OTHER TORTIOUS ACTION, ARISING
OUT OF OR IN CONNECTION WITH THE USE OR PERFORMANCE OF THIS SOFTWARE."#;

const FEATHER_MIT_NOTICE: &str = r#"Feather Icons (MIT License)
https://feathericons.com/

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
SOFTWARE."#;

const LUCIDE_ISC_NOTICE: &str = r#"Lucide Icons (ISC License)
https://lucide.dev/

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
OR IN CONNECTION WITH THE USE OR PERFORMANCE OF THIS SOFTWARE."#;

const APACHE_2_0_TEXT: &str = include_str!("../../LICENSE-APACHE");

/// Generates the root `THIRD_PARTY_NOTICES.md` file for an exported project.
///
/// Always includes the Inter font family copyright notice and SIL Open Font
/// License 1.1 text (embedded via `lumina-engine`'s `default-fonts` feature),
/// and appends Feather/Lucide and/or Google Material Icons license notices
/// whenever bundled `lucide_*` or `material_*` SVG icons are exported.
pub(crate) fn render_third_party_notices(assets: &[(String, Vec<u8>)]) -> String {
    let has_lucide = assets
        .iter()
        .any(|(rel, _)| rel.starts_with("assets/icons/lucide_"));
    let has_material = assets
        .iter()
        .any(|(rel, _)| rel.starts_with("assets/icons/material_"));

    let mut out = String::from(
        "# Third-Party Notices\n\n\
         This project was exported by Lumina Builder and embeds third-party open-source\n\
         assets in its compiled binaries and/or `assets/` directory. Retain this file\n\
         when redistributing source or compiled binaries (native executables, app\n\
         bundles, or WebAssembly builds).\n\n\
         ---\n\n\
         ## 1. Inter Font Family (SIL Open Font License 1.1)\n\n\
         By default, `lumina-ui` enables `lumina-engine`'s `default-fonts` feature,\n\
         which embeds the **Inter** font family (`Inter-Regular.woff2`,\n\
         `Inter-Medium.woff2`, `Inter-SemiBold.woff2`, `Inter-Bold.woff2`) into\n\
         compiled binaries via `include_bytes!`. Applications distributing compiled\n\
         binaries with `default-fonts` enabled must include Inter's copyright notice\n\
         and the SIL Open Font License 1.1 text below alongside their distribution\n\
         (or disable `default-fonts` and supply their own fonts).\n\n\
         ```text\n",
    );
    out.push_str(INTER_OFL_1_1_TEXT);
    out.push_str("\n```\n");

    let mut next_section = 2usize;

    if has_lucide {
        out.push_str(&format!(
            "\n---\n\n\
             ## {next_section}. Bundled `lucide_*.svg` Icons (Feather MIT / Lucide ISC)\n\n\
             The `assets/icons/lucide_*.svg` icons exported into this project are derived\n\
             from **Feather Icons** (MIT License) and **Lucide Icons** (ISC License).\n\n\
             ### Feather Icons (MIT License)\n\n\
             ```text\n"
        ));
        out.push_str(FEATHER_MIT_NOTICE);
        out.push_str("\n```\n\n### Lucide Icons (ISC License)\n\n```text\n");
        out.push_str(LUCIDE_ISC_NOTICE);
        out.push_str("\n```\n");
        next_section += 1;
    }

    if has_material {
        out.push_str(&format!(
            "\n---\n\n\
             ## {next_section}. Bundled `material_*.svg` Icons (Google Material Icons — Apache-2.0)\n\n\
             The `assets/icons/material_*.svg` icons exported into this project are\n\
             sourced from **Google Material Icons** (<https://github.com/google/material-design-icons>),\n\
             licensed under the **Apache License, Version 2.0**:\n\n\
             > Copyright Google LLC\n\
             >\n\
             > Licensed under the Apache License, Version 2.0 (the \"License\"); you may not\n\
             > use these files except in compliance with the License. You may obtain a copy\n\
             > of the License at <http://www.apache.org/licenses/LICENSE-2.0>.\n\n\
             ```text\n"
        ));
        out.push_str(APACHE_2_0_TEXT.trim_end());
        out.push_str("\n```\n");
    }

    out
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    #[test]
    fn no_bundled_icons_emits_inter_sil_ofl_only() {
        let assets = vec![
            ("assets/hero.png".to_string(), vec![1, 2, 3]),
            ("assets/icons/custom_app_logo.svg".to_string(), vec![4, 5]),
        ];
        for text in [
            render_third_party_notices(&[]),
            render_third_party_notices(&assets),
        ] {
            assert!(text.contains("## 1. Inter Font Family (SIL Open Font License 1.1)"));
            assert!(text.contains(
                "Copyright (c) 2016 The Inter Project Authors (https://github.com/rsms/inter)"
            ));
            assert!(text.contains("SIL OPEN FONT LICENSE Version 1.1 - 26 February 2007"));
            assert!(!text.contains("Feather Icons"));
            assert!(!text.contains("Lucide Icons"));
            assert!(!text.contains("Google Material Icons"));
        }
    }

    #[test]
    fn lucide_only_includes_inter_feather_and_lucide_without_material() {
        let assets = vec![("assets/icons/lucide_save.svg".to_string(), vec![1])];
        let text = render_third_party_notices(&assets);
        assert!(text.contains("## 1. Inter Font Family (SIL Open Font License 1.1)"));
        assert!(text.contains("SIL OPEN FONT LICENSE Version 1.1 - 26 February 2007"));
        assert!(text.contains("## 2. Bundled `lucide_*.svg` Icons (Feather MIT / Lucide ISC)"));
        assert!(text.contains("Feather Icons (MIT License)"));
        assert!(text.contains("Copyright (c) 2013-2017 Cole Bemis"));
        assert!(text.contains("Lucide Icons (ISC License)"));
        assert!(text.contains("Lucide Contributors 2022"));
        assert!(!text.contains("Google Material Icons"));
    }

    #[test]
    fn material_only_includes_inter_and_google_apache_without_lucide() {
        let assets = vec![("assets/icons/material_home.svg".to_string(), vec![1])];
        let text = render_third_party_notices(&assets);
        assert!(text.contains("## 1. Inter Font Family (SIL Open Font License 1.1)"));
        assert!(text.contains("SIL OPEN FONT LICENSE Version 1.1 - 26 February 2007"));
        assert!(text.contains("## 2. Bundled `material_*.svg` Icons (Google Material Icons"));
        assert!(text.contains("Google Material Icons"));
        assert!(text.contains("Copyright Google LLC"));
        assert!(text.contains("Apache License"));
        assert!(text.contains("Version 2.0, January 2004"));
        assert!(!text.contains("Feather Icons"));
        assert!(!text.contains("Lucide Icons"));
    }

    #[test]
    fn combined_export_includes_inter_and_both_icon_sets() {
        let assets = vec![
            ("assets/icons/lucide_save.svg".to_string(), vec![1]),
            ("assets/icons/material_home.svg".to_string(), vec![2]),
        ];
        let text = render_third_party_notices(&assets);
        assert!(text.contains("## 1. Inter Font Family (SIL Open Font License 1.1)"));
        assert!(text.contains("SIL OPEN FONT LICENSE Version 1.1 - 26 February 2007"));
        assert!(text.contains("## 2. Bundled `lucide_*.svg` Icons (Feather MIT / Lucide ISC)"));
        assert!(text.contains("## 3. Bundled `material_*.svg` Icons (Google Material Icons"));
        assert!(text.contains("Feather Icons (MIT License)"));
        assert!(text.contains("Lucide Icons (ISC License)"));
        assert!(text.contains("Google Material Icons"));
        assert!(text.contains("Version 2.0, January 2004"));
    }
}
