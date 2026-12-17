// The theme test reads the view tree, so it needs the file system. The ban
// covers the crate source, not this test (design section 2).
#![allow(clippy::disallowed_methods)]

use std::path::{Path, PathBuf};

const SRC: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/src");

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap_or_default()
}

/// Every Rust source file below one directory.
fn sources(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(next) = stack.pop() {
        let Ok(rows) = std::fs::read_dir(&next) else {
            continue;
        };
        for row in rows.flatten() {
            let path = row.path();
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().is_some_and(|ext| ext == "rs") {
                out.push(path);
            }
        }
    }
    out.sort();
    out
}

/// The last part of one path, when it is text.
fn name_of(path: &Path) -> &str {
    path.file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("")
}

/// True for a file on a test-only path.
fn is_test_only(path: &Path) -> bool {
    let name = name_of(path);
    name == "tests.rs"
        || name == "test_support.rs"
        || path
            .components()
            .any(|part| part.as_os_str().to_str() == Some("tests"))
}

/// The end of a raw string literal that starts at `i`, when one starts there.
fn raw_string_end(source: &str, i: usize) -> Option<usize> {
    let bytes = source.as_bytes();
    if bytes.get(i) != Some(&b'r') {
        return None;
    }
    let mut j = i + 1;
    let mut hashes = 0usize;
    while bytes.get(j) == Some(&b'#') {
        hashes += 1;
        j += 1;
    }
    if bytes.get(j) != Some(&b'"') {
        return None;
    }
    j += 1;
    while j < bytes.len() {
        if bytes[j] == b'"' {
            let mut k = j + 1;
            let mut seen = 0usize;
            while seen < hashes && bytes.get(k) == Some(&b'#') {
                seen += 1;
                k += 1;
            }
            if seen == hashes {
                return Some(k);
            }
        }
        j += 1;
    }
    Some(bytes.len())
}

/// The end of a char literal that starts at `i`, when one starts there.
fn char_literal_end(source: &str, i: usize) -> Option<usize> {
    let bytes = source.as_bytes();
    if bytes.get(i) != Some(&b'\'') {
        return None;
    }
    if bytes.get(i + 1) == Some(&b'\\') {
        let mut j = i + 2;
        if j < bytes.len() {
            j += 1;
        }
        while j < bytes.len() && bytes[j] != b'\'' {
            j += 1;
        }
        return (j < bytes.len()).then_some(j + 1);
    }
    if bytes.get(i + 1).is_some() && bytes.get(i + 2) == Some(&b'\'') && bytes[i + 1] != b'\'' {
        return Some(i + 3);
    }
    None
}

/// The index of the `}` that matches the `{` at `open`.
fn matching_brace(source: &str, open: usize) -> Option<usize> {
    let bytes = source.as_bytes();
    let mut depth = 0usize;
    let mut i = open;
    while i < bytes.len() {
        match bytes[i] {
            b'/' if bytes.get(i + 1) == Some(&b'/') => {
                i += 2;
                while i < bytes.len() && bytes[i] != b'\n' {
                    i += 1;
                }
            }
            b'/' if bytes.get(i + 1) == Some(&b'*') => {
                let mut nest = 1usize;
                i += 2;
                while i < bytes.len() && nest > 0 {
                    if bytes[i] == b'/' && bytes.get(i + 1) == Some(&b'*') {
                        nest += 1;
                        i += 2;
                    } else if bytes[i] == b'*' && bytes.get(i + 1) == Some(&b'/') {
                        nest -= 1;
                        i += 2;
                    } else {
                        i += 1;
                    }
                }
            }
            b'\'' => {
                if let Some(end) = char_literal_end(source, i) {
                    i = end;
                } else {
                    i += 1;
                }
            }
            b'"' => {
                i += 1;
                while i < bytes.len() {
                    if bytes[i] == b'\\' {
                        i += 2;
                    } else if bytes[i] == b'"' {
                        i += 1;
                        break;
                    } else {
                        i += 1;
                    }
                }
            }
            b'r' => {
                if let Some(end) = raw_string_end(source, i) {
                    i = end;
                } else {
                    i += 1;
                }
            }
            b'{' => {
                depth += 1;
                i += 1;
            }
            b'}' => {
                depth = depth.checked_sub(1)?;
                i += 1;
                if depth == 0 {
                    return Some(i - 1);
                }
            }
            _ => i += 1,
        }
    }
    None
}

