//! Mechanical copy-hygiene guardrail for `docs/reference/DESIGN_SYSTEM.md`
//! (*Ergonomics, Copy & Safety Rules*).
//!
//! Scans user-facing UI string literals in `src/` (`label`, `button`, `alert`,
//! `confirm_dialog`, `alert_dialog`, `input_dialog`, `disclosure_group*`,
//! `checkbox`, `toggle`, `icon_button`, `empty_state`, `menu_item`,
//! `select_option`, `tab`, `section_header`, `dialog_shell`, `Tooltip::new`,
//! `.tooltip(...)`, `tooltip(_, text)`, `tipped(_, text)`, `toasts.*`,
//! `show_*_toast`, `*_with_tip`, `.subtitle(...)`, `.placeholder(...)`,
//! `.detail(...)`, `.confirm_label(...)`, `.cancel_label(...)`, `.ok_label(...)`,
//! `.description(...)`, `.label(...)`, `.title(...)`, `.header(...)`,
//! `push_issue`) and fails if any literal leaks Markdown backticks, raw Rust
//! `{:?}` debug formatting, banned developer/code jargon (`AppBuilder::`,
//! `LSUIElement`, `toggle_color_scheme`, `src/ui.rs`, `src/main.rs`, `.lumina`,
//! `Responder Chain`, `BCP-47`, `z-order`, `UTF-16`, `Polarity`, `i18n`,
//! `Fork`, `pole`, `a11y`, `slots::`, `tnum`, `enum variant`), raw ASCII/Unicode
//! fallback glyphs (`->`, `▶`, `✕`, `⚠`, `●`, `☰`, `⇄`, `⋮⋮`, `….`, `◇`,
//! `🔗`, `+ ` button prefixes, raw `×` close labels), or hardcoded shortcut
//! strings (`⌘`, `Ctrl+`, `Alt+`, `Shift+`, `⇧`) outside `shortcuts.rs` /
//! `keybindings.rs` / `#[cfg(test)]`.
//!
//! Add `// copy-hygiene: allow` on the same line for an intentional exception.

#![cfg(not(target_arch = "wasm32"))]

use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
enum TokenKind {
    Ident,
    Str,
    Punct,
}

#[derive(Debug, Clone)]
struct Token {
    kind: TokenKind,
    text: String,
    line: usize,
}

#[derive(Debug, PartialEq, Eq)]
struct Violation {
    file: String,
    line: usize,
    call: String,
    rule: &'static str,
    literal: String,
}

fn unescape_rust_string(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let n = bytes.len();
    let mut out = String::with_capacity(n);
    let mut i = 0usize;
    while i < n {
        if bytes[i] != b'\\' {
            let ch = raw[i..].chars().next().unwrap_or('\0');
            out.push(ch);
            i += ch.len_utf8();
            continue;
        }
        i += 1;
        if i >= n {
            out.push('\\');
            break;
        }
        match bytes[i] {
            b'\\' => {
                out.push('\\');
                i += 1;
            }
            b'"' => {
                out.push('"');
                i += 1;
            }
            b'\'' => {
                out.push('\'');
                i += 1;
            }
            b'n' => {
                out.push('\n');
                i += 1;
            }
            b'r' => {
                out.push('\r');
                i += 1;
            }
            b't' => {
                out.push('\t');
                i += 1;
            }
            b'0' => {
                out.push('\0');
                i += 1;
            }
            b'\n' => {
                i += 1;
                while i < n && (bytes[i] == b' ' || bytes[i] == b'\t') {
                    i += 1;
                }
            }
            b'x' if i + 2 < n => {
                if let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3])
                    && let Ok(val) = u8::from_str_radix(hex, 16)
                {
                    out.push(val as char);
                    i += 3;
                } else {
                    out.push('\\');
                    out.push('x');
                    i += 1;
                }
            }
            b'u' if i + 1 < n && bytes[i + 1] == b'{' => {
                let mut j = i + 2;
                let mut hex = String::new();
                while j < n && bytes[j] != b'}' {
                    if bytes[j] != b'_' {
                        hex.push(bytes[j] as char);
                    }
                    j += 1;
                }
                if j < n
                    && bytes[j] == b'}'
                    && !hex.is_empty()
                    && hex.len() <= 6
                    && let Ok(code) = u32::from_str_radix(&hex, 16)
                    && let Some(ch) = char::from_u32(code)
                {
                    out.push(ch);
                    i = j + 1;
                } else {
                    out.push('\\');
                    out.push('u');
                    i += 1;
                }
            }
            other => {
                out.push('\\');
                out.push(other as char);
                i += 1;
            }
        }
    }
    out
}

