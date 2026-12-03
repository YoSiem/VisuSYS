# -*- coding: utf-8 -*-
"""VisuSYS - "Import page from VisuSYS" (EXPERIMENTAL CODESYS Script Command).

Imports the visualization pages VisuSYS left in
``%LOCALAPPDATA%\\VisuSYS\\outbox\\*.export`` into the active application with
``import_native``. A page whose name is new is created. When pages of the
file already exist, the user chooses per file between
  * Replace: each existing *visualization* of that name is updated in place
    (same object, same GUID) through a NativeImportHandler whose
    ``conflict()`` answers ``NativeImportResolve.replace`` only for those
    objects - any other conflict gets a non-replacing answer;
  * Import as copies ``<name>_VisuSYS`` (fresh object GUID);
  * Cancel this file.
An object of another kind with the same name is never replaced. Nothing is
saved, built, downloaded or taken online. Created and replaced pages are
listed in the CODESYS message view and in the closing dialog. Imported
files move to ``outbox\\imported\\``.

Runs inside CODESYS 3.5.22.30+ (IronPython 2.7); also valid CPython 3 so the
pure helpers are unit-tested in integration/codesys/tests.

LIVE-IDE CHECKS STILL OPEN (research 02 section 8):
  L3  NativeImportResolve members other than ``replace`` (the non-replacing
      answer tries skip/keep/ignore/copy/rename in that order), and whether
      ``conflict()`` also fires for a name-only clash (this script avoids
      that case: a replaced page gets the existing page's GUID first).
  I1  Exact return value of ``system.ui.choose`` in 3.5.22 (index, or a
      tuple whose first item is the index - both are handled).
  I2  That importing into the application object places pages under it
      (and not into a sub-folder) for exports produced by VisuSYS.
  I3  That a renamed page with a fresh GUID compiles (no stale references
      to the old GUID inside the element tree).

MEASURED headless on 3.5.22.30 (research 07 "Run 4"): import_native returns
NativeImportResult ok / no_changes; the one-StructuredView-per-object shape
VisuSYS writes gives no_changes, so files are re-wrapped into the IDE's
EntryList shape first (as_entry_list_export). I2: pages land directly under
the application. I3: renamed copies compile (0 errors).
Run 5: re-importing an existing page with the default handler creates a
duplicate (``ValveRows_1``); ``import_native(path, None, handler)`` with
``conflict()`` returning ``NativeImportResolve.replace`` updates the page in
place (same GUID, 0 build errors) - which is what "Replace" does here.
"""
from __future__ import print_function

import os
import re
import time

try:
    text_type = unicode  # noqa: F821
except NameError:
    text_type = str

SUFFIX = u"_VisuSYS"
TYPE_VISU = u"f18bec89-9fef-401d-9953-2f11739a6808"
_ENTRY_OPEN = u'<Single Type="{6198ad31-4b98-445c-927f-3258a0e82fe3}"'
# An export entry opens with a <Single> whose Type is the entry type; other
# attributes may come first (VisuSYS writes xml:space="preserve" before Type,
# measured in Run 4 - the literal _ENTRY_OPEN then matched nothing).
_ENTRY_OPEN_RE = re.compile(u'<Single\\b[^>]*?\\bType="\\{6198ad31-4b98-445c-927f-3258a0e82fe3\\}"', re.I)
_NAME_RE = re.compile(u'(<Single Name="Name" Type="string">)(.*?)(</Single>)', re.S)


def norm_guid(value):
    if value is None:
        return None
    s = text_type(value).strip().strip(u"{}").lower()
    return s or None


def xml_escape(s):
    return s.replace(u"&", u"&amp;").replace(u"<", u"&lt;").replace(u">", u"&gt;")


def xml_unescape(s):
    return s.replace(u"&lt;", u"<").replace(u"&gt;", u">").replace(u"&quot;", u'"').replace(
        u"&apos;", u"'").replace(u"&amp;", u"&")


def _entries(text):
    """(start, end) of every export entry."""
    starts = [m.start() for m in _ENTRY_OPEN_RE.finditer(text)]
    return [(s, starts[i + 1] if i + 1 < len(starts) else len(text)) for i, s in enumerate(starts)]


def _meta(entry):
    """(guid, type_guid, name, name_match) of an entry's MetaObject."""
    meta = entry.find(u'Name="MetaObject"')
    if meta < 0:
        return None
    g = re.compile(u'<Single Name="Guid" Type="System.Guid">(.*?)</Single>').search(entry, meta)
    t = re.compile(u'<Single Name="TypeGuid" Type="System.Guid">(.*?)</Single>').search(entry, meta)
    n = _NAME_RE.search(entry, g.end() if g else meta)
    if not (g and t and n):
        return None
    return norm_guid(g.group(1)), norm_guid(t.group(1)), xml_unescape(n.group(2)), n