/// The source with comments changed to spaces, and line count kept.
fn strip_comments(source: &str) -> String {
    let bytes = source.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'/' && bytes.get(i + 1) == Some(&b'/') {
            while i < bytes.len() && bytes[i] != b'\n' {
                out.push(b' ');
                i += 1;
            }
        } else if bytes[i] == b'/' && bytes.get(i + 1) == Some(&b'*') {
            let mut depth = 1usize;
            out.extend_from_slice(b"  ");
            i += 2;
            while i < bytes.len() && depth > 0 {
                if bytes[i] == b'/' && bytes.get(i + 1) == Some(&b'*') {
                    depth += 1;
                    out.extend_from_slice(b"  ");
                    i += 2;
                } else if bytes[i] == b'*' && bytes.get(i + 1) == Some(&b'/') {
                    depth -= 1;
                    out.extend_from_slice(b"  ");
                    i += 2;
                } else {
                    if bytes[i] == b'\n' {
                        out.push(b'\n');
                    } else {
                        out.push(b' ');
                    }
                    i += 1;
                }
            }
        } else if bytes[i] == b'\'' {
            if let Some(end) = char_literal_end(source, i) {
                out.extend_from_slice(&bytes[i..end]);
                i = end;
            } else {
                out.push(bytes[i]);
                i += 1;
            }
        } else if bytes[i] == b'r' {
            if let Some(end) = raw_string_end(source, i) {
                out.extend_from_slice(&bytes[i..end]);
                i = end;
            } else {
                out.push(bytes[i]);
                i += 1;
            }
        } else if bytes[i] == b'"' {
            out.push(bytes[i]);
            i += 1;
            while i < bytes.len() {
                out.push(bytes[i]);
                if bytes[i] == b'\\' && i + 1 < bytes.len() {
                    i += 1;
                    out.push(bytes[i]);
                } else if bytes[i] == b'"' {
                    i += 1;
                    break;
                }
                i += 1;
            }
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).unwrap_or_default()
}

/// The end of a `#[cfg(test)] mod ...` item that starts after the attribute.
fn test_module_end(source: &str, after_attr: usize) -> Option<usize> {
    let rest = source[after_attr..].trim_start();
    let skipped = source[after_attr..].len() - rest.len();
    if !rest.starts_with("mod") {
        return None;
    }
    let start = after_attr + skipped;
    let next = source[start + 3..].chars().next()?;
    if !(next.is_whitespace() || next == '{') {
        return None;
    }
    let bytes = source.as_bytes();
    let mut i = start + 3;
    while i < bytes.len() {
        match bytes[i] {
            b'{' => return matching_brace(source, i).map(|close| close + 1),
            b';' => return Some(i + 1),
            b' ' | b'\t' | b'\r' | b'\n' => i += 1,
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'_' | b':' => i += 1,
            _ => return None,
        }
    }
    None
}

/// The source with `#[cfg(test)]` modules removed.
fn strip_test_modules(source: &str) -> String {
    let attr = "#[cfg(test)]";
    let mut out = String::with_capacity(source.len());
    let mut cursor = 0usize;
    while let Some(found) = source[cursor..].find(attr) {
        let at = cursor + found;
        out.push_str(&source[cursor..at]);
        let after = at + attr.len();
        if let Some(end) = test_module_end(source, after) {
            out.push('\n');
            cursor = end;
        } else {
            out.push_str(attr);
            cursor = after;
        }
    }
    out.push_str(&source[cursor..]);
    out
}

/// One view source with comments and test modules removed.
fn view_code(source: &str) -> String {
    strip_test_modules(&strip_comments(source))
}

/// Every view source below the crate source, without `colour.rs` and test
/// files.
fn view_sources() -> Vec<(PathBuf, String)> {
    sources(Path::new(SRC))
        .into_iter()
        .filter(|path| name_of(path) != "colour.rs")
        .filter(|path| !is_test_only(path))
        .map(|path| {
            let code = view_code(&read(&path));
            (path, code)
        })
        .collect()
}

/// True when one call argument holds a numeric literal.
fn has_number_literal(text: &str) -> bool {
    let bytes = text.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'"' {
            i += 1;
            while i < bytes.len() {
                if bytes[i] == b'\\' {
                    i += 2;
                } else if bytes[i] == b'"' {
                    i += 1;
                    break;
                } else {
                    i += 1;
                }
            }
        } else if bytes[i].is_ascii_digit() {
            return true;
        } else if bytes[i] == b'.' && bytes.get(i + 1).is_some_and(|b| b.is_ascii_digit()) {
            return true;
        } else {
            i += 1;
        }
    }
    false
}

/// The hex colour string literals of one source.
fn hex_literals(code: &str) -> Vec<String> {
    let bytes = code.as_bytes();
    let mut out = Vec::new();
    let mut i = 0usize;
    while i + 1 < bytes.len() {
        if bytes[i] == b'"' && bytes[i + 1] == b'#' {
            let start = i + 1;
            let mut end = start + 1;
            while end < bytes.len() && bytes[end].is_ascii_hexdigit() {
                end += 1;
            }
            let digits = end - (start + 1);
            if matches!(digits, 3 | 6 | 8) && bytes.get(end) == Some(&b'"') {
                out.push(code[i..=end].to_string());
            }
            i = end;
        } else {
            i += 1;
        }
    }
    out
}