fn tokenize(src: &str) -> Vec<Token> {
    let bytes = src.as_bytes();
    let n = bytes.len();
    let mut i = 0usize;
    let mut line = 1usize;
    let mut out = Vec::new();

    while i < n {
        let b = bytes[i];
        if b == b'\n' {
            line += 1;
            i += 1;
            continue;
        }
        if b.is_ascii_whitespace() {
            i += 1;
            continue;
        }

        // Line comment
        if b == b'/' && i + 1 < n && bytes[i + 1] == b'/' {
            while i < n && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }

        // Nested block comment
        if b == b'/' && i + 1 < n && bytes[i + 1] == b'*' {
            let mut depth = 1usize;
            i += 2;
            while i < n && depth > 0 {
                if bytes[i] == b'\n' {
                    line += 1;
                    i += 1;
                } else if bytes[i] == b'/' && i + 1 < n && bytes[i + 1] == b'*' {
                    depth += 1;
                    i += 2;
                } else if bytes[i] == b'*' && i + 1 < n && bytes[i + 1] == b'/' {
                    depth -= 1;
                    i += 2;
                } else {
                    i += 1;
                }
            }
            continue;
        }

        // Raw string literal: r"...", r#"..."#, br"...", br#"..."#
        let raw_prefix = if b == b'r' {
            Some(1usize)
        } else if b == b'b' && i + 1 < n && bytes[i + 1] == b'r' {
            Some(2usize)
        } else {
            None
        };
        if let Some(prefix_len) = raw_prefix {
            let mut j = i + prefix_len;
            let mut hashes = 0usize;
            while j < n && bytes[j] == b'#' {
                hashes += 1;
                j += 1;
            }
            if j < n && bytes[j] == b'"' {
                let start_line = line;
                j += 1;
                let content_start = j;
                let mut end = n;
                while j < n {
                    if bytes[j] == b'\n' {
                        line += 1;
                    }
                    if bytes[j] == b'"' {
                        let mut h = 0usize;
                        while h < hashes && j + 1 + h < n && bytes[j + 1 + h] == b'#' {
                            h += 1;
                        }
                        if h == hashes {
                            end = j;
                            j += 1 + hashes;
                            break;
                        }
                    }
                    j += 1;
                }
                let content = &src[content_start..end];
                out.push(Token {
                    kind: TokenKind::Str,
                    text: content.to_owned(),
                    line: start_line,
                });
                i = j;
                continue;
            }
        }

        // Regular or byte string literal
        if b == b'"' || (b == b'b' && i + 1 < n && bytes[i + 1] == b'"') {
            let start_line = line;
            i += if b == b'b' { 2 } else { 1 };
            let content_start = i;
            let mut content_end = n;
            while i < n {
                if bytes[i] == b'\\' {
                    if i + 1 < n {
                        if bytes[i + 1] == b'\n' {
                            line += 1;
                        }
                        i += 2;
                        continue;
                    }
                } else if bytes[i] == b'"' {
                    content_end = i;
                    i += 1;
                    break;
                } else if bytes[i] == b'\n' {
                    line += 1;
                }
                i += 1;
            }
            out.push(Token {
                kind: TokenKind::Str,
                text: unescape_rust_string(&src[content_start..content_end]),
                line: start_line,
            });
            continue;
        }

        // Char literal vs lifetime
        if b == b'\'' {
            if i + 2 < n && bytes[i + 1] == b'\\' {
                let mut j = i + 2;
                while j < n && bytes[j] != b'\'' && bytes[j] != b'\n' {
                    j += 1;
                }
                if j < n && bytes[j] == b'\'' {
                    i = j + 1;
                    continue;
                }
            } else if let Some(ch) = src[i + 1..].chars().next() {
                let after = i + 1 + ch.len_utf8();
                if after < n && bytes[after] == b'\'' {
                    i = after + 1;
                    continue;
                }
            }
            out.push(Token {
                kind: TokenKind::Punct,
                text: "'".to_owned(),
                line,
            });
            i += 1;
            continue;
        }

        // Identifier
        if b.is_ascii_alphabetic() || b == b'_' {
            let start = i;
            i += 1;
            while i < n && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            out.push(Token {
                kind: TokenKind::Ident,
                text: src[start..i].to_owned(),
                line,
            });
            continue;
        }

        // Punctuation / numbers (UTF-8 safe advance)
        let ch_len = src[i..].chars().next().map_or(1, char::len_utf8);
        out.push(Token {
            kind: TokenKind::Punct,
            text: src[i..i + ch_len].to_owned(),
            line,
        });
        i += ch_len;
    }

    out
}

