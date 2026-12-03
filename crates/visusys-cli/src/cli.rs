//! The command tree (clap derive). `docs/cli.md` embeds the `--help` text of
//! every command; `visusys-cli help-markdown` regenerates it and a test keeps
//! both in sync.

use std::path::PathBuf;

use clap::{ArgAction, Args, Parser, Subcommand, ValueEnum};

const AFTER_HELP: &str = "\
Exit codes:
  0  success
  1  unexpected failure (I/O error, internal error)
  2  usage error (bad command line)
  3  bad input (unreadable or unsupported file, selector matched nothing,
     unknown property / type / template, invalid value)
  4  a check found problems (round trip differs, self-test failed, binding
     or integration problems reported)
  5  not available right now (no CODESYS elements on the clipboard, nobody
     listening on the pipe, CODESYS running, feature not in this build)

Documentation: docs/cli.md";

/// VisuSYS command-line tool: inspect and convert CODESYS 3.5 visualization
/// files, exchange elements with the CODESYS clipboard, install the CODESYS
/// IDE integration and diagnose copy/paste problems.
#[derive(Debug, Parser)]
#[command(
    name = "visusys-cli",
    version,
    propagate_version = true,
    max_term_width = 100,
    after_help = AFTER_HELP
)]
pub struct Cli {
    #[command(flatten)]
    pub global: GlobalArgs,
    #[command(subcommand)]
    pub command: Command,
}

