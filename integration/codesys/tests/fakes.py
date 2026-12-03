# -*- coding: utf-8 -*-
"""A fake CODESYS ScriptEngine object model for offline tests.

Only the members the VisuSYS scripts use are modelled. Getters behave like
the real ones where it matters: ``textual_declaration`` raises on objects
without a declaration (research 02, section 3.3).
"""
import codecs
import os

APP = "639b491f-5557-464c-af91-1471bac9f549"
DEVICE = "225bfe47-7336-4dbc-9419-4105a7c831fa"
PLC_LOGIC = "40b404f9-e5dc-42c6-907f-c89f4a517386"
POU = "6f9dac99-8de1-4efc-8465-68ac443b7d08"
METHOD = "f8a58466-d7f6-439f-bbb8-d4600e41d099"
PROPERTY = "5a3b8626-d3e9-4f37-98b5-66420063d91e"
ACCESSOR = "792f2eb6-721e-4e64-ba20-bc98351056db"
ITF = "6654496c-404d-479a-aad2-8551054e5f1e"
GVL = "ffbfa93a-b94d-45fc-a329-229860183b1d"
DUT = "2db5746d-d284-4425-9f7f-2663a34b0ebc"
VISU = "f18bec89-9fef-401d-9953-2f11739a6808"
TASKCFG = "ae1de277-a207-4a28-9efb-456c06bd52f3"
TASK = "98a2708a-9b18-4f31-82ed-a1465b24fa2d"
LIBMAN = "adb5cb65-8e1d-4a00-b70a-375ea27582f3"

_counter = [0]


def new_guid():
    _counter[0] += 1
    return "00000000-0000-4000-8000-%012d" % _counter[0]


class FakeDoc(object):
    def __init__(self, text):
        self.text = text


class FakeObj(object):
    def __init__(self, name, type_guid, decl=None, children=(), broken_decl=False,
                 excluded=False, impl=False, **extra):
        self.name = name
        self.type = "{%s}" % type_guid.upper()  # .NET Guid text, braces + upper case
        self.guid = new_guid()
        self._decl = decl
        self._broken = broken_decl
        self._children = list(children)
        self.parent = None
        for c in self._children:
            c.parent = self
        self.has_textual_declaration = decl is not None or broken_decl
        self.has_textual_implementation = impl
        self.effectively_excluded_from_build = excluded
        self.is_application = type_guid == APP
        self.is_device = type_guid == DEVICE
        self.is_libman = type_guid == LIBMAN
        self.is_folder = False
        for k, v in extra.items():
            setattr(self, k, v)

    def get_name(self, resolve_localized_display_name=False):
        return self.name

    def get_children(self, recursive=False):
        if not recursive:
            return list(self._children)
        out = []
        for c in self._children:
            out.append(c)
            out.extend(c.get_children(True))
        return out

    @property
    def textual_declaration(self):
        if self._broken:
            raise Exception("Object has no textual declaration")
        if self._decl is None:
            raise AttributeError("textual_declaration")
        return FakeDoc(self._decl)


class FakeLib(object):
    def __init__(self, name, placeholder=None, resolution=None, namespace=None,
                 qualified_only=False, system_library=False):
        self.name = name
        self.is_placeholder = placeholder is not None
        self.placeholder_name = placeholder
        self.effective_resolution = resolution
        self.default_resolution = resolution
        self.namespace = namespace
        self.qualified_only = qualified_only
        self.system_library = system_library


class FakeLibMan(FakeObj):
    def __init__(self, libs):
        FakeObj.__init__(self, "Library Manager", LIBMAN)
        self._libs = libs

    # Like the real ScriptLibManObject (3.5.22.30, measured live): get_libraries()
    # returns plain name strings, the reference objects come from ``references``.
    def get_libraries(self, recursive=False):
        return [lib.name for lib in self._libs]

    @property
    def references(self):
        return list(self._libs)


IO_CSV = (u"//CoDeSys Mapping Export V1.2\r\n"
          u"//Mapped variable;//Parameter name @ counter in device;//Unit;//Description;//IEC address;//Device name\r\n"
          u"//Important: change only first, third or fourth column\r\n"
          u";K-BUS diagnostics;;K-BUS diagnostics;%IB0;Kbus\r\n"
          u"xUeberspannungsschutz;_IN@1;;\u00dcberspannungsschutz;%IX2.0;_8A2\r\n"
          u"Application.GVL_IO.wAnalog;_IW 1;mA;Analog; raw value;%IW3;_8A2\r\n")