fn contains_word(haystack: &str, needle: &str, case_insensitive: bool) -> bool {
    let h_bytes: Vec<char> = if case_insensitive {
        haystack.to_lowercase().chars().collect()
    } else {
        haystack.chars().collect()
    };
    let n_bytes: Vec<char> = if case_insensitive {
        needle.to_lowercase().chars().collect()
    } else {
        needle.chars().collect()
    };
    if n_bytes.is_empty() || n_bytes.len() > h_bytes.len() {
        return false;
    }
    let is_word = |c: char| c.is_alphanumeric() || c == '_';
    for start in 0..=h_bytes.len() - n_bytes.len() {
        if h_bytes[start..start + n_bytes.len()] == n_bytes[..] {
            let left_ok = start == 0 || !is_word(h_bytes[start - 1]);
            let right_ok =
                start + n_bytes.len() == h_bytes.len() || !is_word(h_bytes[start + n_bytes.len()]);
            if left_ok && right_ok {
                return true;
            }
        }
    }
    false
}

fn contains_debug_format_specifier(lit: &str) -> bool {
    let bytes = lit.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'{' {
            if i + 1 < bytes.len() && bytes[i + 1] == b'{' {
                i += 2;
                continue;
            }
            let start = i + 1;
            if let Some(rel_end) = lit[start..].find('}') {
                let spec = &lit[start..start + rel_end];
                if let Some(colon) = spec.find(':')
                    && spec[colon + 1..].contains('?')
                {
                    return true;
                }
                i = start + rel_end + 1;
                continue;
            }
        }
        i += 1;
    }
    false
}

