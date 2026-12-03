//! `generate faceplate|button|nav-bar|array-grid`.

use serde_json::{Value, json};
use visusys_edit::Plan;
use visusys_edit::generate::faceplate::Look;
use visusys_edit::generate::{
    self, ArrayGrid, BarLayout, ButtonAction, ButtonPreset, CompositeButton, FaceplateSpec,
    FrameLayout, FrameOptions, GridColumn, ValueInput,
};
use visusys_model::clipboard::{self as mclip, PayloadOptions};
use visusys_model::geometry::Rect;
use visusys_model::{Document, ElemId, GuidGen, PageId, geometry};

use super::edit_err;
use crate::cli::{
    ArrayGridArgs, ButtonArgs, FaceplateArgs, FramesArgs, GenOut, GenerateCmd, LookArg, NavBarArgs,
    PresetArg,
};
use crate::cmd::symbols::{build, load_source};
use crate::ctx::Ctx;
use crate::errors;
use crate::input::{self, Body, Kind};
use crate::output::style;

pub fn run(ctx: &Ctx, c: GenerateCmd) -> anyhow::Result<()> {
    match c {
        GenerateCmd::Faceplate(a) => faceplate(ctx, a),
        GenerateCmd::Button(a) => button(ctx, a),
        GenerateCmd::NavBar(a) => nav_bar(ctx, a),
        GenerateCmd::ArrayGrid(a) => array_grid(ctx, a),
        GenerateCmd::Frames(a) => frames(ctx, a),
    }
}

/// What native / project output contains.
enum DocOut {
    /// The target page as a new object.
    Page,
    /// These pages as new objects.
    Pages(Vec<PageId>),
    /// The whole (edited) document, when written in this format.
    Whole(Kind),
}

/// The page that receives the generated elements.
fn page_name(out: &GenOut) -> &str {
    out.page_name.as_deref().unwrap_or("VisuSYS_Page")
}

fn new_doc(ctx: &Ctx, out: &GenOut, pages: &[String]) -> anyhow::Result<(Document, PageId)> {
    let schema = ctx.schema()?;
    let mut doc = Document::new(schema);
    if let Some(s) = out.seed {
        doc.set_guid_generator(GuidGen::seeded(s));
    }
    let mut names: Vec<String> = pages.to_vec();
    let host = page_name(out);
    if !names.iter().any(|n| n.eq_ignore_ascii_case(host)) {
        names.insert(0, host.to_string());
    }
    let mut target = None;
    for n in &names {
        let (pid, _) = doc
            .add_page(n, (1024, 768))
            .map_err(|e| errors::input(format!("page {n:?}: {e}")))?;
        if n.eq_ignore_ascii_case(host) {
            target = Some(pid);
        }
    }
    doc.clear_history();
    let pid = target.ok_or_else(|| errors::input("page not found"))?;
    Ok((doc, pid))
}

/// Applies a plan; returns the inserted elements and added pages.
fn apply(doc: &mut Document, plan: &Plan) -> anyhow::Result<(Vec<ElemId>, Vec<PageId>)> {
    let a = plan.apply(doc).map_err(edit_err)?;
    Ok((a.inserted, a.pages))
}

fn grow_page(doc: &mut Document, page: PageId, ids: &[ElemId]) -> anyhow::Result<()> {
    let Some(p) = doc.page(page) else {
        return Ok(());
    };
    let (w0, h0) = p.size().unwrap_or((1024, 768));
    let (mut w, mut h) = (w0, h0);
    for &id in ids {
        if let Some(r) = p.absolute_frame(id) {
            w = w.max(r.x + r.w + 10);
            h = h.max(r.y + r.h + 10);
        }
    }
    if (w, h) != (w0, h0) {
        doc.resize_page(page, w, h)?;
    }
    Ok(())
}

