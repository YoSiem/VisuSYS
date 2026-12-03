//! Property ids: CRC-32 of the IEC member path.
//!
//! Every property of a visual element is stored in the project as a pair
//! `(Id, Value)`. The id is the CRC-32 (IEEE 802.3, as zlib's `crc32`) of the
//! UTF-8 *member path* of the property inside the element's function block:
//!
//! * member names joined by `.` (`m_StaticPosition.iX`),
//! * a pointer dereference contributes an empty segment
//!   (`m_pTextChanges..pVarText`),
//! * an element of a dynamic array contributes `[n]`
//!   (`m_StaticPosition.pPoints.[0].iX`).
//!
//! ```
//! use visusys_schema::{property_id, MemberPath};
//! assert_eq!(property_id("m_StaticPosition.iX"), 1649127785);
//! let p = MemberPath::new().field("m_StaticPosition").field("pPoints").index(0).field("iX");
//! assert_eq!(p.to_string(), "m_StaticPosition.pPoints.[0].iX");
//! assert_eq!(p.id(), 1697884386);
//! ```

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

/// CRC-32 of the UTF-8 bytes of `path`.
pub fn property_id(path: &str) -> u32 {
    crc32fast::hash(path.as_bytes())
}

/// One segment of a [`MemberPath`].
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Segment {
    /// A member name.
    Field(String),
    /// Pointer dereference (empty segment).
    Deref,
    /// Array element `[n]`; `None` is the template placeholder of a
    /// dynamic array's element type (rendered `[n]`).
    Index(Option<u32>),
}

/// A member path such as `m_pTextChanges..pVarText`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct MemberPath(pub Vec<Segment>);

impl MemberPath {
    /// The empty path.
    pub fn new() -> Self {
        MemberPath(Vec::new())
    }

    /// Appends a member name.
    pub fn field(mut self, name: impl Into<String>) -> Self {
        self.0.push(Segment::Field(name.into()));
        self
    }

    /// Appends a pointer dereference.
    pub fn deref(mut self) -> Self {
        self.0.push(Segment::Deref);
        self
    }

    /// Appends an array index.
    pub fn index(mut self, n: u32) -> Self {
        self.0.push(Segment::Index(Some(n)));
        self
    }

    /// Appends the template placeholder `[n]`.
    pub fn template(mut self) -> Self {
        self.0.push(Segment::Index(None));
        self
    }

    /// Appends a segment.
    pub fn push(&mut self, s: Segment) {
        self.0.push(s);
    }

    /// The segments.
    pub fn segments(&self) -> &[Segment] {
        &self.0
    }

    /// `true` if the path contains a template placeholder.
    pub fn is_template(&self) -> bool {
        self.0.contains(&Segment::Index(None))
    }

    /// Replaces template placeholders, outermost first, by `indexes`.
    /// Returns `None` if there are fewer indexes than placeholders.
    pub fn instantiate(&self, indexes: &[u32]) -> Option<MemberPath> {
        let mut it = indexes.iter();
        let segs = self
            .0
            .iter()
            .map(|s| match s {
                Segment::Index(None) => it.next().map(|&i| Segment::Index(Some(i))),
                other => Some(other.clone()),
            })
            .collect::<Option<Vec<_>>>()?;
        Some(MemberPath(segs))
    }

    /// The property id of this path (CRC-32 of its text form). For template
    /// paths the placeholder renders as `[n]`, which is not a real id.
    pub fn id(&self) -> u32 {
        property_id(&self.to_string())
    }

    /// Text form with template placeholders rendered as `placeholder`.
    /// Descriptors give template members the id of the path with an *empty*
    /// segment in place of the index (`m_StaticPosition.pPoints..iX`), i.e.
    /// `property_id(&p.render(""))`.
    pub fn render(&self, placeholder: &str) -> String {
        let mut s = String::new();
        for (i, seg) in self.0.iter().enumerate() {
            if i > 0 {
                s.push('.');
            }
            match seg {
                Segment::Field(n) => s.push_str(n),
                Segment::Deref => {}
                Segment::Index(Some(n)) => {
                    s.push('[');
                    s.push_str(&n.to_string());
                    s.push(']');
                }
                Segment::Index(None) => s.push_str(placeholder),
            }
        }
        s
    }

    /// The last member name, if the last segment is one.
    pub fn last_name(&self) -> Option<&str> {
        match self.0.last() {
            Some(Segment::Field(n)) => Some(n),
            _ => None,
        }
    }
}

impl fmt::Display for MemberPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.render("[n]"))
    }
}

impl FromStr for MemberPath {
    type Err = std::convert::Infallible;

    /// Parses the text form. `[n]` (literally) parses as the template
    /// placeholder, `[3]` as index 3, an empty segment as dereference.
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        if s.is_empty() {
            return Ok(MemberPath::new());
        }
        Ok(MemberPath(
            s.split('.')
                .map(|seg| {
                    if seg.is_empty() {
                        Segment::Deref
                    } else if seg == "[n]" {
                        Segment::Index(None)
                    } else if let Some(n) = seg
                        .strip_prefix('[')
                        .and_then(|r| r.strip_suffix(']'))
                        .and_then(|d| d.parse().ok())
                    {
                        Segment::Index(Some(n))
                    } else {
                        Segment::Field(seg.to_string())
                    }
                })
                .collect(),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The table from the format research (all verified against CODESYS data).
    #[test]
    fn crc_table() {
        for (path, id) in [
            ("m_StaticPosition.iX", 1649127785u32),
            ("m_StaticPosition.iY", 357335551),
            ("m_StaticPosition.iWidth", 2422045748),
            ("m_StaticPosition.iHeight", 2134141914),
            ("m_StaticCenter.iX", 550940142),
            ("m_StaticCenter.iY", 1473355128),
            ("m_StaticTexts.pstText", 390574330),
            ("m_pTextChanges..pVarText", 2477733581),
            ("m_pVariable..pVariable", 743958181),
            ("m_pStaticTextProperties..Font", 3729828405),
            ("_pstTextId", 823443203),
            ("m_References.pReferences.[0]", 2473092364),
            ("m_References.pReferences.[0].IEventList", 2047142152),
            ("m_StaticPosition.pPoints.[0].iX", 1697884386),
            ("__StaticElementMember", 2597686782),
            (
                "__StaticElementFrameDeactivateBackgroundDrawing",
                1013868361,
            ),
            ("m_bHeadline", 3069297334),
            ("FirstRowIndex", 1255297995),
            ("@@IVisualElemDelegate", 1988609688),
            ("m_StaticPosition.pPoints..iX", 3545132378),
            ("m_StaticPosition.iPointCount", 2567711679),
        ] {
            assert_eq!(property_id(path), id, "{path}");
            let p: MemberPath = path.parse().unwrap();
            assert_eq!(p.to_string(), path);
            assert_eq!(p.id(), id);
        }
    }

    #[test]
    fn builder_and_templates() {
        let p = MemberPath::new()
            .field("m_pTextChanges")
            .deref()
            .field("pVarText");
        assert_eq!(p.to_string(), "m_pTextChanges..pVarText");
        let t = MemberPath::new().field("a").template().field("x");
        assert!(t.is_template());
        assert_eq!(t.to_string(), "a.[n].x");
        assert_eq!(t.instantiate(&[4]).unwrap().to_string(), "a.[4].x");
        assert!(t.instantiate(&[]).is_none());
        assert_eq!("a.[n].x".parse::<MemberPath>().unwrap(), t);
        assert_eq!(p.last_name(), Some("pVarText"));
    }
}
