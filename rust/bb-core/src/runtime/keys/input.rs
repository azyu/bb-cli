use std::fs::File;
use std::io::Read;
use std::path::Path;

use base64::{Engine, engine::general_purpose::STANDARD};

use crate::CliError;

const MAX_INPUT: usize = 64 * 1024;

pub(super) fn read_key(path: &Path, stdin: &mut impl Read) -> Result<String, CliError> {
    let invalid = || {
        CliError::InvalidInput(
            "--input requires one OpenSSH public key (file or - for stdin)".into(),
        )
    };
    let mut file;
    let reader: &mut dyn Read = if path == Path::new("-") {
        stdin
    } else {
        if !path.is_file() {
            return Err(invalid());
        }
        file = File::open(path).map_err(|_| invalid())?;
        &mut file
    };
    let mut input = String::new();
    reader
        .take(MAX_INPUT as u64 + 1)
        .read_to_string(&mut input)
        .map_err(|_| invalid())?;
    let line = input
        .strip_suffix("\r\n")
        .or_else(|| input.strip_suffix('\n'))
        .unwrap_or(&input);
    if input.len() > MAX_INPUT || parse_key(line).is_none() {
        return Err(invalid());
    }
    Ok(line.trim_matches([' ', '\t']).to_owned())
}

pub(super) fn valid_comment(text: &str) -> bool {
    let words = text.split_whitespace();
    !text.chars().any(char::is_control)
        && !text.to_ascii_uppercase().contains("PRIVATE KEY")
        && !text.contains("PuTTY-User-Key-File-")
        // A second key starts with an algorithm and the encoded SSH string length.
        && !words.clone().zip(words.skip(1)).any(|(kind, data)| {
            data.starts_with("AAAA")
                && (kind.starts_with("ssh-") || kind.starts_with("ecdsa-") || kind.starts_with("sk-"))
        })
}

pub(super) fn parse_key(line: &str) -> Option<(&str, &str)> {
    let (material, comment) = split_key(line)?;
    let (kind, encoded) = material.split_once([' ', '\t'])?;
    let blob = STANDARD.decode(encoded.trim_start()).ok()?;
    (valid_comment(comment) && valid_blob(kind, &blob)).then_some((material, comment))
}

// Bitbucket can store keys that `--input` rejects, such as a short RSA key or an sk- key.
// Only check that the line is a public key, and leave its size and comment to the caller.
pub(super) fn split_key(line: &str) -> Option<(&str, &str)> {
    let line = line.trim_matches([' ', '\t']);
    let (kind, rest) = line.split_once([' ', '\t'])?;
    let rest = rest.trim_start_matches([' ', '\t']);
    let encoded = rest.split([' ', '\t']).next()?;
    let material = &line[..line.len() - rest.len() + encoded.len()];
    let comment = rest[encoded.len()..].trim_start_matches([' ', '\t']);
    let blob = STANDARD.decode(encoded).ok()?;
    (field(&mut blob.as_slice()) == Some(kind.as_bytes())).then_some((material, comment))
}

// SSH strings and mpints have a four-byte, big-endian length prefix.
fn field<'a>(blob: &mut &'a [u8]) -> Option<&'a [u8]> {
    let (length, data) = blob.split_first_chunk::<4>()?;
    let (value, rest) = data.split_at_checked(u32::from_be_bytes(*length) as usize)?;
    *blob = rest;
    Some(value)
}

fn positive_integer_bits(blob: &mut &[u8]) -> Option<usize> {
    let raw = field(blob)?;
    let bytes = match raw {
        [0, 128..=255, ..] => &raw[1..],
        [1..=127, ..] => raw,
        _ => return None,
    };
    Some(bytes.len() * 8 - bytes[0].leading_zeros() as usize)
}