/// Copies and/or writes the generated elements (`ids` on `page`); `doc_out`
/// decides what native / project output contains.
#[allow(clippy::too_many_arguments)]
fn deliver(
    ctx: &Ctx,
    doc: &mut Document,
    page: PageId,
    ids: &[ElemId],
    out: &GenOut,
    doc_out: DocOut,
    mut report: Value,
    mut text: String,
) -> anyhow::Result<()> {
    if ids.is_empty() {
        return Err(errors::input("the generator produced no elements"));
    }
    grow_page(doc, page, ids)?;
    let pg = doc
        .page(page)
        .ok_or_else(|| errors::input("page not found"))?;
    let opts = PayloadOptions {
        seed: out.seed,
        ..Default::default()
    };
    report["elements"] = json!(ids.len());
    if out.copy {
        copy(pg, ids, &opts)?;
        report["copied"] = json!(true);
        text.push_str("on the clipboard: click into a visualization in CODESYS and press Ctrl+V\n");
    }
    if let Some(o) = &out.output {
        let kind = input::kind_for_output(o)?;
        let bytes = match kind {
            Kind::Payload | Kind::DumpFolder => mclip::selection_to_payload(pg, ids, &opts)?,
            k => match &doc_out {
                DocOut::Whole(w) if *w == k => input::write_doc(doc, k, None, false, out.seed)?,
                DocOut::Pages(v) => input::write_doc(doc, k, Some(v), true, out.seed)?,
                _ => input::write_doc(doc, k, Some(&[page]), true, out.seed)?,
            },
        };
        input::write_file(o, &bytes)?;
        report["output"] = json!(o);
        report["bytes"] = json!(bytes.len());
        text.push_str(&format!(
            "saved {} ({}, {} bytes)\n",
            o.display(),
            kind.key(),
            bytes.len()
        ));
    }
    ctx.out.emit(&report, || text);
    Ok(())
}

#[cfg(windows)]
fn copy(pg: &visusys_model::Page, ids: &[ElemId], opts: &PayloadOptions) -> anyhow::Result<()> {
    let bytes = mclip::selection_to_payload(pg, ids, opts)?;
    let elems = mclip::selection_elements(pg, ids)?;
    visusys_platform::clipboard::write_codesys_payload(
        &bytes,
        Some(&mclip::payload_summary(&elems)),
    )?;
    Ok(())
}

#[cfg(not(windows))]
fn copy(_pg: &visusys_model::Page, _ids: &[ElemId], _opts: &PayloadOptions) -> anyhow::Result<()> {
    Err(errors::unavailable(
        "--copy needs Windows",
        "use -o file.bin instead",
    ))
}

