//! Lossless JSON mapping of archive trees (used by the `.visusys` project
//! file).
//!
//! Every [`Node`] becomes a JSON object with a kind tag `k`:
//!
//! | node | JSON |
//! |---|---|
//! | scalar | `{"k":"s","n":name,"t":type,"v":value}` |
//! | null | `{"k":"null","n":name}` |
//! | object | `{"k":"o","n":name,"t":class,"m":method,"f":[fields]}` (`m` only if not `IArchivable`) |
//! | list / List2 | `{"k":"l"|"l2","n":name,"t":type,"i":[items]}` |
//! | array | `{"k":"arr","n":name,"t":elemtype,"i":[items]}` or `"b64":"…"` |
//! | dictionary / Dictionary2 | `{"k":"d"|"d2","n":name,"t":type,"e":[[key,value],…]}` |
//! | generic XML element | `{"k":"x","tag":…,"attrs":[[n,v]…],"text":…,"c":[children]}` |
//!
//! `n` / `t` are omitted when absent, extra XML attributes go to
//! `"a":[[name,value],…]`. Scalar values: a JSON string for text, `null` for
//! the binary "no string" reference, else a one-key object naming the
//! binary type (`{"i32":5}`, `{"bool":true}`, `{"guid":"…"}`, `{"f64":"1.5"}` (decimal text, exact);
//! non-finite floats as `{"f64bits":"0x…"}`). XML layout hints are not part
//! of the mapping (they never take part in tree equality either).

use serde_json::{Map, Value as J, json};
use visusys_archive::{
    Array, ArrayContent, Attr, DictKind, Dictionary, Entry, Guid, List, ListKind, Node, Object,
    Scalar, Value,
};

use crate::error::{ModelError, Result};

fn attrs_to_json(a: &[Attr]) -> J {
    J::Array(
        a.iter()
            .map(|x| json!([x.name.clone(), x.value.clone()]))
            .collect(),
    )
}

fn attrs_from_json(v: Option<&J>) -> Result<Vec<Attr>> {
    let Some(v) = v else { return Ok(Vec::new()) };
    let arr = v.as_array().ok_or_else(|| bad("attrs"))?;
    arr.iter()
        .map(|p| {
            let p = p
                .as_array()
                .filter(|p| p.len() == 2)
                .ok_or_else(|| bad("attr pair"))?;
            Ok(Attr::new(
                p[0].as_str().ok_or_else(|| bad("attr name"))?,
                p[1].as_str().ok_or_else(|| bad("attr value"))?,
            ))
        })
        .collect()
}

fn bad(what: &str) -> ModelError {
    ModelError::invalid(format!("project file: bad {what}"))
}

fn float_json(key: &str, text: String, finite: bool, bits: u64) -> J {
    if finite {
        // Rust's shortest representation round-trips exactly
        json!({ key: text })
    } else {
        json!({ format!("{key}bits"): format!("0x{bits:x}") })
    }
}

/// Encodes a scalar value.
pub fn value_to_json(v: &Value) -> J {
    match v {
        Value::Text(s) => J::String(s.clone()),
        Value::NullRef => J::Null,
        Value::Bool(b) => json!({ "bool": b }),
        Value::I8(x) => json!({ "i8": x }),
        Value::U8(x) => json!({ "u8": x }),
        Value::I16(x) => json!({ "i16": x }),
        Value::U16(x) => json!({ "u16": x }),
        Value::Char(x) => json!({ "char": x }),
        Value::I32(x) => json!({ "i32": x }),
        Value::U32(x) => json!({ "u32": x }),
        Value::I64(x) => json!({ "i64": x }),
        Value::U64(x) => json!({ "u64": x }),
        Value::F32(x) => float_json("f32", x.to_string(), x.is_finite(), u64::from(x.to_bits())),
        Value::F64(x) => float_json("f64", x.to_string(), x.is_finite(), x.to_bits()),
        Value::Guid(g) => json!({ "guid": g.to_string() }),
        Value::DateTime(d) => json!({ "datetime": d }),
    }
}

