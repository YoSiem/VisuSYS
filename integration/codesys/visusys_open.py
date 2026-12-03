# -*- coding: utf-8 -*-
"""VisuSYS - "Open in VisuSYS" (CODESYS ScriptEngine Script Command).

Collects the declarations of the primary project (one click, read-only),
writes ``symbols.json`` (schema ``visusys.symbols/1``) plus one native export
of all visualizations to ``%LOCALAPPDATA%\\VisuSYS\\exports\\<project key>\\``
and hands both to VisuSYS over the per-user named pipe, or starts
``visusys.exe`` when VisuSYS is not running.

Runs inside CODESYS 3.5.22.30+ (IronPython 2.7). The file is also valid
CPython 3: every piece of pure logic (JSON writer, kind mapping, hashing,
CSV/XML parsing, the tree walker, message building) runs without the
ScriptEngine globals and is covered by ``integration/codesys/tests``.

Never modifies, saves, builds or goes online with the project. Installed by
``visusys-cli.exe codesys install`` (which bakes the exe path into VISUSYS_EXE);
see docs/codesys-integration.md.

LIVE-IDE CHECKS STILL OPEN (research 02 section 8; run on a real IDE):
  L1  Which ScriptDir / Script Commands folder 3.5.18 reads (not a target,
      but decides whether older IDEs show the button at all).
  L2  Whether ``textual_declaration`` exists on visualization objects (then
      the interface is read directly; else from the native export - both
      paths are implemented, the first that works wins).
  L3  ``import_native`` conflict behaviour / NativeImportResolve values
      (only relevant for visusys_import.py).
  L4  Whether a config.json ``Path`` containing ``..`` is rejected.
  L5  Availability of ``hashlib``, ``ctypes``, ``codecs`` in the 3.5.22
      IronPython (fallbacks to .NET exist for hashlib and file I/O; ctypes is
      only needed for AllowSetForegroundWindow).
  L6  Duration of the full walk on a ~1.5k-object project (target < 3 s).
  L7  Exact keyword names of ``export_native`` and ``system.progress_*`` in
      3.5.22 (positional calls with fallbacks are used).
  L8  That ``export_io_mappings_as_csv`` exists on top-level devices and
      writes Windows-1252 CSV ("CoDeSys Mapping Export V1.2").
  L9  That IScriptTaskObject exposes ``interval`` / ``pous`` on task objects.

MEASURED headless on 3.5.22.30 (--noUI, research 07 "Run 4"): L2 visus have
no textual_declaration (export path used); L5 hashlib/ctypes/codecs/uuid/json
import; L6 1.2 s / 0.6 s on a 19-object application; L7 positional
export_native works; L9 interval/pous read. Fixed then: libraries come from
``references`` (get_libraries() returns names only), System.IO.Pipes needs
clr.AddReference("System.Core").
"""
from __future__ import print_function

import os
import re
import sys
import time

VISUSYS_EXE = None  # baked in by the VisuSYS installer

GENERATOR_NAME = u"visusys-codesys"
GENERATOR_VERSION = u"0.1.0"
SCHEMA = u"visusys.symbols/1"
PROTOCOL_VERSION = 1
PIPE_CONNECT_MS = 300
PIPE_ACK_MS = 1000

try:  # Python 2 / IronPython
    text_type = unicode  # noqa: F821
    int_types = (int, long)  # noqa: F821
except NameError:  # Python 3
    text_type = str
    int_types = (int,)

# ---------------------------------------------------------------------------
# Object kinds (type GUIDs are facts of the CODESYS object model; table
# re-implemented from cds-text-sync docs/object-kinds.md, MIT)
# ---------------------------------------------------------------------------

TYPE_APPLICATION = u"639b491f-5557-464c-af91-1471bac9f549"
TYPE_VISU = u"f18bec89-9fef-401d-9953-2f11739a6808"
TYPE_DEVICE = u"225bfe47-7336-4dbc-9419-4105a7c831fa"
TYPE_SLOT_DEVICE = u"085766fd-043e-4545-8e8d-d651d56d5d3b"
TYPE_TASK = u"98a2708a-9b18-4f31-82ed-a1465b24fa2d"
TYPE_LIBMAN = u"adb5cb65-8e1d-4a00-b70a-375ea27582f3"

