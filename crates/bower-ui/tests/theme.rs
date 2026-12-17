// The theme test reads the view tree, so it needs the file system. The ban
// covers the crate source, not this test (design section 2).
#![allow(clippy::disallowed_methods)]

use std::path::{Path, PathBuf};

use bower_config::theme::KNOWN_SURFACES;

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

/// Every view source below the crate source, without `colour.rs`, `surface.rs`,
/// and test files.
fn view_sources() -> Vec<(PathBuf, String)> {
    sources(Path::new(SRC))
        .into_iter()
        .filter(|path| name_of(path) != "colour.rs")
        .filter(|path| name_of(path) != "surface.rs")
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

/// True when one argument is only a numeric literal.
fn is_numeric_literal(text: &str) -> bool {
    let text = text.trim();
    !text.is_empty()
        && has_number_literal(text)
        && text
            .chars()
            .all(|c| c.is_ascii_digit() || matches!(c, '.' | '_' | '+' | '-' | ' '))
}

/// The inner text of `name(...)` when the whole argument is one call.
fn wrapped_argument<'a>(arg: &'a str, name: &str) -> Option<&'a str> {
    let text = arg.trim();
    let prefix = format!("{name}(");
    let inner = text.strip_prefix(&prefix)?.strip_suffix(')')?;
    Some(inner)
}

/// True when one argument holds a fixed style value.
///
/// A bare number, a `px(<number>)` value, or a `relative(<number>)` share is
/// a local literal. A variable, arithmetic, or a helper call is allowed.
fn literal_value_argument(arg: &str) -> bool {
    let text = arg.trim();
    if text.is_empty() {
        return false;
    }
    if is_numeric_literal(text) {
        return true;
    }
    if let Some(inner) = wrapped_argument(text, "px") {
        return has_number_literal(inner);
    }
    if let Some(inner) = wrapped_argument(text, "relative") {
        return is_numeric_literal(inner);
    }
    false
}

/// True when one argument holds a string literal.
fn has_string_literal(text: &str) -> bool {
    text.contains('"')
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

/// The argument text of each free `name(` call in one source.
fn free_call_arguments<'a>(code: &'a str, name: &str) -> Vec<&'a str> {
    let needle = format!("{name}(");
    let bytes = code.as_bytes();
    let mut out = Vec::new();
    let mut cursor = 0usize;
    while let Some(found) = code[cursor..].find(&needle) {
        let at = cursor + found;
        let before = at.checked_sub(1).and_then(|i| bytes.get(i)).copied();
        if before.is_some_and(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'.') {
            cursor = at + needle.len();
            continue;
        }
        let open = at + needle.len() - 1;
        let Some(close) = closing_paren(code, open) else {
            cursor = open + 1;
            continue;
        };
        out.push(&code[open + 1..close]);
        cursor = close + 1;
    }
    out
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

/// The local colour constructor calls of one source.
fn local_colour_calls(code: &str) -> Vec<String> {
    let mut out = Vec::new();
    for name in ["rgb", "rgba", "hsla", "white", "black", "transparent_black"] {
        for arg in free_call_arguments(code, name) {
            out.push(format!("{name}({arg})"));
        }
    }
    out
}

/// The font calls that hold a string or numeric literal.
fn literal_font_calls(code: &str) -> Vec<String> {
    let mut out = Vec::new();
    for name in ["font", "font_family", "font_weight"] {
        for arg in call_arguments(code, name) {
            if has_string_literal(arg) || has_number_literal(arg) {
                out.push(format!(".{name}({arg})"));
            }
        }
    }
    out
}

/// The calls with a literal argument in one method list.
fn literal_calls(code: &str, names: &[&str]) -> Vec<String> {
    let mut out = Vec::new();
    for name in names {
        for arg in call_arguments(code, name) {
            if literal_value_argument(arg) || has_string_literal(arg) {
                out.push(format!(".{name}({arg})"));
            }
        }
    }
    out
}

/// The size calls that hold a literal size.
fn literal_size_calls(code: &str) -> Vec<String> {
    literal_calls(
        code,
        &[
            "w",
            "h",
            "min_w",
            "min_h",
            "max_w",
            "max_h",
            "size",
            "text_size",
            "line_height",
        ],
    )
}

/// The styled spacing calls that hold a literal value.
fn literal_spacing_calls(code: &str) -> Vec<String> {
    literal_calls(
        code,
        &[
            "p", "px", "py", "pt", "pb", "pl", "pr", "m", "mx", "my", "mt", "mb", "ml", "mr",
            "gap", "gap_x", "gap_y",
        ],
    )
}

/// The caret calls that hold a literal value.
fn literal_caret_calls(code: &str) -> Vec<String> {
    literal_calls(
        code,
        &[
            "caret",
            "caret_color",
            "caret_width",
            "caret_height",
            "caret_size",
            "caret_style",
        ],
    )
}

