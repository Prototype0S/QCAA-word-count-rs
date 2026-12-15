use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BlockType {
    Paragraph,
    Heading,
    ListItem,
    TableCell,
    Footnote,
    Endnote,
    Caption,
    Drawing,
    TextBox,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SpanType {
    Word,
    Abbreviation,
    Number,
    Unit,
    Symbol,
    Equation,
    Calculation,
    Citation,
    Quotation,
    Punctuation,
    Whitespace,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Region {
    Body,
    Title,
    TitlePage,
    Contents,
    Abstract,
    References,
    Appendix,
    VisualText,
    VisualNonText,
    Blank,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Decision {
    Count,
    Exclude,
    Flag,
    Undecided,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    Auto,
    Manual,
    Default,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DecisionRecord {
    pub decision: Decision,
    pub rule_id: Option<String>,
    pub confidence: Option<f32>,
    /// Most auto-classification reasons are static text; keeping them
    /// borrowed avoids one heap allocation per span on large documents.
    pub reason: Option<Cow<'static, str>>,
    pub source: Source,
}

impl Default for DecisionRecord {
    fn default() -> Self {
        Self {
            decision: Decision::Undecided,
            rule_id: None,
            confidence: None,
            reason: None,
            source: Source::Auto,
        }
    }
}

impl DecisionRecord {
    pub fn new(
        decision: Decision,
        rule_id: impl Into<String>,
        confidence: f32,
        reason: impl Into<String>,
        source: Source,
    ) -> Self {
        Self {
            decision,
            rule_id: Some(rule_id.into()),
            confidence: Some(confidence),
            reason: Some(Cow::Owned(reason.into())),
            source,
        }
    }

    pub fn is_resolved(&self) -> bool {
        matches!(self.decision, Decision::Count | Decision::Exclude)
    }

    pub fn needs_review(&self) -> bool {
        matches!(self.decision, Decision::Flag | Decision::Undecided)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TableClass {
    Information,
    Calculation,
    RawData,
    Ambiguous,
}

impl TableClass {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Information => "information",
            Self::Calculation => "calculation",
            Self::RawData => "raw_data",
            Self::Ambiguous => "ambiguous",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TableAnswer {
    CountAll,
    ExcludeAll,
    HeadersOnly,
}

impl TableAnswer {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::CountAll => "count_all",
            Self::ExcludeAll => "exclude_all",
            Self::HeadersOnly => "headers_only",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NoteKind {
    Footnote,
    Endnote,
}

impl NoteKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Footnote => "footnote",
            Self::Endnote => "endnote",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NoteSuggestion {
    Bibliographic,
    Commentary,
    Ambiguous,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Span {
    pub text: String,
    pub block_index: u32,
    /// Character offset (not bytes), matching Python.
    pub char_start: u32,
    pub char_end: u32,
    pub span_type: SpanType,
    /// Immutable auto-classification. User choices live in `Decisions`.
    pub base: DecisionRecord,
    #[serde(default)]
    pub tags: BTreeSet<String>,
}

impl Span {
    pub fn id(&self) -> String {
        format!("{}:{}", self.block_index, self.char_start)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Block {
    pub block_type: BlockType,
    pub spans: Vec<Span>,
    pub region: Region,
    pub region_record: DecisionRecord,
    pub block_index: u32,
    pub style_name: Option<String>,
    pub math_object_count: u32,
    pub raw_text: String,
    pub is_visual: bool,
}

impl Block {
    pub fn text(&self) -> &str {
        &self.raw_text
    }

    pub fn is_empty(&self) -> bool {
        self.raw_text.trim().is_empty() && self.math_object_count == 0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Evidence {
    pub cells: u32,
    pub prose: f32,
    pub numeric: f32,
    pub operators: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Table {
    pub rows: Vec<Vec<Block>>,
    pub table_index: usize,
    pub block_index: u32,
    pub region: Region,
    pub suggestion: TableClass,
    pub suggestion_confidence: f32,
    pub evidence: Option<Evidence>,
    pub answer: Option<TableAnswer>,
    pub answer_record: DecisionRecord,
    pub header_row_index: usize,
}

impl Table {
    pub fn iter_cells(&self) -> impl Iterator<Item = &Block> {
        self.rows.iter().flatten()
    }

    pub fn iter_cells_mut(&mut self) -> impl Iterator<Item = &mut Block> {
        self.rows.iter_mut().flatten()
    }

    pub fn token_count(&self) -> usize {
        self.iter_cells().map(|c| c.spans.len()).sum()
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Citation {
    pub text: String,
    pub occurrences: u32,
    pub source: Source,
    pub pattern_name: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Footnote {
    pub footnote_id: String,
    pub text: String,
    pub kind: NoteKind,
    pub suggestion: NoteSuggestion,
    pub suggestion_confidence: f32,
}

impl Footnote {
    pub fn uid(&self) -> String {
        format!("{}:{}", self.kind.as_str(), self.footnote_id)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct Document {
    pub filename: Option<String>,
    pub blocks: Vec<Block>,
    pub tables: Vec<Table>,
    pub citations: Vec<Citation>,
    pub footnotes: Vec<Footnote>,
    /// Block indices of text boxes (they are already in `blocks`).
    pub text_boxes: Vec<u32>,
    pub drawings: u32,
    pub drawings_with_text: u32,
    pub notices: Vec<String>,
    #[serde(default)]
    pub title_page_promoted: bool,
}

/// A user or default choice. `source` survives into exports.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChoiceRecord {
    pub decision: Decision,
    pub rule_id: Option<String>,
    pub reason: Option<String>,
    pub source: Source,
}

impl ChoiceRecord {
    pub fn manual(decision: Decision, rule: &str, reason: &str) -> Self {
        Self {
            decision,
            rule_id: Some(rule.to_string()),
            reason: Some(reason.to_string()),
            source: Source::Manual,
        }
    }

    pub fn as_record(&self) -> DecisionRecord {
        DecisionRecord {
            decision: self.decision,
            rule_id: self.rule_id.clone(),
            confidence: Some(1.0),
            reason: self.reason.clone().map(Cow::Owned),
            source: self.source,
        }
    }
}

/// Complete decision set. This is the IPC contract: `apply` never takes deltas.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Decisions {
    /// span id `block_index:char_start` -> choice
    #[serde(default)]
    pub spans: BTreeMap<String, ChoiceRecord>,
    /// table index -> answer
    #[serde(default)]
    pub tables: BTreeMap<String, TableAnswer>,
    /// block index -> choice
    #[serde(default)]
    pub blocks: BTreeMap<String, ChoiceRecord>,
    /// footnote uid `kind:id` -> choice
    #[serde(default)]
    pub notes: BTreeMap<String, ChoiceRecord>,
    /// citation texts the user says should count (lowercased)
    #[serde(default)]
    pub citations_counted: BTreeSet<String>,
}

impl Decisions {
    /// True when nothing was saved: no block, table, span, note or citation
    /// choice. A valid but empty sidecar carries no user intent, so the app
    /// can fall back to its defaults instead of showing a bare suggestion total.
    pub fn is_empty(&self) -> bool {
        self.spans.is_empty()
            && self.tables.is_empty()
            && self.blocks.is_empty()
            && self.notes.is_empty()
            && self.citations_counted.is_empty()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ParseOptions {
    /// python-docx resolves style names through its own style object.
    /// Following `w:basedOn` is a known behaviour change, so it is off in
    /// parity mode and on in the app.
    pub resolve_style_names: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CountResult {
    pub total: u32,
    pub buckets: BTreeMap<String, u32>,
    pub bucket_samples: BTreeMap<String, Vec<String>>,
    pub tables: Vec<TableSummary>,
    pub citations: CitationSummary,
    pub footnotes: FootnoteSummary,
    pub math_objects: u32,
    pub unresolved_spans: u32,
    pub unresolved_footnotes: u32,
    pub stated_count: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TableSummary {
    pub index: usize,
    pub suggestion: String,
    pub confidence: Option<f32>,
    pub evidence: Option<Evidence>,
    pub answer: String,
    pub counted: u32,
    pub excluded: u32,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct CitationSummary {
    pub auto: u32,
    pub auto_words: u32,
    pub manual: u32,
    pub manual_words: u32,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct FootnoteSummary {
    pub counted: u32,
    pub counted_words: u32,
    pub excluded: u32,
    pub excluded_words: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SectionCount {
    pub heading: String,
    pub words: u32,
    pub tables: u32,
}
