//! `render` (feature `render`, Windows: GDI+).

use crate::cli::RenderArgs;
use crate::ctx::Ctx;

#[cfg(not(all(feature = "render", windows)))]
pub fn run(_ctx: &Ctx, a: RenderArgs) -> anyhow::Result<()> {
    Err(crate::errors::unavailable(
        format!(
            "cannot render {}: this build has no renderer",
            a.file.display()
        ),
        "build visusys-cli with the default feature `render` on Windows",
    ))
}

#[cfg(all(feature = "render", windows))]
pub fn run(ctx: &Ctx, a: RenderArgs) -> anyhow::Result<()> {
    use serde_json::json;
    use visusys_render::SceneBuilder;
    use visusys_render::service::{Viewport, render_to_png};
    use visusys_render::source::PageSource;

    use crate::errors;
    use crate::input::{self, Body};
    use crate::output::style;
    use crate::view;

    let schema = ctx.schema()?;
    let l = input::load(&a.file, &schema)?;
    let pages = view::build(&l);
    let vp = view::one_page(&pages, a.page.as_deref())?;
    let source = match &l.body {
        Body::Doc(doc) => {
            let pid = vp.page_id.ok_or_else(|| errors::input("page not found"))?;
            let bytes = doc.export_pages_as_new(&[pid], &Default::default())?;
            PageSource::from_xml(&bytes)?
        }
        Body::Payload { bytes, .. } => {
            let mut s = PageSource::from_clipboard(bytes)?;
            let elems = visusys_model::clipboard::payload_to_elements(bytes)?;
            let (w, h) = input::fitting_size(&elems);
            s.size = Some((w as u32, h as u32));
            s
        }
    };
    let scene = SceneBuilder::flat_default().build_page(&source, 1);
    let mut viewport = Viewport::page(&scene);
    viewport.zoom = a.zoom;
    let (w, h) = viewport.pixel_size();
    if let Some(p) = a.output.parent()
        && !p.as_os_str().is_empty()
    {
        std::fs::create_dir_all(p)?;
    }
    render_to_png(&a.output, &scene, &viewport, None)
        .map_err(|e| anyhow::anyhow!("rendering page {:?} failed: {e}", vp.name))?;
    let v = json!({
        "file": a.file, "page": vp.name, "output": a.output,
        "width": w, "height": h, "zoom": a.zoom,
    });
    ctx.out.emit(&v, || {
        format!(
            "{} page {:?} -> {} ({w}x{h} px)\n",
            style::ok("rendered"),
            vp.name,
            a.output.display()
        )
    });
    Ok(())
}
