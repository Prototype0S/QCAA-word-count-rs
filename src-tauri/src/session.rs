//! Desktop session: one open document, its decision overlay, and undo.
//!
//! Everything here is thin. Parsing, classification and counting belong to
//! `qcaa_core`; this module only holds state, validates commands and turns
//! the result into a [`DocumentView`].

use crate::view::{document_view_from_detail, DocumentView};
use qcaa_core::citations::citation_ranges;
use qcaa_core::model::{
    ChoiceRecord, Decision, Decisions, Document, ParseOptions, Source, TableAnswer, TableClass,
};
use qcaa_core::pipeline;
use qcaa_core::state::{default_save_path, load_decisions, save_decisions, LoadStats};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use tauri::State;

const UNDO_DEPTH: usize = 200;

pub struct Session {
    pub path: PathBuf,
    pub document: Document,
    pub decisions: Decisions,
    /// Citation locations, fixed for the life of the session: they depend on
    /// `document.citations`, which only changes while opening. Rebuilding them
    /// per edit used to recompile a regex per citation three times per click.
    pub ranges: std::collections::BTreeMap<u32, Vec<qcaa_core::citations::CitationRange>>,
    pub undo: Vec<Decisions>,
    pub redo: Vec<Decisions>,
    pub dirty: bool,
}

#[derive(Default)]
pub struct AppState(pub Mutex<Option<Session>>);

impl Session {
    pub fn open(path: &Path, load_saved: bool) -> qcaa_core::Result<(Self, LoadStats)> {
        let mut document = pipeline::prepare(path, ParseOptions::default())?;
        let (mut decisions, stats) = if load_saved {
            load_decisions(&mut document, path, None)?
        } else {
            (pipeline::default_decisions(&document), LoadStats::default())
        };
        // No sidecar, an unreadable one, or one that saved no choices means a
        // fresh review: start from the app defaults so tables and captions are
        // counted. An intentionally empty choice set is not a state the UI can
        // produce; "Reset to defaults" saves the defaults themselves.
        if !stats.loaded || decisions.is_empty() {
            decisions = pipeline::default_decisions(&document);
        }
        let ranges = citation_ranges(&document);
        Ok((
            Self {
                path: path.to_path_buf(),
                document,
                decisions,
                ranges,
                undo: Vec::new(),
                redo: Vec::new(),
                dirty: false,
            },
            stats,
        ))
    }

    pub fn view(&self) -> DocumentView {
        let detail =
            pipeline::apply_detailed_with_ranges(&self.document, &self.decisions, &self.ranges);
        document_view_from_detail(
            &self.path,
            &self.document,
            &self.decisions,
            &detail,
            self.dirty,
            &self.ranges,
        )
    }

    /// Apply an edit and record it for undo. A no-op edit records nothing, so
    /// clicking the decision a span already has does not fill the stack.
    pub fn apply<F>(&mut self, apply_edit: F) -> Result<DocumentView, String>
    where
        F: FnOnce(&mut Session) -> Result<(), String>,
    {
        self.record(apply_edit)?;
        Ok(self.view())
    }

    /// Record an edit for undo and report whether it changed anything.
    pub fn record<F>(&mut self, apply_edit: F) -> Result<bool, String>
    where
        F: FnOnce(&mut Session) -> Result<(), String>,
    {
        let before = self.decisions.clone();
        apply_edit(self)?;
        if self.decisions != before {
            self.undo.push(before);
            if self.undo.len() > UNDO_DEPTH {
                self.undo.remove(0);
            }
            self.redo.clear();
            self.dirty = true;
            Ok(true)
        } else {
            Ok(false)
        }
    }

    pub fn undo(&mut self) -> DocumentView {
        if let Some(previous) = self.undo.pop() {
            self.redo.push(self.decisions.clone());
            self.decisions = previous;
            self.dirty = true;
        }
        self.view()
    }

    pub fn redo(&mut self) -> DocumentView {
        if let Some(next) = self.redo.pop() {
            self.undo.push(self.decisions.clone());
            self.decisions = next;
            self.dirty = true;
        }
        self.view()
    }

    pub fn save(&mut self, path: Option<&Path>) -> Result<PathBuf, String> {
        let result = pipeline::apply_with_ranges(&self.document, &self.decisions, &self.ranges);
        let written = save_decisions(
            &self.path,
            &self.document,
            &self.decisions,
            result.total,
            path,
        )
        .map_err(err)?;
        self.dirty = false;
        Ok(written)
    }
}