def pages_in_export(text):
    """[(guid, name)] of the visualization objects in a native export."""
    pages = []
    for start, end in _entries(text):
        m = _meta(text[start:end])
        if m and m[1] == TYPE_VISU:
            pages.append((m[0], m[2]))
    return pages


def unique_name(base, exists):
    """``base_VisuSYS``, then ``base_VisuSYS_2``, ... (first that is free)."""
    candidate = base + SUFFIX
    n = 2
    while exists(candidate):
        candidate = u"%s%s_%d" % (base, SUFFIX, n)
        n += 1
    return candidate


def rename_page(text, guid, new_name, new_guid):
    """The export with page ``guid`` renamed and given ``new_guid``.

    The name is changed in the page's MetaObject only; every occurrence of
    the old GUID (MetaObject, ParentGuid of children, owning-object GUIDs of
    elements) is replaced so the import creates a separate object.
    """
    for start, end in _entries(text):
        entry = text[start:end]
        m = _meta(entry)
        if m and m[0] == norm_guid(guid):
            nm = m[3]
            entry = entry[:nm.start(2)] + xml_escape(new_name) + entry[nm.end(2):]
            text = text[:start] + entry + text[end:]
            break
    else:
        raise ValueError(u"page %s not in export" % guid)
    return re.sub(re.escape(norm_guid(guid)), norm_guid(new_guid), text, flags=re.I)


_EXPORT_WRAPPER = u"{3daac5e4-660e-42e4-9cea-3711b98bfb63}"
_ISROOT_RE = re.compile(u'(<Single Name="IsRoot" Type="bool">)False(</Single>)')


def as_entry_list_export(text, view_guid=None):
    """The export in the shape ``import_native`` accepts.

    Measured on 3.5.22.30 (Run 4): an ``ExportFile`` with one
    ``StructuredView`` per object entry (what VisuSYS writes) is ignored -
    ``import_native`` returns ``NativeImportResult.no_changes``. The IDE's
    own shape (one ``StructuredView`` holding a ``{3daac5e4}`` export with
    an ``EntryList`` of root entries) imports. Files already in that shape
    come back unchanged.
    """
    if _EXPORT_WRAPPER in text:
        return text
    entries = []
    for start, end in _entries(text):
        entry = text[start:end]
        entry = entry[:entry.rfind(u"</Single>") + len(u"</Single>")]
        entry = re.sub(u'^<Single\\b[^>]*?\\bType=', u'<Single Type=', entry)
        entries.append(_ISROOT_RE.sub(u"\\1True\\2", entry, count=1))
    if not entries:
        return text
    return (u'<ExportFile>\r\n  <StructuredView Guid="{%s}">\r\n'
            u'<Single xml:space="preserve" Type="%s" Method="IArchivable">\r\n'
            u'  <Null Name="Profile" />\r\n  <List2 Name="EntryList">\r\n'
            % (norm_guid(view_guid or new_guid()), _EXPORT_WRAPPER)
            + u"\r\n".join(entries)
            + u'\r\n  </List2>\r\n  <Null Name="ProfileName" />\r\n</Single>  </StructuredView>\r\n</ExportFile>\r\n')


def import_succeeded(result):
    """``import_native`` returns a NativeImportResult; ``no_changes`` means nothing was imported."""
    return u"no_changes" not in text_type(result).lower()


def choice_index(result):
    """``system.ui.choose`` returns an index or a tuple starting with one."""
    if isinstance(result, (tuple, list)):
        result = result[0] if result else -1
    try:
        return int(result)
    except Exception:
        return -1


def outbox_files(outbox):
    if not os.path.isdir(outbox):
        return []
    return sorted(os.path.join(outbox, f) for f in os.listdir(outbox)
                  if f.lower().endswith(u".export") and os.path.isfile(os.path.join(outbox, f)))


def read_utf8(path):
    import codecs
    f = codecs.open(path, "r", "utf-8-sig")
    try:
        return f.read()
    finally:
        f.close()


def write_utf8(path, text):
    f = open(path, "wb")
    try:
        f.write(text.encode("utf-8"))
    finally:
        f.close()


def new_guid():
    try:
        import uuid
        return text_type(uuid.uuid4())
    except Exception:
        from System import Guid
        return text_type(Guid.NewGuid().ToString())


def se_global(name):
    g = globals()
    if name in g:
        return g[name]
    try:
        import scriptengine  # noqa: F401
        return getattr(scriptengine, name, None)
    except Exception:
        return None


def ui(kind, msg):
    system = se_global("system")
    try:
        getattr(system.ui, kind)(msg)
    except Exception:
        print(msg)