fn valid_blob(kind: &str, mut blob: &[u8]) -> bool {
    if field(&mut blob) != Some(kind.as_bytes()) {
        return false;
    }
    let valid = match kind {
        "ssh-ed25519" => field(&mut blob).is_some_and(|key| key.len() == 32),
        "ssh-rsa" => {
            positive_integer_bits(&mut blob).is_some()
                && positive_integer_bits(&mut blob).is_some_and(|bits| bits >= 2048)
        }
        "ssh-dss" => {
            positive_integer_bits(&mut blob).is_some_and(|bits| bits >= 1024)
                && (0..3).all(|_| positive_integer_bits(&mut blob).is_some())
        }
        "ecdsa-sha2-nistp256" | "ecdsa-sha2-nistp384" | "ecdsa-sha2-nistp521" => {
            let curve = &kind["ecdsa-sha2-".len()..];
            let size = match curve {
                "nistp256" => 32,
                "nistp384" => 48,
                _ => 66,
            };
            field(&mut blob) == Some(curve.as_bytes())
                && field(&mut blob).is_some_and(|point| match point {
                    [4, xy @ ..] => xy.len() == size * 2,
                    [2 | 3, x @ ..] => x.len() == size,
                    _ => false,
                })
        }
        _ => false,
    };
    valid && blob.is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(kind: &str, fields: &[&[u8]]) -> String {
        let mut blob = Vec::new();
        for field in std::iter::once(kind.as_bytes()).chain(fields.iter().copied()) {
            blob.extend_from_slice(&(field.len() as u32).to_be_bytes());
            blob.extend_from_slice(field);
        }
        format!("{kind} {}", STANDARD.encode(blob))
    }

    #[test]
    fn checks_positive_mpints_and_minimum_sizes() {
        let mut modulus = [0xaa; 257];
        modulus[0] = 0;
        let exponent = [1, 0, 1];
        assert!(parse_key(&line("ssh-rsa", &[&exponent, &modulus])).is_some());
        assert!(parse_key(&line("ssh-rsa", &[&exponent, &modulus[..256]])).is_none());
        for invalid in [&[][..], &[0], &[0, 1], &[0x80]] {
            assert!(parse_key(&line("ssh-rsa", &[invalid, &modulus])).is_none());
        }
        let params: &[&[u8]] = &[&modulus[..129], &[1; 20], &[2], &[3; 128]];
        assert!(parse_key(&line("ssh-dss", params)).is_some());
        assert!(parse_key(&line("ssh-dss", &params[..3])).is_none());
    }

    #[test]
    fn checks_ecdsa_curve_name_and_point_length() {
        for (curve, size) in [("nistp256", 32), ("nistp384", 48), ("nistp521", 66)] {
            let kind = format!("ecdsa-sha2-{curve}");
            let point = vec![4; 1 + size * 2];
            let encoded = |curve: &str, bytes: &[u8]| line(&kind, &[curve.as_bytes(), bytes]);
            assert!(parse_key(&encoded(curve, &point)).is_some());
            assert!(parse_key(&encoded(curve, &point[1..])).is_none());
            assert!(parse_key(&encoded("other", &point)).is_none());
            assert!(parse_key(&encoded(curve, &vec![2; 1 + size])).is_some());
        }
    }

    #[test]
    fn checks_complete_wire_data_and_one_line_input_limit() {
        for fields in [&[&[1; 31][..]][..], &[&[1; 32], &[2]], &[&[1; 33]]] {
            assert!(parse_key(&line("ssh-ed25519", fields)).is_none());
        }
        let mut key = line("ssh-ed25519", &[&[1; 32]]);
        key.push(' ');
        key.push_str(&"a".repeat(MAX_INPUT - key.len()));
        let read = |input: &[u8]| read_key(Path::new("-"), &mut &input[..]);
        assert_eq!(read(key.as_bytes()).unwrap(), key);
        key.push('\n');
        assert!(read(key.as_bytes()).is_err());
        assert!(read(&[0xff]).is_err());
    }

    #[test]
    fn algorithm_names_in_metadata_are_not_additional_keys() {
        let key = line("ssh-ed25519", &[&[1; 32]]);
        assert!(valid_comment("ssh-rsa"));
        assert!(parse_key(&format!("{key} ssh-ed25519 backup")).is_some());
        assert!(parse_key(&format!("{key} backup {key}")).is_none());
    }
}
