# -*- coding: utf-8 -*-
"""Offline tests of visusys_import.py and of the IronPython-2.7-compatible
syntax of every script."""
import ast
import importlib.util
import os
import shutil
import sys
import tempfile
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
SCRIPTS = os.path.dirname(HERE)
sys.path.insert(0, HERE)

import fakes  # noqa: E402


def load(name):
    spec = importlib.util.spec_from_file_location(name, os.path.join(SCRIPTS, name + ".py"))
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


vi = load("visusys_import")
PAGE = "cccccccc-0000-4000-8000-0000000000aa"


class Helpers(unittest.TestCase):
    def test_pages_in_export(self):
        text = fakes.native_export(PAGE, "Overview", "VAR_IN_OUT\r\nEND_VAR")
        self.assertEqual(vi.pages_in_export(text), [(PAGE, "Overview")])
        self.assertEqual(vi.pages_in_export("<ExportFile/>"), [])

    def test_pages_in_visusys_written_export(self):
        # VisuSYS writes xml:space="preserve" before Type on the entry <Single>
        # (Run 4: every generated page was "no visualization page inside").
        ide = fakes.native_export(PAGE, "Overview", "VAR_IN_OUT\r\nEND_VAR")
        vs = ide.replace(u'<Single Type="{6198ad31', u'<Single xml:space="preserve" Type="{6198ad31')
        self.assertNotEqual(ide, vs)
        self.assertEqual(vi.pages_in_export(vs), [(PAGE, "Overview")])
        renamed = vi.rename_page(vs, PAGE, "Overview_VisuSYS", "11111111-2222-3333-4444-555555555555")
        self.assertEqual(vi.pages_in_export(renamed),
                         [("11111111-2222-3333-4444-555555555555", "Overview_VisuSYS")])
        vo = load("visusys_open")
        self.assertEqual(list(vo.parse_native_export_visus(vs)), [PAGE])

    def test_unique_name(self):
        taken = {"Main_VisuSYS", "Main_VisuSYS_2"}
        self.assertEqual(vi.unique_name("Main", lambda n: n in taken), "Main_VisuSYS_3")
        self.assertEqual(vi.unique_name("X", lambda n: False), "X_VisuSYS")

    def test_rename_page(self):
        text = fakes.native_export(PAGE, "Overview", "VAR_IN_OUT\r\nEND_VAR")
        new = "dddddddd-0000-4000-8000-0000000000bb"
        out = vi.rename_page(text, PAGE.upper(), "Overview_VisuSYS & Co", new)
        self.assertEqual(vi.pages_in_export(out), [(new, "Overview_VisuSYS & Co")])
        self.assertIn("Overview_VisuSYS &amp; Co", out)
        self.assertNotIn(PAGE, out)  # every reference re-pointed
        self.assertIn("<Single Name=\"Name\" Type=\"string\">PLC_PRG</Single>", out)  # other entry untouched
        self.assertEqual(out.count(new), 2)
        with self.assertRaises(ValueError):
            vi.rename_page(text, "eeeeeeee-0000-4000-8000-000000000000", "x", new)

    def test_choice_index(self):
        self.assertEqual(vi.choice_index(0), 0)
        self.assertEqual(vi.choice_index((1, False)), 1)
        self.assertEqual(vi.choice_index(None), -1)
        self.assertEqual(vi.choice_index(()), -1)


class FakeResolve(object):
    """Stand-in for NativeImportResolve (member names beyond replace: L3)."""
    replace = "NativeImportResolve.replace"
    skip = "NativeImportResolve.skip"


class FakeObj(object):
    def __init__(self, name, guid, type_guid=fakes.VISU):
        self.name = name
        self.guid = guid
        self.type = "{%s}" % type_guid.upper()
        self.text = None