TYPE_KINDS = {
    u"6f9dac99-8de1-4efc-8465-68ac443b7d08": u"pou",  # refined by declaration
    u"c3fc9989-e24b-4002-a2c7-827a0a2595f4": u"pou",  # check function
    u"f8a58466-d7f6-439f-bbb8-d4600e41d099": u"method",
    u"62ebfd1c-d342-43e5-8efb-f22b6d8e4a04": u"method",  # abstract method
    u"5a3b8626-d3e9-4f37-98b5-66420063d91e": u"property",
    u"792f2eb6-721e-4e64-ba20-bc98351056db": u"accessor",
    u"28747452-a93d-4b34-8d05-d2c6018edd7d": u"accessor",
    u"8ac092e5-3128-4e26-9e7e-11016c6684f2": u"action",
    u"a10c6218-cb94-436f-91c6-e1652575253d": u"transition",
    u"6654496c-404d-479a-aad2-8551054e5f1e": u"itf",
    u"f89f7675-27f1-46b3-8abb-b7da8e774ffd": u"itf_method",
    u"ffbfa93a-b94d-45fc-a329-229860183b1d": u"gvl",
    u"261bd6e6-249c-4232-bb6f-84c2fbeef430": u"persistent_gvl",
    u"c2cda7a9-0ba4-4146-b563-22a42fa0eb72": u"task_local_gvl",
    u"722bc402-e00b-490a-8138-0a7d01b3426e": u"nvl",
    u"2db5746d-d284-4425-9f7f-2663a34b0ebc": u"dut",
    TYPE_VISU: u"visu",
    u"738bea1e-99bb-4f04-90bb-a7a567e74e3a": u"folder",
    TYPE_DEVICE: u"device",
    TYPE_SLOT_DEVICE: u"device",
    TYPE_TASK: u"task",
    TYPE_LIBMAN: u"libman",
    u"2bef0454-1bd3-412a-ac2c-af0f31dbc40f": u"text_list",
    u"63784cbb-9ba0-45e6-9d69-babf3f040511": u"text_list",
    u"bb0b9044-714e-4614-ad3e-33cbdf34d16b": u"image_pool",
}

POU_KEYWORDS = {
    u"PROGRAM": u"pou_program",
    u"FUNCTION_BLOCK": u"pou_fb",
    u"FUNCTION": u"pou_function",
    u"INTERFACE": u"itf",
}

MEMBER_KINDS = (u"method", u"property", u"accessor", u"action", u"transition",
                u"itf_method", u"itf_property")


def norm_guid(value):
    """'{ABC-...}' / .NET Guid -> 'abc-...' (lower case, no braces)."""
    if value is None:
        return None
    s = text_type(value).strip().strip(u"{}").lower()
    return s or None


_COMMENT_RE = re.compile(r"//[^\n]*|/\*.*?\*/", re.S)


def _strip_nested_comments(text):
    """Remove (* ... *) comments, nesting allowed."""
    out = []
    depth = 0
    i = 0
    n = len(text)
    while i < n:
        two = text[i:i + 2]
        if two == u"(*":
            depth += 1
            i += 2
            continue
        if two == u"*)" and depth > 0:
            depth -= 1
            i += 2
            continue
        if depth == 0:
            out.append(text[i])
        i += 1
    return u"".join(out)


def first_keyword(declaration):
    """First ST keyword of a declaration, skipping comments and pragmas."""
    if not declaration:
        return None
    text = _strip_nested_comments(text_type(declaration))
    text = _COMMENT_RE.sub(u" ", text)
    text = re.sub(r"\{[^}]*\}", u" ", text)
    m = re.search(r"[A-Za-z_][A-Za-z0-9_]*", text)
    return m.group(0).upper() if m else None


def kind_for(type_guid, declaration=None, parent_kind=None):
    """Schema ``kind`` for an object."""
    kind = TYPE_KINDS.get(norm_guid(type_guid) or u"", u"other")
    if kind == u"pou":
        return POU_KEYWORDS.get(first_keyword(declaration), u"other")
    if kind == u"property" and parent_kind == u"itf":
        return u"itf_property"
    return kind


# ---------------------------------------------------------------------------
# Hashing and names shared with the Rust side (crates/visusys-platform)
# ---------------------------------------------------------------------------

def _utf8(text):
    return text_type(text).encode("utf-8")


def sha1_hex(text):
    data = _utf8(text)
    try:
        import hashlib
        return text_type(hashlib.sha1(data).hexdigest())
    except Exception:  # IronPython without hashlib: use .NET
        import clr  # noqa: F401
        from System.Security.Cryptography import SHA1
        from System.Text import Encoding
        digest = SHA1.Create().ComputeHash(Encoding.UTF8.GetBytes(text_type(text)))
        return u"".join(u"%02x" % b for b in digest)


def project_key(project_path):
    """Export folder name; identical to paths::project_export_key in Rust."""
    return sha1_hex(text_type(project_path).replace(u"/", u"\\").lower())


def user_key(sid):
    """16 hex chars; identical to ipc::protocol::user_key in Rust."""
    return sha1_hex(text_type(sid))[:16]


def pipe_name(sid):
    """Pipe name as .NET NamedPipeClientStream wants it (no \\\\.\\pipe\\)."""
    return u"visusys-" + user_key(sid)


# ---------------------------------------------------------------------------
# JSON writer (hand-rolled: stdlib json is not guaranteed in IronPython)
# ---------------------------------------------------------------------------