def retarget_page(text, guid, existing_guid):
    """The export with page ``guid`` given the GUID of the existing page.

    Measured on 3.5.22.30 (research 07 "Run 5"): ``import_native`` calls the
    handler's ``conflict()`` for an entry whose GUID already exists, and
    ``NativeImportResolve.replace`` then updates that object in place. Giving
    our page the existing page's GUID makes a replace hit exactly that page.
    Every occurrence of the old GUID in the file is re-pointed (owning-object
    GUIDs of the elements, ParentGuid of children).
    """
    old, new = norm_guid(guid), norm_guid(existing_guid)
    if old == new:
        return text
    if old not in [g for g, _ in pages_in_export(text)]:
        raise ValueError(u"page %s not in export" % guid)
    return re.sub(re.escape(old), new, text, flags=re.I)


def objects_named(app, name):
    try:
        return list(app.find(name, True))
    except Exception:
        return []


def find_in(app, name):
    return len(objects_named(app, name)) > 0


def visu_named(app, name):
    """The existing visualization called ``name`` (names are not unique across
    object kinds: a CFC POU may share a visu's name), or None."""
    for o in objects_named(app, name):
        try:
            if norm_guid(o.type) == TYPE_VISU:
                return o
        except Exception:
            pass
    return None


def plan_file(pages, app):
    """[(page guid, name, existing visu or None, name clash)] for one file."""
    plan = []
    for guid, name in pages:
        plan.append((guid, name, visu_named(app, name), find_in(app, name)))
    return plan


REPLACE, COPIES, CANCEL = 0, 1, 2


def ask_conflict(file_name, plan, app):
    """REPLACE, COPIES or CANCEL for a file with name clashes."""
    system = se_global("system")
    replaceable = [n for _, n, v, _ in plan if v is not None]
    others = [n for _, n, v, clash in plan if clash and v is None]
    lines = [u"VisuSYS: %s contains pages whose names already exist in the application." % file_name]
    if replaceable:
        lines.append(u"Replace updates these visualizations in place (same object, same GUID): "
                     + u", ".join(replaceable))
    if others:
        lines.append(u"Not visualizations, never replaced - imported as copies: " + u", ".join(others))
    lines.append(u"Nothing else in the project is changed. Nothing is saved.")
    options = []
    if replaceable:
        options.append((REPLACE, u"Replace existing visualization(s)"))
    options.append((COPIES, u"Import as copies (%s)" % u", ".join(
        unique_name(n, lambda x: find_in(app, x)) for _, n, _, clash in plan if clash)))
    options.append((CANCEL, u"Cancel this file"))
    try:
        i = choice_index(system.ui.choose(u"\n".join(lines), [t for _, t in options]))
    except Exception:
        return CANCEL
    return options[i][0] if 0 <= i < len(options) else CANCEL


def resolve_value(resolve, name):
    return getattr(resolve, name, None) if resolve is not None else None


def non_replacing(resolve):
    """A NativeImportResolve member that never overwrites (live check L3:
    member names other than ``replace`` are unverified)."""
    for n in (u"skip", u"keep", u"ignore", u"copy", u"rename"):
        v = resolve_value(resolve, n)
        if v is not None:
            return v
    for n in sorted(dir(resolve)) if resolve is not None else []:
        if not n.startswith(u"_") and n.lower() != u"replace":
            return getattr(resolve, n)
    return None


def make_handler(base, resolve, allowed_guids):
    """A NativeImportHandler answering ``replace`` only for the existing
    objects in ``allowed_guids`` (the pages of our file the user agreed to
    replace) and a non-replacing answer for every other conflict."""
    allowed = set(norm_guid(g) for g in allowed_guids)

    class VisusysReplaceHandler(base):
        # Class attributes, fresh per make_handler() call: no __init__ on a
        # subclass of the .NET NativeImportHandler (as in the Run 5 probe).
        replaced = []
        refused = []
        errors = []

        def conflict(self, name, existingObject, newguid):
            try:
                existing = norm_guid(existingObject.guid)
            except Exception:
                existing = None
            if existing is not None and existing in allowed:
                self.replaced.append((text_type(name), existing))
                return resolve_value(resolve, u"replace")
            self.refused.append((text_type(name), existing))
            return non_replacing(resolve)

        def progress(self, name, pastedObject, exception):
            if exception is not None:
                self.errors.append(u"%s: %s" % (name, exception))

        def skipped(self, *args):
            self.errors.append(u"skipped by CODESYS: %s" % u", ".join(text_type(a) for a in args))

    return VisusysReplaceHandler()