class FakeApp(object):
    """Models import_native as measured in Run 5: an entry whose GUID exists
    goes to handler.conflict(); without a handler (or with a non-replace
    answer other than skip) CODESYS creates a duplicate ``<name>_1``."""

    def __init__(self, existing):
        self.objects = []
        for i, e in enumerate(existing):
            if isinstance(e, FakeObj):
                self.objects.append(e)
            else:
                self.objects.append(FakeObj(e, "eeeeeeee-0000-4000-8000-%012d" % i))
        self.imported = []
        self.handlers = []

    def names(self):
        return sorted(o.name for o in self.objects)

    def find(self, name, recursive=True):
        return [o for o in self.objects if o.name == name]

    def _add(self, name, guid):
        while any(o.name == name for o in self.objects):
            name = name + "_1"
        self.objects.append(FakeObj(name, guid))

    def import_native(self, path, filter=None, handler=None):
        with open(path, "rb") as f:
            text = f.read().decode("utf-8")
        self.imported.append(text)
        self.handlers.append(handler)
        for guid, name in vi.pages_in_export(text):
            same = [o for o in self.objects if o.guid == guid]
            if same:
                answer = handler.conflict(name, same[0], "ffffffff-0000-4000-8000-000000000001") if handler else None
                if answer == FakeResolve.replace:
                    same[0].text = text
                elif answer != FakeResolve.skip:
                    self._add(name, "ffffffff-0000-4000-8000-000000000001")
            else:
                self._add(name, guid)
        return "_3S.CoDeSys.ScriptEngine.BasicFunctionality.NativeImportResult.ok"


class OutboxCase(unittest.TestCase):
    """Fake outbox + fake ScriptEngine; no tests of its own."""
    def setUp(self):
        self.tmp = tempfile.mkdtemp()
        self.old = dict(os.environ)
        os.environ["LOCALAPPDATA"] = self.tmp
        self.outbox = os.path.join(self.tmp, "VisuSYS", "outbox")
        os.makedirs(self.outbox)

    def tearDown(self):
        os.environ.clear()
        os.environ.update(self.old)
        shutil.rmtree(self.tmp)

    def run_main(self, existing, choose_result):
        mod = load("visusys_import")
        mod.system = fakes.FakeSystem(choose_result)
        mod.NativeImportHandler = object
        mod.NativeImportResolve = FakeResolve
        app = FakeApp(existing)
        mod.projects = type("P", (), {"primary": type("Prj", (), {"active_application": app})()})()
        mod.main()
        return mod.system.log, app

    def drop(self, name, page_name, guid=PAGE):
        with open(os.path.join(self.outbox, name), "wb") as f:
            f.write(fakes.native_export(guid, page_name, "VAR\r\nEND_VAR").encode("utf-8"))

    def messages(self, log):
        return [e[1] for e in log if e[0] == "message"]


