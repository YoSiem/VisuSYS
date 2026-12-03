//! The Messages log (bottom dock) and toast notifications.

use visusys_model::{ElemId, PageId};

/// Message severity (CODESYS: error / warning / message).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Severity {
    /// Error.
    Error,
    /// Warning.
    Warning,
    /// Information.
    Info,
}

/// Where a message came from (the source drop-down of the Messages panel).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Source {
    /// VisuSYS checks (`visusys_edit::lint` findings).
    Lint,
    /// Editing commands (arrange, generators, bindings).
    Checks,
    /// Copy / paste with CODESYS.
    CopyPaste,
    /// Opening, importing, saving and exporting files.
    Import,
}

impl Source {
    /// All sources in drop-down order.
    pub const ALL: [Source; 4] = [
        Source::Lint,
        Source::Checks,
        Source::CopyPaste,
        Source::Import,
    ];

    /// Display name.
    pub fn label(self) -> &'static str {
        match self {
            Source::Lint => "VisuSYS checks",
            Source::Checks => "Editing",
            Source::CopyPaste => "Copy/Paste",
            Source::Import => "Import",
        }
    }
}

/// One message.
#[derive(Clone, Debug, PartialEq)]
pub struct Message {
    /// Severity.
    pub severity: Severity,
    /// Source.
    pub source: Source,
    /// Description.
    pub text: String,
    /// Page (id, name).
    pub page: Option<(PageId, String)>,
    /// Element (id, name).
    pub element: Option<(ElemId, String)>,
    /// Position (page coordinates).
    pub position: Option<(i32, i32)>,
    /// Check rule id.
    pub rule: Option<String>,
    /// Property / binding the finding is about.
    pub location: Option<String>,
    /// Quick fix: (index into `ChecksState::fixes`, label).
    pub fix: Option<(usize, String)>,
}

impl Message {
    /// A message without location.
    pub fn new(severity: Severity, source: Source, text: impl Into<String>) -> Self {
        Message {
            severity,
            source,
            text: text.into(),
            page: None,
            element: None,
            position: None,
            rule: None,
            location: None,
            fix: None,
        }
    }

    /// With a page.
    pub fn on_page(mut self, id: PageId, name: &str) -> Self {
        self.page = Some((id, name.to_string()));
        self
    }
}

/// The log with the panel's filter state.
#[derive(Clone, Debug)]
pub struct MessageLog {
    /// All messages, oldest first.
    pub items: Vec<Message>,
    /// Show errors.
    pub show_errors: bool,
    /// Show warnings.
    pub show_warnings: bool,
    /// Show informational messages.
    pub show_infos: bool,
    /// Source filter (`None` = all sources).
    pub source: Option<Source>,
    /// Selected row (index into `items`).
    pub selected: Option<usize>,
}

impl Default for MessageLog {
    fn default() -> Self {
        MessageLog {
            items: Vec::new(),
            show_errors: true,
            show_warnings: true,
            show_infos: true,
            source: None,
            selected: None,
        }
    }
}

/// Upper bound of kept messages.
const MAX_MESSAGES: usize = 2000;

impl MessageLog {
    /// Appends a message (also logged with `tracing`).
    pub fn push(&mut self, m: Message) {
        match m.severity {
            Severity::Error => tracing::error!(source = m.source.label(), "{}", m.text),
            Severity::Warning => tracing::warn!(source = m.source.label(), "{}", m.text),
            Severity::Info => tracing::info!(source = m.source.label(), "{}", m.text),
        }
        self.items.push(m);
        if self.items.len() > MAX_MESSAGES {
            let n = self.items.len() - MAX_MESSAGES;
            self.items.drain(..n);
            self.selected = None;
        }
    }

    /// Counts per severity (all sources) `(errors, warnings, infos)`.
    pub fn counts(&self) -> (usize, usize, usize) {
        let mut c = (0, 0, 0);
        for m in self
            .items
            .iter()
            .filter(|m| self.source.is_none_or(|s| s == m.source))
        {
            match m.severity {
                Severity::Error => c.0 += 1,
                Severity::Warning => c.1 += 1,
                Severity::Info => c.2 += 1,
            }
        }
        c
    }

    /// Indexes of the visible messages.
    pub fn visible(&self) -> Vec<usize> {
        self.items
            .iter()
            .enumerate()
            .filter(|(_, m)| self.source.is_none_or(|s| s == m.source))
            .filter(|(_, m)| match m.severity {
                Severity::Error => self.show_errors,
                Severity::Warning => self.show_warnings,
                Severity::Info => self.show_infos,
            })
            .map(|(i, _)| i)
            .collect()
    }

    /// Removes all messages of the current source filter.
    pub fn clear(&mut self) {
        match self.source {
            None => self.items.clear(),
            Some(s) => self.items.retain(|m| m.source != s),
        }
        self.selected = None;
    }

    /// "Total n error(s), n warning(s), n message(s)" (CODESYS wording).
    pub fn title(&self) -> String {
        let (e, w, i) = self.counts();
        format!("Messages - Total {e} error(s), {w} warning(s), {i} message(s)")
    }
}

/// Toast kind (semantic stripe and icon).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToastKind {
    /// Success (green).
    Success,
    /// Information (blue).
    Info,
    /// Warning (amber).
    Warning,
    /// Error (red) — stays until closed.
    Error,
}

/// What a toast's action button does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToastAction {
    /// Undo the last step.
    Undo,
    /// Show the Messages panel.
    ShowMessages,
    /// Retry the last clipboard operation.
    RetryClipboard,
    /// Reload the variables from the symbols file.
    ReloadSymbols,
    /// Run the checks and show their findings.
    ShowChecks,
    /// Add the pages of the CODESYS project the editor was started from.
    OpenCodesysPages,
}

/// A toast notification.
#[derive(Clone, Debug, PartialEq)]
pub struct Toast {
    /// Kind.
    pub kind: ToastKind,
    /// Title (12/600).
    pub title: String,
    /// One line of detail.
    pub body: String,
    /// Optional action button.
    pub action: Option<(String, ToastAction)>,
    /// Creation time (egui time, seconds); `None` until first shown.
    pub shown_at: Option<f64>,
    /// Unique id.
    pub id: u64,
}

impl Toast {
    /// Lifetime in seconds (`None` = stays).
    pub fn lifetime(&self) -> Option<f64> {
        match (self.kind, &self.action) {
            (ToastKind::Error, _) => None,
            (_, Some(_)) => Some(8.0),
            _ => Some(4.0),
        }
    }
}
