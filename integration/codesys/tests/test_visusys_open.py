# -*- coding: utf-8 -*-
"""Offline tests of visusys_open.py (CPython 3, no CODESYS).

    python -m unittest discover -s integration/codesys/tests -v
"""
import hashlib
import importlib.util
import json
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


vo = load("visusys_open")

# Key sets of the frozen schema example (research 02, section 6.4).
TOP_KEYS = {"schema", "generator", "generated_utc", "ide", "project", "applications",
            "project_pool", "diagnostics"}
IDE_KEYS = {"exe", "version", "pid", "ui_language"}
PROJECT_KEYS = {"path", "name", "dirty"}
APP_KEYS = {"guid", "name", "tree_path", "active", "libraries", "objects", "visus", "io", "tasks"}
LIB_KEYS = {"display", "placeholder", "resolved", "namespace", "qualified_only", "system"}
OBJ_KEYS = {"guid", "parent_guid", "type_guid", "kind", "name", "tree_path", "owner", "language",
            "excluded_from_build", "declaration", "decl_sha1"}
VISU_KEYS = {"guid", "name", "size", "is_start", "interface", "native_export"}
IO_KEYS = {"device_path", "parameter", "variable", "creates_variable", "iec_address", "iec_type",
           "description"}
TASK_KEYS = {"name", "interval", "pous"}
DIAG_KEYS = {"guid", "message"}
KINDS = set("pou_program pou_fb pou_function method property accessor action transition itf "
            "itf_method itf_property gvl persistent_gvl task_local_gvl nvl dut visu folder device "
            "task libman text_list image_pool other".split())


class SharedVectors(unittest.TestCase):
    """Must match the Rust tests in crates/visusys-platform."""

    def test_project_key(self):
        self.assertEqual(vo.project_key(u"C:\\Projects\\Demo.project"),
                         "8f6867086f71ff613ac5888252f7f73d8feb7c34")
        self.assertEqual(vo.project_key(u"c:/projects/DEMO.project"),
                         vo.project_key(u"C:\\Projects\\Demo.project"))

    def test_pipe_name(self):
        sid = u"S-1-5-21-1000-2000-3000-1001"
        self.assertEqual(vo.user_key(sid), "99a8c946a1e8728f")
        self.assertEqual(vo.pipe_name(sid), "visusys-99a8c946a1e8728f")

    def test_open_message(self):
        line = vo.build_open_message(u"C:\\P\\a.project", u"C:\\s.json", 12)
        self.assertTrue(line.endswith("\n"))
        self.assertEqual(line.count("\n"), 1)
        self.assertEqual(json.loads(line), {"v": 1, "cmd": "open", "project": "C:\\P\\a.project",
                                            "symbols": "C:\\s.json", "ide_pid": 12})
        self.assertNotIn("ide_pid", json.loads(vo.build_open_message(u"p", u"s", None)))

    def test_parse_reply(self):
        self.assertEqual(vo.parse_reply('{"v":1,"ok":true,"pid":77,"app":"visusys"}\n'), (True, 77))
        self.assertEqual(vo.parse_reply('{"v":1,"ok":false,"error":{"code":"x"}}'), (False, None))
        self.assertEqual(vo.parse_reply(""), (False, None))


class JsonWriter(unittest.TestCase):
    def test_roundtrip_and_ascii(self):
        value = vo.Obj(("s", u"a\"b\\c\n\t\u00e9\u2028 \U0001F600 \x01"), ("i", 3), ("f", 1.5),
                       ("t", True), ("n", None), ("l", [1, [], {}]), ("d", {"b": 1, "a": 2}),
                       ("nan", float("nan")))
        for indent in (0, 1, 2):
            text = vo.json_dumps(value, indent)
            text.encode("ascii")  # ASCII only
            back = json.loads(text)
            self.assertEqual(back["s"], u"a\"b\\c\n\t\u00e9\u2028 \U0001F600 \x01")
            self.assertEqual(back["l"], [1, [], {}])
            self.assertEqual(list(back["d"]), ["a", "b"])  # plain dicts sorted
            self.assertIsNone(back["nan"])
            self.assertEqual(list(back)[:3], ["s", "i", "f"])  # Obj keeps order

    def test_bool_is_not_int(self):
        self.assertEqual(vo.json_dumps([True, False, 0, 1], 0), "[true,false,0,1]")


