//! Pure receipt image base64 decoding and magic-byte validation (decision 0011).
//! No I/O, disk access, or external crates.

use super::RuleError;

/// Maximum decoded receipt image size (4 MiB).
pub const MAX_IMAGE_BYTES: usize = 4 * 1024 * 1024;
/// Maximum HTTP JSON body size for `/api/v1/entries/parse-receipt` (6 MiB).
pub const RECEIPT_BODY_LIMIT: usize = 6 * 1024 * 1024;
const MIN_IMAGE_BYTES: usize = 12;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidatedImage {
    pub mime: &'static str,
    pub clean_base64: String,
}

impl ValidatedImage {
    pub fn data_uri(&self) -> String {
        format!("data:{};base64,{}", self.mime, self.clean_base64)
    }
}

fn err(reason: &'static str) -> RuleError {
    RuleError {
        field: "image_base64",
        reason,
    }
}

fn b64_val(byte: u8) -> Option<u8> {
    match byte {
        b'A'..=b'Z' => Some(byte - b'A'),
        b'a'..=b'z' => Some(byte - b'a' + 26),
        b'0'..=b'9' => Some(byte - b'0' + 52),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    }
}

fn decode_base64_strict(clean: &[u8]) -> Result<Vec<u8>, RuleError> {
    if clean.is_empty() {
        return Err(err("required"));
    }
    let max_b64_len = MAX_IMAGE_BYTES.div_ceil(3) * 4;
    if clean.len() > max_b64_len {
        return Err(err("too_large"));
    }
    if !clean.len().is_multiple_of(4) {
        return Err(err("invalid"));
    }

    let mut out = Vec::with_capacity((clean.len() / 4) * 3);
    let (chunks, _) = clean.as_chunks::<4>();
    let last_idx = chunks.len() - 1;
    for (idx, chunk) in chunks.iter().enumerate() {
        let a = b64_val(chunk[0]).ok_or_else(|| err("invalid"))?;
        let b = b64_val(chunk[1]).ok_or_else(|| err("invalid"))?;
        if chunk[2] == b'=' {
            if idx != last_idx || chunk[3] != b'=' || (b & 0x0F) != 0 {
                return Err(err("invalid"));
            }
            out.push((a << 2) | (b >> 4));
        } else if chunk[3] == b'=' {
            if idx != last_idx {
                return Err(err("invalid"));
            }
            let c = b64_val(chunk[2]).ok_or_else(|| err("invalid"))?;
            if (c & 0x03) != 0 {
                return Err(err("invalid"));
            }
            out.push((a << 2) | (b >> 4));
            out.push((b << 4) | (c >> 2));
        } else {
            let c = b64_val(chunk[2]).ok_or_else(|| err("invalid"))?;
            let d = b64_val(chunk[3]).ok_or_else(|| err("invalid"))?;
            out.push((a << 2) | (b >> 4));
            out.push((b << 4) | (c >> 2));
            out.push((c << 6) | d);
        }
    }
    Ok(out)
}

fn detect_mime(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some("image/jpeg")
    } else if bytes.starts_with(&[0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A]) {
        Some("image/png")
    } else if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some("image/webp")
    } else {
        None
    }
}

/// Validates a raw or `data:...;base64,` receipt image strictly by decoded size and magic bytes.
/// Any client-declared MIME header is ignored in favor of the detected image signature.
pub fn validate_receipt_base64(raw: &str) -> Result<ValidatedImage, RuleError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(err("required"));
    }

    let payload = if trimmed.starts_with("data:") {
        let (_, rest) = trimmed
            .split_once(";base64,")
            .ok_or_else(|| err("invalid"))?;
        rest
    } else {
        trimmed
    };

    let clean: Vec<u8> = payload
        .bytes()
        .filter(|b| !matches!(b, b' ' | b'\n' | b'\r' | b'\t'))
        .collect();
    let decoded = decode_base64_strict(&clean)?;
    if decoded.len() > MAX_IMAGE_BYTES {
        return Err(err("too_large"));
    }
    if decoded.len() < MIN_IMAGE_BYTES {
        return Err(err("invalid"));
    }
    let mime = detect_mime(&decoded).ok_or_else(|| err("invalid"))?;
    Ok(ValidatedImage {
        mime,
        clean_base64: String::from_utf8(clean).expect("validated base64 is ASCII"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

    fn encode_b64(bytes: &[u8]) -> String {
        let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
        for chunk in bytes.chunks(3) {
            let b0 = chunk[0] as usize;
            let b1 = *chunk.get(1).unwrap_or(&0) as usize;
            let b2 = *chunk.get(2).unwrap_or(&0) as usize;
            let n = (b0 << 16) | (b1 << 8) | b2;
            out.push(ALPHABET[(n >> 18) & 63] as char);
            out.push(ALPHABET[(n >> 12) & 63] as char);
            out.push(if chunk.len() > 1 {
                ALPHABET[(n >> 6) & 63] as char
            } else {
                '='
            });
            out.push(if chunk.len() > 2 {
                ALPHABET[n & 63] as char
            } else {
                '='
            });
        }
        out
    }

    #[test]
    fn accepts_jpeg_png_webp_and_ignores_spoofed_mime_prefix() {
        let jpeg = [
            0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10, 0x4A, 0x46, 0x49, 0x46, 0x00, 0x01,
        ];
        let png = [
            0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D,
        ];
        let webp = *b"RIFF\x24\x00\x00\x00WEBP";

        let j = validate_receipt_base64(&encode_b64(&jpeg)).unwrap();
        assert_eq!(j.mime, "image/jpeg");
        assert!(j.data_uri().starts_with("data:image/jpeg;base64,"));

        // Spoofed `image/jpeg` header over actual PNG bytes -> detected as `image/png`.
        let p_input = format!("data:image/jpeg;base64,  {}\n", encode_b64(&png));
        let p = validate_receipt_base64(&p_input).unwrap();
        assert_eq!(p.mime, "image/png");
        assert_eq!(
            p.data_uri(),
            format!("data:image/png;base64,{}", encode_b64(&png))
        );

        let w = validate_receipt_base64(&encode_b64(&webp)).unwrap();
        assert_eq!(w.mime, "image/webp");
    }

    #[test]
    fn rejects_empty_spoofed_non_images_bad_base64_and_oversized() {
        assert_eq!(validate_receipt_base64("   "), Err(err("required")));
        assert_eq!(
            validate_receipt_base64("data:image/png;base64,   "),
            Err(err("required"))
        );

        for raw_payload in [
            b"<svg xmlns=\"http://www.w3.org/2000/svg\"></svg>".as_slice(),
            b"<html><body>hi</body></html>".as_slice(),
            b"%PDF-1.7\n1 0 obj".as_slice(),
            b"hello world!!".as_slice(),
            &[0x89, 0x50, 0x4E, 0x47], // too short (< 12 bytes)
        ] {
            let spoofed = format!("data:image/jpeg;base64,{}", encode_b64(raw_payload));
            assert_eq!(validate_receipt_base64(&spoofed), Err(err("invalid")));
        }

        for bad_b64 in ["not-base64!", "AAAA====", "AA=A", "data:image/png,abc"] {
            assert_eq!(
                validate_receipt_base64(bad_b64),
                Err(err("invalid")),
                "{bad_b64}"
            );
        }

        let mut huge = vec![0u8; MAX_IMAGE_BYTES + 1];
        huge[..3].copy_from_slice(&[0xFF, 0xD8, 0xFF]);
        assert_eq!(
            validate_receipt_base64(&encode_b64(&huge)),
            Err(err("too_large"))
        );
    }
}