/// The separator calls that hold a literal value.
fn literal_separator_calls(code: &str) -> Vec<String> {
    literal_calls(
        code,
        &[
            "separator",
            "separator_color",
            "separator_width",
            "separator_height",
            "separator_size",
            "separator_margin",
            "separator_margin_x",
            "separator_margin_y",
        ],
    )
}

/// The local style violations of one view source.
fn view_violations(code: &str) -> Vec<String> {
    let mut out = Vec::new();
    for literal in hex_literals(code) {
        out.push(format!("hex colour literal {literal}"));
    }
    for call in local_colour_calls(code) {
        out.push(format!("local colour call {call}"));
    }
    for call in literal_font_calls(code) {
        out.push(format!("local font literal {call}"));
    }
    for call in literal_size_calls(code) {
        out.push(format!("local size literal {call}"));
    }
    for call in literal_spacing_calls(code) {
        out.push(format!("local spacing literal {call}"));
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
    for call in literal_caret_calls(code) {
        out.push(format!("local caret literal {call}"));
    }
    for call in literal_separator_calls(code) {
        out.push(format!("local separator literal {call}"));
    }
    out
}

/// Split one argument list on its top-level commas.
fn split_arguments(text: &str) -> Vec<&str> {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut depth = 0usize;
    let mut start = 0usize;
    let mut i = 0usize;
    while i < bytes.len() {
        match bytes[i] {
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
            b'(' | b'[' | b'{' => {
                depth += 1;
                i += 1;
            }
            b')' | b']' | b'}' => {
                depth = depth.saturating_sub(1);
                i += 1;
            }
            b',' if depth == 0 => {
                out.push(text[start..i].trim());
                start = i + 1;
                i += 1;
            }
            _ => i += 1,
        }
    }
    let tail = text[start..].trim();
    if !tail.is_empty() {
        out.push(tail);
    }
    out
}

/// The value of one string literal argument.
fn string_literal_value(text: &str) -> Option<String> {
    let inner = text.trim().strip_prefix('"')?.strip_suffix('"')?;
    if inner.contains('"') || inner.contains('\\') {
        return None;
    }
    Some(inner.to_string())
}

/// The literal surface names each `surface::resolve` call in one source reads.
fn resolved_surfaces(code: &str) -> Vec<String> {
    let needle = "surface::resolve";
    let bytes = code.as_bytes();
    let mut out = Vec::new();
    let mut cursor = 0usize;
    while let Some(found) = code[cursor..].find(needle) {
        let at = cursor + found;
        let mut open = at + needle.len();
        while bytes.get(open).is_some_and(|b| b.is_ascii_whitespace()) {
            open += 1;
        }
        if bytes.get(open) != Some(&b'(') {
            cursor = at + needle.len();
            continue;
        }
        let Some(close) = closing_paren(code, open) else {
            cursor = open;
            continue;
        };
        let args = split_arguments(&code[open + 1..close]);
        if let Some(name) = args.get(1).and_then(|arg| string_literal_value(arg)) {
            out.push(name);
        }
        cursor = close + 1;
    }
    out
}

/// The draw site of each known surface, from the surface map.
const SURFACE_DRAW_SITES: &[(&str, &str)] = &[
    ("window", "root/render.rs"),
    ("sidebar", "sidebar.rs"),
    ("pane", "pane.rs"),
    ("pane_empty", "root/render.rs"),
    ("pane_header", "root/render.rs"),
    ("prompt", "root/render.rs"),
    ("tabbar", "tabbar.rs"),
    ("status", "status.rs"),
    ("notices", "notification.rs"),
    ("hint", "root/overlay.rs"),
    ("palette", "root/overlay.rs"),
    ("favorite_files", "root/overlay.rs"),
    ("tasks", "tasks.rs"),
    ("history", "root/overlay.rs"),
    ("properties", "root/overlay.rs"),
    ("checksum", "root/overlay.rs"),
    ("menu", "root/overlay.rs"),
    ("input", "root/overlay.rs"),
    ("input_field", "root/overlay.rs"),
    ("search_bar", "root/overlay.rs"),
    ("search_field", "root/overlay.rs"),
    ("search_modal", "root/overlay.rs"),
    ("drag", "root/drag.rs"),
    ("picker_window", "picker/view.rs"),
    ("picker_path", "picker/view.rs"),
    ("picker_places", "picker/view.rs"),
    ("picker_entries", "picker/view.rs"),
    ("picker_filter", "picker/view.rs"),
    ("picker_choices", "picker/view.rs"),
    ("picker_save", "picker/view.rs"),
    ("picker_new_folder", "picker/view.rs"),
    ("picker_dialog", "picker/view.rs"),
    ("picker_messages", "picker/view.rs"),
];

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
fn views_hold_no_local_style_literal() {
    let mut failures = Vec::new();
    for (path, code) in view_sources() {
        for violation in view_violations(&code) {
            failures.push(format!("{}: {violation}", path.display()));
        }
    }
    assert!(
        failures.is_empty(),
        "view source holds local style values:\n{}",
        failures.join("\n")
    );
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
    assert!(views.iter().all(|(path, _)| name_of(path) != "surface.rs"));
    assert!(views.iter().all(|(path, _)| !is_test_only(path)));
}

#[test]
fn every_surface_name_resolves_at_a_draw_site() {
    let views: Vec<(String, Vec<String>)> = view_sources()
        .into_iter()
        .map(|(path, code)| {
            (
                path.to_string_lossy().replace('\\', "/"),
                resolved_surfaces(&code),
            )
        })
        .collect();
    for (path, names) in &views {
        for name in names {
            assert!(
                KNOWN_SURFACES.contains(&name.as_str()),
                "{path} resolves an unknown surface name: {name}"
            );
        }
    }
    let site_names: Vec<&str> = SURFACE_DRAW_SITES.iter().map(|(name, _)| *name).collect();
    assert_eq!(
        site_names, KNOWN_SURFACES,
        "the draw-site table covers all 33 known surfaces"
    );
    for &(name, site) in SURFACE_DRAW_SITES {
        let found = views.iter().any(|(path, names)| {
            path.ends_with(site) && names.iter().any(|resolved| resolved == name)
        });
        assert!(
            found,
            "{name} must resolve through surface::resolve at {site}"
        );
    }
}

#[test]
fn overlay_panel_resolves_radius_and_shadow() {
    let path = Path::new(SRC).join("root/overlay.rs");
    let code = view_code(&read(&path));
    let panel = function_body(&code, "panel").expect("root/overlay.rs holds fn panel");
    assert!(
        panel.contains("named_panel("),
        "the panel must delegate to named_panel"
    );
    let named = function_body(&code, "named_panel").expect("root/overlay.rs holds fn named_panel");
    assert!(
        named.contains("surface::resolve("),
        "named_panel must resolve its named surface"
    );
    let element =
        function_body(&code, "panel_element").expect("root/overlay.rs holds fn panel_element");
    assert!(
        element.contains(".rounded(style.radius)"),
        "the panel must apply the resolved radius"
    );
    assert!(
        element.contains(".shadow(style.shadow.boxes.clone())"),
        "the panel must apply the resolved shadow"
    );
    assert!(
        !code.contains("colour::radius("),
        "the overlay must not read a local radius helper"
    );
    assert!(
        !code.contains("colour::shadow("),
        "the overlay must not read a local shadow helper"
    );
}

#[test]
fn the_scan_allows_the_resolver_colour_helper_and_helper_calls() {
    let source = r##"
fn clean_view(theme: &Theme) -> Div {
    let surface = surface::resolve(theme, "pane");
    let accent = colour::token(theme, "palette", "accent");
    let row = row_height(&surface);
    div()
        .bg(surface.bg)
        .text_color(accent)
        .text_size(px(surface.font.size))
        .w(px(row))
        .px(surface.shape.padding_x)
        .gap(surface.shape.item_gap)
        .border(surface.border.width)
        .border_color(surface.border.color)
        .rounded(surface.radius)
        .shadow(surface.shadow.boxes.clone())
        .opacity(surface.opacity)
        .border_l(surface.border.focus_width)
}
"##;
    let violations = view_violations(&view_code(source));
    assert!(
        violations.is_empty(),
        "the scan rejected an allowed helper call: {violations:?}"
    );
}

#[test]
fn the_scan_skips_layout_offsets_and_flex_alignment() {
    let source = r##"
fn layout_view(width: f32) -> Div {
    div()
        .flex()
        .flex_row()
        .items_center()
        .justify_center()
        .top(px(0.0))
        .left(px(0.0))
        .right(px(8.0))
        .bottom(px(12.0))
        .position(point(px(20.0), px(24.0)))
        .w(relative(width / 100.0))
}
"##;
    let violations = view_violations(&view_code(source));
    assert!(
        violations.is_empty(),
        "the scan rejected a layout offset or flex alignment: {violations:?}"
    );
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
    // Colour literals.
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
    assert_eq!(local_colour_calls("let c = rgb(0x001b1b1f);").len(), 1);
    assert_eq!(local_colour_calls("let c = rgba(0x001b1b1f);").len(), 1);
    assert!(local_colour_calls("let c = colour::token(theme, \"row\", \"name\");").is_empty());

    // Font literals.
    assert_eq!(literal_font_calls(".font_family(\"monospace\")").len(), 1);
    assert_eq!(
        literal_font_calls(".font_weight(FontWeight(600.0))").len(),
        1
    );
    assert!(literal_font_calls(".font_family(family.clone())").is_empty());
    assert!(literal_font_calls(".font_weight(FontWeight(weight))").is_empty());

    // Size literals.
    assert_eq!(literal_size_calls(".text_size(px(12.0))").len(), 1);
    assert_eq!(literal_size_calls(".line_height(px(16.0))").len(), 1);
    assert_eq!(literal_size_calls(".w(px(10.0))").len(), 1);
    assert_eq!(literal_size_calls(".h(px(18.0))").len(), 1);
    assert_eq!(literal_size_calls(".min_w(px(0.0))").len(), 1);
    assert_eq!(literal_size_calls(".min_h(px(0.0))").len(), 1);
    assert_eq!(literal_size_calls(".w(relative(0.5))").len(), 1);
    assert!(literal_size_calls(".text_size(px(style.font.size))").is_empty());
    assert!(literal_size_calls(".w(style.shape.icon_width)").is_empty());
    assert!(literal_size_calls(".h(px(row_height(surface)))").is_empty());
    assert!(literal_size_calls(".w(relative(style.shape.width_share))").is_empty());
    assert!(literal_size_calls(".w(relative(width / 100.0))").is_empty());

    // Styled spacing literals.
    assert_eq!(literal_spacing_calls(".px(px(8.0))").len(), 1);
    assert_eq!(literal_spacing_calls(".pt(px(8.0))").len(), 1);
    assert_eq!(literal_spacing_calls(".gap(px(4.0))").len(), 1);
    assert_eq!(literal_spacing_calls(".mx(4.0)").len(), 1);
    assert!(literal_spacing_calls(".px(style.shape.padding_x)").is_empty());
    assert!(literal_spacing_calls(".gap(style.shape.gap)").is_empty());
    assert!(literal_spacing_calls(".mx(style.separator.margin_x)").is_empty());

    // Border, radius, and shadow literals.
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

    // Caret literals.
    assert_eq!(literal_caret_calls(".caret_width(px(2.0))").len(), 1);
    assert_eq!(literal_caret_calls(".caret_color(\"red\")").len(), 1);
    assert!(literal_caret_calls(".caret_width(style.caret.width)").is_empty());
    let caret_box = "fn caret_mark(style: &ResolvedSurface) -> Div { div().w(px(2.0)).h(px(16.0)).bg(transparent_black()) }";
    let caret_violations = view_violations(caret_box);
    assert!(
        caret_violations
            .iter()
            .any(|item| item.contains(".w(px(2.0))"))
    );
    assert!(
        caret_violations
            .iter()
            .any(|item| item.contains("transparent_black"))
    );

    // Separator literals.
    assert_eq!(
        literal_separator_calls(".separator_height(px(1.0))").len(),
        1
    );
    assert_eq!(
        literal_separator_calls(".separator_color(\"red\")").len(),
        1
    );
    assert!(literal_separator_calls(".separator_height(style.separator.height)").is_empty());
    let separator_box = "fn menu_separator() -> Div { div().h(px(1.0)).mx(px(4.0)).my(px(2.0)).bg(transparent_black()) }";
    let separator_violations = view_violations(separator_box);
    assert!(
        separator_violations
            .iter()
            .any(|item| item.contains(".h(px(1.0))"))
    );
    assert!(
        separator_violations
            .iter()
            .any(|item| item.contains(".mx(px(4.0))"))
    );

    // Every style literal class is caught end to end.
    for (label, snippet) in [
        ("colour", "let c = rgb(0x001b1b1f);"),
        ("font", ".font_family(\"monospace\")"),
        ("size", ".text_size(px(12.0))"),
        ("styled spacing", ".pt(px(8.0))"),
        ("border", ".border(px(1.0))"),
        ("radius", ".rounded(px(4.0))"),
        (
            "shadow",
            ".shadow(vec![BoxShadow::new(px(0.0), px(0.0), rgba(0).into())])",
        ),
        ("caret", ".caret_width(px(2.0))"),
        ("separator", ".separator_height(px(1.0))"),
    ] {
        assert!(
            !view_violations(snippet).is_empty(),
            "the scan missed a {label} literal: {snippet}"
        );
    }
}

#[test]
fn the_scan_skips_test_modules_and_comments() {
    let source = r##"
// The comment names "#fff", .rounded(px(1.0)), rgb(0), .font_family("Iosevka"),
// and .pt(px(8.0)).
fn clean_view(theme: &Theme) -> Rgba {
    colour::token(theme, "row", "name")
}
#[cfg(test)]
mod tests {
    fn local() {
        let _ = transparent_black();
        let _ = "#b34141";
        let _ = rgb(0x001b1b1f);
        let _ = div().font_family("monospace").pt(px(8.0));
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