fn faceplate(ctx: &Ctx, a: FaceplateArgs) -> anyhow::Result<()> {
    let index = build(&load_source(&a.symbols)?).1;
    let at = input::parse_point(&a.out.at)?;
    if !a.as_frame && a.instance.is_none() {
        return Err(errors::input_hint(
            "a faceplate without --as-frame binds to an instance",
            "give --instance PLC_PRG.fbPump1 (or --as-frame with --type)",
        ));
    }
    // Frames: --instance first, then --frame-instances, duplicates dropped
    let mut frame_instances: Vec<String> = Vec::new();
    if a.as_frame {
        for i in a.instance.iter().chain(a.frame_instances.iter()) {
            let i = i.trim();
            if !i.is_empty() && !frame_instances.iter().any(|f| f.eq_ignore_ascii_case(i)) {
                frame_instances.push(i.to_string());
            }
        }
    }
    if a.as_frame && frame_instances.is_empty() && a.out.page_name.is_some() {
        return Err(errors::input_hint(
            "--page-name has no effect here: plain --as-frame writes only the frame visualization",
            "name it with --visu-name, or give --instance / --frame-instances to place Frames on \
             --page-name",
        ));
    }
    let (mut doc, page) = new_doc(ctx, &a.out, &[])?;
    let type_label = a
        .type_name
        .clone()
        .or_else(|| a.instance.clone())
        .unwrap_or_default();
    let base = type_label
        .rsplit('.')
        .next()
        .unwrap_or(&type_label)
        .to_string();
    let mut spec = FaceplateSpec {
        instance: a.instance.clone().unwrap_or_default(),
        type_name: a.type_name.clone(),
        members: (!a.members.is_empty()).then(|| a.members.clone()),
        origin: at,
        columns: a.columns,
        title: a.title.clone(),
        look: match a.look {
            LookArg::Codesys => Look::Codesys,
            LookArg::Clean => Look::Clean,
        },
        frame: a.as_frame.then(|| FrameOptions {
            visu_name: a.visu_name.clone().unwrap_or_else(|| format!("FP_{base}")),
            parameter: a.parameter.clone().unwrap_or_else(|| "inst".to_string()),
        }),
        frame_instances,
        frame_layout: FrameLayout {
            columns: a.frame_columns.max(1),
            ..Default::default()
        },
        ..Default::default()
    };
    let host_clash = |spec: &FaceplateSpec| match &spec.frame {
        Some(f) if f.visu_name.eq_ignore_ascii_case(page_name(&a.out)) => Err(errors::input_hint(
            format!(
                "the frame visualization {:?} would have the name of the page that receives \
                     the Frames (--page-name)",
                f.visu_name
            ),
            "choose another --page-name or --visu-name",
        )),
        _ => Ok(()),
    };
    host_clash(&spec)?;
    let mut fp = generate::faceplate(&doc, Some(page), &index, &spec).map_err(edit_err)?;
    // --as-frame --instance without --type / --visu-name: name the frame
    // visualization after the resolved type (FP_FB_Pump, not FP_fbPump)
    if a.as_frame && a.type_name.is_none() && a.visu_name.is_none() {
        let ty = fp.interface.as_deref().and_then(interface_type);
        if let (Some(ty), Some(f)) = (ty, spec.frame.as_mut()) {
            let name = format!("FP_{ty}");
            if f.visu_name != name {
                f.visu_name = name;
                host_clash(&spec)?;
                fp = generate::faceplate(&doc, Some(page), &index, &spec).map_err(edit_err)?;
            }
        }
    }
    let (ids, pages) = apply(&mut doc, &fp.plan)?;
    let frame_page = if a.as_frame {
        Some(
            *pages
                .first()
                .ok_or_else(|| errors::input("no frame page was added"))?,
        )
    } else {
        None
    };
    let frame_name = frame_page.and_then(|p| doc.page(p).map(|p| p.name().to_string()));
    // frame mode with instances: the Frames on the page are the elements to
    // copy, and an export holds the frame visualization plus that page
    let stamped = a.as_frame && !fp.frames.is_empty();
    let (target, target_ids, doc_out) = match frame_page {
        Some(fpid) if stamped => {
            let roots = doc
                .page(page)
                .map(|p| p.roots().to_vec())
                .unwrap_or_default();
            (page, roots, DocOut::Pages(vec![fpid, page]))
        }
        Some(fpid) => {
            let roots = doc.page(fpid).map(|p| p.roots().to_vec()).unwrap_or(ids);
            (fpid, roots, DocOut::Page)
        }
        None => (page, ids, DocOut::Page),
    };
    let fields: Vec<Value> = fp
        .fields
        .iter()
        .map(|f| {
            json!({
                "member": f.member, "binding": f.path, "label": f.label, "unit": f.unit,
                "type": f.type_name, "writable": f.writable,
                "kind": format!("{:?}", f.kind).to_lowercase(), "format": f.format,
            })
        })
        .collect();
    let mut text = format!(
        "{} faceplate for {} with {} field(s){}\n",
        style::ok("generated"),
        type_label,
        fp.fields.len(),
        match &frame_name {
            Some(n) if stamped => format!(
                " as frame visualization {n:?}, {} Frame(s) on {:?}",
                fp.frames.len(),
                page_name(&a.out)
            ),
            Some(n) => format!(" as frame visualization {n:?}"),
            None => String::new(),
        }
    );
    for f in &fp.fields {
        text.push_str(&format!(
            "  {:<24} {:<40} {:?} {}{}\n",
            f.label,
            f.path,
            f.kind,
            f.format,
            f.unit
                .as_deref()
                .map(|u| format!(" [{u}]"))
                .unwrap_or_default()
        ));
    }
    if let Some(itf) = &fp.interface {
        text.push_str(&format!("interface:\n{itf}\n"));
        if a.out.copy {
            text.push_str(if stamped {
                "note: the copied Frames reference the frame visualization; import it first \
                 (-o file.export holds both pages)\n"
            } else {
                "note: the bindings use the VAR_IN_OUT parameter; import the .export (-o) to get \
                 the frame visualization with its interface\n"
            });
        }
    }
    let report = json!({
        "generator": "faceplate",
        "type": type_label,
        "instance": a.instance,
        "fields": fields,
        "interface": fp.interface,
        "frame_visu": frame_name,
        "frames": fp.frames.len(),
    });
    deliver(
        ctx,
        &mut doc,
        target,
        &target_ids,
        &a.out,
        doc_out,
        report,
        text,
    )
}

