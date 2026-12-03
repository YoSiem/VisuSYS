//! Helpers on archive trees: serialization form, form-aware node
//! construction, field access, deterministic GUID generation.

use visusys_archive::{Guid, Node, Value, convert};

use crate::error::Result;

/// The serialization form a tree is held in.
///
/// Trees read from native XML hold every scalar as text (`string` type name);
/// trees decoded from a clipboard payload hold typed primitives
/// (`System.String` type name). The model keeps each tree in the form it
/// came in, so that unedited data re-serializes byte for byte, and creates
/// new nodes in the form of the tree they are inserted into.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum Form {
    /// XML form (native `.export` / project-view XML).
    Xml,
    /// Binary form (clipboard payload).
    Binary,
}

impl Form {
    /// Detects the form of a tree: the first string-typed scalar decides
    /// (`System.String` → binary); trees without one count as XML.
    pub fn detect(node: &Node) -> Form {
        let mut found = None;
        node.walk(&mut |n| {
            if found.is_none()
                && let Node::Scalar(s) = n
            {
                if s.ty == "System.String" || s.value.is_primitive() {
                    found = Some(Form::Binary);
                } else if s.ty == "string" {
                    found = Some(Form::Xml);
                }
            }
        });
        found.unwrap_or(Form::Xml)
    }

    /// Converts `node` (any form) to this form.
    pub fn convert(self, node: &Node) -> Result<Node> {
        Ok(match self {
            Form::Xml => convert::to_xml_form(node)?,
            Form::Binary => convert::to_binary_form(node)?,
        })
    }

    /// Adapts a node built in XML form (text values, `string` type) to this
    /// form. Falls back to the XML node if the conversion fails (which only
    /// happens for text that does not parse as its declared primitive type).
    pub fn adapt(self, node: Node) -> Node {
        match self {
            Form::Xml => node,
            Form::Binary => convert::to_binary_form(&node).unwrap_or(node),
        }
    }
}

/// A scalar in `form`: XML type names (`string`, `int`, …) and text are
/// given; for the binary form the value is converted.
pub(crate) fn scalar(form: Form, name: Option<&str>, ty: &str, text: impl Into<String>) -> Node {
    form.adapt(Node::scalar(name, ty, text))
}

/// The text of field `name` of an object.
pub(crate) fn field_str<'a>(node: &'a Node, name: &str) -> Option<&'a str> {
    node.field(name).and_then(Node::as_str)
}

/// Sets scalar field `name` to `text` if it exists (keeping its type), else
/// appends a `string` field. Returns `true` if something changed.
pub(crate) fn set_field_str(node: &mut Node, name: &str, text: &str, form: Form) -> bool {
    if let Some(f) = node.field_mut(name) {
        if f.as_str() == Some(text) {
            return false;
        }
        if let Node::Scalar(_) = f {
            let _ = f.set_str(text);
        } else {
            *f = scalar(form, Some(name), "string", text);
        }
        return true;
    }
    if let Some(c) = node.children_mut() {
        c.push(scalar(form, Some(name), "string", text));
        return true;
    }
    false
}

/// Sets a boolean field if it exists (or appends a `bool` field).
pub(crate) fn set_field_bool(node: &mut Node, name: &str, v: bool, form: Form) -> bool {
    if let Some(f) = node.field_mut(name) {
        if f.as_bool() == Some(v) {
            return false;
        }
        if f.set_bool(v).is_err() {
            *f = scalar(form, Some(name), "bool", if v { "True" } else { "False" });
        }
        return true;
    }
    if let Some(c) = node.children_mut() {
        c.push(scalar(
            form,
            Some(name),
            "bool",
            if v { "True" } else { "False" },
        ));
        return true;
    }
    false
}

/// Sets an integer field if it exists (keeping its type) or appends an
/// `int` field.
pub(crate) fn set_field_i64(node: &mut Node, name: &str, v: i64, form: Form) -> bool {
    if let Some(f) = node.field_mut(name) {
        if f.as_i64() == Some(v) {
            return false;
        }
        if f.set_i64(v).is_err() {
            *f = scalar(form, Some(name), "int", v.to_string());
        }
        return true;
    }
    if let Some(c) = node.children_mut() {
        c.push(scalar(form, Some(name), "int", v.to_string()));
        return true;
    }
    false
}

/// Sets a GUID field (keeping its representation).
pub(crate) fn set_field_guid(node: &mut Node, name: &str, g: Guid) -> bool {
    match node.field_mut(name) {
        Some(f) if f.as_guid() != Some(g) => f.set_guid(g).is_ok(),
        _ => false,
    }
}

/// Child index path to a node (indexes into [`Node::children`]).
pub(crate) type NodePath = Vec<usize>;

/// Node at a child-index path.
pub(crate) fn node_at<'a>(root: &'a Node, path: &[usize]) -> Option<&'a Node> {
    let mut cur = root;
    for &i in path {
        cur = cur.children().get(i)?;
    }
    Some(cur)
}