class Obj(object):
    """Ordered JSON object: a list of (key, value) pairs."""

    def __init__(self, *pairs):
        self.pairs = list(pairs)

    def add(self, key, value):
        self.pairs.append((key, value))
        return self

    def get(self, key, default=None):
        for k, v in self.pairs:
            if k == key:
                return v
        return default

    def set(self, key, value):
        for i, (k, _) in enumerate(self.pairs):
            if k == key:
                self.pairs[i] = (key, value)
                return self
        return self.add(key, value)


def json_string(s):
    out = [u'"']
    for ch in text_type(s):
        o = ord(ch)
        if ch == u'"':
            out.append(u'\\"')
        elif ch == u"\\":
            out.append(u"\\\\")
        elif ch == u"\n":
            out.append(u"\\n")
        elif ch == u"\r":
            out.append(u"\\r")
        elif ch == u"\t":
            out.append(u"\\t")
        elif o < 0x20 or 0x7F <= o <= 0xFFFF:
            out.append(u"\\u%04x" % o)
        elif o > 0xFFFF:  # CPython 3: split into a surrogate pair
            o -= 0x10000
            out.append(u"\\u%04x\\u%04x" % (0xD800 + (o >> 10), 0xDC00 + (o & 0x3FF)))
        else:
            out.append(ch)
    out.append(u'"')
    return u"".join(out)


def json_dumps(value, indent=1, _level=0):
    """Serialise Obj/dict/list/str/int/float/bool/None to ASCII-only JSON."""
    pad = u"\n" + u" " * (indent * (_level + 1)) if indent else u""
    end = u"\n" + u" " * (indent * _level) if indent else u""
    sep = u": " if indent else u":"
    if value is None:
        return u"null"
    if value is True:
        return u"true"
    if value is False:
        return u"false"
    if isinstance(value, int_types):
        return text_type(value)
    if isinstance(value, float):
        if value != value or value in (float("inf"), float("-inf")):
            return u"null"
        return text_type(repr(value))
    if isinstance(value, Obj):
        items = value.pairs
    elif isinstance(value, dict):
        items = sorted(value.items())
    else:
        items = None
    if items is not None:
        if not items:
            return u"{}"
        parts = [pad + json_string(k) + sep + json_dumps(v, indent, _level + 1) for k, v in items]
        return u"{" + u",".join(parts) + end + u"}"
    if isinstance(value, (list, tuple)):
        if not value:
            return u"[]"
        parts = [pad + json_dumps(v, indent, _level + 1) for v in value]
        return u"[" + u",".join(parts) + end + u"]"
    return json_string(value)


# ---------------------------------------------------------------------------
# Small text helpers
# ---------------------------------------------------------------------------

def utc_now_iso(now=None):
    t = time.gmtime(now if now is not None else time.time())
    return text_type(time.strftime("%Y-%m-%dT%H:%M:%SZ", t))


def quote_arg(arg):
    """Quote one argument for a Windows command line (CommandLineToArgvW rules)."""
    arg = text_type(arg)
    if arg and not re.search(r'[\s"]', arg):
        return arg
    out = [u'"']
    backslashes = 0
    for ch in arg:
        if ch == u"\\":
            backslashes += 1
        elif ch == u'"':
            out.append(u"\\" * (backslashes * 2 + 1) + u'"')
            backslashes = 0
        else:
            out.append(u"\\" * backslashes + ch)
            backslashes = 0
    out.append(u"\\" * (backslashes * 2) + u'"')
    return u"".join(out)


def build_command_line(project_path, symbols_path, ide_pid):
    args = [u"--project", project_path, u"--symbols", symbols_path]
    if ide_pid:
        args += [u"--ide-pid", text_type(ide_pid)]
    return u" ".join(quote_arg(a) for a in args)


def build_open_message(project_path, symbols_path, ide_pid):
    """One protocol-v1 line (with trailing newline)."""
    msg = Obj((u"v", PROTOCOL_VERSION), (u"cmd", u"open"),
              (u"project", project_path), (u"symbols", symbols_path))
    if ide_pid:
        msg.add(u"ide_pid", int(ide_pid))
    return json_dumps(msg, indent=0) + u"\n"


def parse_reply(line):
    """Minimal check of a reply line: (ok, pid or None)."""
    if not line:
        return False, None
    ok = re.search(r'"ok"\s*:\s*true', line) is not None
    m = re.search(r'"pid"\s*:\s*(\d+)', line)
    return ok, (int(m.group(1)) if m else None)


def candidate_exes(baked, env_value, registry_dirs, sidecar_exe):
    """Exe lookup order of research 6.5: baked, env, registry, sidecar."""
    out = []
    for c in [baked, env_value]:
        if c:
            out.append(text_type(c))
    for d in registry_dirs or []:
        if d:
            out.append(os.path.join(text_type(d), u"visusys.exe"))
    if sidecar_exe:
        out.append(text_type(sidecar_exe))
    return out


def find_exe(candidates, exists=os.path.isfile):
    for c in candidates:
        if exists(c):
            return c
    return None


# ---------------------------------------------------------------------------
# IO mapping CSV ("CoDeSys Mapping Export V1.2": ';', 6 columns, cp1252)
# ---------------------------------------------------------------------------