class Helpers(unittest.TestCase):
    def test_first_keyword(self):
        self.assertEqual(vo.first_keyword("{attribute 'x'}\n(* a (* b *) c *)\n// x\nFUNCTION_BLOCK FB"),
                         "FUNCTION_BLOCK")
        self.assertEqual(vo.first_keyword("/* c */ program P"), "PROGRAM")
        self.assertIsNone(vo.first_keyword(""))
        self.assertIsNone(vo.first_keyword(None))

    def test_kind_for(self):
        self.assertEqual(vo.kind_for("{6F9DAC99-8DE1-4EFC-8465-68AC443B7D08}", "FUNCTION F : INT"), "pou_function")
        self.assertEqual(vo.kind_for(fakes.POU, None), "other")
        self.assertEqual(vo.kind_for(fakes.PROPERTY, "", "itf"), "itf_property")
        self.assertEqual(vo.kind_for(fakes.PROPERTY, "", "pou_fb"), "property")
        self.assertEqual(vo.kind_for("12345678-0000-0000-0000-000000000000"), "other")
        self.assertTrue(set(vo.TYPE_KINDS.values()) - {"pou"} <= KINDS)

    def test_quote_arg(self):
        self.assertEqual(vo.quote_arg(u"plain"), u"plain")
        self.assertEqual(vo.quote_arg(u"C:\\Program Files\\x"), u'"C:\\Program Files\\x"')
        self.assertEqual(vo.quote_arg(u"C:\\a b\\"), u'"C:\\a b\\\\"')
        self.assertEqual(vo.quote_arg(u'say "hi"'), u'"say \\"hi\\""')
        self.assertEqual(vo.quote_arg(u""), u'""')
        cl = vo.build_command_line(u"C:\\P q\\a.project", u"C:\\s.json", 5)
        self.assertEqual(cl, u'--project "C:\\P q\\a.project" --symbols C:\\s.json --ide-pid 5')

    def test_exe_lookup(self):
        c = vo.candidate_exes(u"C:\\baked.exe", None, [u"D:\\VisuSYS"], u"E:\\side.exe")
        self.assertEqual(c, [u"C:\\baked.exe", os.path.join(u"D:\\VisuSYS", u"visusys.exe"), u"E:\\side.exe"])
        self.assertEqual(vo.find_exe(c, lambda p: p.startswith("E:")), u"E:\\side.exe")
        self.assertIsNone(vo.find_exe(c, lambda p: False))

    def test_io_csv(self):
        rows = vo.parse_io_csv(fakes.IO_CSV)
        self.assertEqual(len(rows), 3)
        self.assertEqual(rows[1]["description"], u"\u00dcberspannungsschutz")
        self.assertEqual(rows[2]["description"], u"Analog; raw value")
        self.assertEqual(rows[2]["iec_address"], u"%IW3")
        recs = vo.io_records(rows, {"_8a2": ["PFC200", "Kbus", "_8A2"]})
        self.assertEqual(len(recs), 2)  # the unnamed diagnostics row is skipped
        self.assertTrue(recs[0].get("creates_variable"))
        self.assertFalse(recs[1].get("creates_variable"))
        self.assertEqual(recs[0].get("iec_type"), "BOOL")
        self.assertEqual(recs[1].get("iec_type"), "WORD")
        self.assertEqual(vo.iec_type_from_address("%QD7"), "DWORD")
        self.assertIsNone(vo.iec_type_from_address("%I*"))

    def test_native_export_parser(self):
        text = fakes.native_export("cccccccc-0000-4000-8000-000000000001", "Start",
                                   "VAR_IN_OUT\r\n\tx : INT; // a<b & c\r\nEND_VAR", (800, 480), False)
        info = vo.parse_native_export_visus(text)
        self.assertEqual(list(info), ["cccccccc-0000-4000-8000-000000000001"])
        v = info["cccccccc-0000-4000-8000-000000000001"]
        self.assertEqual(v["name"], "Start")
        self.assertEqual(v["size"], [800, 480])
        self.assertFalse(v["is_start"])
        self.assertEqual(v["interface"], "VAR_IN_OUT\r\n\tx : INT; // a<b & c\r\nEND_VAR")


