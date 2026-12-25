//! URI helpers shared by the crates.
//!
//! The helpers hold no file system call.

use std::path::{Path, PathBuf};

#[cfg(unix)]
use std::os::unix::ffi::OsStringExt;

use crate::location::{Location, Scheme};

/// The uppercase hex characters of one byte value (R-226, R-227).
const HEX: &[u8; 16] = b"0123456789ABCDEF";

/// Encode one path as the path part of a URI (R-226, R-227).
///
/// A byte of the RFC 3986 unreserved set and the `/` byte stays. Every other
/// byte gives one uppercase `%XX` group.
pub fn percent_encode_path(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len());
    for &byte in bytes {
        if is_unreserved(byte) || byte == b'/' {
            out.push(byte as char);
        } else {
            out.push('%');
            out.push(HEX[usize::from(byte >> 4)] as char);
            out.push(HEX[usize::from(byte & 0x0f)] as char);
        }
    }
    out
}

/// The `file://` URI of one local location (R-226, R-227).
///
/// A location of another scheme gives `None`. A local location gives
/// `file:///path`, with the path bytes from [`percent_encode_path`].
pub fn file_uri(at: &Location) -> Option<String> {
    if at.scheme != Scheme::Local {
        return None;
    }
    let mut uri = String::from("file://");
    uri.push_str(&percent_encode_path(&path_bytes(&at.path)));
    Some(uri)
}

/// Decode one `file://` URI into a local path (R-4, R-6).
///
/// The authority is empty or `localhost`. A non-`file://` text and a URI with
/// another host give `Ok(None)`. A missing leading `/` and a bad `%XX` escape
/// give `Err`. On Unix, a decoded byte keeps its raw value in the path.
pub fn parse_file_uri(text: &str) -> std::result::Result<Option<PathBuf>, String> {
    let Some(rest) = text.strip_prefix("file://") else {
        return Ok(None);
    };
    let (authority, path) = split_authority(rest);
    if !authority.is_empty() && authority != "localhost" {
        return Ok(None);
    }
    if !path.starts_with('/') {
        return Err(format!("the file URI has no absolute path: {text}"));
    }
    let bytes = percent_decode(path)
        .ok_or_else(|| format!("the file URI holds a bad percent escape: {text}"))?;
    Ok(Some(path_from_bytes(bytes)))
}

/// Split the authority and the path of one URI after `file://`.
///
/// `rest` of `/home/a` gives an empty authority and `/home/a`. A value of
/// `localhost/home/a` gives `localhost` and `/home/a`.
fn split_authority(rest: &str) -> (&str, &str) {
    match rest.find('/') {
        Some(index) => (&rest[..index], &rest[index..]),
        None => (rest, ""),
    }
}

/// Build one path from a decoded byte list.
fn path_from_bytes(bytes: Vec<u8>) -> PathBuf {
    #[cfg(unix)]
    {
        PathBuf::from(std::ffi::OsString::from_vec(bytes))
    }
    #[cfg(not(unix))]
    {
        PathBuf::from(String::from_utf8_lossy(&bytes).into_owned())
    }
}

/// True for a byte of the unreserved set of RFC 3986.
fn is_unreserved(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~')
}

/// The bytes of one path. A byte of a non-UTF-8 name keeps its value on Unix.
fn path_bytes(path: &Path) -> Vec<u8> {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        path.as_os_str().as_bytes().to_vec()
    }
    #[cfg(not(unix))]
    {
        path.to_string_lossy().into_owned().into_bytes()
    }
}

/// The bytes of one percent-encoded text (R-111).
///
/// A `%XX` pair gives one byte. A `%` without two hex digits gives `None`.
pub fn percent_decode(text: &str) -> Option<Vec<u8>> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            let high = hex_value(*bytes.get(index + 1)?)?;
            let low = hex_value(*bytes.get(index + 2)?)?;
            out.push(high * 16 + low);
            index += 3;
        } else {
            out.push(bytes[index]);
            index += 1;
        }
    }
    Some(out)
}