fn check_literal(
    file: &str,
    line: usize,
    call: &str,
    _is_tooltip: bool,
    lit: &str,
    violations: &mut Vec<Violation>,
) {
    let mut push = |rule: &'static str| {
        violations.push(Violation {
            file: file.to_owned(),
            line,
            call: call.to_owned(),
            rule,
            literal: lit.to_owned(),
        });
    };

    let lower = lit.to_ascii_lowercase();

    if lit.contains('`') {
        push("literal Markdown backtick in UI text");
    }
    if contains_debug_format_specifier(lit) {
        push("raw Rust Debug `{:?}` formatter in UI text");
    }
    if contains_word(lit, "i18n", true) {
        push("developer abbreviation `i18n` in UI text (use plain language)");
    }
    if lower.contains("bcp-47") || lower.contains("bcp 47") {
        push("RFC jargon `BCP-47` in UI text (use `language code`)");
    }
    if contains_word(lit, "fork", true)
        || contains_word(lit, "forked", true)
        || contains_word(lit, "auto-forks", true)
    {
        push("Git jargon `Fork` in UI text (use `Customize in Project`)");
    }
    if contains_word(lit, "pole", true) {
        push("internal term `pole` in UI text (use `Light mode` / `Dark mode`)");
    }
    if contains_word(lit, "polarity", true) {
        push("internal term `Polarity` in UI text (use `Appearance` / `Tone`)");
    }
    if contains_word(lit, "a11y", true) {
        push("developer abbreviation `a11y` in UI text (spell out `Accessibility`)");
    }
    if lit.contains("AppBuilder::") {
        push("internal Rust API `AppBuilder::` in UI text");
    }
    if lower.contains("lsuielement") {
        push("internal macOS key `LSUIElement` in UI text");
    }
    if lit.contains("toggle_color_scheme") {
        push("internal Rust identifier `toggle_color_scheme` in UI text");
    }
    if lit.contains("src/ui.rs") || lit.contains("src/main.rs") {
        push("internal file path `src/ui.rs` / `src/main.rs` in UI text");
    }
    if lower.contains(".lumina") {
        push("raw file extension `.lumina` in UI text (use `project file` / `trace capture`)");
    }
    if lower.contains("responder chain") {
        push("internal jargon `Responder Chain` in UI text");
    }
    if lower.contains("z-order") {
        push("internal layout jargon `z-order` in UI text");
    }
    if lower.contains("utf-16") {
        push("encoding jargon `UTF-16` in UI text");
    }
    if lower.contains("enum variant") {
        push("internal Rust jargon `enum variant` in UI text");
    }
    if lit.contains("slots::") {
        push("internal Rust path `slots::` in UI text");
    }
    if lit.contains("nav.back()") {
        push("internal Rust call `nav.back()` in UI text");
    }
    if contains_word(lit, "tnum", true) {
        push("OpenType tag `tnum` in UI text (use `Tabular Numbers`)");
    }
    if lit.contains("min_width") || lit.contains("min_height") || lit.contains("max_width") {
        push("internal style field name (`min_width`/`min_height`/`max_width`) in UI text");
    }
    if lit.contains("->") {
        push("raw ASCII arrow `->` in UI text");
    }
    if lit.contains('\u{25B6}') {
        push("raw Unicode triangle `▶` in UI text (use vector SVG icon)");
    }
    if lit.contains('\u{2715}') {
        push("raw Unicode cross `✕` in UI text (use vector SVG icon)");
    }
    if lit.contains('\u{26A0}') {
        push("raw Unicode warning `⚠` in UI text (use vector SVG icon)");
    }
    if lit.contains('\u{25CF}') {
        push("raw Unicode bullet `●` in UI text (use vector view/icon)");
    }
    if lit.contains('\u{2630}') {
        push("raw Unicode menu glyph `☰` in UI text (use vector SVG icon)");
    }
    if lit.contains('\u{21C4}') {
        push("raw Unicode arrows `⇄` in UI text (use vector SVG icon)");
    }
    if lit.contains("\u{22EE}\u{22EE}") {
        push("raw Unicode grip `⋮⋮` in UI text (use vector SVG icon)");
    }
    if lit.contains("\u{2026}.") || lit.contains("....") {
        push("malformed punctuation `….` in UI text");
    }
    if lit.contains('\u{25C7}') {
        push("raw Unicode diamond `◇` in UI text (use vector SVG icon)");
    }
    if lit.contains('\u{1F517}') {
        push("emoji link `🔗` in UI text (use vector SVG icon)");
    }
    if matches!(call, "button" | "menu_item") && lit.starts_with("+ ") {
        push("raw `+ ` prefix on button/menu label (use `.icon(WidgetIcons::builtin().plus)`)");
    }
    if lit == "\u{00D7}"
        || lit.ends_with(" \u{00D7}")
        || (matches!(call, "button" | "menu_item") && lit.ends_with('\u{00D7}'))
    {
        push("raw `×` close label in UI text (use vector close SVG icon)");
    }

    let skip_shortcut_check = file.ends_with("shortcuts.rs") || file.ends_with("keybindings.rs");
    if !skip_shortcut_check
        && (lit.contains('⌘')
            || lit.contains("Ctrl+")
            || lit.contains("Alt+")
            || lit.contains("Shift+")
            || lit.contains('⇧'))
    {
        push("hardcoded shortcut string in UI text (use `ActionRegistry` / `Shortcut::display`)");
    }
}