class Walker(unittest.TestCase):
    def setUp(self):
        self.project, self.parts = fakes.sample_project()

    def build(self, tmp):
        walk = vo.walk_project(self.project, vo.norm_guid(self.parts["app"].guid))
        name = vo.export_visus(self.project, walk.visu_objects, tmp, walk.diagnostics)
        info = vo.parse_native_export_visus(vo.read_text(os.path.join(tmp, name), "utf-8-sig"))
        io = vo.export_io(walk, tmp)
        ide = vo.Obj(("exe", None), ("version", "3.5.22.30"), ("pid", 1), ("ui_language", "de-DE"))
        doc = vo.build_symbols(self.project, walk, ide, "2026-12-02T10:15:00Z", info, name, io)
        return json.loads(vo.json_dumps(doc))

    def test_document_matches_schema(self):
        tmp = tempfile.mkdtemp()
        try:
            doc = self.build(tmp)
        finally:
            shutil.rmtree(tmp)
        self.assertEqual(set(doc), TOP_KEYS)
        self.assertEqual(doc["schema"], "visusys.symbols/1")
        self.assertEqual(doc["generator"], {"name": "visusys-codesys", "version": "0.1.0"})
        self.assertEqual(set(doc["ide"]), IDE_KEYS)
        self.assertEqual(set(doc["project"]), PROJECT_KEYS)
        self.assertEqual(doc["project"]["name"], u"D\u00e9mo")
        self.assertTrue(doc["project"]["dirty"])

        self.assertEqual(len(doc["applications"]), 1)
        app = doc["applications"][0]
        self.assertEqual(set(app), APP_KEYS)
        self.assertTrue(app["active"])
        self.assertEqual(app["tree_path"], ["PFC200", "Plc Logic", "Application"])

        for lib in app["libraries"]:
            self.assertEqual(set(lib), LIB_KEYS)
        std = app["libraries"][0]
        self.assertEqual((std["placeholder"], std["resolved"], std["system"]),
                         ("Standard", "Standard, 3.5.17.0 (System)", True))
        self.assertTrue(app["libraries"][1]["qualified_only"])
        self.assertIsNone(app["libraries"][1]["placeholder"])

        objs = {o["name"]: o for o in app["objects"]}
        for o in app["objects"]:
            self.assertEqual(set(o), OBJ_KEYS)
            self.assertIn(o["kind"], KINDS)
            self.assertNotIn("{", o["type_guid"])
            self.assertEqual(o["tree_path"][:3], ["PFC200", "Plc Logic", "Application"])
        expect = {"GVL_Visu": "gvl", "PLC_PRG": "pou_program", "CFC_Main": "pou_program",
                  "F_Add": "pou_function", "FB_Motor": "pou_fb", "Start": "method",
                  "Speed": "property", "Get": "accessor", "I_Dev": "itf", "Prop": "itf_property",
                  "ST_Point": "dut", "GVL_Broken": "gvl", "Visualization": "visu",
                  "MainTask": "task", "Library Manager": "libman", "Task Configuration": "other"}
        self.assertEqual({n: objs[n]["kind"] for n in expect}, expect)
        self.assertEqual(objs["Start"]["owner"], objs["FB_Motor"]["guid"])
        self.assertEqual(objs["Get"]["owner"], objs["Speed"]["guid"])
        self.assertIsNone(objs["PLC_PRG"]["owner"])
        self.assertEqual(objs["Start"]["tree_path"][-2:], ["FB_Motor", "Start"])
        self.assertEqual(objs["PLC_PRG"]["language"], "ST")
        self.assertIsNone(objs["CFC_Main"]["language"])
        self.assertTrue(objs["CFC_Main"]["excluded_from_build"])
        gvl = objs["GVL_Visu"]
        self.assertIn(u"\U0001F600", gvl["declaration"])
        self.assertEqual(gvl["decl_sha1"], hashlib.sha1(gvl["declaration"].encode("utf-8")).hexdigest())
        self.assertIsNone(objs["GVL_Broken"]["declaration"])
        self.assertIsNone(objs["GVL_Broken"]["decl_sha1"])

        self.assertEqual(len(app["visus"]), 1)
        visu = app["visus"][0]
        self.assertEqual(set(visu), VISU_KEYS)
        self.assertEqual(visu["guid"], objs["Visualization"]["guid"])
        self.assertEqual((visu["size"], visu["is_start"], visu["native_export"]), ([1024, 600], True, "visus.export"))
        self.assertEqual(visu["interface"], "VAR_IN_OUT\r\n\tpRef : ST_Point; // <ref>\r\nEND_VAR")

        self.assertEqual(len(app["io"]), 2)
        for io in app["io"]:
            self.assertEqual(set(io), IO_KEYS)
        self.assertEqual(app["io"][0]["device_path"], ["PFC200", "Kbus", "_8A2"])
        self.assertEqual(app["io"][0]["variable"], "xUeberspannungsschutz")

        self.assertEqual(app["tasks"], [{"name": "MainTask", "interval": "t#10ms", "pous": ["PLC_PRG"]}])
        self.assertEqual(set(app["tasks"][0]), TASK_KEYS)

        pool = doc["project_pool"]["objects"]
        self.assertEqual([(o["name"], o["kind"]) for o in pool[-1:]], [("FB_Pool", "pou_fb")])
        self.assertTrue(any(o["kind"] == "device" for o in pool))

        self.assertTrue(doc["diagnostics"])
        for d in doc["diagnostics"]:
            self.assertEqual(set(d), DIAG_KEYS)
        self.assertTrue(any(d["guid"] == objs["GVL_Broken"]["guid"] for d in doc["diagnostics"]))

    def test_walk_never_writes(self):
        tmp = tempfile.mkdtemp()
        try:
            self.build(tmp)
            self.build(tmp)  # a second export goes to a fresh name again (no overwrite prompt)
            self.assertEqual(len(self.project.exported), 2)
            self.assertEqual(len(set(self.project.exported)), 2)
            self.assertTrue(os.path.isfile(os.path.join(tmp, "visus.export")))
        finally:
            shutil.rmtree(tmp)