class FakeDevice(FakeObj):
    def __init__(self, name, children=()):
        FakeObj.__init__(self, name, DEVICE, children=children)

    def export_io_mappings_as_csv(self, path):
        with codecs.open(path, "w", "cp1252") as f:
            f.write(IO_CSV)


def native_export(visu_guid, name, interface, size=(1024, 600), start=True):
    """A minimal native export with one VisualObject entry (+ one POU entry)."""
    esc = interface.replace("&", "&amp;").replace("<", "&lt;").replace(">", "&gt;")
    return (u'<ExportFile>\r\n  <StructuredView Guid="{21af5390-6b4f-4d2e-a8a2-1d0e0e1b0e11}">\r\n'
            u'    <Single xml:space="preserve" Type="{3daac5e4-660e-42e4-9cea-3711b98bfb63}" Method="IArchivable">\r\n'
            u'      <List2 Name="EntryList">\r\n'
            u'        <Single Type="{6198ad31-4b98-445c-927f-3258a0e82fe3}" Method="IArchivable">\r\n'
            u'          <Single Name="MetaObject" Type="{81297157-7ec9-45ce-845e-84cab2b88ade}" Method="IArchivable">\r\n'
            u'            <Single Name="Guid" Type="System.Guid">aaaaaaaa-0000-4000-8000-000000000001</Single>\r\n'
            u'            <Single Name="Name" Type="string">PLC_PRG</Single>\r\n'
            u'            <Single Name="TypeGuid" Type="System.Guid">6f9dac99-8de1-4efc-8465-68ac443b7d08</Single>\r\n'
            u'          </Single>\r\n'
            u'          <Single Name="TextBlobForSerialisation" Type="string">PROGRAM PLC_PRG\r\nVAR\r\nEND_VAR</Single>\r\n'
            u'        </Single>\r\n'
            u'        <Single Type="{6198ad31-4b98-445c-927f-3258a0e82fe3}" Method="IArchivable">\r\n'
            u'          <Single Name="MetaObject" Type="{81297157-7ec9-45ce-845e-84cab2b88ade}" Method="IArchivable">\r\n'
            u'            <Single Name="Guid" Type="System.Guid">%s</Single>\r\n'
            u'            <Single Name="ParentGuid" Type="System.Guid">bbbbbbbb-0000-4000-8000-000000000001</Single>\r\n'
            u'            <Single Name="Name" Type="string">%s</Single>\r\n'
            u'            <Dictionary Type="{2c41fa04-1834-41c1-816e-303c7aa2c05b}" Name="Properties">\r\n'
            u'              <Entry><Key><Single Type="System.Guid">477d844b-9b2a-407e-90a4-d36fd6dde2fc</Single></Key>\r\n'
            u'              <Value><Single Type="{477d844b-9b2a-407e-90a4-d36fd6dde2fc}" Method="IArchivable">\r\n'
            u'                <Single Name="SizeX" Type="int">%d</Single>\r\n'
            u'                <Single Name="SizeY" Type="int">%d</Single>\r\n'
            u'                <Single Name="IsStartVisu" Type="bool">%s</Single>\r\n'
            u'              </Single></Value></Entry>\r\n'
            u'            </Dictionary>\r\n'
            u'            <Single Name="TypeGuid" Type="System.Guid">f18bec89-9fef-401d-9953-2f11739a6808</Single>\r\n'
            u'          </Single>\r\n'
            u'          <Single Name="Object" Type="{f18bec89-9fef-401d-9953-2f11739a6808}" Method="IArchivable">\r\n'
            u'            <Single Name="VisualElementOwningObjectGuid" Type="System.Guid">%s</Single>\r\n'
            u'            <Single Name="TextBlobForSerialisation" Type="string">%s</Single>\r\n'
            u'          </Single>\r\n'
            u'        </Single>\r\n'
            u'      </List2>\r\n    </Single>\r\n  </StructuredView>\r\n</ExportFile>'
            % (visu_guid, name, size[0], size[1], "True" if start else "False", visu_guid, esc))