/// Returns the zero-based argument indices that carry user-visible copy for a
/// UI widget/diagnostic call, plus whether the call is a tooltip.
fn ui_text_arg_spec(tokens: &[Token], idx: usize) -> Option<(&'static [usize], bool)> {
    const ARG0: &[usize] = &[0];
    const ARG1: &[usize] = &[1];
    const ARG0_1: &[usize] = &[0, 1];
    const LINT_ARGS: &[usize] = &[7, 8];

    let name = tokens[idx].text.as_str();
    let is_method =
        idx > 0 && tokens[idx - 1].kind == TokenKind::Punct && tokens[idx - 1].text == ".";
    if idx > 0 && tokens[idx - 1].kind == TokenKind::Ident && tokens[idx - 1].text == "fn" {
        return None;
    }
    // `Tooltip::new("...")`
    if name == "new"
        && idx >= 3
        && tokens[idx - 1].text == ":"
        && tokens[idx - 2].text == ":"
        && tokens[idx - 3].kind == TokenKind::Ident
        && tokens[idx - 3].text == "Tooltip"
    {
        return Some((ARG0, true));
    }
    // `toasts.{info,success,warning,error}("...")`
    if is_method
        && matches!(name, "info" | "success" | "warning" | "error")
        && idx >= 2
        && tokens[idx - 2].kind == TokenKind::Ident
        && tokens[idx - 2].text == "toasts"
    {
        return Some((ARG0, false));
    }
    match (name, is_method) {
        (
            "label"
            | "button"
            | "badge"
            | "alert"
            | "section_header"
            | "dialog_shell"
            | "disclosure_group"
            | "disclosure_group_controlled"
            | "empty_state"
            | "menu_item"
            | "menu_bar_item"
            | "select_option"
            | "select_items_with_state"
            | "tab"
            | "tabs"
            | "segmented_control"
            | "segmented_control_controlled"
            | "segmented_control_static"
            | "show_error_toast"
            | "show_info_toast"
            | "show_warning_toast"
            | "show_success_toast",
            false,
        ) => Some((ARG0, false)),
        ("confirm_dialog" | "alert_dialog" | "input_dialog", false) => Some((ARG0_1, false)),
        ("checkbox" | "toggle" | "switch" | "icon_button", false) => Some((ARG1, false)),
        (
            "subtitle" | "placeholder" | "detail" | "confirm_label" | "cancel_label" | "ok_label"
            | "description" | "label" | "title" | "header",
            true,
        ) => Some((ARG0, false)),
        ("tooltip", true) => Some((ARG0, true)),
        ("tooltip" | "tipped", false) => Some((ARG1, true)),
        ("toggle_row_with_tip" | "slider_num_row_with_tip" | "select_row_with_tip", false) => {
            Some((ARG0_1, true))
        }
        ("push_issue", false) => Some((LINT_ARGS, false)),
        _ => None,
    }
}

fn scan_source(file_label: &str, src: &str) -> Vec<Violation> {
    let code = strip_cfg_test_items(src);
    let lines: Vec<&str> = code.lines().collect();
    let tokens = tokenize(&code);
    let mut violations = Vec::new();

    for idx in 0..tokens.len() {
        if tokens[idx].kind != TokenKind::Ident {
            continue;
        }
        if idx + 1 >= tokens.len()
            || tokens[idx + 1].kind != TokenKind::Punct
            || tokens[idx + 1].text != "("
        {
            continue;
        }
        let Some((target_args, is_tooltip)) = ui_text_arg_spec(&tokens, idx) else {
            continue;
        };

        let call_name = tokens[idx].text.as_str();
        let mut paren_depth = 1usize;
        let mut nest_depth = 0usize;
        let mut arg_idx = 0usize;
        let mut j = idx + 2;

        while j < tokens.len() && paren_depth > 0 {
            let tok = &tokens[j];
            if tok.kind == TokenKind::Punct {
                match tok.text.as_str() {
                    "(" => paren_depth += 1,
                    ")" => paren_depth -= 1,
                    "{" | "[" => nest_depth += 1,
                    "}" | "]" => nest_depth = nest_depth.saturating_sub(1),
                    "," if paren_depth == 1 && nest_depth == 0 => arg_idx += 1,
                    _ => {}
                }
            } else if tok.kind == TokenKind::Str && target_args.contains(&arg_idx) {
                let allowed = lines
                    .get(tok.line.saturating_sub(1))
                    .is_some_and(|l| l.contains("copy-hygiene: allow"));
                if !allowed {
                    check_literal(
                        file_label,
                        tok.line,
                        call_name,
                        is_tooltip,
                        &tok.text,
                        &mut violations,
                    );
                }
            }
            j += 1;
        }
    }

    violations
}