/// True when one source names a local transparent black colour.
fn has_transparent_black(code: &str) -> bool {
    code.contains("transparent_black")
}

/// The index of the `)` that matches the `(` at `open`.
fn closing_paren(code: &str, open: usize) -> Option<usize> {
    let bytes = code.as_bytes();
    let mut depth = 0usize;
    let mut i = open;
    while i < bytes.len() {
        match bytes[i] {
            b'(' => depth += 1,
            b')' => {
                depth = depth.checked_sub(1)?;
                if depth == 0 {
                    return Some(i);
                }
            }
            _ => {}
        }
        i += 1;
    }
    None
}

/// The argument text of each `.name(` call in one source.
fn call_arguments<'a>(code: &'a str, name: &str) -> Vec<&'a str> {
    let needle = format!(".{name}");
    let bytes = code.as_bytes();
    let mut out = Vec::new();
    let mut cursor = 0usize;
    while let Some(found) = code[cursor..].find(&needle) {
        let at = cursor + found;
        let after = at + needle.len();
        if bytes.get(after) != Some(&b'(') {
            cursor = after;
            continue;
        }
        let Some(close) = closing_paren(code, after) else {
            cursor = after;
            continue;
        };
        out.push(&code[after + 1..close]);
        cursor = close + 1;
    }
    out
}

/// The argument text of each border width call in one source.
fn border_arguments(code: &str) -> Vec<&str> {
    let bytes = code.as_bytes();
    let mut out = Vec::new();
    let mut i = 0usize;
    while i + 7 <= bytes.len() {
        if &bytes[i..i + 7] == b".border" {
            let mut j = i + 7;
            if bytes.get(j) == Some(&b'_') {
                j += 1;
                if bytes
                    .get(j)
                    .copied()
                    .is_some_and(|b| matches!(b, b'l' | b'r' | b't' | b'b' | b'x' | b'y'))
                {
                    j += 1;
                } else {
                    i += 1;
                    continue;
                }
            }
            if bytes.get(j) == Some(&b'(')
                && let Some(close) = closing_paren(code, j)
            {
                out.push(&code[j + 1..close]);
                i = close + 1;
                continue;
            }
        }
        i += 1;
    }
    out
}

/// The border width calls that hold a fixed numeric value.
fn fixed_border_widths(code: &str) -> Vec<String> {
    border_arguments(code)
        .into_iter()
        .filter(|arg| has_number_literal(arg))
        .map(str::to_string)
        .collect()
}

/// The `.rounded` calls that hold a direct pixel value or a literal number.
fn literal_radius_calls(code: &str) -> Vec<String> {
    call_arguments(code, "rounded")
        .into_iter()
        .filter(|arg| arg.trim_start().starts_with("px(") || has_number_literal(arg))
        .map(str::to_string)
        .collect()
}

/// The `.shadow` calls that hold a literal shadow value.
fn literal_shadow_calls(code: &str) -> Vec<String> {
    call_arguments(code, "shadow")
        .into_iter()
        .filter(|arg| {
            arg.contains("BoxShadow")
                || arg.contains("vec!")
                || arg.contains("px(")
                || has_number_literal(arg)
        })
        .map(str::to_string)
        .collect()
}

/// The local colour and shape violations of one view source.
fn view_violations(code: &str) -> Vec<String> {
    let mut out = Vec::new();
    for literal in hex_literals(code) {
        out.push(format!("hex colour literal {literal}"));
    }
    if has_transparent_black(code) {
        out.push("transparent_black call".to_string());
    }
    for arg in fixed_border_widths(code) {
        out.push(format!("fixed border width {arg}"));
    }
    for arg in literal_radius_calls(code) {
        out.push(format!(".rounded({arg})"));
    }
    for arg in literal_shadow_calls(code) {
        out.push(format!(".shadow({arg})"));
    }
    out
}

/// The body text of the first `fn name` in one source.
fn function_body<'a>(code: &'a str, name: &str) -> Option<&'a str> {
    let needle = format!("fn {name}");
    let bytes = code.as_bytes();
    let mut cursor = 0usize;
    while let Some(found) = code[cursor..].find(&needle) {
        let at = cursor + found;
        let after = at + needle.len();
        if bytes
            .get(after)
            .is_some_and(|b| b.is_ascii_alphanumeric() || *b == b'_')
        {
            cursor = after;
            continue;
        }
        let rest = &code[after..];
        let brace = rest.find('{');
        let semi = rest.find(';');
        match (brace, semi) {
            (Some(open), Some(semi)) if semi < open => {
                cursor = after + semi + 1;
            }
            (Some(open), _) => {
                let open = after + open;
                let close = matching_brace(code, open)?;
                return Some(&code[open + 1..close]);
            }
            (None, _) => return None,
        }
    }
    None
}