def iec_type_from_address(address):
    m = re.match(r"%[IQM]([XBWDL])", (address or u"").strip().upper())
    if not m:
        return None
    return {u"X": u"BOOL", u"B": u"BYTE", u"W": u"WORD", u"D": u"DWORD", u"L": u"LWORD"}[m.group(1)]


def parse_io_csv(text):
    """Rows of a mapping export as dicts (variable may be empty)."""
    rows = []
    for raw in text.splitlines():
        line = raw.strip(u"\r\n")
        if not line.strip() or line.lstrip().startswith(u"//"):
            continue
        f = line.split(u";")
        if len(f) < 6:
            continue
        if len(f) > 6:  # unquoted ';' inside the description
            f = f[:3] + [u";".join(f[3:-2])] + f[-2:]
        rows.append({u"variable": f[0].strip(), u"parameter": f[1].strip(),
                     u"unit": f[2].strip(), u"description": f[3].strip(),
                     u"iec_address": f[4].strip(), u"device": f[5].strip()})
    return rows


def io_records(rows, device_paths):
    """Schema ``io`` entries for mapped rows (unnamed rows are skipped)."""
    out = []
    for r in rows:
        var = r[u"variable"]
        if not var:
            continue
        out.append(Obj(
            (u"device_path", device_paths.get(r[u"device"].lower(), [r[u"device"]])),
            (u"parameter", r[u"parameter"]),
            (u"variable", var),
            # A plain identifier creates a new variable; a dotted path maps to
            # an existing one (CODESYS mapping semantics).
            (u"creates_variable", u"." not in var),
            (u"iec_address", r[u"iec_address"] or None),
            (u"iec_type", iec_type_from_address(r[u"iec_address"])),
            (u"description", r[u"description"] or None)))
    return out


# ---------------------------------------------------------------------------
# Native export (.export XML) - visualization facts
# ---------------------------------------------------------------------------

_ENTRY_OPEN = u'<Single Type="{6198ad31-4b98-445c-927f-3258a0e82fe3}"'
# Attribute order is not fixed (VisuSYS writes xml:space="preserve" first).
_ENTRY_OPEN_RE = re.compile(u'<Single\\b[^>]*?\\bType="\\{6198ad31-4b98-445c-927f-3258a0e82fe3\\}"', re.I)


def xml_unescape(s):
    s = re.sub(u"&#x([0-9A-Fa-f]+);", lambda m: unichr_(int(m.group(1), 16)), s)
    s = re.sub(u"&#([0-9]+);", lambda m: unichr_(int(m.group(1))), s)
    return (s.replace(u"&lt;", u"<").replace(u"&gt;", u">").replace(u"&quot;", u'"')
            .replace(u"&apos;", u"'").replace(u"&amp;", u"&"))


def unichr_(code):
    try:
        return unichr(code)  # noqa: F821
    except NameError:
        return chr(code)


def _single(name, typ, text, start=0):
    m = re.compile(u'<Single Name="%s" Type="%s">(.*?)</Single>' % (name, re.escape(typ)), re.S).search(text, start)
    return (xml_unescape(m.group(1)), m.end()) if m else (None, start)


def parse_native_export_visus(text):
    """guid -> {name, size, is_start, interface} for every VisualObject entry."""
    result = {}
    starts = [m.start() for m in _ENTRY_OPEN_RE.finditer(text)]
    for i, pos in enumerate(starts):
        entry = text[pos:starts[i + 1] if i + 1 < len(starts) else len(text)]
        meta = entry.find(u'Name="MetaObject"')
        if meta < 0:
            continue
        guid, after = _single(u"Guid", u"System.Guid", entry, meta)
        type_guid, _ = _single(u"TypeGuid", u"System.Guid", entry, meta)
        if norm_guid(type_guid) != TYPE_VISU or not guid:
            continue
        name, _ = _single(u"Name", u"string", entry, after)
        sx, _ = _single(u"SizeX", u"int", entry, meta)
        sy, _ = _single(u"SizeY", u"int", entry, meta)
        start, _ = _single(u"IsStartVisu", u"bool", entry, meta)
        blobs = re.findall(u'<Single Name="TextBlobForSerialisation" Type="string">(.*?)</Single>', entry, re.S)
        interface = None
        for b in reversed(blobs):  # the visu interface is the object's own text document
            if u"VAR" in b.upper():
                interface = xml_unescape(b)
                break
        size = None
        if sx is not None and sy is not None:
            try:
                size = [int(sx), int(sy)]
            except ValueError:
                size = None
        result[norm_guid(guid)] = {u"name": name, u"size": size,
                                   u"is_start": (start or u"").strip().lower() == u"true",
                                   u"interface": interface}
    return result


# ---------------------------------------------------------------------------
# ScriptEngine access (all getters wrapped)
# ---------------------------------------------------------------------------