fn collect_rs_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_rs_files(&path, out);
        } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
            let file_name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
            // Skip pure unit-test modules and sample project data (canvas demo widgets).
            if file_name == "tests.rs"
                || file_name == "sample.rs"
                || file_name == "test_harness_e2e.rs"
            {
                continue;
            }
            out.push(path);
        }
    }
}

#[test]
fn builder_ui_copy_follows_design_system_hygiene() {
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let src_dir = manifest_dir.join("src");
    let mut files = Vec::new();
    collect_rs_files(&src_dir, &mut files);
    files.sort();
    assert!(
        !files.is_empty(),
        "expected source files under {}",
        src_dir.display()
    );

    let mut all_violations = Vec::new();
    for path in files {
        let rel = path
            .strip_prefix(manifest_dir)
            .unwrap_or(&path)
            .display()
            .to_string();
        let src = fs::read_to_string(&path)
            .unwrap_or_else(|e| panic!("failed to read {}: {e}", path.display()));
        all_violations.extend(scan_source(&rel, &src));
    }

    if !all_violations.is_empty() {
        let mut msg = String::from(
            "UI copy-hygiene violations found (see docs/reference/DESIGN_SYSTEM.md — Ergonomics, Copy & Safety Rules):\n",
        );
        for v in &all_violations {
            msg.push_str(&format!(
                "  {}:{} [{}] {}: {:?}\n",
                v.file, v.line, v.call, v.rule, v.literal
            ));
        }
        panic!("{msg}");
    }
}

#[test]
fn catches_backticks_jargon_debug_fmt_and_hardcoded_shortcuts() {
    let bad = r#"
fn view() {
    let _ = label("Use `key = value` syntax");
    let _ = button("i18n");
    let _ = button("Fork");
    let _ = label("Dark pole");
    let _ = label(format!("Error: {err:?}"));
    let _ = icon_btn.tooltip("Save (⌘S)");
    let _ = tooltip(icon_btn, "Extract to i18n:<key>");
    let _ = dialog_shell("i18n Settings", body).subtitle("Manage `foo`");
    let _ = Tooltip::new("Save (Alt+S)");
    let _ = input.placeholder("i18n:welcome");
    toasts.warning("Invalid BCP-47 tag");
    push_issue(p, out, r, s, c, t, k, "Error in `en-US`", "Unresolved i18n key", None);
}
"#;
    let found = scan_source("sample.rs", bad);
    assert_eq!(found.len(), 14, "unexpected violations: {found:#?}");
}

#[test]
fn allows_plain_copy_comments_and_explicit_allow_marker() {
    let ok = r#"
fn view() {
    // label("i18n") and button("Fork") in comments are ignored
    let _ = label("Localization & Translations");
    let _ = button("Import .ftl…");
    let _ = label("Use `key = value`"); // copy-hygiene: allow
    let _ = dialog_shell("Preferences", label("Light mode"));
    let _ = emit_code("label(\"i18n\")");
}
"#;
    let found = scan_source("sample.rs", ok);
    assert!(found.is_empty(), "expected no violations, got: {found:#?}");
}