/// Mutable node at a child-index path.
pub(crate) fn node_at_mut<'a>(root: &'a mut Node, path: &[usize]) -> Option<&'a mut Node> {
    let mut cur = root;
    for &i in path {
        cur = cur.children_mut()?.get_mut(i)?;
    }
    Some(cur)
}

/// Visits every node with its child-index path (pre-order; dictionaries are
/// not descended, they hold no project objects).
pub(crate) fn walk_paths(root: &Node, f: &mut dyn FnMut(&Node, &[usize]) -> bool) {
    fn rec(n: &Node, path: &mut Vec<usize>, f: &mut dyn FnMut(&Node, &[usize]) -> bool) {
        if !f(n, path) {
            return;
        }
        for (i, c) in n.children().iter().enumerate() {
            path.push(i);
            rec(c, path, f);
            path.pop();
        }
    }
    rec(root, &mut Vec::new(), f);
}

/// Replaces every scalar holding GUID `from` (text or binary) by `to`.
/// Returns the number of replacements.
pub(crate) fn replace_guid(node: &mut Node, from: Guid, to: Guid) -> usize {
    let mut n = 0;
    replace_guid_rec(node, from, to, &mut n);
    n
}

fn replace_guid_rec(node: &mut Node, from: Guid, to: Guid, n: &mut usize) {
    if let Node::Scalar(s) = node {
        let hit = match &s.value {
            Value::Guid(g) => *g == from,
            Value::Text(t) => (s.ty == "System.Guid") && Guid::parse(t.trim()).ok() == Some(from),
            _ => false,
        };
        if hit {
            let _ = node.set_guid(to);
            *n += 1;
        }
        return;
    }
    if let Some(entries) = node.entries_mut() {
        for e in entries {
            replace_guid_rec(&mut e.key, from, to, n);
            replace_guid_rec(&mut e.value, from, to, n);
        }
    } else if let Some(c) = node.children_mut() {
        for x in c {
            replace_guid_rec(x, from, to, n);
        }
    }
}

/// Adds every GUID-valued scalar of a tree (typed, or text that parses as a
/// GUID) to `out`.
pub(crate) fn collect_all_guids(node: &Node, out: &mut std::collections::HashSet<Guid>) {
    node.walk(&mut |n| {
        if let Some(g) = n.as_guid() {
            out.insert(g);
        }
    });
}

/// Deterministic generator of version-4 GUIDs (SplitMix64). A document owns
/// one; seed it for reproducible output (tests), or seed it randomly.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct GuidGen {
    state: u64,
}

impl GuidGen {
    /// A generator with a fixed seed.
    pub fn seeded(seed: u64) -> Self {
        GuidGen { state: seed }
    }

    /// A generator seeded from the operating system's randomness.
    pub fn random() -> Self {
        let g = Guid::new_v4();
        let b = g.as_bytes();
        let mut s = 0u64;
        for (i, x) in b.iter().enumerate() {
            s ^= u64::from(*x) << ((i % 8) * 8);
        }
        GuidGen { state: s }
    }

    fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// The next GUID (version 4 layout).
    pub fn next_guid(&mut self) -> Guid {
        let a = self.next_u64().to_le_bytes();
        let b = self.next_u64().to_le_bytes();
        let mut bytes = [0u8; 16];
        bytes[..8].copy_from_slice(&a);
        bytes[8..].copy_from_slice(&b);
        bytes[6] = (bytes[6] & 0x0F) | 0x40;
        bytes[8] = (bytes[8] & 0x3F) | 0x80;
        Guid::from_bytes(bytes)
    }

    /// The next GUID that is neither nil nor in `used`; it is added to
    /// `used`. Renewing identities must use this: a generator seeded like
    /// the document's own replays the document's GUIDs (page, elements), and
    /// mapping an element onto such a GUID makes it collide with its owner.
    pub(crate) fn next_unused(&mut self, used: &mut std::collections::HashSet<Guid>) -> Guid {
        loop {
            let g = self.next_guid();
            if !g.is_nil() && used.insert(g) {
                return g;
            }
        }
    }
}

impl Default for GuidGen {
    fn default() -> Self {
        GuidGen::random()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guid_gen_is_deterministic_and_v4() {
        let mut a = GuidGen::seeded(7);
        let mut b = GuidGen::seeded(7);
        let g = a.next_guid();
        assert_eq!(g, b.next_guid());
        assert_ne!(g, a.next_guid());
        assert_eq!(g.to_string().as_bytes()[14], b'4');
    }

    #[test]
    fn form_detection() {
        let x = Node::object(None, "{x}", vec![Node::string(Some("A"), "a")]);
        assert_eq!(Form::detect(&x), Form::Xml);
        let b = Form::Binary.convert(&x).unwrap();
        assert_eq!(Form::detect(&b), Form::Binary);
    }
}