def se_global(name):
    """A ScriptEngine global (``projects``, ``system``) or None outside CODESYS."""
    g = globals()
    if name in g:
        return g[name]
    try:
        import scriptengine  # noqa: F401
        return getattr(scriptengine, name, None)
    except Exception:
        return None


def safe(diag, guid, what, fn, default=None):
    try:
        return fn()
    except Exception as e:  # ScriptEngine getters raise instead of returning None
        if diag is not None:
            diag.append(Obj((u"guid", guid), (u"message", u"%s raised: %s" % (what, text_type(e)))))
        return default


def _attr(obj, name, default=None):
    try:
        return getattr(obj, name)
    except Exception:
        return default


def obj_name(obj):
    for fn in (lambda: obj.get_name(False), lambda: obj.name):
        try:
            v = fn()
            if v is not None:
                return text_type(v)
        except Exception:
            pass
    return u""


def read_text_document(diag, guid, obj, attr):
    # Only called when has_textual_declaration is set, so a raise is news.
    doc = safe(diag, guid, attr, lambda: getattr(obj, attr))
    if doc is None:
        return None
    text = safe(diag, guid, attr + u".text", lambda: doc.text)
    if text is None:
        return None
    if isinstance(text, bytes) and not isinstance(text, text_type):
        try:
            text = text.decode("utf-8")
        except Exception:
            text = text.decode("latin-1")
    return text_type(text)


def has_flag(obj, name):
    v = _attr(obj, name, False)
    try:
        return bool(v() if callable(v) else v)
    except Exception:
        return False


class Walk(object):
    """Result of :func:`walk_project`."""

    def __init__(self):
        self.applications = []      # Obj per application
        self.pool_objects = []      # objects outside any application
        self.visu_objects = []      # (script object, app Obj or None)
        self.devices = []           # (script object, tree_path) of top-level devices
        self.device_paths = {}      # lower-case device name -> tree path
        self.libmans = []           # (script object, app Obj or None)
        self.diagnostics = []


def walk_project(project, active_app_guid=None, progress=None):
    """Depth-first walk of the project tree; never writes to the project."""
    w = Walk()
    roots = safe(w.diagnostics, None, u"project.get_children", lambda: list(project.get_children(False)), [])
    stack = [(o, None, [], None, None) for o in reversed(roots)]
    count = 0
    while stack:
        obj, parent_info, parent_path, app, parent_kind = stack.pop()
        count += 1
        if progress is not None and count % 50 == 0:
            progress(count)
        guid = norm_guid(safe(w.diagnostics, None, u"guid", lambda: obj.guid))
        type_guid = norm_guid(safe(w.diagnostics, guid, u"type", lambda: obj.type))
        name = obj_name(obj)
        path = parent_path + [name]
        is_app = type_guid == TYPE_APPLICATION or has_flag(obj, u"is_application")
        children = safe(w.diagnostics, guid, u"get_children", lambda: list(obj.get_children(False)), [])
        if is_app:
            new_app = Obj((u"guid", guid), (u"name", name), (u"tree_path", path),
                          (u"active", bool(active_app_guid) and guid == active_app_guid),
                          (u"libraries", []), (u"objects", []), (u"visus", []),
                          (u"io", []), (u"tasks", []))
            w.applications.append(new_app)
            for c in reversed(children):
                stack.append((c, guid, path, new_app, u"application"))
            continue

        declaration = None
        if has_flag(obj, u"has_textual_declaration"):
            declaration = read_text_document(w.diagnostics, guid, obj, u"textual_declaration")
        kind = kind_for(type_guid, declaration, parent_kind)
        if kind == u"other" and has_flag(obj, u"is_device"):
            kind = u"device"
        if kind == u"other" and has_flag(obj, u"is_libman"):
            kind = u"libman"
        if kind == u"other" and has_flag(obj, u"is_folder"):
            kind = u"folder"
        excluded = bool(safe(None, guid, u"excluded", lambda: obj.effectively_excluded_from_build, False))
        language = u"ST" if has_flag(obj, u"has_textual_implementation") else None
        record = Obj((u"guid", guid), (u"parent_guid", parent_info), (u"type_guid", type_guid),
                     (u"kind", kind), (u"name", name), (u"tree_path", path),
                     (u"owner", parent_info if kind in MEMBER_KINDS else None),
                     (u"language", language), (u"excluded_from_build", excluded),
                     (u"declaration", declaration),
                     (u"decl_sha1", sha1_hex(declaration) if declaration is not None else None))
        (app.get(u"objects") if app is not None else w.pool_objects).append(record)

        if kind == u"device":
            w.device_paths.setdefault(name.lower(), path)
            if parent_info is None:
                w.devices.append((obj, path))
        elif kind == u"visu":
            w.visu_objects.append((obj, app, record))
        elif kind == u"libman":
            w.libmans.append((obj, app))
        elif kind == u"task" and app is not None:
            app.get(u"tasks").append(task_record(w.diagnostics, guid, obj, name))
        for c in reversed(children):
            stack.append((c, guid, path, app, kind))
    return w


