//! URI helpers shared by the crates.
//!
//! The helpers hold no file system call.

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
}