def import_file(app, path, replace_guids):
    """``import_native`` with our replace handler; returns (result, handler)."""
    base = se_global("NativeImportHandler") or object
    resolve = se_global("NativeImportResolve")
    handler = make_handler(base, resolve, replace_guids)
    if resolve is None and replace_guids:
        raise RuntimeError(u"NativeImportResolve is not available; cannot replace")
    return app.import_native(path, None, handler), handler


def move_to_imported(path, outbox):
    done = os.path.join(outbox, u"imported")
    if not os.path.isdir(done):
        os.makedirs(done)
    target = os.path.join(done, u"%s-%s" % (time.strftime("%Y%m%d-%H%M%S"), os.path.basename(path)))
    os.rename(path, target)


def message(msg):
    """One line in the CODESYS message view."""
    system = se_global("system")
    try:
        system.write_message(msg)
    except Exception:
        print(msg)


def process_file(app, path):
    """Imports one outbox file. Returns (created, replaced, skipped, failed)."""
    base = os.path.basename(path)
    try:
        text = read_utf8(path)
    except Exception as e:
        return [], [], [], [u"%s: %s" % (base, e)]
    pages = pages_in_export(text)
    if not pages:
        return [], [], [u"%s: no visualization page inside" % base], []
    plan = plan_file(pages, app)
    choice = None
    if any(clash for _, _, _, clash in plan):
        choice = ask_conflict(base, plan, app)
        if choice == CANCEL:
            return [], [], [u"%s: cancelled" % base], []
    to_create, to_replace = [], {}
    for guid, name, visu, clash in plan:
        if clash and choice == REPLACE and visu is not None:
            existing = norm_guid(visu.guid)
            text = retarget_page(text, guid, existing)
            to_replace[existing] = name
        elif clash:
            alt = unique_name(name, lambda n: find_in(app, n))
            text = rename_page(text, guid, alt, new_guid())
            to_create.append(alt)
        else:
            to_create.append(name)
    tmp = path + u".importing"
    try:
        write_utf8(tmp, as_entry_list_export(text))
        result, handler = import_file(app, tmp, list(to_replace))
    except Exception as e:
        return [], [], [], [u"%s: %s" % (base, e)]
    finally:
        if os.path.exists(tmp):
            try:
                os.remove(tmp)
            except Exception:
                pass
    confirmed = set(g for _, g in handler.replaced)
    created = [n for n in to_create if find_in(app, n)]
    replaced = [to_replace[g] for g in to_replace if g in confirmed]
    failed = []
    for g, n in to_replace.items():
        if g not in confirmed:
            failed.append(u"%s: CODESYS did not offer to replace %s; check the application for a "
                          u"duplicate such as %s_1" % (base, n, n))
    missing = [n for n in to_create if n not in created]
    if missing or not import_succeeded(result):
        failed.append(u"%s: CODESYS imported nothing for %s (import_native: %s)"
                      % (base, u", ".join(missing or to_create or list(to_replace.values())), text_type(result)))
    for name, g in handler.refused:
        failed.append(u"%s: conflict with existing object %s (%s) refused - not replaced" % (base, name, g))
    failed += [u"%s: %s" % (base, e) for e in handler.errors]
    for n in created:
        message(u"VisuSYS import: created %s" % n)
    for n in replaced:
        message(u"VisuSYS import: replaced %s (updated in place)" % n)
    for f in failed:
        message(u"VisuSYS import: FAILED " + f)
    if not failed:
        move_to_imported(path, os.path.dirname(path))
    return created, replaced, [], failed


def main():
    projects = se_global("projects")
    project = getattr(projects, "primary", None) if projects is not None else None
    if project is None:
        ui("info", u"VisuSYS: open a project first.")
        return
    try:
        app = project.active_application
    except Exception:
        app = None
    if app is None:
        ui("info", u"VisuSYS: the project has no active application.")
        return
    outbox = os.path.join(os.environ.get("LOCALAPPDATA", u""), u"VisuSYS", u"outbox")
    files = outbox_files(outbox)
    if not files:
        ui("info", u"VisuSYS: nothing to import (%s is empty)." % outbox)
        return

    created, replaced, skipped, failed = [], [], [], []
    for path in files:
        c, r, s, f = process_file(app, path)
        created += c
        replaced += r
        skipped += s
        failed += f

    lines = []
    if created:
        lines.append(u"Created (not saved): " + u", ".join(created))
    if replaced:
        lines.append(u"Replaced in place (not saved): " + u", ".join(replaced))
    lines += [u"Skipped " + s for s in skipped]
    lines += [u"Failed " + s for s in failed]
    ok = created or replaced
    ui("error" if failed and not ok else "info", u"VisuSYS import\n\n" + u"\n".join(lines))


if __name__ == "__main__":
    main()