/// Decodes a scalar value.
pub fn value_from_json(j: &J) -> Result<Value> {
    match j {
        J::String(s) => Ok(Value::Text(s.clone())),
        J::Null => Ok(Value::NullRef),
        J::Object(m) if m.len() == 1 => {
            let (k, v) = m.iter().next().ok_or_else(|| bad("value"))?;
            let i = || v.as_i64().ok_or_else(|| bad("integer"));
            let u = || v.as_u64().ok_or_else(|| bad("unsigned"));
            let bits = || {
                v.as_str()
                    .and_then(|s| s.strip_prefix("0x"))
                    .and_then(|h| u64::from_str_radix(h, 16).ok())
                    .ok_or_else(|| bad("float bits"))
            };
            Ok(match k.as_str() {
                "bool" => Value::Bool(v.as_bool().ok_or_else(|| bad("bool"))?),
                "i8" => Value::I8(conv::<i8>(i()?)?),
                "u8" => Value::U8(conv::<u8>(u()?)?),
                "i16" => Value::I16(conv::<i16>(i()?)?),
                "u16" => Value::U16(conv::<u16>(u()?)?),
                "char" => Value::Char(conv::<u16>(u()?)?),
                "i32" => Value::I32(conv::<i32>(i()?)?),
                "u32" => Value::U32(conv::<u32>(u()?)?),
                "i64" => Value::I64(i()?),
                "u64" => Value::U64(u()?),
                "f32" => Value::F32(match v {
                    J::String(t) => t.parse().map_err(|_| bad("float"))?,
                    _ => v.as_f64().ok_or_else(|| bad("float"))? as f32,
                }),
                "f64" => Value::F64(match v {
                    J::String(t) => t.parse().map_err(|_| bad("float"))?,
                    _ => v.as_f64().ok_or_else(|| bad("float"))?,
                }),
                "f32bits" => Value::F32(f32::from_bits(
                    u32::try_from(bits()?).map_err(|_| bad("float bits"))?,
                )),
                "f64bits" => Value::F64(f64::from_bits(bits()?)),
                "guid" => Value::Guid(
                    Guid::parse(v.as_str().ok_or_else(|| bad("guid"))?).map_err(|_| bad("guid"))?,
                ),
                "datetime" => Value::DateTime(u()?),
                _ => return Err(bad("value type")),
            })
        }
        _ => Err(bad("value")),
    }
}

fn conv<T: TryFrom<i128>>(v: impl Into<i128>) -> Result<T> {
    T::try_from(v.into()).map_err(|_| bad("integer range"))
}

fn put_name(m: &mut Map<String, J>, name: Option<&str>) {
    if let Some(n) = name {
        m.insert("n".into(), J::String(n.to_string()));
    }
}

fn put_attrs(m: &mut Map<String, J>, a: &[Attr]) {
    if !a.is_empty() {
        m.insert("a".into(), attrs_to_json(a));
    }
}

/// Encodes a node.
pub fn node_to_json(n: &Node) -> J {
    let mut m = Map::new();
    match n {
        Node::Scalar(s) => {
            m.insert("k".into(), "s".into());
            put_name(&mut m, s.name.as_deref());
            m.insert("t".into(), J::String(s.ty.clone()));
            m.insert("v".into(), value_to_json(&s.value));
            put_attrs(&mut m, &s.extra_attrs);
        }
        Node::Null(x) => {
            m.insert("k".into(), "null".into());
            put_name(&mut m, x.name.as_deref());
            put_attrs(&mut m, &x.extra_attrs);
        }
        Node::Object(o) => {
            m.insert("k".into(), "o".into());
            put_name(&mut m, o.name.as_deref());
            m.insert("t".into(), J::String(o.ty.clone()));
            if o.method != "IArchivable" {
                m.insert("m".into(), J::String(o.method.clone()));
            }
            m.insert(
                "f".into(),
                J::Array(o.fields.iter().map(node_to_json).collect()),
            );
            put_attrs(&mut m, &o.extra_attrs);
        }
        Node::List(l) => {
            m.insert(
                "k".into(),
                match l.kind {
                    ListKind::List => "l",
                    ListKind::List2 => "l2",
                }
                .into(),
            );
            put_name(&mut m, l.name.as_deref());
            if let Some(t) = &l.ty {
                m.insert("t".into(), J::String(t.clone()));
            }
            m.insert(
                "i".into(),
                J::Array(l.items.iter().map(node_to_json).collect()),
            );
            put_attrs(&mut m, &l.extra_attrs);
        }
        Node::Array(a) => {
            m.insert("k".into(), "arr".into());
            put_name(&mut m, a.name.as_deref());
            m.insert("t".into(), J::String(a.ty.clone()));
            match &a.content {
                ArrayContent::Items(v) => {
                    m.insert("i".into(), J::Array(v.iter().map(node_to_json).collect()));
                }
                ArrayContent::Base64(s) => {
                    m.insert("b64".into(), J::String(s.clone()));
                }
            }
            put_attrs(&mut m, &a.extra_attrs);
        }
        Node::Dictionary(d) => {
            m.insert(
                "k".into(),
                match d.kind {
                    DictKind::Dictionary => "d",
                    DictKind::Dictionary2 => "d2",
                }
                .into(),
            );
            put_name(&mut m, d.name.as_deref());
            if let Some(t) = &d.ty {
                m.insert("t".into(), J::String(t.clone()));
            }
            m.insert(
                "e".into(),
                J::Array(
                    d.entries
                        .iter()
                        .map(|e| J::Array(vec![node_to_json(&e.key), node_to_json(&e.value)]))
                        .collect(),
                ),
            );
            put_attrs(&mut m, &d.extra_attrs);
        }
        Node::Element(e) => {
            m.insert("k".into(), "x".into());
            m.insert("tag".into(), J::String(e.tag.clone()));
            if !e.attrs.is_empty() {
                m.insert("attrs".into(), attrs_to_json(&e.attrs));
            }
            if !e.text.is_empty() {
                m.insert("text".into(), J::String(e.text.clone()));
            }
            if !e.children.is_empty() {
                m.insert(
                    "c".into(),
                    J::Array(e.children.iter().map(node_to_json).collect()),
                );
            }
        }
    }
    J::Object(m)
}