/// The value of one hex digit.
fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_percent_pair_gives_one_byte() {
        assert_eq!(percent_decode("a%20b%2f%2Fc"), Some(b"a b//c".to_vec()));
    }

    #[test]
    fn a_non_ascii_pair_gives_the_utf8_byte() {
        assert_eq!(percent_decode("na%C3%AFve"), Some(b"na\xc3\xafve".to_vec()));
    }

    #[test]
    fn a_plain_text_keeps_every_byte() {
        assert_eq!(percent_decode("plain.txt"), Some(b"plain.txt".to_vec()));
    }

    #[test]
    fn a_bad_percent_escape_gives_none() {
        assert_eq!(percent_decode("a%"), None);
        assert_eq!(percent_decode("a%2"), None);
        assert_eq!(percent_decode("a%zz"), None);
    }

    #[test]
    fn percent_encode_path_keeps_unreserved_bytes_and_slash() {
        assert_eq!(
            percent_encode_path(b"/tmp/AZaz09-._~/x"),
            "/tmp/AZaz09-._~/x"
        );
    }

    #[test]
    fn percent_encode_path_escapes_a_space_and_a_byte_outside_the_set() {
        assert_eq!(
            percent_encode_path(b"/tmp/a file#1?.txt"),
            "/tmp/a%20file%231%3F.txt"
        );
    }

    #[test]
    fn percent_encode_path_escapes_every_non_ascii_byte() {
        assert_eq!(
            percent_encode_path("naïve".as_bytes()),
            "na%C3%AFve".to_string()
        );
        assert_eq!(percent_encode_path(&[0xff, 0x00]), "%FF%00");
    }

    #[test]
    fn file_uri_of_a_local_path_keeps_the_empty_authority_form() {
        let at = Location::new_local("/tmp/a file.txt");
        assert_eq!(file_uri(&at), Some("file:///tmp/a%20file.txt".to_string()));
        assert_eq!(
            file_uri(&Location::new_local("/")),
            Some("file:///".to_string())
        );
    }

    #[cfg(unix)]
    #[test]
    fn file_uri_keeps_a_non_utf8_byte_as_one_percent_group() {
        use std::ffi::OsString;
        use std::os::unix::ffi::OsStringExt;
        use std::path::PathBuf;

        let path = PathBuf::from(OsString::from_vec(b"/tmp/\xffa".to_vec()));
        let at = Location::new_local(&path);
        assert_eq!(file_uri(&at), Some("file:///tmp/%FFa".to_string()));
    }

    #[test]
    fn parse_file_uri_decodes_encoded_spaces() {
        assert_eq!(
            parse_file_uri("file:///tmp/a%20file%231.txt"),
            Ok(Some(PathBuf::from("/tmp/a file#1.txt")))
        );
    }

    #[test]
    fn parse_file_uri_accepts_the_localhost_authority() {
        assert_eq!(
            parse_file_uri("file://localhost/tmp/a%20file.txt"),
            Ok(Some(PathBuf::from("/tmp/a file.txt")))
        );
        assert_eq!(
            parse_file_uri("file://localhost/"),
            Ok(Some(PathBuf::from("/")))
        );
    }

    #[test]
    fn parse_file_uri_gives_none_for_another_host() {
        assert_eq!(parse_file_uri("file://example.com/tmp/a"), Ok(None));
    }

    #[test]
    fn parse_file_uri_rejects_a_bad_percent_escape() {
        assert!(parse_file_uri("file:///tmp/%ZZ").is_err());
    }

    #[test]
    fn parse_file_uri_rejects_a_missing_leading_slash() {
        assert!(parse_file_uri("file://localhost").is_err());
        assert!(parse_file_uri("file://").is_err());
    }

    #[test]
    fn parse_file_uri_gives_none_for_non_file_schemes() {
        assert_eq!(parse_file_uri("https://example.com/a"), Ok(None));
        assert_eq!(parse_file_uri("sftp://host/a"), Ok(None));
        assert_eq!(parse_file_uri("/tmp/a"), Ok(None));
    }

    #[cfg(unix)]
    #[test]
    fn parse_file_uri_keeps_a_non_utf8_byte() {
        use std::ffi::OsString;
        use std::os::unix::ffi::OsStringExt;

        let expected = PathBuf::from(OsString::from_vec(b"/tmp/\xffa".to_vec()));
        assert_eq!(parse_file_uri("file:///tmp/%FFa"), Ok(Some(expected)));
    }

    #[test]
    fn file_uri_of_another_scheme_gives_none() {
        use std::path::PathBuf;

        let ssh = Location::from_parts(
            Scheme::Ssh {
                destination: "host".to_string(),
                session: crate::location::SshSession(2),
            },
            PathBuf::from("/home/a"),
        );
        let archive = Location::from_parts(
            Scheme::Archive {
                container: PathBuf::from("/tmp/a.zip"),
            },
            PathBuf::from("/inner"),
        );
        assert_eq!(file_uri(&ssh), None);
        assert_eq!(file_uri(&archive), None);
    }
}