fn frames(ctx: &Ctx, a: FramesArgs) -> anyhow::Result<()> {
    let at = input::parse_point(&a.out.at)?;
    let size = a.size.as_deref().map(input::parse_size).transpose()?;
    let schema = ctx.schema()?;
    let (mut doc, kind) = match (&a.from, &a.interface) {
        (Some(from), _) => {
            let l = input::load(from, &schema)?;
            let Body::Doc(doc) = l.body else {
                return Err(errors::input(
                    "--from needs a file with pages (.export, .xml, .visusys)",
                ));
            };
            (doc, Some(l.kind))
        }
        (None, Some(itf)) => {
            // a stand-in for the visualization in the project: only its
            // interface and size matter, and it is not written out
            let mut doc = Document::new(schema.clone());
            let (w, h) = size.ok_or_else(|| errors::input("--interface needs --size"))?;
            let (p, _) = doc
                .add_page(&a.visu, (w, h))
                .map_err(|e| errors::input(format!("--visu {:?}: {e}", a.visu)))?;
            doc.set_page_interface(p, &normalize_interface(itf))
                .map_err(|e| errors::input(format!("--interface: {e}")))?;
            (doc, None)
        }
        (None, None) => return Err(errors::input("give --from FILE or --interface TEXT")),
    };
    if let Some(s) = a.out.seed {
        doc.set_guid_generator(GuidGen::seeded(s));
    }
    let (page, doc_out) = match (&a.page, kind) {
        (Some(p), Some(k)) => (super::page_of(&doc, Some(p))?, DocOut::Whole(k)),
        _ => {
            let (p, _) = doc
                .add_page(page_name(&a.out), (1024, 768))
                .map_err(|e| errors::input(format!("page {:?}: {e}", page_name(&a.out))))?;
            (p, DocOut::Page)
        }
    };
    let layout = FrameLayout {
        origin: Some(at),
        size,
        columns: a.columns.max(1),
        gap_x: a.gap,
        gap_y: a.gap,
    };
    let plan = generate::frames_for_instances(&doc, page, &a.visu, &a.instances, &layout)
        .map_err(edit_err)?;
    let (ids, _) = apply(&mut doc, &plan)?;
    let report = json!({
        "generator": "frames",
        "visu": a.visu,
        "instances": a.instances,
        "page": doc.page(page).map(|p| p.name().to_string()),
    });
    let text = format!(
        "{} {} Frame(s) referencing {:?} on {:?}\n",
        style::ok("generated"),
        ids.len(),
        a.visu,
        doc.page(page)
            .map(|p| p.name().to_string())
            .unwrap_or_default()
    );
    deliver(ctx, &mut doc, page, &ids, &a.out, doc_out, report, text)
}

