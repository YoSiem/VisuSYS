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


class FakeApp(object):
    def __init__(self, existing):
        self.existing = set(existing)
        self.imported = []

    def find(self, name, recursive=True):
        return [name] if name in self.existing else []

    def import_native(self, path):
        with open(path, "rb") as f:
            text = f.read().decode("utf-8")
        for _, name in vi.pages_in_export(text):
            self.existing.add(name)
        self.imported.append(text)


class MainOffline(unittest.TestCase):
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
        app = FakeApp(existing)
        mod.projects = type("P", (), {"primary": type("Prj", (), {"active_application": app})()})()
        mod.main()
        return mod.system.log, app

    def drop(self, name, page_name):
        with open(os.path.join(self.outbox, name), "wb") as f:
            f.write(fakes.native_export(PAGE, page_name, "VAR\r\nEND_VAR").encode("utf-8"))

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
        self.assertIn("Imported (not saved): Overview", log[-1][1])

    def test_existing_page_is_renamed_when_confirmed(self):
        self.drop("a.export", "Overview")
        log, app = self.run_main(["Overview"], 0)
        self.assertEqual([e[0] for e in log].count("choose"), 1)
        self.assertEqual(vi.pages_in_export(app.imported[0])[0][1], "Overview_VisuSYS")
        self.assertNotEqual(vi.pages_in_export(app.imported[0])[0][0], PAGE)
        self.assertIn("Overview_VisuSYS", log[-1][1])

    def test_existing_page_cancel_imports_nothing(self):
        self.drop("a.export", "Overview")
        log, app = self.run_main(["Overview"], 1)
        self.assertEqual(app.imported, [])
        self.assertTrue(os.path.exists(os.path.join(self.outbox, "a.export")))
        self.assertIn("cancelled", log[-1][1])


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