class MainOffline(OutboxCase):

    def test_empty_outbox(self):
        log, app = self.run_main([], 0)
        self.assertEqual(log[0][0], "info")
        self.assertIn("nothing to import", log[0][1])

    def test_new_page_is_imported_and_moved(self):
        self.drop("a.export", "Overview")
        log, app = self.run_main(["Other"], 0)
        self.assertEqual(len(app.imported), 1)
        self.assertNotIn("choose", [e[0] for e in log])
        self.assertFalse(os.path.exists(os.path.join(self.outbox, "a.export")))
        self.assertEqual(len(os.listdir(os.path.join(self.outbox, "imported"))), 1)
        self.assertIn("Created (not saved): Overview", log[-1][1])
        self.assertEqual(self.messages(log), ["VisuSYS import: created Overview"])
        self.assertIsNotNone(app.handlers[0], "always our handler, never the duplicating default")

    def test_existing_page_is_copied_when_chosen(self):
        self.drop("a.export", "Overview")
        log, app = self.run_main(["Overview"], 1)
        self.assertEqual([e[0] for e in log].count("choose"), 1)
        self.assertEqual(vi.pages_in_export(app.imported[0])[0][1], "Overview_VisuSYS")
        self.assertNotEqual(vi.pages_in_export(app.imported[0])[0][0], PAGE)
        self.assertIn("Overview_VisuSYS", log[-1][1])
        self.assertEqual(app.names(), ["Overview", "Overview_VisuSYS"])

    def test_no_changes_result_is_a_failure(self):
        # Live 3.5.22.30: import_native returned NativeImportResult.no_changes and
        # created nothing, yet the script reported the page as imported.
        self.drop("a.export", "Overview")
        mod = load("visusys_import")
        mod.system = fakes.FakeSystem(0)
        mod.NativeImportResolve = FakeResolve

        class Ignoring(FakeApp):
            def import_native(self, path, filter=None, handler=None):
                return "_3S.CoDeSys.ScriptEngine.BasicFunctionality.NativeImportResult.no_changes"
        app = Ignoring([])
        mod.projects = type("P", (), {"primary": type("Prj", (), {"active_application": app})()})()
        mod.main()
        self.assertEqual(mod.system.log[-1][0], "error")
        self.assertIn("imported nothing", mod.system.log[-1][1])
        self.assertTrue(os.path.exists(os.path.join(self.outbox, "a.export")))

    def test_per_object_export_is_wrapped_before_import(self):
        ide = fakes.native_export(PAGE, "Overview", "VAR\r\nEND_VAR")
        start = ide.index(u'<Single Type="{6198ad31', ide.index(u"PLC_PRG"))
        entry = ide[start:ide.rindex(u"</List2>")].rstrip()
        entry = entry.replace(u'<Single Type="{6198ad31', u'<Single xml:space="preserve" Type="{6198ad31', 1)
        entry = entry.replace(u'<Single Name="MetaObject"',
                              u'<Single Name="IsRoot" Type="bool">False</Single>\r\n<Single Name="MetaObject"', 1)
        per_object = (u'<ExportFile>\r\n  <StructuredView Guid="{%s}">\r\n%s  </StructuredView>\r\n</ExportFile>\r\n'
                      % (PAGE, entry))
        self.assertEqual(vi.pages_in_export(per_object), [(PAGE, "Overview")])
        wrapped = vi.as_entry_list_export(per_object, "12345678-0000-4000-8000-000000000000")
        self.assertEqual(wrapped.count(u"{3daac5e4-660e-42e4-9cea-3711b98bfb63}"), 1)
        self.assertIn(u'<List2 Name="EntryList">', wrapped)
        self.assertIn(u'<Single Name="IsRoot" Type="bool">True</Single>', wrapped)
        self.assertNotIn(u"xml:space=\"preserve\" Type=\"{6198ad31", wrapped)
        self.assertEqual(vi.pages_in_export(wrapped), [(PAGE, "Overview")])
        self.assertEqual(vi.as_entry_list_export(wrapped), wrapped)  # IDE shape stays as is
        self.assertEqual(vi.as_entry_list_export(ide), ide)
        self.assertTrue(vi.import_succeeded("NativeImportResult.ok"))
        self.assertFalse(vi.import_succeeded("NativeImportResult.no_changes"))

    def test_existing_page_cancel_imports_nothing(self):
        self.drop("a.export", "Overview")
        log, app = self.run_main(["Overview"], 2)
        self.assertEqual(app.imported, [])
        self.assertTrue(os.path.exists(os.path.join(self.outbox, "a.export")))
        self.assertIn("cancelled", log[-1][1])