def task_record(diag, guid, obj, name):
    interval = safe(None, guid, u"interval", lambda: obj.interval)
    pous = safe(None, guid, u"pous", lambda: list(obj.pous), []) or []
    names = []
    for p in pous:
        n = _attr(p, u"name", None) or _attr(p, u"pou_name", None)
        names.append(text_type(n if n is not None else p))
    return Obj((u"name", name), (u"interval", text_type(interval) if interval is not None else None),
               (u"pous", names))


def library_records(diag, libman):
    # Measured on 3.5.22.30: get_libraries() returns plain name strings; the
    # reference objects (placeholder, resolution, namespace, flags) are in
    # ``references`` (ScriptEngine 3.5.5.0+). Names only are the fallback.
    refs = safe(diag, None, u"references", lambda: list(libman.references), None)
    if refs is None:
        names = safe(diag, None, u"get_libraries", lambda: list(libman.get_libraries(False)), []) or []
        return [Obj((u"display", text_type(n)), (u"placeholder", None), (u"resolved", text_type(n)),
                    (u"namespace", None), (u"qualified_only", False), (u"system", False))
                for n in names if n is not None]
    out = []
    for r in refs:
        def a(n):
            v = _attr(r, n, None)
            return text_type(v) if v is not None else None
        placeholder = a(u"placeholder_name") if has_flag(r, u"is_placeholder") else None
        resolved = a(u"effective_resolution") or a(u"default_resolution") or a(u"name")
        out.append(Obj((u"display", a(u"name")), (u"placeholder", placeholder),
                       (u"resolved", resolved), (u"namespace", a(u"namespace")),
                       (u"qualified_only", has_flag(r, u"qualified_only")),
                       (u"system", has_flag(r, u"system_library"))))
    return out


def build_symbols(project, walk, ide, generated_utc, visu_info, export_name, io_by_device):
    """Assemble the ``visusys.symbols/1`` document."""
    for libman, app in walk.libmans:
        if app is not None:
            app.get(u"libraries").extend(library_records(walk.diagnostics, libman))
    for obj, app, record in walk.visu_objects:
        if app is None:
            continue
        guid = record.get(u"guid")
        info = visu_info.get(guid, {})
        # Live check L2: a direct textual_declaration wins over the export.
        interface = record.get(u"declaration") or info.get(u"interface")
        app.get(u"visus").append(Obj(
            (u"guid", guid), (u"name", record.get(u"name")),
            (u"size", info.get(u"size")), (u"is_start", bool(info.get(u"is_start"))),
            (u"interface", interface), (u"native_export", export_name)))
    for device_path, rows in io_by_device:
        target = None
        for app in walk.applications:
            tp = app.get(u"tree_path")
            if tp[:len(device_path)] == device_path:
                if target is None or app.get(u"active"):
                    target = app
        if target is None and walk.applications:
            target = walk.applications[0]
        if target is not None:
            target.get(u"io").extend(io_records(rows, walk.device_paths))
    path = text_type(_attr(project, u"path", u"") or u"")
    name = os.path.splitext(os.path.basename(path))[0] if path else u""
    return Obj(
        (u"schema", SCHEMA),
        (u"generator", Obj((u"name", GENERATOR_NAME), (u"version", GENERATOR_VERSION))),
        (u"generated_utc", generated_utc),
        (u"ide", ide),
        (u"project", Obj((u"path", path), (u"name", name),
                         (u"dirty", bool(safe(None, None, u"dirty", lambda: project.dirty, False))))),
        (u"applications", walk.applications),
        (u"project_pool", Obj((u"objects", walk.pool_objects))),
        (u"diagnostics", walk.diagnostics))


# ---------------------------------------------------------------------------
# File output
# ---------------------------------------------------------------------------

def write_text_utf8(path, text):
    data = text_type(text).encode("utf-8")
    f = open(path, "wb")
    try:
        f.write(data)
    finally:
        f.close()


def read_text(path, encoding):
    import codecs
    f = codecs.open(path, "r", encoding)
    try:
        return f.read()
    finally:
        f.close()


def replace_file(src, dst):
    """Atomic-ish rename over an existing file (IronPython has no os.replace)."""
    if hasattr(os, "replace"):
        os.replace(src, dst)
        return
    try:
        from System.IO import File
        if File.Exists(dst):
            File.Replace(src, dst, None)
            return
    except ImportError:
        pass
    if os.path.exists(dst):
        os.remove(dst)
    os.rename(src, dst)


def write_atomic(path, text):
    part = path + u".part"
    write_text_utf8(part, text)
    replace_file(part, path)


def export_dir_for(project_path, local_app_data):
    return os.path.join(local_app_data, u"VisuSYS", u"exports", project_key(project_path))


# ---------------------------------------------------------------------------
# IDE side effects (only reached inside CODESYS)
# ---------------------------------------------------------------------------