class MainOffline(unittest.TestCase):
    """main() end to end with fake ScriptEngine globals (no pipe, no exe)."""

    def setUp(self):
        self.tmp = tempfile.mkdtemp()
        self.old_env = dict(os.environ)
        os.environ["LOCALAPPDATA"] = self.tmp
        os.environ.pop("VISUSYS_EXE", None)
        self.mod = load("visusys_open")
        self.system = fakes.FakeSystem()
        self.mod.system = self.system

    def tearDown(self):
        os.environ.clear()
        os.environ.update(self.old_env)
        shutil.rmtree(self.tmp)

    def test_no_project(self):
        self.mod.projects = type("P", (), {"primary": None})()
        self.mod.main()
        self.assertEqual(self.system.log[0][0], "info")

    def test_writes_symbols_then_reports_missing_exe(self):
        project, _ = fakes.sample_project(os.path.join(self.tmp, "Proj.project"))
        self.mod.projects = type("P", (), {"primary": project})()
        self.mod.VISUSYS_EXE = os.path.join(self.tmp, "missing", "visusys.exe")
        self.mod.main()
        out = os.path.join(self.tmp, "VisuSYS", "exports", self.mod.project_key(project.path))
        with open(os.path.join(out, "symbols.json"), "rb") as f:
            raw = f.read()
        self.assertFalse(raw.startswith(b"\xef\xbb\xbf"))
        doc = json.loads(raw.decode("utf-8"))
        self.assertEqual(doc["schema"], "visusys.symbols/1")
        self.assertTrue(os.path.isfile(os.path.join(out, "visus.export")))
        self.assertFalse(os.path.exists(os.path.join(out, "symbols.json.part")))
        kinds = [e[0] for e in self.system.log]
        self.assertIn("progress_start", kinds)
        self.assertIn("progress_finish", kinds)
        errors = [e[1] for e in self.system.log if e[0] == "error"]
        self.assertEqual(len(errors), 1)
        self.assertIn("visusys.exe was not found", errors[0])
        self.assertIn("symbols.json", errors[0])

    def test_found_exe_without_dotnet_fails_politely(self):
        project, _ = fakes.sample_project(os.path.join(self.tmp, "Proj.project"))
        self.mod.projects = type("P", (), {"primary": project})()
        exe = os.path.join(self.tmp, "visusys.exe")
        open(exe, "wb").close()
        os.environ["VISUSYS_EXE"] = exe
        self.mod.main()  # CPython has no clr: start_exe raises, main reports
        errors = [e[1] for e in self.system.log if e[0] == "error"]
        self.assertEqual(len(errors), 1)
        self.assertIn("could not start", errors[0])