#[test]
fn views_hold_no_local_colour_or_shape_literal() {
    for (path, code) in view_sources() {
        let violations = view_violations(&code);
        assert!(
            violations.is_empty(),
            "{} holds local colour or shape values: {violations:?}",
            path.display()
        );
    }
}

#[test]
fn the_scan_reaches_the_view_files() {
    let views = view_sources();
    assert!(!views.is_empty(), "the scan found no view source");
    assert!(views.iter().any(|(path, _)| path.ends_with("shell.rs")));
    assert!(
        views
            .iter()
            .any(|(path, _)| path.ends_with("root/overlay.rs"))
    );
    assert!(
        views
            .iter()
            .any(|(path, _)| path.ends_with("picker/view.rs"))
    );
    assert!(views.iter().all(|(path, _)| name_of(path) != "colour.rs"));
    assert!(views.iter().all(|(path, _)| !is_test_only(path)));
}

#[test]
fn overlay_panel_uses_radius_and_shadow_helpers() {
    let path = Path::new(SRC).join("root/overlay.rs");
    let code = view_code(&read(&path));
    let body = function_body(&code, "panel").expect("root/overlay.rs holds fn panel");
    assert!(
        body.contains("colour::radius("),
        "the panel must call colour::radius"
    );
    assert!(
        body.contains("\"panel\""),
        "the panel must read the panel radius token"
    );
    assert!(
        body.contains("colour::shadow("),
        "the panel must call colour::shadow"
    );
    assert!(
        body.contains(".rounded("),
        "the panel must apply the radius"
    );
    assert!(body.contains(".shadow("), "the panel must apply the shadow");
}

#[test]
fn picker_uses_token_helper_and_holds_no_hex_parser() {
    let picker: Vec<(PathBuf, String)> = view_sources()
        .into_iter()
        .filter(|(path, _)| {
            path.components()
                .any(|part| part.as_os_str().to_str() == Some("picker"))
        })
        .collect();
    assert!(!picker.is_empty(), "the scan found no picker source");
    let text = picker
        .iter()
        .map(|(_, code)| code.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        text.contains("token(") && (text.contains("colour::token") || text.contains("colour::{")),
        "the picker must call the shared colour::token helper"
    );
    for marker in [
        "fn hex",
        "from_str_radix",
        "is_ascii_hexdigit",
        "strip_prefix('#')",
        "strip_prefix(\"#\")",
    ] {
        assert!(
            !text.contains(marker),
            "the picker holds a hex parser marker: {marker}"
        );
    }
}

#[test]
fn the_scan_catches_planted_violations() {
    assert_eq!(
        hex_literals("let c = \"#e8e6e3\";"),
        vec!["\"#e8e6e3\"".to_string()]
    );
    assert_eq!(hex_literals("let c = \"#fff\";").len(), 1);
    assert_eq!(hex_literals("let c = \"#11223344\";").len(), 1);
    assert!(hex_literals("let c = \"#1234\";").is_empty());
    assert!(
        view_violations("let c = transparent_black();")
            .iter()
            .any(|item| item.contains("transparent_black"))
    );
    assert_eq!(fixed_border_widths(".border(px(1.0))").len(), 1);
    assert_eq!(fixed_border_widths(".border_l(px(2.0))").len(), 1);
    assert!(fixed_border_widths(".border(px(self.theme.border.width))").is_empty());
    assert_eq!(literal_radius_calls(".rounded(px(4.0))").len(), 1);
    assert!(literal_radius_calls(".rounded(radius(&theme, \"row\"))").is_empty());
    assert_eq!(
        literal_shadow_calls(".shadow(vec![BoxShadow::new(px(0.0), px(0.0), rgba(0).into())])")
            .len(),
        1
    );
    assert!(literal_shadow_calls(".shadow(colour::shadow(&self.theme))").is_empty());
}

#[test]
fn the_scan_skips_test_modules_and_comments() {
    let source = r##"
// The comment names "#fff" and .rounded(px(1.0)).
fn clean_view(theme: &Theme) -> Rgba {
    colour::token(theme, "row", "name")
}
#[cfg(test)]
mod tests {
    fn local() {
        let _ = transparent_black();
        let _ = "#b34141";
    }
}
"##;
    let code = view_code(source);
    assert!(
        view_violations(&code).is_empty(),
        "the scan found a test-only or comment value: {:?}",
        view_violations(&code)
    );
    let bad = "fn view() { let _ = hex(\"#b34141\"); }";
    assert!(!view_violations(bad).is_empty());
    let test_fn = "#[cfg(test)]\nfn helper() { let _ = \"#b34141\"; }";
    assert!(!view_violations(&view_code(test_fn)).is_empty());
}
