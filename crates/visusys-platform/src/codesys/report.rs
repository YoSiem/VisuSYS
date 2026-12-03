//! Structured result of install / uninstall / check, renderable by a CLI
//! ([`std::fmt::Display`]) and by a GUI dialog (iterate [`Report::items`],
//! or serialise to JSON).

use std::fmt;
use std::path::PathBuf;

use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Operation {
    Install,
    Uninstall,
    Check,
}

/// What happened (or, in dry-run / check, would happen) to one item.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    /// File created or replaced.
    Write,
    /// Already as wanted.
    Unchanged,
    /// Text file edited in place (config.json, toolbar).
    Patch,
    /// One-time backup created.
    Backup,
    /// File or folder deleted.
    Remove,
    /// Our config entry replaced by the placeholder.
    Placeholder,
    /// Deliberately not done; see message.
    Skip,
    /// Information for the user.
    Note,
    /// Something is wrong; the operation is incomplete.
    Problem,
}

impl Action {
    fn label(self, dry: bool) -> &'static str {
        match (self, dry) {
            (Action::Write, false) => "wrote",
            (Action::Write, true) => "would write",
            (Action::Unchanged, _) => "up to date",
            (Action::Patch, false) => "patched",
            (Action::Patch, true) => "would patch",
            (Action::Backup, false) => "backed up",
            (Action::Backup, true) => "would back up",
            (Action::Remove, false) => "removed",
            (Action::Remove, true) => "would remove",
            (Action::Placeholder, false) => "placeholder",
            (Action::Placeholder, true) => "would leave placeholder",
            (Action::Skip, _) => "skipped",
            (Action::Note, _) => "note",
            (Action::Problem, _) => "PROBLEM",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ReportItem {
    pub action: Action,
    pub path: Option<PathBuf>,
    pub message: String,
}

/// Where a command ended up in config.json.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CommandSlot {
    pub key: String,
    pub name: String,
    pub index: usize,
    /// `ExecuteScript1n`
    pub command: String,
    pub guid: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Report {
    pub operation: Operation,
    /// Nothing was written (dry run, or `check`).
    pub dry_run: bool,
    pub items: Vec<ReportItem>,
    pub commands: Vec<CommandSlot>,
}

impl Report {
    pub fn new(operation: Operation, dry_run: bool) -> Self {
        Self {
            operation,
            dry_run,
            items: Vec::new(),
            commands: Vec::new(),
        }
    }

    pub fn push(&mut self, action: Action, path: Option<PathBuf>, message: impl Into<String>) {
        self.items.push(ReportItem {
            action,
            path,
            message: message.into(),
        });
    }

    pub fn problems(&self) -> impl Iterator<Item = &ReportItem> {
        self.items.iter().filter(|i| i.action == Action::Problem)
    }

    pub fn has_problems(&self) -> bool {
        self.problems().next().is_some()
    }

    /// Number of items that change (or would change) something on disk.
    pub fn changes(&self) -> usize {
        self.items
            .iter()
            .filter(|i| {
                matches!(
                    i.action,
                    Action::Write
                        | Action::Patch
                        | Action::Backup
                        | Action::Remove
                        | Action::Placeholder
                )
            })
            .count()
    }

    pub fn items_with(&self, action: Action) -> impl Iterator<Item = &ReportItem> {
        self.items.iter().filter(move |i| i.action == action)
    }
}

impl fmt::Display for Report {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let op = match self.operation {
            Operation::Install => "install",
            Operation::Uninstall => "uninstall",
            Operation::Check => "check",
        };
        let mode = if self.dry_run && self.operation != Operation::Check {
            " (dry run)"
        } else {
            ""
        };
        writeln!(f, "VisuSYS CODESYS integration: {op}{mode}")?;
        for c in &self.commands {
            writeln!(
                f,
                "  command {:<16} slot {:>2} = {} {{{}}}",
                c.name, c.index, c.command, c.guid
            )?;
        }
        for i in &self.items {
            write!(f, "  {:<24} ", i.action.label(self.dry_run))?;
            if let Some(p) = &i.path {
                write!(f, "{}", p.display())?;
                if !i.message.is_empty() {
                    write!(f, " — ")?;
                }
            }
            writeln!(f, "{}", i.message)?;
        }
        let problems = self.problems().count();
        write!(
            f,
            "  => {} change(s), {} problem(s)",
            self.changes(),
            problems
        )
    }
}