def ui_info(msg):
    system = se_global("system")
    try:
        system.ui.info(msg)
    except Exception:
        print(msg)


def ui_error(msg):
    system = se_global("system")
    try:
        system.ui.error(msg)
    except Exception:
        print(u"ERROR: " + msg)


def write_message(msg):
    system = se_global("system")
    try:
        system.write_message(msg)
    except Exception:
        print(msg)


class Progress(object):
    def __init__(self, title, total):
        self.system = se_global("system")
        self.ok = False
        try:
            self.system.progress_start(title, total)
            self.ok = True
        except Exception:
            pass

    def step(self, text=u""):
        if self.ok:
            try:
                self.system.progress_step(text)
            except Exception:
                self.ok = False

    def finish(self):
        if self.ok:
            try:
                self.system.progress_finish()
            except Exception:
                pass


def ide_info():
    exe, pid, version, lang = None, None, None, None
    try:
        import clr  # noqa: F401
        from System.Diagnostics import Process, FileVersionInfo
        from System.Globalization import CultureInfo
        p = Process.GetCurrentProcess()
        pid = int(p.Id)
        exe = text_type(p.MainModule.FileName)
        m = re.search(r"CODESYS (\d+\.\d+\.\d+\.\d+)", exe)
        version = m.group(1) if m else text_type(FileVersionInfo.GetVersionInfo(exe).ProductVersion)
        lang = text_type(CultureInfo.CurrentUICulture.Name)
    except Exception:
        pid = os.getpid() if hasattr(os, "getpid") else None
    return Obj((u"exe", exe), (u"version", version), (u"pid", pid), (u"ui_language", lang))


def current_user_sid():
    try:
        import clr  # noqa: F401
        from System.Security.Principal import WindowsIdentity
        return text_type(WindowsIdentity.GetCurrent().User.Value)
    except Exception:
        return None


def registry_install_dirs():
    out = []
    try:
        import clr  # noqa: F401
        from Microsoft.Win32 import Registry
        for hive in (Registry.CurrentUser, Registry.LocalMachine):
            key = hive.OpenSubKey(u"Software\\VisuSYS")
            if key is not None:
                v = key.GetValue(u"InstallDir")
                if v:
                    out.append(text_type(v))
                key.Close()
    except Exception:
        pass
    return out


def sidecar_exe():
    """``visusys.json`` next to this script: {"exe": "..."} (optional)."""
    try:
        here = os.path.dirname(os.path.abspath(__file__))
    except NameError:
        return None
    p = os.path.join(here, u"visusys.json")
    if not os.path.isfile(p):
        return None
    try:
        m = re.search(r'"exe"\s*:\s*"((?:[^"\\]|\\.)*)"', read_text(p, "utf-8"))
        return m.group(1).replace(u"\\\\", u"\\") if m else None
    except Exception:
        return None


def allow_foreground():
    try:
        import ctypes
        ctypes.windll.user32.AllowSetForegroundWindow(-1)  # ASFW_ANY
    except Exception:
        pass


def load_pipe_types():
    """(NamedPipeClientStream, PipeDirection, PipeOptions) from .NET.

    On .NET Framework System.IO.Pipes lives in System.Core.dll, which the
    CODESYS IronPython does not reference by default (measured on 3.5.22.30:
    "No module named Pipes" without the AddReference).
    """
    import clr
    try:
        clr.AddReference("System.Core")
    except Exception:
        pass
    from System.IO.Pipes import NamedPipeClientStream, PipeDirection, PipeOptions
    return NamedPipeClientStream, PipeDirection, PipeOptions


def send_to_running(line, sid):
    """True when a running VisuSYS took the request (or at least connected)."""
    if not sid:
        return False
    try:
        NamedPipeClientStream, PipeDirection, PipeOptions = load_pipe_types()
        from System.Text import UTF8Encoding
        from System import Array, Byte
    except Exception as e:
        write_message(u"VisuSYS: named pipes unavailable (%s); starting the exe instead" % text_type(e))
        return False
    stream = NamedPipeClientStream(u".", pipe_name(sid), PipeDirection.InOut, PipeOptions.Asynchronous)
    try:
        try:
            stream.Connect(PIPE_CONNECT_MS)
        except Exception:
            return False
        allow_foreground()
        data = UTF8Encoding(False).GetBytes(line)
        stream.Write(data, 0, data.Length)
        buf = Array.CreateInstance(Byte, 4096)
        ar = stream.BeginRead(buf, 0, buf.Length, None, None)
        if ar.AsyncWaitHandle.WaitOne(PIPE_ACK_MS):
            n = stream.EndRead(ar)
            reply = UTF8Encoding(False).GetString(buf, 0, n)
            ok, _ = parse_reply(reply)
            if not ok:
                write_message(u"VisuSYS answered: " + reply.strip())
        else:
            write_message(u"VisuSYS did not acknowledge within %d ms; request sent anyway" % PIPE_ACK_MS)
        return True
    finally:
        try:
            stream.Dispose()
        except Exception:
            pass