class FakeProject(object):
    def __init__(self, path, roots, active_application=None, dirty=True):
        self.path = path
        self.dirty = dirty
        self._roots = roots
        self.active_application = active_application
        self.exported = []

    def get_children(self, recursive=False):
        return list(self._roots)

    def export_native(self, objects, destination, recursive=False):
        if os.path.exists(destination):
            raise Exception("would prompt: file exists")
        visu = [o for o in objects if o.type.strip("{}").lower() == VISU][0]
        self.exported.append(destination)
        with codecs.open(destination, "w", "utf-8") as f:
            f.write(native_export(visu.guid, visu.name, u"VAR_IN_OUT\r\n\tpRef : ST_Point; // <ref>\r\nEND_VAR"))


class FakeUi(object):
    def __init__(self, log, choose_result=0):
        self.log = log
        self.choose_result = choose_result

    def info(self, msg):
        self.log.append(("info", msg))

    def error(self, msg):
        self.log.append(("error", msg))

    def choose(self, message, options):
        self.log.append(("choose", message, list(options)))
        return self.choose_result


class FakeSystem(object):
    def __init__(self, choose_result=0):
        self.log = []
        self.ui = FakeUi(self.log, choose_result)

    def write_message(self, msg):
        self.log.append(("message", msg))

    def progress_start(self, title, total):
        self.log.append(("progress_start", title))

    def progress_step(self, text):
        pass

    def progress_finish(self):
        self.log.append(("progress_finish",))


def sample_project(path=u"C:\\Projects\\D\u00e9mo.project"):
    """PFC200 > Plc Logic > Application with every interesting kind."""
    accessor = FakeObj("Get", ACCESSOR, decl="")
    prop = FakeObj("Speed", PROPERTY, decl="PROPERTY Speed : REAL", children=[accessor])
    method = FakeObj("Start", METHOD, decl="METHOD Start : BOOL\nVAR_INPUT\n  x : INT;\nEND_VAR", impl=True)
    fb = FakeObj("FB_Motor", POU, impl=True, children=[method, prop],
                 decl="{attribute 'reflection'}\n(* motor (* nested *) block *)\n"
                      "FUNCTION_BLOCK FB_Motor EXTENDS FB_Base\nVAR_INPUT\n  rSoll : REAL;\nEND_VAR")
    itf = FakeObj("I_Dev", ITF, decl="INTERFACE I_Dev",
                  children=[FakeObj("Prop", PROPERTY, decl="PROPERTY Prop : INT")])
    gvl = FakeObj("GVL_Visu", GVL, decl=u"{attribute 'qualified_only'}\nVAR_GLOBAL\n  visu_rSoll : REAL; // Soll \u00b0C \U0001F600\nEND_VAR")
    prg = FakeObj("PLC_PRG", POU, decl="PROGRAM PLC_PRG\nVAR\n  fbM : FB_Motor;\nEND_VAR", impl=True)
    cfc = FakeObj("CFC_Main", POU, decl="PROGRAM CFC_Main\nVAR\nEND_VAR", impl=False, excluded=True)
    fun = FakeObj("F_Add", POU, decl="// helper\nFUNCTION F_Add : INT\nVAR_INPUT a, b : INT; END_VAR", impl=True)
    dut = FakeObj("ST_Point", DUT, decl="TYPE ST_Point :\nSTRUCT\n  x, y : INT;\nEND_STRUCT\nEND_TYPE")
    broken = FakeObj("GVL_Broken", GVL, broken_decl=True)
    visu = FakeObj("Visualization", VISU)
    task = FakeObj("MainTask", TASK, interval="t#10ms", pous=[FakeObj("PLC_PRG", POU)])
    taskcfg = FakeObj("Task Configuration", TASKCFG, children=[task])
    libman = FakeLibMan([
        FakeLib("Standard, * (System)", placeholder="Standard", resolution="Standard, 3.5.17.0 (System)",
                namespace="Standard", system_library=True),
        FakeLib("WagoAppHVAC, 1.2.3.4 (WAGO)", namespace="WagoAppHVAC", qualified_only=True),
    ])
    app = FakeObj("Application", APP, children=[libman, gvl, prg, cfc, fun, fb, itf, dut, broken, visu, taskcfg])
    plc = FakeObj("Plc Logic", PLC_LOGIC, children=[app])
    kbus = FakeDevice("Kbus", children=[FakeDevice("_8A2")])
    dev = FakeDevice("PFC200", children=[plc, kbus])
    pool_fb = FakeObj("FB_Pool", POU, decl="FUNCTION_BLOCK FB_Pool")
    project = FakeProject(path, [dev, pool_fb], active_application=app)
    return project, {"app": app, "visu": visu, "gvl": gvl, "broken": broken}