fn err(error: qcaa_core::CoreError) -> String {
    error.to_string()
}

/// Run `edit` against the open session and return the refreshed view.
fn edit<F>(state: &State<'_, AppState>, apply_edit: F) -> Result<DocumentView, String>
where
    F: FnOnce(&mut Session) -> Result<(), String>,
{
    let mut guard = state.0.lock().map_err(|_| "session lock poisoned")?;
    let session = guard.as_mut().ok_or("no document is open")?;
    session.apply(apply_edit)
}

fn choice(decision: &str, rule: &str, reason: &str) -> Result<ChoiceRecord, String> {
    let decision = match decision {
        "count" => Decision::Count,
        "exclude" => Decision::Exclude,
        "flag" => Decision::Flag,
        other => return Err(format!("unknown decision: {other}")),
    };
    Ok(ChoiceRecord {
        decision,
        rule_id: Some(rule.to_string()),
        reason: Some(reason.to_string()),
        source: Source::Manual,
    })
}

#[tauri::command]
pub fn open_document(
    state: State<'_, AppState>,
    path: String,
    load_saved: Option<bool>,
) -> Result<DocumentView, String> {
    let path = PathBuf::from(path);
    let (session, _stats) = Session::open(&path, load_saved.unwrap_or(true)).map_err(err)?;
    let view = session.view();
    *state.0.lock().map_err(|_| "session lock poisoned")? = Some(session);
    Ok(view)
}

#[tauri::command]
pub fn close_document(state: State<'_, AppState>) -> Result<(), String> {
    // Dropping the session frees the parsed document, its decision overlay
    // and the undo stack; the launch page then costs only the webview.
    *state.0.lock().map_err(|_| "session lock poisoned")? = None;
    Ok(())
}

#[derive(serde::Serialize)]
pub struct SpanUpdate {
    counts: crate::view::CountView,
    span: crate::view::SpanView,
    target: crate::view::UpdateTarget,
    dirty: bool,
}

#[tauri::command]
pub fn set_span(
    state: State<'_, AppState>,
    id: String,
    decision: Option<String>,
) -> Result<SpanUpdate, String> {
    let mut guard = state.0.lock().map_err(|_| "session lock poisoned")?;
    let session = guard.as_mut().ok_or("no document is open")?;
    session.record(|session| {
        match decision {
            None => {
                session.decisions.spans.remove(&id);
            }
            Some(decision) => {
                session.decisions.spans.insert(
                    id.clone(),
                    choice(
                        &decision,
                        "I-USER-OVERRIDE",
                        "Manual per-word override in the review screen",
                    )?,
                );
            }
        }
        Ok(())
    })?;
    let detail = pipeline::apply_detailed_with_ranges(
        &session.document,
        &session.decisions,
        &session.ranges,
    );
    let counts = crate::view::counts_from_detail(&session.document, &detail);
    let (span, target) =
        crate::view::span_update(&session.document, &session.decisions, &session.ranges, &id)
            .ok_or("the changed word is no longer in the document")?;
    Ok(SpanUpdate {
        counts,
        span,
        target,
        dirty: session.dirty,
    })
}

#[tauri::command]
pub fn set_block(
    state: State<'_, AppState>,
    index: u32,
    decision: Option<String>,
) -> Result<DocumentView, String> {
    edit(&state, |session| {
        match decision {
            None => {
                session.decisions.blocks.remove(&index.to_string());
            }
            Some(decision) => {
                let record = choice(
                    &decision,
                    "MANUAL",
                    "Manual block decision in the review screen",
                )?;
                session.decisions.blocks.insert(index.to_string(), record);
            }
        }
        Ok(())
    })
}

#[tauri::command]
pub fn set_table(
    state: State<'_, AppState>,
    index: usize,
    answer: Option<String>,
) -> Result<DocumentView, String> {
    edit(&state, |session| {
        match answer {
            None => {
                session.decisions.tables.remove(&index.to_string());
            }
            Some(answer) => {
                let answer = match answer.as_str() {
                    "count_all" => TableAnswer::CountAll,
                    "exclude_all" => TableAnswer::ExcludeAll,
                    "headers_only" => TableAnswer::HeadersOnly,
                    other => return Err(format!("unknown table answer: {other}")),
                };
                session.decisions.tables.insert(index.to_string(), answer);
            }
        }
        Ok(())
    })
}

#[tauri::command]
pub fn set_note(
    state: State<'_, AppState>,
    uid: String,
    decision: String,
) -> Result<DocumentView, String> {
    edit(&state, |session| {
        let record = choice(
            &decision,
            "F-MANUAL",
            "Manual footnote decision in the review screen",
        )?;
        session.decisions.notes.insert(uid, record);
        Ok(())
    })
}

#[tauri::command]
pub fn set_citation(
    state: State<'_, AppState>,
    text: String,
    counted: bool,
) -> Result<DocumentView, String> {
    edit(&state, |session| {
        let key = text.to_lowercase();
        if counted {
            session.decisions.citations_counted.insert(key);
        } else {
            session.decisions.citations_counted.remove(&key);
        }
        Ok(())
    })
}

#[tauri::command]
pub fn set_captions(state: State<'_, AppState>, counted: bool) -> Result<DocumentView, String> {
    edit(&state, |session| {
        let caption_blocks: Vec<u32> = session
            .document
            .blocks
            .iter()
            .filter(|block| block.region_record.rule_id.as_deref() == Some("R-CAPTION"))
            .map(|block| block.block_index)
            .collect();
        let (decision, reason) = if counted {
            ("count", "Captions counted for a maximum total")
        } else {
            ("exclude", "Captions excluded as visual elements")
        };
        for index in caption_blocks {
            let record = choice(decision, "R-CAPTION", reason)?;
            session.decisions.blocks.insert(index.to_string(), record);
        }
        Ok(())
    })
}

#[tauri::command]
pub fn set_data_tables(state: State<'_, AppState>, counted: bool) -> Result<DocumentView, String> {
    edit(&state, |session| {
        let answer = if counted {
            TableAnswer::CountAll
        } else {
            TableAnswer::ExcludeAll
        };
        let data_tables: Vec<usize> = session
            .document
            .tables
            .iter()
            .filter(|table| {
                matches!(
                    table.suggestion,
                    TableClass::RawData | TableClass::Calculation
                )
            })
            .map(|table| table.table_index)
            .collect();
        for index in data_tables {
            session.decisions.tables.insert(index.to_string(), answer);
        }
        Ok(())
    })
}

#[tauri::command]
pub fn use_suggestions(state: State<'_, AppState>) -> Result<DocumentView, String> {
    edit(&state, |session| {
        session.decisions = pipeline::default_decisions(&session.document);
        Ok(())
    })
}

#[tauri::command]
pub fn undo(state: State<'_, AppState>) -> Result<DocumentView, String> {
    let mut guard = state.0.lock().map_err(|_| "session lock poisoned")?;
    let session = guard.as_mut().ok_or("no document is open")?;
    Ok(session.undo())
}

#[tauri::command]
pub fn redo(state: State<'_, AppState>) -> Result<DocumentView, String> {
    let mut guard = state.0.lock().map_err(|_| "session lock poisoned")?;
    let session = guard.as_mut().ok_or("no document is open")?;
    Ok(session.redo())
}

#[derive(serde::Serialize)]
pub struct FileEntry {
    name: String,
    path: String,
    is_dir: bool,
}

#[derive(serde::Serialize)]
pub struct DirListing {
    path: String,
    parent: Option<String>,
    entries: Vec<FileEntry>,
}

fn display_path(path: &Path) -> String {
    let text = path.display().to_string();
    text.strip_prefix(r"\\?\")
        .map(str::to_string)
        .unwrap_or(text)
}

/// In-app folder browser. Native dialogs were unreliable across machines and
/// left the Open button doing nothing; listing a directory and rendering it in
/// the window cannot fail that way.
#[tauri::command]
pub fn list_directory(app: tauri::AppHandle, path: Option<String>) -> Result<DirListing, String> {
    use tauri::Manager;

    let start = match path {
        Some(path) => PathBuf::from(path),
        None => app
            .path()
            .document_dir()
            .or_else(|_| app.path().home_dir())
            .map_err(|error| format!("cannot find a start folder: {error}"))?,
    };
    let start = start.canonicalize().unwrap_or_else(|_| start.to_path_buf());

    let mut entries = Vec::new();
    let read = std::fs::read_dir(&start)
        .map_err(|error| format!("cannot read {}: {error}", start.display()))?;
    for entry in read.flatten() {
        let file_name = entry.file_name().to_string_lossy().into_owned();
        if file_name.starts_with('.') {
            continue;
        }
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        let is_dir = kind.is_dir();
        if !is_dir {
            let lower = file_name.to_lowercase();
            if !lower.ends_with(".docx") {
                continue;
            }
        }
        entries.push(FileEntry {
            name: file_name,
            path: display_path(&entry.path()),
            is_dir,
        });
    }
    entries.sort_by(|a, b| {
        b.is_dir
            .cmp(&a.is_dir)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });

    Ok(DirListing {
        path: display_path(&start),
        parent: start
            .parent()
            .filter(|parent| parent.parent().is_some())
            .map(display_path),
        entries,
    })
}

#[derive(serde::Serialize)]
pub struct DownloadEntry {
    name: String,
    path: String,
    bytes: u64,
    modified_ms: u64,
}

fn modified_ms(metadata: &std::fs::Metadata) -> u64 {
    metadata
        .modified()
        .ok()
        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or(0)
}

/// `.docx` files waiting in Downloads, newest first. This is where reports
/// are usually left, so the launch page shows them without a dialog.
#[tauri::command]
pub fn list_downloads(app: tauri::AppHandle) -> Result<Vec<DownloadEntry>, String> {
    use tauri::Manager;

    let dir = app
        .path()
        .download_dir()
        .or_else(|_| app.path().home_dir().map(|home| home.join("Downloads")))
        .map_err(|error| format!("cannot find the Downloads folder: {error}"))?;
    let read = std::fs::read_dir(&dir)
        .map_err(|error| format!("cannot read {}: {error}", dir.display()))?;
    let mut entries = Vec::new();
    for entry in read.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        // Word's ~$ lock files are not documents.
        if name.starts_with("~$") || !name.to_lowercase().ends_with(".docx") {
            continue;
        }
        let Ok(metadata) = entry.metadata() else {
            continue;
        };
        if !metadata.is_file() {
            continue;
        }
        entries.push(DownloadEntry {
            name,
            path: display_path(&entry.path()),
            bytes: metadata.len(),
            modified_ms: modified_ms(&metadata),
        });
    }
    entries.sort_by(|a, b| {
        b.modified_ms
            .cmp(&a.modified_ms)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    Ok(entries)
}

#[tauri::command]
pub fn save_state(state: State<'_, AppState>, path: Option<String>) -> Result<String, String> {
    let mut guard = state.0.lock().map_err(|_| "session lock poisoned")?;
    let session = guard.as_mut().ok_or("no document is open")?;
    let target = path.map(PathBuf::from);
    let written = session.save(target.as_deref())?;
    Ok(written.display().to_string())
}

#[tauri::command]
pub fn export_report(state: State<'_, AppState>, path: Option<String>) -> Result<String, String> {
    let guard = state.0.lock().map_err(|_| "session lock poisoned")?;
    let session = guard.as_ref().ok_or("no document is open")?;
    let result =
        pipeline::apply_with_ranges(&session.document, &session.decisions, &session.ranges);
    let html = qcaa_report::render_html(qcaa_report::Audit {
        document: &session.document,
        decisions: &session.decisions,
        result: &result,
    });
    let target = path
        .map(PathBuf::from)
        .unwrap_or_else(|| default_save_path(&session.path).with_extension("html"));
    std::fs::write(&target, html).map_err(|error| format!("cannot write report: {error}"))?;
    Ok(target.display().to_string())
}

/// Writes the audit trail next to the document, in both formats, and returns
/// the paths written. No dialog: a button that always produces a file is
/// better than one that can silently do nothing.
#[tauri::command]
pub fn export_decisions(
    state: State<'_, AppState>,
    path: Option<String>,
) -> Result<Vec<String>, String> {
    let guard = state.0.lock().map_err(|_| "session lock poisoned")?;
    let session = guard.as_ref().ok_or("no document is open")?;
    let result =
        pipeline::apply_with_ranges(&session.document, &session.decisions, &session.ranges);

    let base = match path {
        Some(path) => PathBuf::from(path),
        None => default_save_path(&session.path).with_file_name(format!(
            "{}_qcaa_decision_log",
            session
                .path
                .file_stem()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_else(|| "report".into())
        )),
    };
    let json_path = base.with_extension("json");
    let csv_path = base.with_extension("csv");

    let json = qcaa_export::decisions_json(&session.document, &session.decisions, &result);
    let csv = qcaa_export::decisions_csv(&session.document, &session.decisions, &result);
    std::fs::write(&json_path, json).map_err(|error| format!("cannot write log: {error}"))?;
    std::fs::write(&csv_path, csv).map_err(|error| format!("cannot write log: {error}"))?;

    Ok(vec![
        json_path.display().to_string(),
        csv_path.display().to_string(),
    ])
}
