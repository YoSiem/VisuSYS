//! A 128-bit GUID as used by CODESYS (`System.Guid`).

use std::fmt;
use std::str::FromStr;

/// A GUID / UUID.
///
/// Stored in the canonical RFC 4122 byte order, i.e. the order in which the
/// hexadecimal digits appear in the text form
/// `xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx`.
///
/// CODESYS writes GUIDs in archives in the .NET "D" text format with lower-case
/// digits (`3f0cb170-ad60-4e3d-803f-9676b88f799e`); class ids in `Type`
/// attributes use the "B" format with braces (`{f86c2928-…}`). [`Guid::parse`]
/// accepts both, [`fmt::Display`] produces the "D" form and
/// [`Guid::to_braced`] the "B" form.
///
/// ```
/// use visusys_archive::Guid;
/// let g = Guid::parse("{F86C2928-8614-4CCA-824B-E819AC4D58C4}").unwrap();
/// assert_eq!(g.to_string(), "f86c2928-8614-4cca-824b-e819ac4d58c4");
/// assert_eq!(g.to_braced(), "{f86c2928-8614-4cca-824b-e819ac4d58c4}");
/// assert_eq!(Guid::from_dotnet_bytes(g.to_dotnet_bytes()), g);
/// ```
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Default)]
pub struct Guid([u8; 16]);

/// Error returned by [`Guid::parse`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("invalid GUID text {0:?}")]
pub struct GuidParseError(pub String);

impl Guid {
    /// The all-zero GUID `00000000-0000-0000-0000-000000000000`.
    pub const NIL: Guid = Guid([0; 16]);

    /// Creates a GUID from its 16 bytes in RFC (text) order.
    pub const fn from_bytes(bytes: [u8; 16]) -> Self {
        Guid(bytes)
    }

    /// The 16 bytes in RFC (text) order.
    pub const fn as_bytes(&self) -> &[u8; 16] {
        &self.0
    }

    /// Creates a GUID from the .NET `Guid.ToByteArray()` layout (first three
    /// groups little-endian).
    pub fn from_dotnet_bytes(b: [u8; 16]) -> Self {
        let mut r = b;
        r[0..4].reverse();
        r[4..6].reverse();
        r[6..8].reverse();
        Guid(r)
    }

    /// Returns the .NET `Guid.ToByteArray()` layout (first three groups
    /// little-endian).
    pub fn to_dotnet_bytes(&self) -> [u8; 16] {
        let mut r = self.0;
        r[0..4].reverse();
        r[4..6].reverse();
        r[6..8].reverse();
        r
    }

    /// Generates a new random (version 4) GUID.
    pub fn new_v4() -> Self {
        Guid(*uuid::Uuid::new_v4().as_bytes())
    }

    /// Returns `true` for the all-zero GUID.
    pub fn is_nil(&self) -> bool {
        self.0 == [0; 16]
    }

    /// Parses the "D" (`8-4-4-4-12`), "B" (`{…}`) or "N" (32 hex digits)
    /// formats, case-insensitively. Surrounding whitespace is not accepted.
    pub fn parse(s: &str) -> Result<Self, GuidParseError> {
        let err = || GuidParseError(s.to_string());
        let inner = if let Some(rest) = s.strip_prefix('{') {
            rest.strip_suffix('}').ok_or_else(err)?
        } else {
            s
        };
        let b = inner.as_bytes();
        let hex: Vec<u8> = match b.len() {
            36 => {
                for &i in &[8usize, 13, 18, 23] {
                    if b[i] != b'-' {
                        return Err(err());
                    }
                }
                b.iter().copied().filter(|&c| c != b'-').collect()
            }
            32 => b.to_vec(),
            _ => return Err(err()),
        };
        if hex.len() != 32 {
            return Err(err());
        }
        let mut out = [0u8; 16];
        for i in 0..16 {
            let hi = hex_val(hex[2 * i]).ok_or_else(err)?;
            let lo = hex_val(hex[2 * i + 1]).ok_or_else(err)?;
            out[i] = (hi << 4) | lo;
        }
        Ok(Guid(out))
    }

    /// The "B" format with braces, lower-case: `{xxxxxxxx-xxxx-…}`.
    pub fn to_braced(&self) -> String {
        format!("{{{self}}}")
    }
}

fn hex_val(c: u8) -> Option<u8> {
    match c {
        b'0'..=b'9' => Some(c - b'0'),
        b'a'..=b'f' => Some(c - b'a' + 10),
        b'A'..=b'F' => Some(c - b'A' + 10),
        _ => None,
    }
}

impl fmt::Display for Guid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let b = &self.0;
        write!(
            f,
            "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
            b[0],
            b[1],
            b[2],
            b[3],
            b[4],
            b[5],
            b[6],
            b[7],
            b[8],
            b[9],
            b[10],
            b[11],
            b[12],
            b[13],
            b[14],
            b[15]
        )
    }
}

impl fmt::Debug for Guid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Guid({self})")
    }
}

impl FromStr for Guid {
    type Err = GuidParseError;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Guid::parse(s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats() {
        let g = Guid::parse("3f0cb170-ad60-4e3d-803f-9676b88f799e").unwrap();
        assert_eq!(g.to_string(), "3f0cb170-ad60-4e3d-803f-9676b88f799e");
        assert_eq!(Guid::parse("3F0CB170AD604E3D803F9676B88F799E").unwrap(), g);
        assert!(Guid::parse("3f0cb170-ad60-4e3d-803f-9676b88f799").is_err());
        assert!(Guid::parse("{3f0cb170-ad60-4e3d-803f-9676b88f799e").is_err());
        assert!(Guid::parse("3f0cb170xad60-4e3d-803f-9676b88f799e").is_err());
        assert!(Guid::parse("ü").is_err());
    }

    #[test]
    fn dotnet_layout() {
        // {FD9EA796-3B13-4370-A679-56106BB288FB} is stored as 96 A7 9E FD 13 3B 70 43 ...
        let g = Guid::parse("FD9EA796-3B13-4370-A679-56106BB288FB").unwrap();
        assert_eq!(
            g.to_dotnet_bytes(),
            [
                0x96, 0xA7, 0x9E, 0xFD, 0x13, 0x3B, 0x70, 0x43, 0xA6, 0x79, 0x56, 0x10, 0x6B, 0xB2,
                0x88, 0xFB
            ]
        );
    }

    #[test]
    fn v4_is_random_and_versioned() {
        let a = Guid::new_v4();
        let b = Guid::new_v4();
        assert_ne!(a, b);
        assert_eq!(a.as_bytes()[6] >> 4, 4);
    }
}