class Replace(OutboxCase):
    """Run 5: an update must replace the existing visualization, not duplicate it."""

    EXISTING = "abababab-0000-4000-8000-000000000001"

    def test_replace_updates_the_existing_page_in_place(self):
        self.drop("a.export", "Overview")  # VisuSYS page: other GUID than the IDE's page
        log, app = self.run_main([FakeObj("Overview", self.EXISTING), "Other"], 0)
        choose = [e for e in log if e[0] == "choose"][0]
        self.assertEqual(choose[2][0], "Replace existing visualization(s)")
        self.assertEqual(app.names(), ["Other", "Overview"], "no Overview_1 duplicate")
        page = app.find("Overview")[0]
        self.assertEqual(page.guid, self.EXISTING)
        self.assertEqual(vi.pages_in_export(page.text), [(self.EXISTING, "Overview")])
        self.assertNotIn(PAGE, page.text, "element owner GUIDs re-pointed too")
        self.assertEqual(self.messages(log), ["VisuSYS import: replaced Overview (updated in place)"])
        self.assertIn("Replaced in place (not saved): Overview", log[-1][1])
        self.assertEqual(len(os.listdir(os.path.join(self.outbox, "imported"))), 1)

    def test_round_trip_with_the_same_guid_is_replaced(self):
        self.drop("a.export", "Overview", guid=self.EXISTING)
        log, app = self.run_main([FakeObj("Overview", self.EXISTING)], 0)
        self.assertEqual(app.names(), ["Overview"])
        self.assertIsNotNone(app.find("Overview")[0].text)

    def test_default_handler_would_have_duplicated(self):
        # The measured CODESYS default, for contrast.
        app = FakeApp([FakeObj("Overview", PAGE)])
        path = os.path.join(self.tmp, "x.export")
        with open(path, "wb") as f:
            f.write(fakes.native_export(PAGE, "Overview", "VAR\r\nEND_VAR").encode("utf-8"))
        app.import_native(path)
        self.assertEqual(app.names(), ["Overview", "Overview_1"])

    def test_mixed_file_reports_created_and_replaced(self):
        text = fakes.native_export(PAGE, "Overview", "VAR\r\nEND_VAR")
        second = fakes.native_export("cccccccc-0000-4000-8000-0000000000bb", "Details", "VAR\r\nEND_VAR")
        s = second.index(u'<Single Type="{6198ad31', second.index(u"PLC_PRG") + 1)
        e = second.rindex(u"</List2>")
        text = text.replace(u"</List2>", second[s:e] + u"</List2>")
        self.assertEqual(len(vi.pages_in_export(text)), 3 - 1)
        with open(os.path.join(self.outbox, "two.export"), "wb") as f:
            f.write(text.encode("utf-8"))
        log, app = self.run_main([FakeObj("Overview", self.EXISTING)], 0)
        self.assertEqual(app.names(), ["Details", "Overview"])
        self.assertEqual(sorted(self.messages(log)), [
            "VisuSYS import: created Details",
            "VisuSYS import: replaced Overview (updated in place)"])
        self.assertIn("Created (not saved): Details", log[-1][1])
        self.assertIn("Replaced in place (not saved): Overview", log[-1][1])

    def test_object_of_another_kind_is_never_replaced(self):
        self.drop("a.export", "Overview")
        pou = FakeObj("Overview", self.EXISTING, fakes.POU)
        log, app = self.run_main([pou], 0)
        choose = [e for e in log if e[0] == "choose"][0]
        self.assertNotIn("Replace existing visualization(s)", choose[2])
        self.assertIn("Not visualizations, never replaced", choose[1])
        self.assertEqual(app.names(), ["Overview", "Overview_VisuSYS"])  # index 0 = copies here
        self.assertIsNone(pou.text)

    def test_handler_replaces_only_allowed_objects(self):
        h = vi.make_handler(object, FakeResolve, [self.EXISTING.upper()])
        self.assertEqual(h.conflict("Overview", FakeObj("Overview", "{%s}" % self.EXISTING), "n"),
                         FakeResolve.replace)
        self.assertEqual(h.conflict("GVL", FakeObj("GVL", PAGE, fakes.GVL), "n"), FakeResolve.skip)
        self.assertEqual(h.conflict("X", None, "n"), FakeResolve.skip)
        self.assertEqual([n for n, _ in h.replaced], ["Overview"])
        self.assertEqual([n for n, _ in h.refused], ["GVL", "X"])
        h2 = vi.make_handler(object, FakeResolve, [])
        self.assertEqual(h2.replaced, [], "state is per handler")
        h.progress("Overview", None, Exception("boom"))
        self.assertIn("boom", h.errors[0])

    def test_non_replacing_fallback(self):
        class OnlyCopy(object):
            replace = "r"
            copy = "c"

        class Odd(object):
            replace = "r"
            Keep_Both = "k"
        self.assertEqual(vi.non_replacing(OnlyCopy), "c")
        self.assertEqual(vi.non_replacing(Odd), "k")
        self.assertIsNone(vi.non_replacing(None))

    def test_unconfirmed_replace_is_reported(self):
        # If CODESYS never calls conflict() the update did not happen.
        self.drop("a.export", "Overview")
        mod = load("visusys_import")
        mod.system = fakes.FakeSystem(0)
        mod.NativeImportHandler = object
        mod.NativeImportResolve = FakeResolve

        class NoConflict(FakeApp):
            def import_native(self, path, filter=None, handler=None):
                self.handlers.append(handler)
                return "NativeImportResult.ok"
        app = NoConflict([FakeObj("Overview", self.EXISTING)])
        mod.projects = type("P", (), {"primary": type("Prj", (), {"active_application": app})()})()
        mod.main()
        self.assertEqual(mod.system.log[-1][0], "error")
        self.assertIn("did not offer to replace Overview", mod.system.log[-1][1])
        self.assertTrue(os.path.exists(os.path.join(self.outbox, "a.export")))

    def test_retarget_page(self):
        text = fakes.native_export(PAGE, "Overview", "VAR\r\nEND_VAR")
        out = vi.retarget_page(text, PAGE.upper(), "{%s}" % self.EXISTING.upper())
        self.assertEqual(vi.pages_in_export(out), [(self.EXISTING, "Overview")])
        self.assertEqual(vi.retarget_page(out, self.EXISTING, self.EXISTING), out)
        with self.assertRaises(ValueError):
            vi.retarget_page(text, "eeeeeeee-0000-4000-8000-000000000000", self.EXISTING)