/// The type of the first `name : TYPE;` declaration of an interface.
fn interface_type(itf: &str) -> Option<String> {
    itf.lines().find_map(|l| {
        let (_, t) = l.split_once(':')?;
        let t = t.split([';', ':']).next()?.trim();
        (!t.is_empty()
            && t.chars()
                .all(|c| c.is_alphanumeric() || c == '_' || c == '.'))
        .then(|| t.rsplit('.').next().unwrap_or(t).to_string())
    })
}

/// `inst : ST_Motor;` alone becomes a VAR_IN_OUT block.
fn normalize_interface(text: &str) -> String {
    let t = text.trim();
    if t.to_ascii_uppercase().contains("VAR") {
        t.to_string()
    } else {
        format!("VAR_IN_OUT\n\t{t}\nEND_VAR\n")
    }
}

/// Applies `--input` actions to element `id`: tap / toggle become the
/// complex inputs, the rest one OnMouseClick list. Returns a JSON summary.
pub fn apply_inputs(
    doc: &mut Document,
    page: PageId,
    id: ElemId,
    specs: &[String],
) -> anyhow::Result<Vec<Value>> {
    use visusys_model::actions::{self, EventActions, InputAction};
    let mut click = Vec::new();
    let mut done = Vec::new();
    for s in specs {
        let a = parse_action(s)?;
        let fail = |e: visusys_model::ModelError| errors::input(format!("--input {s:?}: {e}"));
        match a {
            ButtonAction::None => continue,
            ButtonAction::Tap(v) => {
                doc.set_complex_input(page, id, "Tap", &v).map_err(fail)?;
            }
            ButtonAction::Toggle(v) => {
                doc.set_complex_input(page, id, "Toggle", &v)
                    .map_err(fail)?;
            }
            ButtonAction::Write { variable, numpad } => {
                click.push(generate::write_action(&variable, numpad, "", ""))
            }
            ButtonAction::ChangeVisu(t) => click.push(InputAction::ChangeVisu {
                kind: "Assignment".to_string(),
                target: t,
                expr: String::new(),
            }),
            ButtonAction::OpenDialog(d) => {
                let node = InputAction::default_node(actions::OPEN_DIALOG)
                    .ok_or_else(|| errors::input("no open-dialog action template"))?;
                let mut a = InputAction::decode(&node);
                if let InputAction::OpenDialog { dialog, .. } = &mut a {
                    *dialog = d;
                }
                click.push(a);
            }
            ButtonAction::ExecuteSt(code) => click.push(InputAction::ExecuteSt { code }),
        }
        done.push(json!(s.trim()));
    }
    if !click.is_empty() {
        doc.set_input_actions(
            page,
            id,
            &[EventActions {
                event: "OnMouseClick".to_string(),
                actions: click,
            }],
        )
        .map_err(|e| errors::input(format!("--input: {e}")))?;
    }
    Ok(done)
}

/// Parses `tap:VAR`, `toggle:VAR`, `write:VAR`, `write-text:VAR`,
/// `visu:NAME`, `dialog:NAME`, `st:CODE`, `none`.
pub fn parse_action(s: &str) -> anyhow::Result<ButtonAction> {
    let t = s.trim();
    if t.eq_ignore_ascii_case("none") || t.is_empty() {
        return Ok(ButtonAction::None);
    }
    let (k, v) = t.split_once(':').ok_or_else(|| {
        errors::input_hint(
            format!("action {t:?} not understood"),
            "use tap:VAR, toggle:VAR, write:VAR, write-text:VAR, visu:NAME, dialog:NAME, st:CODE \
             or none",
        )
    })?;
    let v = v.trim().to_string();
    if v.is_empty() {
        return Err(errors::input(format!("action {t:?}: the value is empty")));
    }
    Ok(match k.trim().to_ascii_lowercase().as_str() {
        "tap" => ButtonAction::Tap(v),
        "toggle" => ButtonAction::Toggle(v),
        "write" => ButtonAction::Write {
            variable: v,
            numpad: true,
        },
        "write-text" => ButtonAction::Write {
            variable: v,
            numpad: false,
        },
        "visu" => ButtonAction::ChangeVisu(v),
        "dialog" => ButtonAction::OpenDialog(v),
        "st" => ButtonAction::ExecuteSt(v),
        other => {
            return Err(errors::input_hint(
                format!("unknown action kind {other:?}"),
                "tap, toggle, write, write-text, visu, dialog, st or none",
            ));
        }
    })
}