/// Options accepted by every command.
#[derive(Debug, Args, Clone)]
pub struct GlobalArgs {
    /// Print machine-readable JSON on stdout instead of text
    #[arg(long, global = true)]
    pub json: bool,
    /// More log output on stderr (-v info, -vv debug, -vvv trace)
    #[arg(short, long, action = ArgAction::Count, global = true)]
    pub verbose: u8,
    /// Only errors on stderr; no progress or notes
    #[arg(short, long, global = true, conflicts_with = "verbose")]
    pub quiet: bool,
    /// Also write a debug log to this file (appended)
    #[arg(long, global = true, value_name = "FILE")]
    pub log_file: Option<PathBuf>,
    /// Coloured output: auto = only on a terminal (honours NO_COLOR)
    #[arg(long, global = true, value_enum, default_value_t = ColorMode::Auto)]
    pub color: ColorMode,
    /// Element schema: auto = the installed CODESYS profile if present, else
    /// the built-in 4.10.0.0 snapshot
    #[arg(long, global = true, value_enum, default_value_t = SchemaChoice::Auto)]
    pub schema: SchemaChoice,
    /// Language of Properties-panel labels (en, de, ...; non-English needs an
    /// installed CODESYS)
    #[arg(long, global = true, default_value = "en", value_name = "LANG")]
    pub lang: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum ColorMode {
    Auto,
    Always,
    Never,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum SchemaChoice {
    Auto,
    Installed,
    Builtin,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    /// Version, build, CODESYS installations, schema and styles, data folders
    Info,
    /// Show the pages and elements of a file as a tree
    ///
    /// Accepts a native .export / project-view XML file, a .visusys project,
    /// a clipboard payload (.bin) or a folder written by `clipboard dump`.
    Inspect(InspectArgs),
    /// Convert between .export, .visusys and clipboard payload (.bin)
    ///
    /// The output format follows the extension of -o: .export/.xml,
    /// .visusys/.json or .bin.
    Convert(ConvertArgs),
    /// Exchange elements with the CODESYS visualization editor clipboard
    #[command(subcommand)]
    Clipboard(ClipboardCmd),
    /// Create an element from a toolbox template and copy or save it
    New(NewArgs),
    /// The built-in toolbox templates (CODESYS 3.5.22.30 IDE defaults)
    #[command(subcommand)]
    Templates(TemplatesCmd),
    /// Read and write element properties for scripted edits
    #[command(subcommand)]
    Props(PropsCmd),
    /// Element types and their Properties-panel trees
    #[command(subcommand)]
    Schema(SchemaCmd),
    /// Project symbols (symbols.json or a cds-text-sync folder) and binding checks
    #[command(subcommand)]
    Symbols(SymbolsCmd),
    /// Check bindings, texts, inputs and layout (lint rules with fixes)
    Lint(LintArgs),
    /// Generate faceplates, composite buttons, navigation bars, array grids
    #[command(subcommand)]
    Generate(GenerateCmd),
    /// Find & replace in bindings, texts, names, image ids and style names
    Replace(ReplaceArgs),
    /// Align, distribute, space, size, centre or grid-pack elements
    Arrange(ArrangeArgs),
    /// Render a page to PNG (feature `render`)
    Render(RenderArgs),
    /// Install, check and remove the CODESYS IDE integration
    #[command(subcommand)]
    Codesys(CodesysCmd),
    /// Single-instance pipe: listen like the GUI, send open/focus/ping
    #[command(subcommand)]
    Ipc(IpcCmd),
    /// Offline end-to-end self-test with the embedded templates
    Selftest(SelftestArgs),
    /// Print the command reference as Markdown (keeps docs/cli.md in sync)
    #[command(hide = true)]
    HelpMarkdown,
}

// ------------------------------------------------------------------ inspect

#[derive(Debug, Args)]
pub struct InspectArgs {
    /// File (.export, .xml, .visusys, .bin) or clipboard dump folder
    pub file: PathBuf,
    /// Only this page (name or 1-based number)
    #[arg(long, value_name = "PAGE")]
    pub page: Option<String>,
    /// Only elements matching a selector (repeatable; see `docs/cli.md`):
    /// NAME, id:N, type:T, guid:G, text:S, path:0.1, *
    #[arg(short, long = "element", value_name = "SELECTOR")]
    pub element: Vec<String>,
    /// List every property with its Properties-panel label path
    #[arg(long)]
    pub props: bool,
    /// Dump the raw archive tree instead of the element view
    #[arg(long, conflicts_with = "props")]
    pub raw: bool,
}

// ------------------------------------------------------------------ convert

#[derive(Debug, Args)]
pub struct ConvertArgs {
    /// Input file (.export, .xml, .visusys, .bin) or clipboard dump folder
    pub input: PathBuf,
    /// Output file; the extension selects the format
    #[arg(short, long, value_name = "FILE")]
    pub output: PathBuf,
    /// Only these pages (name or 1-based number; repeatable)
    #[arg(long, value_name = "PAGE")]
    pub page: Vec<String>,
    /// Write .export pages so that CODESYS imports them as new objects
    /// (fresh object and element GUIDs, parent link stripped)
    #[arg(long)]
    pub as_new: bool,
    /// .bin output: keep element GUIDs (default: fresh ones, like a copy)
    #[arg(long)]
    pub keep_identity: bool,
    /// Tests only: seed for generated GUIDs (deterministic identities; never
    /// import such files into a real project)
    #[arg(long, value_name = "N", hide = true)]
    pub seed: Option<u64>,
    /// Page name when the input is a clipboard payload
    #[arg(long, default_value = "VisuSYS_Page", value_name = "NAME")]
    pub page_name: String,
    /// Page size WxH when the input is a clipboard payload
    #[arg(long, value_name = "WxH")]
    pub page_size: Option<String>,
    /// Read the output back and compare it with the input
    #[arg(long)]
    pub check_roundtrip: bool,
}

// ---------------------------------------------------------------- clipboard

#[derive(Debug, Subcommand)]
pub enum ClipboardCmd {
    /// Save every clipboard format plus manifest.json into a folder (attach
    /// it to bug reports)
    Dump {
        /// Target folder (created)
        folder: PathBuf,
    },
    /// Put a dumped clipboard back
    Restore {
        /// Folder written by `clipboard dump`
        folder: PathBuf,
        /// Also restore the OLE bookkeeping formats
        #[arg(long)]
        with_ole: bool,
        /// Only these format names (repeatable)
        #[arg(long, value_name = "FORMAT")]
        only: Vec<String>,
    },
    /// Decode what CODESYS copied
    Show {
        /// List every property
        #[arg(long)]
        props: bool,
        /// Dump the raw archive tree
        #[arg(long, conflicts_with = "props")]
        raw: bool,
    },
    /// Put elements of a file on the clipboard for Ctrl+V in CODESYS
    Copy {
        /// File (.export, .xml, .visusys, .bin) or clipboard dump folder
        file: PathBuf,
        /// Page (name or 1-based number); default: the only/first page
        #[arg(long, value_name = "PAGE")]
        page: Option<String>,
        /// Only matching elements (repeatable selectors); default: all
        #[arg(long = "elements", value_name = "SELECTOR", num_args = 1..)]
        elements: Vec<String>,
        /// Move the selection's top-left corner to X,Y
        #[arg(long, value_name = "X,Y")]
        at: Option<String>,
        /// Do not add the plain-text summary (CF_UNICODETEXT)
        #[arg(long)]
        no_text: bool,
        /// Tests only: seed for the fresh element GUIDs
        #[arg(long, value_name = "N", hide = true)]
        seed: Option<u64>,
    },
    /// Save what was copied in CODESYS (.bin, .export or .visusys)
    Paste {
        /// Output file; the extension selects the format
        #[arg(short, long, value_name = "FILE")]
        output: PathBuf,
        /// Page name for .export / .visusys output
        #[arg(long, default_value = "VisuSYS_Page", value_name = "NAME")]
        page_name: String,
        /// Page size WxH for .export / .visusys output
        #[arg(long, value_name = "WxH")]
        page_size: Option<String>,
    },
    /// Print a line whenever CODESYS elements appear on the clipboard
    Watch {
        /// Stop after N payloads
        #[arg(long, value_name = "N")]
        count: Option<usize>,
        /// Report every clipboard change, not only CODESYS payloads
        #[arg(long)]
        all: bool,
        /// Save each payload as DIR\SEQUENCE.bin
        #[arg(long, value_name = "DIR")]
        save_dir: Option<PathBuf>,
    },
}

// --------------------------------------------------------------------- new

#[derive(Debug, Args)]
#[command(group(clap::ArgGroup::new("target").required(true).multiple(true).args(["copy", "output"])))]
pub struct NewArgs {
    /// Toolbox entry: key (Basis/Rechteck), English or German name
    /// (Rectangle, Rechteck) or element type
    pub entry: String,
    /// Top-left corner X,Y (default 10,10). With --set Points the points are
    /// moved so that their bounding box starts here
    #[arg(long, value_name = "X,Y")]
    pub at: Option<String>,
    /// Size WxH (default: the IDE default size)
    #[arg(long, value_name = "WxH")]
    pub size: Option<String>,
    /// Set a property: "Label path=value", "member.path=value" or "id=value"
    /// (repeatable). An exact label path wins over a shorter suffix; an
    /// ambiguous one is refused with the candidates
    #[arg(long, value_name = "PROP=VALUE")]
    pub set: Vec<String>,
    /// Input configuration (repeatable): tap:VAR, toggle:VAR, write:VAR
    /// (numpad), write-text:VAR, visu:NAME, dialog:NAME or st:CODE. Tap and
    /// toggle are the Tap / Toggle inputs, the others run in order on
    /// OnMouseClick
    #[arg(long, value_name = "ACTION")]
    pub input: Vec<String>,
    /// Element name (IEC identifier, e.g. btnStart)
    #[arg(long, value_name = "NAME")]
    pub name: Option<String>,
    /// Put the element on the clipboard
    #[arg(long)]
    pub copy: bool,
    /// Save to a file (.bin, .export, .visusys)
    #[arg(short, long, value_name = "FILE")]
    pub output: Option<PathBuf>,
    /// Page name for .export / .visusys output
    #[arg(long, default_value = "VisuSYS_Page", value_name = "NAME")]
    pub page_name: String,
    /// Tests only: seed for generated GUIDs (deterministic identities)
    #[arg(long, value_name = "N", hide = true)]
    pub seed: Option<u64>,
}

#[derive(Debug, Subcommand)]
pub enum TemplatesCmd {
    /// List the toolbox entries by category
    List,
}

// ------------------------------------------------------------------- props

#[derive(Debug, Subcommand)]
pub enum PropsCmd {
    /// Print one property (or all) of the selected elements
    Get {
        /// File (.export, .xml, .visusys, .bin) or clipboard dump folder
        file: PathBuf,
        /// Element selector (repeatable)
        #[arg(short, long = "element", value_name = "SELECTOR", required = true)]
        element: Vec<String>,
        /// Page (name or 1-based number)
        #[arg(long, value_name = "PAGE")]
        page: Option<String>,
        /// Label path ("Colors/Normal state/Fill color"), member path
        /// (m_StaticPosition.iX) or numeric id; omit for all
        property: Option<String>,
    },
    /// Set (or reset) one property of the selected elements and save
    Set {
        /// File (.export, .xml, .visusys, .bin)
        file: PathBuf,
        /// Element selector (repeatable)
        #[arg(short, long = "element", value_name = "SELECTOR", required = true)]
        element: Vec<String>,
        /// Page (name or 1-based number)
        #[arg(long, value_name = "PAGE")]
        page: Option<String>,
        /// Label path, member path or numeric id
        property: String,
        /// New value (see docs/cli.md for colours, fonts, points)
        #[arg(required_unless_present = "reset")]
        value: Option<String>,
        /// Reset to the IDE default instead of setting a value
        #[arg(long, conflicts_with = "value")]
        reset: bool,
        /// Write the result here (same format as the input)
        #[arg(short, long, value_name = "FILE", required_unless_present = "in_place")]
        output: Option<PathBuf>,
        /// Overwrite the input file
        #[arg(long, conflicts_with = "output")]
        in_place: bool,
    },
}

// ------------------------------------------------------------------ schema

#[derive(Debug, Subcommand)]
pub enum SchemaCmd {
    /// List the element types of the schema
    ListTypes {
        /// Include invisible / internal types
        #[arg(long)]
        all: bool,
    },
    /// The Properties-panel tree of a type with ids, IEC types and enums
    Show {
        /// Type name (VisuFbElemButton), toolbox name (Button) or template key
        #[arg(value_name = "TYPE")]
        type_name: String,
    },
}

// ----------------------------------------------------------------- symbols

#[derive(Debug, Subcommand)]
pub enum SymbolsCmd {
    /// Load symbols.json or a cds-text-sync folder and list the symbols
    Import {
        /// symbols.json or cds-text-sync folder
        source: PathBuf,
        /// Only counts and diagnostics
        #[arg(long)]
        summary: bool,
        /// Also write the source as normalised symbols.json
        #[arg(short, long, value_name = "FILE")]
        output: Option<PathBuf>,
    },
    /// Fuzzy search for variables
    Find {
        /// Search text (fuzzy; a trailing '.' lists members)
        query: String,
        /// symbols.json or cds-text-sync folder (or env VISUSYS_SYMBOLS)
        #[arg(long, env = "VISUSYS_SYMBOLS", value_name = "PATH")]
        symbols: PathBuf,
        /// Expected type
        #[arg(long = "type", value_enum, value_name = "TYPE")]
        type_filter: Option<TypeArg>,
        /// Visualization whose interface variables are in scope
        #[arg(long, value_name = "VISU")]
        visu: Option<String>,
        /// Maximum number of hits
        #[arg(long, default_value_t = 20)]
        limit: usize,
    },
    /// Validate every binding expression of a visu file against the symbols
    Check {
        /// File (.export, .xml, .visusys, .bin)
        file: PathBuf,
        /// symbols.json or cds-text-sync folder (or env VISUSYS_SYMBOLS)
        #[arg(long, env = "VISUSYS_SYMBOLS", value_name = "PATH")]
        symbols: PathBuf,
        /// Only this page
        #[arg(long, value_name = "PAGE")]
        page: Option<String>,
        /// Also list warnings and notes (default: errors and warnings)
        #[arg(long)]
        all: bool,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum TypeArg {
    #[value(name = "BOOL", alias = "bool")]
    Bool,
    Numeric,
    Integer,
    Real,
    String,
    Time,
}

#[derive(Debug, Args)]
pub struct LintArgs {
    /// File to lint (.export, .xml, .visusys, .bin or a dump folder)
    #[arg(required_unless_present = "list_rules")]
    pub file: Option<PathBuf>,
    /// symbols.json or cds-text-sync folder: enables the binding rules
    /// (or env VISUSYS_SYMBOLS)
    #[arg(long, env = "VISUSYS_SYMBOLS", value_name = "PATH")]
    pub symbols: Option<PathBuf>,
    /// Rule level: ID=off|info|warn|error (repeatable)
    #[arg(long = "rule", value_name = "ID=LEVEL")]
    pub rule: Vec<String>,
    /// Only this page
    #[arg(long, value_name = "PAGE")]
    pub page: Option<String>,
    /// The file holds every visualization of the project (references to
    /// missing pages are then reported without symbols)
    #[arg(long)]
    pub complete: bool,
    /// Do not measure texts (skips text-overflow)
    #[arg(long)]
    pub no_measure: bool,
    /// Apply the automatic fixes, then report what is left
    #[arg(long)]
    pub fix: bool,
    /// Write the fixed file here
    #[arg(short, long, value_name = "FILE", requires = "fix")]
    pub output: Option<PathBuf>,
    /// Overwrite the input with the fixed file
    #[arg(long, requires = "fix", conflicts_with = "output")]
    pub in_place: bool,
    /// List the rules with their default levels and exit
    #[arg(long)]
    pub list_rules: bool,
}

// ----------------------------------------------------------------- generate

/// Where generated elements go (one of --copy / -o is required).
#[derive(Debug, Args, Clone)]
pub struct GenOut {
    /// Put the elements on the clipboard (Ctrl+V in CODESYS)
    #[arg(long)]
    pub copy: bool,
    /// Save to a file (.bin, .export, .visusys)
    #[arg(short, long, value_name = "FILE")]
    pub output: Option<PathBuf>,
    /// Name of the page that receives the generated elements (default
    /// VisuSYS_Page); it is the page written to .export / .visusys output
    #[arg(long, value_name = "NAME")]
    pub page_name: Option<String>,
    /// Top-left corner X,Y
    #[arg(long, value_name = "X,Y", default_value = "10,10")]
    pub at: String,
    /// Tests only: seed for generated GUIDs (deterministic identities)
    #[arg(long, value_name = "N", hide = true)]
    pub seed: Option<u64>,
}

#[derive(Debug, Subcommand)]
pub enum GenerateCmd {
    /// One row per member of an FB or STRUCT instance (label, value, unit)
    Faceplate(FaceplateArgs),
    /// A composite button (background, caption, overlays, input on top)
    Button(ButtonArgs),
    /// One composite button per visualization page that shows that page
    #[command(alias = "navigation-bar")]
    NavBar(NavBarArgs),
    /// A table of value fields: one row per array element, one column per member
    ArrayGrid(ArrayGridArgs),
    /// One Frame per instance referencing an existing frame visualization
    Frames(FramesArgs),
}

#[derive(Debug, Args)]
#[command(group(clap::ArgGroup::new("target").required(true).multiple(true).args(["copy", "output"])))]
#[command(group(clap::ArgGroup::new("source").required(true).args(["from", "interface"])))]
pub struct FramesArgs {
    /// The frame visualization (its VAR_IN_OUT / VAR_INPUT interface decides
    /// the parameters)
    #[arg(long, value_name = "PAGE")]
    pub visu: String,
    /// Instance paths (comma-separated), one Frame each
    #[arg(long, value_delimiter = ',', value_name = "PATHS", required = true)]
    pub instances: Vec<String>,
    /// File holding the frame visualization (.export, .xml, .visusys)
    #[arg(long, value_name = "FILE")]
    pub from: Option<PathBuf>,
    /// Instead of --from: the interface of a frame visualization that
    /// already exists in the CODESYS project, e.g. "VAR_IN_OUT inst :
    /// ST_Motor; END_VAR" (needs --size)
    #[arg(long, value_name = "TEXT", requires = "size", conflicts_with = "page")]
    pub interface: Option<String>,
    /// Put the Frames on this page of the --from file and write the whole
    /// file (default: a new page named --page-name)
    #[arg(long, value_name = "PAGE", conflicts_with = "page_name")]
    pub page: Option<String>,
    /// Frames per row
    #[arg(long, default_value_t = 4)]
    pub columns: u32,
    /// Gap between Frames
    #[arg(long, default_value_t = 10)]
    pub gap: i32,
    /// Frame size WxH (default: the size of the visualization)
    #[arg(long, value_name = "WxH")]
    pub size: Option<String>,
    #[command(flatten)]
    pub out: GenOut,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum LookArg {
    Codesys,
    Clean,
}

#[derive(Debug, Args)]
#[command(group(clap::ArgGroup::new("target").required(true).multiple(true).args(["copy", "output"])))]
pub struct FaceplateArgs {
    /// Instance path (PLC_PRG.fbPump1, GVL.stMotor)
    #[arg(long, value_name = "PATH")]
    pub instance: Option<String>,
    /// FB or STRUCT type (default: the type of --instance)
    #[arg(
        long = "type",
        value_name = "TYPE",
        required_unless_present = "instance"
    )]
    pub type_name: Option<String>,
    /// symbols.json or cds-text-sync folder (or env VISUSYS_SYMBOLS)
    #[arg(long, env = "VISUSYS_SYMBOLS", value_name = "PATH")]
    pub symbols: PathBuf,
    /// Members in this order (comma-separated; default: inputs/outputs of an
    /// FB, all members of a STRUCT)
    #[arg(long, value_delimiter = ',', value_name = "NAMES")]
    pub members: Vec<String>,
    /// Number of columns
    #[arg(long, default_value_t = 1)]
    pub columns: u32,
    /// Title row
    #[arg(long, value_name = "TEXT")]
    pub title: Option<String>,
    /// Look
    #[arg(long, value_enum, default_value_t = LookArg::Codesys)]
    pub look: LookArg,
    /// Generate a frame visualization with a VAR_IN_OUT interface of the
    /// type instead of bindings to the instance; with --instance a Frame
    /// referencing it (instance assigned) is placed on --page-name as well
    #[arg(long)]
    pub as_frame: bool,
    /// Name of the frame visualization (default FP_TYPE)
    #[arg(long, value_name = "NAME", requires = "as_frame")]
    pub visu_name: Option<String>,
    /// Name of the VAR_IN_OUT parameter (default: inst)
    #[arg(long, value_name = "NAME", requires = "as_frame")]
    pub parameter: Option<String>,
    /// With --as-frame: also place one Frame per instance (comma-separated)
    /// on --page-name, each with its instance assigned to the parameter.
    /// With --instance too, Frames are placed for --instance first, then
    /// these (duplicates dropped, case-insensitive)
    #[arg(
        long,
        value_delimiter = ',',
        value_name = "PATHS",
        requires = "as_frame"
    )]
    pub frame_instances: Vec<String>,
    /// Frames per row
    #[arg(long, default_value_t = 4, value_name = "N", requires = "as_frame")]
    pub frame_columns: u32,
    #[command(flatten)]
    pub out: GenOut,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum PresetArg {
    Primary,
    Secondary,
    Danger,
    Outline,
}

#[derive(Debug, Args)]
#[command(group(clap::ArgGroup::new("target").required(true).multiple(true).args(["copy", "output"])))]
pub struct ButtonArgs {
    /// Colour preset
    #[arg(long, value_enum, default_value_t = PresetArg::Primary)]
    pub preset: PresetArg,
    /// Caption
    #[arg(long, value_name = "TEXT")]
    pub text: String,
    /// tap:VAR, toggle:VAR, write:VAR (numpad), write-text:VAR, visu:NAME,
    /// dialog:NAME, st:CODE or none
    #[arg(long, default_value = "none", value_name = "ACTION")]
    pub action: String,
    /// Size WxH
    #[arg(long, default_value = "120x40", value_name = "WxH")]
    pub size: String,
    /// Expression that disables the button
    #[arg(long, value_name = "EXPR")]
    pub disabled: Option<String>,
    /// Expression that shows the pressed overlay (default: the tap/toggle
    /// variable)
    #[arg(long, value_name = "EXPR")]
    pub pressed: Option<String>,
    /// Image id (Pool.Id) of an icon left of the caption
    #[arg(long, value_name = "ID")]
    pub icon: Option<String>,
    /// Caption font size in pixels
    #[arg(long, value_name = "PX")]
    pub font_size: Option<i32>,
    #[command(flatten)]
    pub out: GenOut,
}

#[derive(Debug, Args)]
#[command(group(clap::ArgGroup::new("target").required(true).multiple(true).args(["copy", "output"])))]
#[command(group(clap::ArgGroup::new("source").required(true).args(["pages", "from"])))]
pub struct NavBarArgs {
    /// Page names (comma-separated), one button each; the bar is placed on
    /// --page-name
    #[arg(long, value_delimiter = ',', value_name = "NAMES")]
    pub pages: Vec<String>,
    /// Take the pages from a file (.export, .xml, .visusys); the bar is
    /// placed on its page --page-name (default: --current, else the first)
    /// and the whole file is written
    #[arg(long, value_name = "FILE")]
    pub from: Option<PathBuf>,
    /// The highlighted button (default: --page-name when it is one of the
    /// pages, else the first page)
    #[arg(long, value_name = "PAGE")]
    pub current: Option<String>,
    /// Vertical bar
    #[arg(long)]
    pub vertical: bool,
    /// Button size WxH
    #[arg(long, default_value = "120x40", value_name = "WxH")]
    pub size: String,
    /// Gap between buttons
    #[arg(long, default_value_t = 8)]
    pub gap: i32,
    /// symbols.json or cds-text-sync folder (or env VISUSYS_SYMBOLS): warn
    /// about pages that have interface parameters (frame visualizations)
    #[arg(long, env = "VISUSYS_SYMBOLS", value_name = "PATH")]
    pub symbols: Option<PathBuf>,
    #[command(flatten)]
    pub out: GenOut,
}

#[derive(Debug, Args)]
#[command(group(clap::ArgGroup::new("target").required(true).multiple(true).args(["copy", "output"])))]
pub struct ArrayGridArgs {
    /// Array path (GVL.aMotors)
    #[arg(long, value_name = "PATH")]
    pub array: String,
    /// First index
    #[arg(long, value_name = "N", allow_hyphen_values = true)]
    pub first: i64,
    /// Last index
    #[arg(long, value_name = "N", allow_hyphen_values = true)]
    pub last: i64,
    /// Column: HEADER=MEMBER[;FORMAT[;WIDTH[;none|numpad|keypad]]]
    /// (repeatable; MEMBER empty for arrays of scalars)
    #[arg(long = "column", value_name = "SPEC", required = true)]
    pub columns: Vec<String>,
    /// No header row
    #[arg(long)]
    pub no_header: bool,
    /// Width of the index column (0 = none)
    #[arg(long, default_value_t = 40)]
    pub index_width: i32,
    /// Row height
    #[arg(long, default_value_t = 28)]
    pub row_height: i32,
    /// Gap between cells
    #[arg(long, default_value_t = 4)]
    pub gap: i32,
    #[command(flatten)]
    pub out: GenOut,
}

// ------------------------------------------------------------ replace/arrange

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum ReplaceMode {
    /// Instance-path prefix in expressions (symbol rename)
    Symbol,
    /// Plain text
    Text,
    /// Regular expression ($1, ${name} in the replacement)
    Regex,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum ReplaceTarget {
    Expressions,
    Texts,
    Names,
    Images,
    Styles,
    All,
}

/// Where an edit goes (one of --dry-run / -o / --in-place is required).
#[derive(Debug, Args, Clone)]
#[group(required = true, multiple = false)]
pub struct EditOut {
    /// Only print what would change
    #[arg(long)]
    pub dry_run: bool,
    /// Write the result here
    #[arg(short, long, value_name = "FILE")]
    pub output: Option<PathBuf>,
    /// Overwrite the input file
    #[arg(long)]
    pub in_place: bool,
}

#[derive(Debug, Args)]
pub struct ReplaceArgs {
    /// File (.export, .xml, .visusys, .bin)
    pub file: PathBuf,
    /// Search text, pattern or instance path
    #[arg(long, value_name = "TEXT")]
    pub find: String,
    /// Replacement
    #[arg(long = "with", value_name = "TEXT", allow_hyphen_values = true)]
    pub with: String,
    /// Matching mode
    #[arg(long, value_enum, default_value_t = ReplaceMode::Text)]
    pub mode: ReplaceMode,
    /// Match case (text and regex modes)
    #[arg(long)]
    pub case_sensitive: bool,
    /// Whole words only (text mode)
    #[arg(long)]
    pub whole_word: bool,
    /// What to search (comma-separated)
    #[arg(
        long = "in",
        value_enum,
        value_delimiter = ',',
        default_value = "expressions"
    )]
    pub targets: Vec<ReplaceTarget>,
    /// Only this page
    #[arg(long, value_name = "PAGE")]
    pub page: Option<String>,
    #[command(flatten)]
    pub out: EditOut,
}

#[derive(Debug, Args)]
pub struct ArrangeArgs {
    /// File (.export, .xml, .visusys, .bin)
    pub file: PathBuf,
    /// Elements to arrange (selector, repeatable)
    #[arg(short, long = "elements", value_name = "SELECTOR", required = true)]
    pub elements: Vec<String>,
    /// Page (name or 1-based number)
    #[arg(long, value_name = "PAGE")]
    pub page: Option<String>,
    #[command(flatten)]
    pub out: EditOut,
    #[command(subcommand)]
    pub op: ArrangeOp,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum EdgeArg {
    Left,
    Hcenter,
    Right,
    Top,
    Vcenter,
    Bottom,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum AxisArg {
    Horizontal,
    Vertical,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum DimArg {
    Width,
    Height,
    Both,
}

#[derive(Debug, Subcommand)]
pub enum ArrangeOp {
    /// Align edges or centres
    Align {
        /// Edge or centre line
        edge: EdgeArg,
        /// selection, page, or a selector of the key element (which stays)
        #[arg(long, default_value = "selection", value_name = "TARGET")]
        to: String,
    },
    /// Distribute centres evenly (or make the gaps equal with --gaps)
    Distribute {
        /// Direction
        axis: AxisArg,
        /// Equal gaps instead of evenly spaced centres
        #[arg(long)]
        gaps: bool,
    },
    /// Exactly N pixels between neighbours (0 = touching)
    Spacing {
        /// Direction
        axis: AxisArg,
        /// Gap in pixels
        gap: i32,
    },
    /// Same width / height / size
    SameSize {
        /// Which dimension
        dim: DimArg,
        /// largest, smallest, or a selector of the key element
        #[arg(long = "ref", default_value = "largest", value_name = "REF")]
        reference: String,
    },
    /// Arrange in R rows x C columns (cells as large as the largest element)
    PackGrid {
        /// Rows
        #[arg(long)]
        rows: u32,
        /// Columns
        #[arg(long)]
        cols: u32,
        /// Horizontal gap
        #[arg(long, default_value_t = 8)]
        gap_x: i32,
        /// Vertical gap
        #[arg(long, default_value_t = 8)]
        gap_y: i32,
        /// Fill column by column
        #[arg(long)]
        column_major: bool,
        /// Top-left of the grid (default: the selection's)
        #[arg(long, value_name = "X,Y")]
        at: Option<String>,
    },
    /// Centre the selection on the page
    Center {
        /// Which direction
        dim: DimArg,
    },
}

#[derive(Debug, Args)]
pub struct RenderArgs {
    /// File (.export, .xml, .visusys, .bin)
    pub file: PathBuf,
    /// Page (name or 1-based number); default: the first page
    #[arg(long, value_name = "PAGE")]
    pub page: Option<String>,
    /// Output PNG
    #[arg(short, long, value_name = "FILE")]
    pub output: PathBuf,
    /// Zoom factor (0.1 - 32)
    #[arg(long, default_value_t = 1.0)]
    pub zoom: f64,
}

// ----------------------------------------------------------------- codesys

/// Where the integration is installed. Without options: the real per-user
/// folders. The overrides exist for tests and for trying it out safely.
#[derive(Debug, Args, Clone, Default)]
pub struct TargetDirs {
    /// Use a fake user profile: DIR\Local\CODESYS, DIR\Roaming\CODESYS and
    /// DIR\Local\VisuSYS\codesys-integration.json
    #[arg(long, value_name = "DIR")]
    pub user_root: Option<PathBuf>,
    /// Override %LOCALAPPDATA%\CODESYS (holds "Script Commands")
    #[arg(long, value_name = "DIR")]
    pub codesys_local: Option<PathBuf>,
    /// Override %APPDATA%\CODESYS (holds UserOptions-*\*.opt.tbar)
    #[arg(long, value_name = "DIR")]
    pub codesys_roaming: Option<PathBuf>,
    /// Override %LOCALAPPDATA%\VisuSYS\codesys-integration.json
    #[arg(long, value_name = "FILE")]
    pub state_file: Option<PathBuf>,
    /// Treat CODESYS as not running (only allowed with directory overrides)
    #[arg(long)]
    pub ignore_running_codesys: bool,
}

#[derive(Debug, Subcommand)]
pub enum CodesysCmd {
    /// Installed CODESYS IDEs and whether they are supported
    List {
        /// Search these folders instead of the Program Files folders
        #[arg(long, value_name = "DIR")]
        program_files: Vec<PathBuf>,
    },
    /// Compare the installed integration with its state file
    Check {
        #[command(flatten)]
        dirs: TargetDirs,
        /// GUI executable to check for (default: the one recorded at install)
        #[arg(long, value_name = "EXE")]
        exe: Option<PathBuf>,
    },
    /// Install the Script Commands (and optionally the toolbar button)
    Install {
        #[command(flatten)]
        dirs: TargetDirs,
        /// GUI executable baked into the script (default: visusys.exe next
        /// to this program)
        #[arg(long, value_name = "EXE")]
        exe: Option<PathBuf>,
        /// Also add the button to the Standard toolbar of every profile
        /// (CODESYS must be closed)
        #[arg(long)]
        toolbar: bool,
        /// Also install the experimental "Import page from VisuSYS" command
        #[arg(long)]
        import: bool,
        /// Report what would change; write nothing
        #[arg(long)]
        dry_run: bool,
    },
    /// Remove everything the installer wrote
    Uninstall {
        #[command(flatten)]
        dirs: TargetDirs,
        /// Report what would change; write nothing
        #[arg(long)]
        dry_run: bool,
    },
}

// --------------------------------------------------------------------- ipc

#[derive(Debug, Args, Clone)]
pub struct PipeArg {
    /// Pipe name (default: the per-user VisuSYS pipe); a bare name gets the
    /// \\.\pipe\ prefix
    #[arg(long, value_name = "NAME")]
    pub pipe: Option<String>,
    /// Seconds to wait for the connection and the reply
    #[arg(long, default_value_t = 3.0, value_name = "SECS")]
    pub timeout: f64,
}

#[derive(Debug, Subcommand)]
pub enum IpcCmd {
    /// Serve the pipe like the GUI would and print every request
    Listen {
        /// Pipe name (default: the per-user VisuSYS pipe)
        #[arg(long, value_name = "NAME")]
        pipe: Option<String>,
        /// Exit after N requests
        #[arg(long, value_name = "N")]
        count: Option<usize>,
        /// Exit after this many seconds without a request
        #[arg(long, value_name = "SECS")]
        idle_exit: Option<f64>,
    },
    /// Send a request
    #[command(subcommand)]
    Send(IpcSendCmd),
    /// Ask whether a VisuSYS instance is listening
    Ping {
        #[command(flatten)]
        pipe: PipeArg,
    },
}

#[derive(Debug, Subcommand)]
pub enum IpcSendCmd {
    /// open: what the CODESYS toolbar button sends
    Open {
        /// CODESYS project path
        #[arg(long, value_name = "PATH")]
        project: Option<String>,
        /// symbols.json path
        #[arg(long, value_name = "PATH")]
        symbols: Option<String>,
        /// Process id of the CODESYS IDE
        #[arg(long, value_name = "PID")]
        ide_pid: Option<u32>,
        #[command(flatten)]
        pipe: PipeArg,
    },
    /// focus: bring the window to the front
    Focus {
        #[command(flatten)]
        pipe: PipeArg,
    },
    /// Send one raw protocol line (for protocol tests)
    Raw {
        /// JSON line
        line: String,
        #[command(flatten)]
        pipe: PipeArg,
    },
}

#[derive(Debug, Args)]
pub struct SelftestArgs {
    /// Only templates whose key contains this text
    #[arg(long, value_name = "TEXT")]
    pub filter: Option<String>,
}