#[test]
fn catches_expanded_jargon_glyphs_and_hardcoded_shortcuts() {
    let bad = r#"
fn view() {
    let _ = label("Uses AppBuilder::transparent");
    let _ = checkbox(false, "Background app (LSUIElement)");
    let _ = label("Calls toggle_color_scheme()");
    let _ = label("Edits src/ui.rs and src/main.rs");
    let _ = label("Saved to .lumina file");
    let _ = label("Responder Chain scratchpad");
    let _ = label("Higher z-order");
    let _ = label("Offset UTF-16");
    let _ = label("Surface Polarity");
    let _ = button("+ Screen");
    let _ = button("×");
    let _ = label("▶ Preview");
    let _ = label("✕ 0 · ⚠ 1 · ● Live");
    let _ = label("☰ · ⇄ · ⋮⋮ · ….");
    let _ = label("File -> Recover");
    let _ = label("Press Shift+G");
    let _ = label("Press Ctrl+S");
}
"#;
    let found = scan_source("ui_view.rs", bad);
    assert!(
        found.len() >= 17,
        "expected violations for all expanded rules, got {}: {found:#?}",
        found.len()
    );
}

#[test]
fn catches_unicode_and_hex_escaped_glyphs_and_shortcuts() {
    let bad = concat!(
        "fn view() {\n",
        "    let _ = label(\"SR \\u{26A0}\");\n",
        "    let _ = label(\"Save (\\u{2318}D)\");\n",
        "    let _ = button(\"\\u{2715}\");\n",
        "    let _ = label(\"Use \\x60key\\x60 here\");\n",
        "}\n",
    );
    let found = scan_source("escaped_ui.rs", bad);
    assert_eq!(
        found.len(),
        4,
        "expected 4 violations for escaped glyphs/shortcuts/backticks, got {}: {found:#?}",
        found.len()
    );
}

#[test]
fn cfg_test_in_comment_does_not_truncate_production_scan() {
    let src = r#"
// Note: #[cfg(test)] is stripped only when it annotates an actual test item.
fn view() {
    let _ = badge("i18n");
    let _ = switch(false, "Fork");
}
#[cfg(test)]
mod tests {
    fn helper() {
        let _ = label("i18n inside tests is ignored");
    }
}
"#;
    let found = scan_source("comment_before_prod.rs", src);
    assert_eq!(
        found.len(),
        2,
        "expected violations after comment mentioning #[cfg(test)], got {found:#?}"
    );
}