def start_exe(exe, project_path, symbols_path, ide_pid):
    import clr  # noqa: F401
    from System.Diagnostics import Process, ProcessStartInfo
    allow_foreground()
    psi = ProcessStartInfo(exe, build_command_line(project_path, symbols_path, ide_pid))
    psi.UseShellExecute = False
    Process.Start(psi)


def export_visus(project, visu_objects, out_dir, diag):
    """One export_native of all visus into a fresh file; returns file name or None."""
    objs = [o for o, _, _ in visu_objects]
    if not objs:
        return None
    tmp_name = u"visus-%d.export" % int(time.time() * 1000)
    tmp = os.path.join(out_dir, tmp_name)
    done = False
    for call in (lambda: project.export_native(objs, tmp, False),
                 lambda: project.export_native(objs, tmp)):
        try:
            call()
            done = os.path.isfile(tmp)
            if done:
                break
        except Exception as e:
            diag.append(Obj((u"guid", None), (u"message", u"export_native raised: %s" % text_type(e))))
    if not done:
        return None
    final = os.path.join(out_dir, u"visus.export")
    replace_file(tmp, final)
    return u"visus.export"


def export_io(walk, out_dir):
    result = []
    for dev, path in walk.devices:
        fn = getattr(dev, "export_io_mappings_as_csv", None)
        if fn is None:
            continue
        csv_path = os.path.join(out_dir, u"io-%s.csv" % re.sub(r"[^A-Za-z0-9_.-]", u"_", path[-1]))
        try:
            fn(csv_path)
            result.append((path, parse_io_csv(read_text(csv_path, "cp1252"))))
        except Exception as e:
            walk.diagnostics.append(Obj((u"guid", None),
                                        (u"message", u"IO export of %s failed: %s" % (path[-1], text_type(e)))))
    return result


def main():
    projects = se_global("projects")
    project = _attr(projects, "primary", None) if projects is not None else None
    if project is None:
        ui_info(u"VisuSYS: open a project first.")
        return
    project_path = text_type(_attr(project, "path", u"") or u"")
    if not project_path:
        ui_info(u"VisuSYS: save the project once so it has a file name, then try again.")
        return
    local = os.environ.get("LOCALAPPDATA")
    if not local:
        ui_error(u"VisuSYS: %LOCALAPPDATA% is not set.")
        return
    out_dir = export_dir_for(project_path, local)
    try:
        if not os.path.isdir(out_dir):
            os.makedirs(out_dir)
    except Exception as e:
        ui_error(u"VisuSYS: cannot create %s: %s" % (out_dir, e))
        return

    progress = Progress(u"VisuSYS: collecting declarations", 100)
    try:
        active = safe(None, None, u"active_application", lambda: project.active_application)
        active_guid = norm_guid(_attr(active, "guid", None)) if active is not None else None
        walk = walk_project(project, active_guid, lambda n: progress.step(u"%d objects" % n))
        progress.step(u"exporting visualizations")
        export_name = export_visus(project, walk.visu_objects, out_dir, walk.diagnostics)
        visu_info = {}
        if export_name:
            try:
                visu_info = parse_native_export_visus(read_text(os.path.join(out_dir, export_name), "utf-8-sig"))
            except Exception as e:
                walk.diagnostics.append(Obj((u"guid", None), (u"message", u"reading visus.export: %s" % e)))
        progress.step(u"exporting IO mappings")
        io_by_device = export_io(walk, out_dir)
        ide = ide_info()
        doc = build_symbols(project, walk, ide, utc_now_iso(), visu_info, export_name, io_by_device)
        symbols_path = os.path.join(out_dir, u"symbols.json")
        write_atomic(symbols_path, json_dumps(doc) + u"\n")
    except Exception as e:
        progress.finish()
        ui_error(u"VisuSYS: collecting the project failed: %s" % text_type(e))
        return
    progress.finish()

    line = build_open_message(project_path, symbols_path, ide.get(u"pid"))
    if send_to_running(line, current_user_sid()):
        write_message(u"VisuSYS: sent %s" % symbols_path)
        return
    exe = find_exe(candidate_exes(VISUSYS_EXE, os.environ.get("VISUSYS_EXE"),
                                  registry_install_dirs(), sidecar_exe()))
    if exe is None:
        ui_error(u"VisuSYS is not running and visusys.exe was not found.\n"
                 u"Tried: the installer's path, %VISUSYS_EXE%, HKCU/HKLM\\Software\\VisuSYS\\InstallDir, "
                 u"visusys.json next to this script.\nRun 'visusys-cli.exe codesys install' again.\n\n"
                 u"The symbols were written to " + symbols_path)
        return
    try:
        start_exe(exe, project_path, symbols_path, ide.get(u"pid"))
        write_message(u"VisuSYS: started %s" % exe)
    except Exception as e:
        ui_error(u"VisuSYS: could not start %s: %s" % (exe, text_type(e)))


if __name__ == "__main__":
    main()
