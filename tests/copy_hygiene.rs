//! Mechanical copy-hygiene guardrail for `docs/reference/DESIGN_SYSTEM.md`
//! (*Ergonomics, Copy & Safety Rules*).
//!
//! Scans user-facing UI string literals in `src/` (`label`, `button`, `alert`,
//! `section_header`, `dialog_shell` title, `.tooltip(...)`, and `tooltip(_, text)`)
//! and fails if any literal leaks Markdown backticks, raw Rust `{:?}` debug
//! formatting, banned developer jargon (`i18n`, `Fork`, `pole`), or hardcoded
//! `"⌘"` / `"Alt+"` shortcuts in Builder chrome tooltips.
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
                text: src[content_start..content_end].to_owned(),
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
    is_tooltip: bool,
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

    if lit.contains('`') {
        push("literal Markdown backtick in UI text");
    }
    if contains_debug_format_specifier(lit) {
        push("raw Rust Debug `{:?}` formatter in UI text");
    }
    if contains_word(lit, "i18n", true) {
        push("developer abbreviation `i18n` in UI text (use plain language)");
    }
    if lit.to_ascii_lowercase().contains("bcp-47") || lit.to_ascii_lowercase().contains("bcp 47") {
        push("RFC jargon `BCP-47` in UI text (use `language code`)");
    }
    if contains_word(lit, "Fork", false) {
        push("Git jargon `Fork` in UI text (use `Customize in Project`)");
    }
    if contains_word(lit, "pole", true) {
        push("internal term `pole` in UI text (use `Light mode` / `Dark mode`)");
    }
    if is_tooltip && (lit.contains('⌘') || lit.contains("Alt+")) {
        push("hardcoded shortcut glyph in tooltip (use `ActionRegistry` / `keybindings`)");
    }
}

/// Returns the zero-based argument indices that carry user-visible copy for a
/// UI widget/diagnostic call, plus whether the call is a tooltip.
fn ui_text_arg_spec(tokens: &[Token], idx: usize) -> Option<(&'static [usize], bool)> {
    const ARG0: &[usize] = &[0];
    const ARG1: &[usize] = &[1];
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
        ("label" | "button" | "alert" | "section_header" | "dialog_shell", false) => {
            Some((ARG0, false))
        }
        ("subtitle" | "placeholder", true) => Some((ARG0, false)),
        ("tooltip", true) => Some((ARG0, true)),
        ("tooltip", false) => Some((ARG1, true)),
        ("push_issue", false) => Some((LINT_ARGS, false)),
        _ => None,
    }
}

fn scan_source(file_label: &str, src: &str) -> Vec<Violation> {
    // Exclude inline `#[cfg(test)]` modules at the bottom of source files.
    let code = match src.find("#[cfg(test)]") {
        Some(pos) => &src[..pos],
        None => src,
    };
    let lines: Vec<&str> = code.lines().collect();
    let tokens = tokenize(code);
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
            if file_name == "tests.rs" || file_name == "sample.rs" {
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