fn strip_cfg_test_items(src: &str) -> String {
    let bytes = src.as_bytes();
    let n = bytes.len();
    let mut out = String::with_capacity(n);
    let mut i = 0usize;

    let blank_span = |buf: &mut String, slice: &str| {
        for ch in slice.chars() {
            buf.push(if ch == '\n' { '\n' } else { ' ' });
        }
    };

    let skip_string_or_comment = |pos: usize| -> Option<usize> {
        if pos >= n {
            return None;
        }
        let b = bytes[pos];
        if b == b'/' && pos + 1 < n && bytes[pos + 1] == b'/' {
            let mut j = pos + 2;
            while j < n && bytes[j] != b'\n' {
                j += 1;
            }
            return Some(j);
        }
        if b == b'/' && pos + 1 < n && bytes[pos + 1] == b'*' {
            let mut depth = 1usize;
            let mut j = pos + 2;
            while j < n && depth > 0 {
                if bytes[j] == b'/' && j + 1 < n && bytes[j + 1] == b'*' {
                    depth += 1;
                    j += 2;
                } else if bytes[j] == b'*' && j + 1 < n && bytes[j + 1] == b'/' {
                    depth -= 1;
                    j += 2;
                } else {
                    j += 1;
                }
            }
            return Some(j);
        }
        let raw_prefix = if b == b'r' {
            Some(1usize)
        } else if b == b'b' && pos + 1 < n && bytes[pos + 1] == b'r' {
            Some(2usize)
        } else {
            None
        };
        if let Some(plen) = raw_prefix {
            let mut j = pos + plen;
            let mut hashes = 0usize;
            while j < n && bytes[j] == b'#' {
                hashes += 1;
                j += 1;
            }
            if j < n && bytes[j] == b'"' {
                j += 1;
                while j < n {
                    if bytes[j] == b'"' {
                        let mut h = 0usize;
                        while h < hashes && j + 1 + h < n && bytes[j + 1 + h] == b'#' {
                            h += 1;
                        }
                        if h == hashes {
                            return Some(j + 1 + hashes);
                        }
                    }
                    j += 1;
                }
                return Some(n);
            }
        }
        if b == b'"' || (b == b'b' && pos + 1 < n && bytes[pos + 1] == b'"') {
            let mut j = pos + if b == b'b' { 2 } else { 1 };
            while j < n {
                if bytes[j] == b'\\' {
                    j += 2;
                } else if bytes[j] == b'"' {
                    return Some(j + 1);
                } else {
                    j += 1;
                }
            }
            return Some(n);
        }
        None
    };

    while i < n {
        if let Some(next_i) = skip_string_or_comment(i) {
            out.push_str(&src[i..next_i]);
            i = next_i;
            continue;
        }
        if src[i..].starts_with("#[cfg(test)]") || src[i..].starts_with("#[cfg(all(test") {
            let item_start = i;
            let mut j = i;
            // Consume stacked attributes before the item body.
            loop {
                while j < n && bytes[j].is_ascii_whitespace() {
                    j += 1;
                }
                if j + 1 < n && bytes[j] == b'#' && bytes[j + 1] == b'[' {
                    let mut adepth = 1usize;
                    j += 2;
                    while j < n && adepth > 0 {
                        if let Some(nx) = skip_string_or_comment(j) {
                            j = nx;
                            continue;
                        }
                        match bytes[j] {
                            b'[' => adepth += 1,
                            b']' => adepth -= 1,
                            _ => {}
                        }
                        j += 1;
                    }
                    continue;
                }
                break;
            }
            // Skip until `;` at brace depth 0 (e.g. `mod tests;`) or matching `}` of `{ ... }`.
            let mut bdepth = 0usize;
            while j < n {
                if let Some(nx) = skip_string_or_comment(j) {
                    j = nx;
                    continue;
                }
                match bytes[j] {
                    b'{' => {
                        bdepth += 1;
                        j += 1;
                    }
                    b'}' => {
                        bdepth = bdepth.saturating_sub(1);
                        j += 1;
                        if bdepth == 0 {
                            break;
                        }
                    }
                    b';' if bdepth == 0 => {
                        j += 1;
                        break;
                    }
                    _ => j += 1,
                }
            }
            blank_span(&mut out, &src[item_start..j]);
            i = j;
            continue;
        }
        let ch = src[i..].chars().next().unwrap_or('\0');
        out.push(ch);
        i += ch.len_utf8();
    }

    out
}

fn scan_source_full_production(file_label: &str, src: &str) -> Vec<Violation> {
    scan_source(file_label, src)
}

#[test]
fn builder_ui_copy_full_file_and_expanded_widgets_hygiene() {
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let src_dir = manifest_dir.join("src");
    let mut files = Vec::new();
    collect_rs_files(&src_dir, &mut files);
    files.sort();

    let mut all_violations = Vec::new();
    for path in files {
        let rel = path
            .strip_prefix(manifest_dir)
            .unwrap_or(&path)
            .display()
            .to_string();
        let src = fs::read_to_string(&path)
            .unwrap_or_else(|e| panic!("failed to read {}: {e}", path.display()));
        all_violations.extend(scan_source_full_production(&rel, &src));
    }

    if !all_violations.is_empty() {
        let mut msg = String::from(
            "UI copy-hygiene violations found in production code after `#[cfg(test)]` items or in expanded widget builders:\n",
        );
        for v in &all_violations {
            msg.push_str(&format!(
                "  {}:{} [{}] {}: {:?}\n",
                v.file, v.line, v.call, v.rule, v.literal
            ));
        }
        panic!("{msg}");
    }
}
