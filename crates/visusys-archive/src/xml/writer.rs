//! XML writer: canonical CODESYS formatting plus validated layout hints.

use std::borrow::Cow;

use super::escape::{decode_text, escape_text};
use super::reader::parse_tag_hint;
use super::{Content, View, XmlFlavor, indent_after, render_start};
use crate::node::{EmptyForm, LayoutHints};

fn push_spaces(out: &mut String, n: usize) {
    for _ in 0..n {
        out.push(' ');
    }
}

fn write_start(
    out: &mut String,
    tag: &str,
    attrs: &[(&str, &str)],
    self_close: bool,
    hints: Option<&LayoutHints>,
) {
    if let Some(raw) = hints.and_then(|h| h.start_tag.as_deref())
        && let Some(t) = parse_tag_hint(raw)
        && t.tag == tag
        && t.self_closed == self_close
        && t.attrs.len() == attrs.len()
        && attrs
            .iter()
            .all(|(k, v)| t.attrs.iter().any(|(rk, rv)| rk == k && rv == v))
    {
        out.push_str(raw);
        return;
    }
    render_start(out, tag, attrs, self_close);
}

fn write_end(out: &mut String, tag: &str, hints: Option<&LayoutHints>) {
    if let Some(raw) = hints.and_then(|h| h.end_tag.as_deref())
        && let Some(rest) = raw.strip_prefix("</").and_then(|r| r.strip_prefix(tag))
        && let Some(ws) = rest.strip_suffix('>')
        && !ws.is_empty()
        && ws
            .bytes()
            .all(|c| matches!(c, b' ' | b'\t' | b'\r' | b'\n'))
    {
        out.push_str(raw);
        return;
    }
    out.push_str("</");
    out.push_str(tag);
    out.push('>');
}

pub(crate) fn write_view(out: &mut String, v: View<'_>, indent: usize, flavor: XmlFlavor) {
    let nl = flavor.newline();
    let tag = v.tag();
    let attrs = v.attrs();
    let hints = v.layout().hints();
    match v.content() {
        Content::Children(ch) if !ch.is_empty() => {
            write_start(out, tag, &attrs, false, hints);
            let gaps = hints
                .and_then(|h| h.gaps.as_ref())
                .filter(|g| g.len() == ch.len() + 1);
            let ci = hints
                .and_then(|h| h.child_indent)
                .map_or(indent + 2, |c| c as usize);
            for (i, c) in ch.iter().enumerate() {
                let col = if let Some(g) = gaps {
                    out.push_str(&g[i]);
                    indent_after(&g[i])
                } else {
                    out.push_str(nl);
                    push_spaces(out, ci);
                    ci
                };
                write_view(out, *c, col, flavor);
            }
            if let Some(g) = gaps {
                out.push_str(&g[ch.len()]);
            } else {
                out.push_str(nl);
                let e = hints
                    .and_then(|h| h.end_indent)
                    .map_or(indent, |c| c as usize);
                push_spaces(out, e);
            }
            write_end(out, tag, hints);
        }
        content => {
            let text: Cow<'_, str> = match content {
                Content::Text(t) => t,
                Content::Children(_) => Cow::Borrowed(""),
            };
            let raw = hints
                .and_then(|h| h.text_raw.as_deref())
                .filter(|r| decode_text(r).is_ok_and(|d| d == text));
            if !text.is_empty() || raw.is_some_and(|r| !r.is_empty()) {
                write_start(out, tag, &attrs, false, hints);
                match raw {
                    Some(r) => out.push_str(r),
                    None => escape_text(&text, out),
                }
                write_end(out, tag, hints);
            } else if let Some(g) = hints.and_then(|h| h.gaps.as_ref()).filter(|g| g.len() == 1) {
                write_start(out, tag, &attrs, false, hints);
                out.push_str(&g[0]);
                write_end(out, tag, hints);
            } else {
                let form = hints
                    .and_then(|h| h.empty)
                    .unwrap_or_else(|| v.canonical_empty(flavor));
                match form {
                    EmptyForm::SelfClose => write_start(out, tag, &attrs, true, hints),
                    EmptyForm::Explicit => {
                        write_start(out, tag, &attrs, false, hints);
                        write_end(out, tag, hints);
                    }
                }
            }
        }
    }
}