class LiveIdeFindings(unittest.TestCase):
    """Regressions found against the real CODESYS 3.5.22.30 ScriptEngine (Run 4)."""

    def test_libraries_come_from_references_not_get_libraries(self):
        # Real get_libraries() returns name strings; reading attributes of those
        # gave 17 all-null library records in the live symbols.json.
        lm = fakes.FakeLibMan([fakes.FakeLib("Standard, * (System)", placeholder="Standard",
                                             resolution="Standard, 3.5.17.0 (System)",
                                             namespace="Standard", system_library=True)])
        recs = vo.library_records([], lm)
        self.assertEqual(len(recs), 1)
        self.assertEqual((recs[0].get("display"), recs[0].get("placeholder"), recs[0].get("resolved"),
                          recs[0].get("namespace"), recs[0].get("system")),
                         ("Standard, * (System)", "Standard", "Standard, 3.5.17.0 (System)",
                          "Standard", True))

    def test_libraries_fall_back_to_names(self):
        class NamesOnly(object):
            @property
            def references(self):
                raise AttributeError("no references before 3.5.5")

            def get_libraries(self, recursive=False):
                return ["Standard, 3.5.17.0 (System)"]
        diag = []
        recs = vo.library_records(diag, NamesOnly())
        self.assertEqual([(r.get("display"), r.get("resolved")) for r in recs],
                         [("Standard, 3.5.17.0 (System)", "Standard, 3.5.17.0 (System)")])
        self.assertEqual(len(diag), 1)

    def test_pipe_types_need_system_core_reference(self):
        # IronPython in CODESYS: "No module named Pipes" until System.Core is referenced.
        import types
        pipes = types.ModuleType("System.IO.Pipes")
        pipes.NamedPipeClientStream, pipes.PipeDirection, pipes.PipeOptions = "S", "D", "O"
        system = types.ModuleType("System")
        system_io = types.ModuleType("System.IO")
        system.IO = system_io
        added = []
        clr = types.ModuleType("clr")

        def add_reference(name):
            added.append(name)
            if name == "System.Core":
                sys.modules["System.IO.Pipes"] = pipes
                system_io.Pipes = pipes
        clr.AddReference = add_reference
        saved = {k: sys.modules.get(k) for k in ("clr", "System", "System.IO", "System.IO.Pipes")}
        sys.modules.update({"clr": clr, "System": system, "System.IO": system_io})
        sys.modules.pop("System.IO.Pipes", None)
        try:
            self.assertEqual(vo.load_pipe_types(), ("S", "D", "O"))
            self.assertEqual(added, ["System.Core"])
        finally:
            for k, v in saved.items():
                if v is None:
                    sys.modules.pop(k, None)
                else:
                    sys.modules[k] = v


if __name__ == "__main__":
    unittest.main()
