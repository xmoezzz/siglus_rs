//! Low-level primitives shared by the independent Siglus build tools.
//!
//! The formats here follow the recovered C++ `C_stream`, `Clzss_pack`, and
//! XOR loops. Higher-level compiler and linker policy deliberately lives in
//! the compiler and linker modules.

use std::path::Path;

use anyhow::{Context, Result, bail};

/// Fixed Gameexe XOR table recovered from the existing Rust resources.
///
/// The original `TNM_GAMEEXE_DAT_ANGOU_CODE` macro is missing from the
/// recovered C++ headers, so callers must be able to override this value.
pub const RECOVERED_GAMEEXE_KEY: [u8; 256] = siglus_assets::keys::GAMEEXE_KEY;

/// Fixed scene XOR table recovered from the existing Rust resources.
///
/// The original `TNM_EASY_ANGOU_CODE` macro is missing from the recovered C++
/// headers, so callers must be able to override this value.
pub const RECOVERED_SCENE_KEY: [u8; 256] = siglus_assets::keys::SCENE_KEY;

/// Initial 16-byte executable-derived key from `exe_angou.cpp`.
pub const EXE_KEY_SEED: [u8; 16] = [
    0x36, 0x59, 0xc9, 0x73, 0x2e, 0xb5, 0x09, 0xba, 0xe4, 0x4c, 0xf2, 0x6a, 0xa2, 0x34, 0xec, 0x7c,
];

pub fn xor_cycle(data: &mut [u8], key: &[u8]) {
    if key.is_empty() {
        return;
    }
    for (byte, key_byte) in data.iter_mut().zip(key.iter().cycle()) {
        *byte ^= *key_byte;
    }
}

/// Implements `C_tnms_exe_angou::make_angou_element` exactly.
pub fn derive_exe_key(key_material: &[u8]) -> [u8; 16] {
    let mut out = EXE_KEY_SEED;
    if key_material.is_empty() {
        return out;
    }
    let count = key_material.len().max(out.len());
    for i in 0..count {
        out[i % out.len()] ^= key_material[i % key_material.len()];
    }
    out
}

pub fn put_i32(dst: &mut Vec<u8>, value: i32) {
    dst.extend_from_slice(&value.to_le_bytes());
}

pub fn put_index(dst: &mut Vec<u8>, offset: i32, size: i32) {
    put_i32(dst, offset);
    put_i32(dst, size);
}

pub fn utf16le(text: &str) -> Vec<u8> {
    text.encode_utf16().flat_map(u16::to_le_bytes).collect()
}

pub fn parse_hex(raw: &str) -> Result<Vec<u8>> {
    let compact: String = raw
        .chars()
        .filter(|c| !c.is_ascii_whitespace() && *c != ':' && *c != '-')
        .collect();
    if !compact.len().is_multiple_of(2) {
        bail!("hex value must contain an even number of digits");
    }
    let mut out = Vec::with_capacity(compact.len() / 2);
    for pair in compact.as_bytes().as_chunks::<2>().0 {
        let pair = std::str::from_utf8(pair).unwrap();
        out.push(u8::from_str_radix(pair, 16)?);
    }
    Ok(out)
}

/// Reads the repository-wide `key.toml` schema used by the runtime.  Both
/// `key = [0x.., ...]` and `key_hex = "..."` are accepted; an absent key is
/// explicitly represented as `None` so callers can select the unencrypted
/// package mode rather than silently accepting malformed material.
pub fn load_key16_from_toml(path: &Path) -> Result<Option<[u8; 16]>> {
    let text = std::fs::read_to_string(path).with_context(|| format!("read {}", path.display()))?;
    parse_key16_toml(&text)
}

pub fn parse_key16_toml(text: &str) -> Result<Option<[u8; 16]>> {
    let mut assignment = None;
    let mut collecting = false;
    let mut raw = String::new();
    for line in text.lines() {
        let line = line.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        if !collecting {
            let Some((lhs, rhs)) = line.split_once('=') else {
                bail!("key.toml: malformed assignment {line:?}");
            };
            let key = lhs.trim();
            if key != "key" && key != "key_hex" {
                continue;
            }
            assignment = Some(key.to_owned());
            raw.push_str(rhs.trim());
            if raw.contains(']') || (raw.starts_with('"') && raw.ends_with('"')) {
                break;
            }
            collecting = true;
        } else {
            raw.push(' ');
            raw.push_str(line);
            if line.contains(']') {
                break;
            }
        }
    }
    let Some(key) = assignment else {
        return Ok(None);
    };
    let value = raw.trim();
    let bytes = if value.starts_with('[') {
        let end = value
            .find(']')
            .ok_or_else(|| anyhow::anyhow!("key.toml: {key} array missing closing ]"))?;
        let inner = &value[1..end];
        let mut bytes = Vec::new();
        for token in inner.split(',') {
            let token = token.trim();
            if token.is_empty() {
                continue;
            }
            let byte = if let Some(hex) = token
                .strip_prefix("0x")
                .or_else(|| token.strip_prefix("0X"))
            {
                u8::from_str_radix(hex, 16)
                    .with_context(|| format!("key.toml: invalid hex byte {token}"))?
            } else {
                token
                    .parse::<u8>()
                    .with_context(|| format!("key.toml: invalid byte {token}"))?
            };
            bytes.push(byte);
        }
        if bytes.is_empty() {
            bail!("key.toml: {key} array is empty");
        }
        bytes
    } else if value.starts_with('"') && value.ends_with('"') {
        parse_hex(&value[1..value.len() - 1])
            .with_context(|| format!("key.toml: invalid hex for {key}"))?
    } else {
        bail!("key.toml: {key} must be a byte array or quoted hex string");
    };
    if bytes.len() != 16 {
        bail!(
            "key.toml: key must contain exactly 16 bytes, got {}",
            bytes.len()
        );
    }
    Ok(Some(bytes.try_into().expect("length checked")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exe_key_derivation_matches_cpp_loop() {
        assert_eq!(derive_exe_key(&[]), EXE_KEY_SEED);
        let got = derive_exe_key(b"12345678");
        assert_eq!(got[0], 0x36 ^ b'1');
        assert_eq!(got[8], 0xe4 ^ b'1');
    }

    #[test]
    fn key_toml_schema_accepts_array_hex_and_absence() {
        assert!(parse_key16_toml("title = \"demo\"\n").unwrap().is_none());
        let key =
            parse_key16_toml("key = [0x00, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15]\n")
                .unwrap()
                .unwrap();
        assert_eq!(key[1], 1);
        assert_eq!(
            parse_key16_toml("key_hex = \"000102030405060708090a0b0c0d0e0f\"\n")
                .unwrap()
                .unwrap()[15],
            15
        );
        assert!(parse_key16_toml("key = [1, 2]\n").is_err());
        assert!(parse_key16_toml("key = [0xGG]\n").is_err());
        let multiline = parse_key16_toml(
            "# repository format\nkey = [\n  0x00, 0x01, 0x02, 0x03,\n  0x04, 0x05, 0x06, 0x07,\n  0x08, 0x09, 0x0A, 0x0B,\n  0x0C, 0x0D, 0x0E, 0x0F,\n]\n",
        )
        .unwrap()
        .unwrap();
        assert_eq!(multiline[15], 0x0f);
    }
}
