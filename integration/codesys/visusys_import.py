# -*- coding: utf-8 -*-
"""VisuSYS - "Import page from VisuSYS" (EXPERIMENTAL CODESYS Script Command).

Imports the visualization pages VisuSYS left in
``%LOCALAPPDATA%\\VisuSYS\\outbox\\*.export`` into the active application with
``import_native``. Only **new** pages are created: when a page of the same
name exists, the user chooses between importing it as ``<name>_VisuSYS``
(fresh object GUID) and cancelling that file. Nothing is overwritten,
saved, built, downloaded or taken online. Imported files move to
``outbox\\imported\\``.

Runs inside CODESYS 3.5.22.30+ (IronPython 2.7); also valid CPython 3 so the
pure helpers are unit-tested in integration/codesys/tests.

LIVE-IDE CHECKS STILL OPEN (research 02 section 8):
  L3  ``import_native`` conflict handling and NativeImportResolve values
      (this script avoids conflicts by renaming before the import).
  I1  Exact return value of ``system.ui.choose`` in 3.5.22 (index, or a
      tuple whose first item is the index - both are handled).
  I2  That importing into the application object places pages under it
      (and not into a sub-folder) for exports produced by VisuSYS.
  I3  That a renamed page with a fresh GUID compiles (no stale references
      to the old GUID inside the element tree).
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
    out = []
    pos = text.find(_ENTRY_OPEN)
    while pos >= 0:
        nxt = text.find(_ENTRY_OPEN, pos + 1)
        out.append((pos, nxt if nxt >= 0 else len(text)))
        pos = nxt
    return out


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


def ask_rename(name, alt):
    system = se_global("system")
    options = [u"Import as '%s'" % alt, u"Cancel this file"]
    try:
        return choice_index(system.ui.choose(
            u"VisuSYS: a page named '%s' already exists in the application.\n"
            u"Existing pages are never overwritten." % name, options)) == 0
    except Exception:
        return False


def find_in(app, name):
    try:
        return len(list(app.find(name, True))) > 0
    except Exception:
        return False


def move_to_imported(path, outbox):
    done = os.path.join(outbox, u"imported")
    if not os.path.isdir(done):
        os.makedirs(done)
    target = os.path.join(done, u"%s-%s" % (time.strftime("%Y%m%d-%H%M%S"), os.path.basename(path)))
    os.rename(path, target)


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

    imported, skipped, failed = [], [], []
    for path in files:
        try:
            text = read_utf8(path)
        except Exception as e:
            failed.append(u"%s: %s" % (os.path.basename(path), e))
            continue
        pages = pages_in_export(text)
        if not pages:
            skipped.append(u"%s: no visualization page inside" % os.path.basename(path))
            continue
        names = []
        cancelled = False
        for guid, name in pages:
            if find_in(app, name):
                alt = unique_name(name, lambda n: find_in(app, n))
                if not ask_rename(name, alt):
                    cancelled = True
                    break
                text = rename_page(text, guid, alt, new_guid())
                names.append(alt)
            else:
                names.append(name)
        if cancelled:
            skipped.append(u"%s: cancelled" % os.path.basename(path))
            continue
        tmp = path + u".importing"
        try:
            write_utf8(tmp, text)
            app.import_native(tmp)
            imported.extend(names)
            os.remove(tmp)
            move_to_imported(path, outbox)
        except Exception as e:
            failed.append(u"%s: %s" % (os.path.basename(path), e))
            if os.path.exists(tmp):
                try:
                    os.remove(tmp)
                except Exception:
                    pass

    lines = []
    if imported:
        lines.append(u"Imported (not saved): " + u", ".join(imported))
    lines += [u"Skipped " + s for s in skipped]
    lines += [u"Failed " + s for s in failed]
    ui("error" if failed and not imported else "info", u"VisuSYS import\n\n" + u"\n".join(lines))


if __name__ == "__main__":
    main()