fn opt_str(m: &Map<String, J>, k: &str) -> Result<Option<String>> {
    match m.get(k) {
        None => Ok(None),
        Some(J::String(s)) => Ok(Some(s.clone())),
        Some(_) => Err(bad(k)),
    }
}

fn req_str(m: &Map<String, J>, k: &str) -> Result<String> {
    opt_str(m, k)?.ok_or_else(|| bad(k))
}

fn nodes(m: &Map<String, J>, k: &str, depth: usize) -> Result<Vec<Node>> {
    match m.get(k) {
        None => Ok(Vec::new()),
        Some(J::Array(a)) => a
            .iter()
            .map(|x| node_from_json_depth(x, depth + 1))
            .collect(),
        Some(_) => Err(bad(k)),
    }
}

/// Decodes a node.
pub fn node_from_json(j: &J) -> Result<Node> {
    node_from_json_depth(j, 0)
}

fn node_from_json_depth(j: &J, depth: usize) -> Result<Node> {
    if depth > 512 {
        return Err(bad("nesting depth"));
    }
    let m = j.as_object().ok_or_else(|| bad("node"))?;
    let kind = req_str(m, "k")?;
    let name = opt_str(m, "n")?;
    let attrs = attrs_from_json(m.get("a"))?;
    let mut n = match kind.as_str() {
        "s" => {
            let mut s = Scalar::new(
                name.as_deref(),
                &req_str(m, "t")?,
                value_from_json(m.get("v").ok_or_else(|| bad("v"))?)?,
            );
            s.extra_attrs = attrs.clone();
            Node::Scalar(s)
        }
        "null" => Node::null(name.as_deref()),
        "o" => {
            let mut o = Node::object(name.as_deref(), &req_str(m, "t")?, nodes(m, "f", depth)?);
            if let (Node::Object(Object { method, .. }), Some(mm)) = (&mut o, opt_str(m, "m")?) {
                *method = mm;
            }
            o
        }
        "l" | "l2" => {
            let mut l = Node::list(name.as_deref(), "", nodes(m, "i", depth)?);
            if let Node::List(List { kind: k, ty, .. }) = &mut l {
                *k = if kind == "l" {
                    ListKind::List
                } else {
                    ListKind::List2
                };
                *ty = opt_str(m, "t")?;
            }
            l
        }
        "arr" => {
            let mut a = Node::array(name.as_deref(), &req_str(m, "t")?, nodes(m, "i", depth)?);
            if let (Node::Array(Array { content, .. }), Some(b)) = (&mut a, opt_str(m, "b64")?) {
                *content = ArrayContent::Base64(b);
            }
            a
        }
        "d" | "d2" => {
            let mut entries = Vec::new();
            if let Some(e) = m.get("e") {
                for pair in e.as_array().ok_or_else(|| bad("entries"))? {
                    let p = pair
                        .as_array()
                        .filter(|p| p.len() == 2)
                        .ok_or_else(|| bad("entry"))?;
                    entries.push(Entry::new(
                        node_from_json_depth(&p[0], depth + 1)?,
                        node_from_json_depth(&p[1], depth + 1)?,
                    ));
                }
            }
            let mut d = Node::dictionary(name.as_deref(), "", entries);
            if let Node::Dictionary(Dictionary { kind: k, ty, .. }) = &mut d {
                *k = if kind == "d" {
                    DictKind::Dictionary
                } else {
                    DictKind::Dictionary2
                };
                *ty = opt_str(m, "t")?;
            }
            d
        }
        "x" => {
            let mut e = visusys_archive::Element::new(req_str(m, "tag")?);
            e.attrs = attrs_from_json(m.get("attrs"))?;
            e.text = opt_str(m, "text")?.unwrap_or_default();
            e.children = nodes(m, "c", depth)?;
            return Ok(Node::Element(e));
        }
        _ => return Err(bad("node kind")),
    };
    match &mut n {
        Node::Scalar(_) => {}
        Node::Null(x) => x.extra_attrs = attrs,
        Node::Object(x) => x.extra_attrs = attrs,
        Node::List(x) => x.extra_attrs = attrs,
        Node::Array(x) => x.extra_attrs = attrs,
        Node::Dictionary(x) => x.extra_attrs = attrs,
        Node::Element(_) => {}
    }
    Ok(n)
}