class Py27Syntax(unittest.TestCase):
    """The scripts run in IronPython 2.7: reject Python-3-only syntax."""

    FILES = ["visusys_open.py", "visusys_import.py", "visusys_removed.py"]

    def test_no_py3_only_constructs(self):
        banned = tuple(getattr(ast, n) for n in (
            "JoinedStr", "Nonlocal", "AnnAssign", "AsyncFunctionDef", "Await",
            "YieldFrom", "NamedExpr", "MatchValue") if hasattr(ast, n))
        for name in self.FILES:
            with open(os.path.join(SCRIPTS, name), "rb") as f:
                src = f.read().decode("utf-8")
            tree = ast.parse(src)
            self.assertIn("from __future__ import print_function", src, name)
            for node in ast.walk(tree):
                self.assertNotIsInstance(node, banned, "%s:%s" % (name, getattr(node, "lineno", "?")))
                if isinstance(node, (ast.FunctionDef, ast.Lambda)):
                    a = node.args
                    self.assertFalse(a.kwonlyargs or a.posonlyargs, name)
                    self.assertFalse(any(x.annotation for x in a.args), name)
                if isinstance(node, ast.FunctionDef):
                    self.assertIsNone(node.returns, name)
                if isinstance(node, ast.Starred):
                    self.assertFalse(isinstance(getattr(node, "ctx", None), ast.Store), name)
                if isinstance(node, ast.Call):
                    self.assertFalse(sum(isinstance(a, ast.Starred) for a in node.args) > 1, name)
                if isinstance(node, ast.Constant) and isinstance(node.value, bytes):
                    self.fail("bytes literal in %s:%d" % (name, node.lineno))

    def test_exe_marker_present_once(self):
        with open(os.path.join(SCRIPTS, "visusys_open.py"), "rb") as f:
            lines = f.read().decode("utf-8").splitlines()
        marker = "VISUSYS_EXE = None  # baked in by the VisuSYS installer"
        self.assertEqual(lines.count(marker), 1)


if __name__ == "__main__":
    unittest.main()