fn preset(p: PresetArg) -> ButtonPreset {
    match p {
        PresetArg::Primary => ButtonPreset::Primary,
        PresetArg::Secondary => ButtonPreset::Secondary,
        PresetArg::Danger => ButtonPreset::Danger,
        PresetArg::Outline => ButtonPreset::Outline,
    }
}

fn button(ctx: &Ctx, a: ButtonArgs) -> anyhow::Result<()> {
    let at = input::parse_point(&a.out.at)?;
    let (w, h) = input::parse_size(&a.size)?;
    let action = parse_action(&a.action)?;
    let mut b = CompositeButton::preset(
        preset(a.preset),
        &a.text,
        Rect::new(at.x, at.y, w, h),
        action,
    );
    b.disabled_expr = a.disabled.clone();
    if a.pressed.is_some() {
        b.pressed_expr = a.pressed.clone();
    }
    b.icon = a.icon.clone();
    if a.font_size.is_some() {
        b.font_size = a.font_size;
    }
    let (mut doc, page) = new_doc(ctx, &a.out, &[])?;
    let plan = generate::composite_button(&doc, page, &b).map_err(edit_err)?;
    let (ids, _) = apply(&mut doc, &plan)?;
    let parts = doc
        .page(page)
        .and_then(|p| ids.first().map(|&g| p.children(g).len()))
        .unwrap_or(0);
    let report = json!({
        "generator": "button",
        "text": a.text,
        "action": a.action,
        "preset": format!("{:?}", a.preset).to_lowercase(),
        "frame": { "x": at.x, "y": at.y, "w": w, "h": h },
        "parts": parts,
    });
    let text = format!(
        "{} button {:?} ({} parts in one group) at {},{} size {w}x{h}, action {}\n",
        style::ok("generated"),
        a.text,
        parts,
        at.x,
        at.y,
        a.action
    );
    deliver(
        ctx,
        &mut doc,
        page,
        &ids,
        &a.out,
        DocOut::Page,
        report,
        text,
    )
}

