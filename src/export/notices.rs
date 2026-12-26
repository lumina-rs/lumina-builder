//! Third-party license notice generation for bundled icons copied into an
//! exported project's `assets/icons/` directory.

/// Relative path of the generated icon attribution file inside an exported crate.
pub const ICON_NOTICES_REL_PATH: &str = "assets/icons/THIRD_PARTY_NOTICES.txt";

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

/// Generates `assets/icons/THIRD_PARTY_NOTICES.txt` when exported `assets`
/// include bundled `lucide_*` or `material_*` SVG icons. Returns `None` when
/// no bundled third-party icon sets are present (for example, projects with
/// no icons or only user-supplied custom SVGs).
pub(crate) fn render_bundled_icon_notices(assets: &[(String, Vec<u8>)]) -> Option<String> {
    let has_lucide = assets
        .iter()
        .any(|(rel, _)| rel.starts_with("assets/icons/lucide_"));
    let has_material = assets
        .iter()
        .any(|(rel, _)| rel.starts_with("assets/icons/material_"));

    if !has_lucide && !has_material {
        return None;
    }

    let mut out = String::from(
        "Third-Party Icon Notices\n\
         ========================\n\n\
         This directory contains SVG icons exported by Lumina Builder from the\n\
         following open-source icon sets. Retain this file when redistributing\n\
         these assets or binaries that embed them.\n",
    );

    if has_lucide {
        out.push_str(
            "\n----------------------------------------------------------------------\n\
             Bundled `lucide_*.svg` Icons (Feather MIT / Lucide ISC)\n\
             ----------------------------------------------------------------------\n\n",
        );
        out.push_str(FEATHER_MIT_NOTICE);
        out.push_str("\n\n");
        out.push_str(LUCIDE_ISC_NOTICE);
        out.push('\n');
    }

    if has_material {
        out.push_str(
            "\n----------------------------------------------------------------------\n\
             Bundled `material_*.svg` Icons (Google Material Icons — Apache-2.0)\n\
             ----------------------------------------------------------------------\n\n\
             Google Material Icons\n\
             https://github.com/google/material-design-icons\n\n\
             Copyright Google LLC\n\n\
             Licensed under the Apache License, Version 2.0 (the \"License\");\n\
             you may not use these files except in compliance with the License.\n\
             You may obtain a copy of the License at:\n\n\
                 http://www.apache.org/licenses/LICENSE-2.0\n\n",
        );
        out.push_str(APACHE_2_0_TEXT.trim_end());
        out.push('\n');
    }

    Some(out)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    #[test]
    fn returns_none_when_no_bundled_icons_exported() {
        let assets = vec![
            ("assets/hero.png".to_string(), vec![1, 2, 3]),
            ("assets/icons/custom_app_logo.svg".to_string(), vec![4, 5]),
        ];
        assert!(render_bundled_icon_notices(&[]).is_none());
        assert!(render_bundled_icon_notices(&assets).is_none());
    }

    #[test]
    fn lucide_only_includes_feather_and_lucide_without_material() {
        let assets = vec![("assets/icons/lucide_save.svg".to_string(), vec![1])];
        let text = render_bundled_icon_notices(&assets).expect("lucide notice expected");
        assert!(text.contains("Feather Icons (MIT License)"));
        assert!(text.contains("Copyright (c) 2013-2017 Cole Bemis"));
        assert!(text.contains("Lucide Icons (ISC License)"));
        assert!(text.contains("Lucide Contributors 2022"));
        assert!(!text.contains("Google Material Icons"));
    }

    #[test]
    fn material_only_includes_google_apache_without_lucide() {
        let assets = vec![("assets/icons/material_home.svg".to_string(), vec![1])];
        let text = render_bundled_icon_notices(&assets).expect("material notice expected");
        assert!(text.contains("Google Material Icons"));
        assert!(text.contains("Copyright Google LLC"));
        assert!(text.contains("Apache License"));
        assert!(text.contains("Version 2.0, January 2004"));
        assert!(!text.contains("Feather Icons"));
        assert!(!text.contains("Lucide Icons"));
    }

    #[test]
    fn combined_export_includes_both_icon_sets() {
        let assets = vec![
            ("assets/icons/lucide_save.svg".to_string(), vec![1]),
            ("assets/icons/material_home.svg".to_string(), vec![2]),
        ];
        let text = render_bundled_icon_notices(&assets).expect("combined notices expected");
        assert!(text.contains("Feather Icons (MIT License)"));
        assert!(text.contains("Lucide Icons (ISC License)"));
        assert!(text.contains("Google Material Icons"));
        assert!(text.contains("Version 2.0, January 2004"));
    }
}