fn nav_bar(ctx: &Ctx, a: NavBarArgs) -> anyhow::Result<()> {
    let at = input::parse_point(&a.out.at)?;
    let (w, h) = input::parse_size(&a.size)?;
    let layout = BarLayout {
        origin: at,
        width: w,
        height: h,
        gap: a.gap,
        vertical: a.vertical,
    };
    let (mut doc, page, plan, doc_out) = match &a.from {
        // a file: the bar goes on one of its pages (--page-name, else
        // --current, else the first) and links all its visualization pages
        Some(f) => {
            let schema = ctx.schema()?;
            let l = input::load(f, &schema)?;
            let Body::Doc(mut d) = l.body else {
                return Err(errors::input(
                    "--from needs a file with pages (.export, .xml, .visusys)",
                ));
            };
            if let Some(s) = a.out.seed {
                d.set_guid_generator(GuidGen::seeded(s));
            }
            let host = a.out.page_name.as_deref().or(a.current.as_deref());
            let p = super::page_of(&d, host)?;
            let items = nav_items(
                d.pages()
                    .iter()
                    .filter(|p| p.usage_type() == visusys_model::UsageType::Visualization)
                    .map(|p| p.name().to_string()),
            );
            let cur = match &a.current {
                Some(c) => Some(c.clone()),
                None => d.page(p).map(|p| p.name().to_string()),
            };
            let plan = nav_plan(&d, p, &items, cur.as_deref(), &layout)?;
            (d, p, plan, DocOut::Whole(l.kind))
        }
        // page names: the bar goes on --page-name
        None => {
            let items = nav_items(a.pages.iter().cloned());
            let (d, p) = new_doc(ctx, &a.out, &[])?;
            let host = page_name(&a.out);
            let cur = a.current.clone().or_else(|| {
                items
                    .iter()
                    .find(|n| n.eq_ignore_ascii_case(host))
                    .or(items.first())
                    .cloned()
            });
            let plan = nav_plan(&d, p, &items, cur.as_deref(), &layout)?;
            (d, p, plan, DocOut::Page)
        }
    };
    // a button that shows a visualization with interface parameters
    // (a frame visualization) leaves them unassigned
    let index = match &a.symbols {
        Some(p) => Some(build(&load_source(p)?).1),
        None => None,
    };
    let mut parameterized = Vec::new();
    for n in &plan.2 {
        let params: Vec<String> = match doc.page_by_name(n) {
            Some(p) => visusys_model::frames::interface_frame_parameters(p.interface())
                .into_iter()
                .map(|p| p.name)
                .collect(),
            None => index
                .as_ref()
                .and_then(|ix| {
                    ix.app()
                        .visus
                        .iter()
                        .find(|v| v.name.eq_ignore_ascii_case(n))
                })
                .map(|v| {
                    v.interface
                        .iter()
                        .filter(|m| {
                            matches!(
                                m.section,
                                visusys_symbols::ast::VarKind::Input
                                    | visusys_symbols::ast::VarKind::InOut
                            )
                        })
                        .map(|m| m.name.clone())
                        .collect()
                })
                .unwrap_or_default(),
        };
        if !params.is_empty() {
            ctx.out.warn(format!(
                "nav-bar: {n:?} has interface parameters ({}); a button that shows it leaves \
                 them unassigned and CODESYS does not download it with the application; show \
                 it in a Frame instead",
                params.join(", ")
            ));
            parameterized.push(n.clone());
        }
    }
    let (ids, _) = apply(&mut doc, &plan.0)?;
    let host = doc
        .page(page)
        .map(|p| p.name().to_string())
        .unwrap_or_default();
    let report = json!({
        "generator": "nav-bar",
        "page": host,
        "current": plan.1,
        "buttons": plan.2,
        "parameterized": parameterized,
    });
    let text = format!(
        "{} navigation bar with {} button(s) ({}) on {:?}{}\n",
        style::ok("generated"),
        ids.len(),
        plan.2.join(", "),
        host,
        plan.1
            .as_deref()
            .map(|c| format!(", {c:?} highlighted"))
            .unwrap_or_default()
    );
    deliver(ctx, &mut doc, page, &ids, &a.out, doc_out, report, text)
}

/// Trimmed, non-empty, case-insensitively unique page names.
fn nav_items(names: impl Iterator<Item = String>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for n in names {
        let n = n.trim().to_string();
        if !n.is_empty() && !out.iter().any(|o| o.eq_ignore_ascii_case(&n)) {
            out.push(n);
        }
    }
    out
}

/// One button per page (`current` primary, the rest secondary); returns the
/// plan, the highlighted page and the captions.
fn nav_plan(
    doc: &Document,
    page: PageId,
    items: &[String],
    current: Option<&str>,
    layout: &BarLayout,
) -> anyhow::Result<(Plan, Option<String>, Vec<String>)> {
    if items.is_empty() {
        return Err(errors::input("no pages for the navigation bar"));
    }
    let cur = match current {
        Some(c) => Some(
            items
                .iter()
                .find(|n| n.eq_ignore_ascii_case(c.trim()))
                .cloned()
                .ok_or_else(|| {
                    errors::input_hint(
                        format!("--current {c:?} is not one of the pages"),
                        format!("pages: {}", items.join(", ")),
                    )
                })?,
        ),
        None => None,
    };
    let mut els = Vec::with_capacity(items.len());
    for (k, n) in items.iter().enumerate() {
        let preset = if cur.as_deref() == Some(n.as_str()) {
            ButtonPreset::Primary
        } else {
            ButtonPreset::Secondary
        };
        let k = k as i32;
        let r = if layout.vertical {
            Rect::new(
                layout.origin.x,
                layout.origin.y + k * (layout.height + layout.gap),
                layout.width,
                layout.height,
            )
        } else {
            Rect::new(
                layout.origin.x + k * (layout.width + layout.gap),
                layout.origin.y,
                layout.width,
                layout.height,
            )
        };
        let b = CompositeButton::preset(preset, n, r, ButtonAction::ChangeVisu(n.clone()));
        els.push(generate::composite_button_element(doc.repo(), &b).map_err(edit_err)?);
    }
    let plan = generate::insert_plan("Insert navigation bar", page, els);
    Ok((plan, cur, items.to_vec()))
}

fn parse_column(s: &str) -> anyhow::Result<GridColumn> {
    let (header, rest) = s.split_once('=').ok_or_else(|| {
        errors::input_hint(
            format!("--column {s:?}: expected HEADER=MEMBER[;FORMAT[;WIDTH[;INPUT]]]"),
            "e.g. --column \"Speed=rSpeed;%.0f;80;numpad\"",
        )
    })?;
    let mut parts = rest.split(';');
    let member = parts.next().unwrap_or("").trim().to_string();
    let format = parts
        .next()
        .map(str::trim)
        .filter(|f| !f.is_empty())
        .unwrap_or("%s")
        .to_string();
    let width = match parts.next().map(str::trim).filter(|w| !w.is_empty()) {
        Some(w) => w
            .parse()
            .map_err(|_| errors::input(format!("--column {s:?}: bad width {w:?}")))?,
        None => 90,
    };
    let input = match parts
        .next()
        .map(|x| x.trim().to_ascii_lowercase())
        .as_deref()
    {
        None | Some("") | Some("none") => ValueInput::None,
        Some("numpad") => ValueInput::Numpad {
            min: String::new(),
            max: String::new(),
        },
        Some("keypad") => ValueInput::Keypad,
        Some(o) => {
            return Err(errors::input(format!(
                "--column {s:?}: input {o:?} must be none, numpad or keypad"
            )));
        }
    };
    Ok(GridColumn {
        header: header.trim().to_string(),
        member,
        format,
        width,
        input,
    })
}

fn array_grid(ctx: &Ctx, a: ArrayGridArgs) -> anyhow::Result<()> {
    if a.last < a.first {
        return Err(errors::input("--last must not be smaller than --first"));
    }
    let at = input::parse_point(&a.out.at)?;
    let columns = a
        .columns
        .iter()
        .map(|c| parse_column(c))
        .collect::<anyhow::Result<Vec<_>>>()?;
    let g = ArrayGrid {
        array: a.array.clone(),
        first: a.first,
        last: a.last,
        columns,
        origin: at,
        row_height: a.row_height,
        gap: a.gap,
        header: !a.no_header,
        index_width: a.index_width,
    };
    let (mut doc, page) = new_doc(ctx, &a.out, &[])?;
    let plan = generate::array_grid(&doc, page, &g).map_err(edit_err)?;
    let (ids, _) = apply(&mut doc, &plan)?;
    let bounds = doc.page(page).and_then(|p| {
        geometry::union_all(ids.iter().filter_map(|&i| p.absolute_bounds(i))).map(|r| r.to_rect())
    });
    let report = json!({
        "generator": "array-grid",
        "array": a.array,
        "rows": a.last - a.first + 1,
        "columns": a.columns,
        "bounds": bounds.map(|r| json!({ "x": r.x, "y": r.y, "w": r.w, "h": r.h })),
    });
    let text = format!(
        "{} array grid {}[{}..{}] with {} column(s): {} element(s)\n",
        style::ok("generated"),
        a.array,
        a.first,
        a.last,
        a.columns.len(),
        ids.len()
    );
    deliver(
        ctx,
        &mut doc,
        page,
        &ids,
        &a.out,
        DocOut::Page,
        report,
        text,
    )
}
