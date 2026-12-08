//! `.docx` -> `Document`. Body order preserved, text rules identical to
//! Python `helpers._extract_text_from_element` and `_cell_parts`.
//!
//! Uses a read-only XML tree (`roxmltree`) rather than a streaming state
//! machine: documents are small, and the traversal order is the spec.

use crate::{
    classify::is_numeric_token,
    model::{Block, BlockType, Document, NoteKind, ParseOptions, Table, TableAnswer, TableClass},
    text::{make_spans, tokenize},
    CoreError, Result, MAX_DOCX_BYTES, MAX_UNCOMPRESSED_BYTES, MAX_ZIP_ENTRIES,
};
use regex::Regex;
use roxmltree::{Document as XmlDoc, Node};
use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::Read;
use std::path::Path;
use std::sync::OnceLock;

type XmlResult<T> = std::result::Result<T, CoreError>;

fn heading_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^Heading (\d+)$").unwrap())
}

pub fn heading_level_from_style(style: Option<&str>) -> Option<u32> {
    heading_re()
        .captures(style.unwrap_or(""))
        .and_then(|c| c.get(1))
        .and_then(|m| m.as_str().parse().ok())
}

fn name<'a>(node: Node<'a, 'a>) -> &'a str {
    node.tag_name().name()
}

fn attr<'a>(node: Node<'a, 'a>, key: &str) -> Option<&'a str> {
    node.attributes()
        .find(|a| a.name() == key)
        .map(|a| a.value())
}

fn child<'a>(node: Node<'a, 'a>, tag: &str) -> Option<Node<'a, 'a>> {
    node.children().find(|n| n.is_element() && name(*n) == tag)
}

fn inside(node: Node<'_, '_>, tag: &str) -> bool {
    node.ancestors()
        .skip(1)
        .any(|n| n.is_element() && name(n) == tag)
}

fn is_math(node: Node<'_, '_>) -> bool {
    matches!(name(node), "oMath" | "oMathPara")
}

fn count_math(node: Node<'_, '_>) -> u32 {
    node.descendants()
        .filter(|n| n.is_element() && is_math(*n))
        .count() as u32
}

/// Python `_extract_text_from_element`.
fn extract_text(node: Node<'_, '_>, skip_text_boxes: bool) -> (String, u32) {
    let mut parts = String::new();
    let mut dropped = false;
    fn walk(node: Node<'_, '_>, skip_text_boxes: bool, parts: &mut String, dropped: &mut bool) {
        for n in node.children().filter(|n| n.is_element()) {
            let tag = name(n);
            if skip_text_boxes && tag == "txbxContent" {
                continue;
            }
            if is_math(n) {
                *dropped = true;
                continue;
            }
            match tag {
                "t" => {
                    let text = n.text().unwrap_or("");
                    if !text.is_empty() {
                        if *dropped
                            && !parts.is_empty()
                            && !parts.ends_with(char::is_whitespace)
                            && !text.starts_with(char::is_whitespace)
                        {
                            parts.push(' ');
                        }
                        *dropped = false;
                    }
                    parts.push_str(text);
                }
                "tab" => {
                    parts.push('\t');
                    *dropped = false;
                }
                "br" | "cr" => {
                    parts.push('\n');
                    *dropped = false;
                }
                "drawing" => {
                    *dropped = true;
                }
                _ => walk(n, skip_text_boxes, parts, dropped),
            }
        }
    }
    walk(node, skip_text_boxes, &mut parts, &mut dropped);
    (parts, count_math(node))
}

pub fn paragraph_text(node: Node<'_, '_>) -> (String, u32) {
    extract_text(node, true)
}

/// Python `paragraph_text_boxes`: one entry per `w:txbxContent`, minus the
/// `mc:Fallback` duplicate Word always writes.
pub fn paragraph_text_boxes(node: Node<'_, '_>) -> Vec<(String, u32)> {
    let mut out = Vec::new();
    for n in node.descendants() {
        if !n.is_element() || name(n) != "txbxContent" || inside(n, "Fallback") {
            continue;
        }
        let (text, math) = extract_text(n, false);
        if !text.trim().is_empty() || math > 0 {
            out.push((text, math));
        }
    }
    out
}

fn paragraph_is_list_item(node: Node<'_, '_>) -> bool {
    child(node, "pPr").and_then(|p| child(p, "numPr")).is_some()
}

fn paragraph_style_id(node: Node<'_, '_>) -> Option<String> {
    child(node, "pPr")
        .and_then(|p| child(p, "pStyle"))
        .and_then(|s| attr(s, "val"))
        .map(str::to_string)
}

/// Python `_cell_parts`: paragraphs and nested tables in order.
fn cell_parts(node: Node<'_, '_>, depth: u32) -> Vec<(String, u32)> {
    if depth > 6 {
        return Vec::new();
    }
    let mut out = Vec::new();
    for child_node in node.children().filter(|n| n.is_element()) {
        match name(child_node) {
            "p" => {
                out.push(paragraph_text(child_node));
                out.extend(paragraph_text_boxes(child_node));
            }
            "tbl" => {
                let mut seen: HashSet<roxmltree::NodeId> = HashSet::new();
                for tr in child_node
                    .children()
                    .filter(|n| n.is_element() && name(*n) == "tr")
                {
                    for tc in tr.children().filter(|n| n.is_element() && name(*n) == "tc") {
                        if !seen.insert(tc.id()) {
                            continue;
                        }
                        out.extend(cell_parts(tc, depth + 1));
                    }
                }
            }
            "sdt" | "sdtContent" | "customXml" => {
                out.extend(cell_parts(child_node, depth));
            }
            _ => {}
        }
    }
    out
}

fn cell_text(node: Node<'_, '_>) -> (String, u32) {
    let mut parts = Vec::new();
    let mut math = 0;
    for (text, m) in cell_parts(node, 0) {
        math += m;
        if !text.is_empty() {
            parts.push(text);
        }
    }
    (parts.join("\n"), math)
}

struct Parser {
    styles: HashMap<String, String>,
    opts: ParseOptions,
    document: Document,
    block_index: u32,
    table_index: usize,
}

impl Parser {
    fn style_name(&self, node: Node<'_, '_>) -> Option<String> {
        let id = paragraph_style_id(node)?;
        let direct = self.styles.get(&id).cloned().unwrap_or_else(|| id.clone());
        if !self.opts.resolve_style_names {
            return Some(direct);
        }
        Some(direct)
    }

    fn push_paragraph(&mut self, node: Node<'_, '_>) {
        let (text, math) = paragraph_text(node);
        if !text.trim().is_empty() || math > 0 {
            let style = self.style_name(node);
            let block_type = if heading_level_from_style(style.as_deref()).is_some() {
                BlockType::Heading
            } else if paragraph_is_list_item(node) {
                BlockType::ListItem
            } else {
                BlockType::Paragraph
            };
            let spans = make_spans(&text, self.block_index);
            self.document.blocks.push(Block {
                block_type,
                spans,
                region: crate::model::Region::Unknown,
                region_record: Default::default(),
                block_index: self.block_index,
                style_name: style,
                math_object_count: math,
                raw_text: text,
                is_visual: false,
            });
            self.block_index += 1;
        }

        for (box_text, box_math) in paragraph_text_boxes(node) {
            let spans = make_spans(&box_text, self.block_index);
            let index = self.block_index;
            self.document.blocks.push(Block {
                block_type: BlockType::TextBox,
                spans,
                region: crate::model::Region::Unknown,
                region_record: Default::default(),
                block_index: index,
                style_name: None,
                math_object_count: box_math,
                raw_text: box_text,
                is_visual: false,
            });
            self.document.text_boxes.push(index);
            self.block_index += 1;
        }
    }

    fn push_table(&mut self, node: Node<'_, '_>) {
        let table = self.read_table(node);
        self.document.tables.push(table);
        self.table_index += 1;
    }

    fn read_table(&self, node: Node<'_, '_>) -> Table {
        let base = 100_000 + (self.table_index as u32) * 1_000_000;
        let mut rows: Vec<Vec<Block>> = Vec::new();
        let mut active_merge: HashMap<usize, bool> = HashMap::new();
        let mut header_row = 0;

        for (r, tr) in node
            .children()
            .filter(|n| n.is_element() && name(*n) == "tr")
            .enumerate()
        {
            if child(tr, "trPr")
                .and_then(|p| child(p, "tblHeader"))
                .is_some()
            {
                header_row = r;
            }
            // Python's table.rows gives the logical grid, so a gridSpan
            // cell repeats as empty blocks. Reproduce that shape.
            let mut col = 0usize;
            let mut row: Vec<Block> = Vec::new();
            for tc in tr.children().filter(|n| n.is_element() && name(*n) == "tc") {
                let span = child(tc, "tcPr")
                    .and_then(|p| child(p, "gridSpan"))
                    .and_then(|g| attr(g, "val"))
                    .and_then(|v| v.parse::<usize>().ok())
                    .unwrap_or(1)
                    .max(1);
                let vmerge = child(tc, "tcPr").and_then(|p| child(p, "vMerge"));
                let restart = vmerge
                    .and_then(|v| attr(v, "val"))
                    .map(|v| v == "restart")
                    .unwrap_or(false);
                let continuation = vmerge.is_some() && !restart;
                let skip = continuation && *active_merge.get(&col).unwrap_or(&false);

                let (text, math) = if skip {
                    (String::new(), 0)
                } else {
                    cell_text(tc)
                };

                for offset in 0..span {
                    let index = base + (r as u32) * 1000 + (col + offset) as u32;
                    let cell_text = if offset == 0 {
                        text.clone()
                    } else {
                        String::new()
                    };
                    row.push(Block {
                        block_type: BlockType::TableCell,
                        spans: make_spans(&cell_text, index),
                        region: crate::model::Region::Unknown,
                        region_record: Default::default(),
                        block_index: index,
                        style_name: None,
                        math_object_count: if offset == 0 { math } else { 0 },
                        raw_text: cell_text,
                        is_visual: false,
                    });
                }

                if restart {
                    for offset in 0..span {
                        active_merge.insert(col + offset, true);
                    }
                } else if !continuation {
                    for offset in 0..span {
                        active_merge.insert(col + offset, false);
                    }
                }
                col += span;
            }
            rows.push(row);
        }

        Table {
            rows,
            table_index: self.table_index,
            block_index: self.block_index,
            region: crate::model::Region::Body,
            suggestion: TableClass::Ambiguous,
            suggestion_confidence: 0.0,
            evidence: None,
            answer: None,
            answer_record: Default::default(),
            header_row_index: header_row,
        }
    }

    fn walk(&mut self, node: Node<'_, '_>) {
        for child_node in node.children().filter(|n| n.is_element()) {
            match name(child_node) {
                "p" => self.push_paragraph(child_node),
                "tbl" => self.push_table(child_node),
                "sdt" | "sdtContent" | "customXml" => self.walk(child_node),
                _ => {}
            }
        }
    }
}

fn read_part(archive: &mut zip::ZipArchive<File>, part: &str) -> XmlResult<Option<String>> {
    match archive.by_name(part) {
        Ok(mut entry) => {
            let mut text = String::new();
            entry
                .read_to_string(&mut text)
                .map_err(|e| CoreError::Invalid(format!("cannot read {part}: {e}")))?;
            Ok(Some(text))
        }
        Err(zip::result::ZipError::FileNotFound) => Ok(None),
        Err(e) => Err(CoreError::Invalid(format!("cannot read {part}: {e}"))),
    }
}

fn parse_xml<'a>(text: &'a str, part: &str) -> XmlResult<XmlDoc<'a>> {
    XmlDoc::parse(text).map_err(|e| CoreError::Xml {
        part: part.to_string(),
        detail: e.to_string(),
    })
}

fn canonical_style_name(name: &str) -> String {
    // python-docx's BabelFish exposes built-in styles by their UI name
    // ("Heading 1"); styles.xml stores "heading 1". Match the reference.
    let lower = name.to_lowercase();
    if let Some(rest) = lower.strip_prefix("heading ") {
        if rest.chars().all(|c| c.is_ascii_digit()) && !rest.is_empty() {
            return format!("Heading {rest}");
        }
    }
    name.to_string()
}

fn style_map(xml: &str, resolve: bool) -> HashMap<String, String> {
    let Ok(doc) = XmlDoc::parse(xml) else {
        return HashMap::new();
    };
    let mut direct = HashMap::new();
    let mut based_on = HashMap::new();
    for style in doc
        .descendants()
        .filter(|n| n.is_element() && name(*n) == "style")
    {
        let Some(id) = attr(style, "styleId") else {
            continue;
        };
        let name = child(style, "name")
            .and_then(|n| attr(n, "val"))
            .map(canonical_style_name);
        if let Some(name) = name {
            direct.insert(id.to_string(), name);
        }
        if let Some(base) = child(style, "basedOn").and_then(|n| attr(n, "val")) {
            based_on.insert(id.to_string(), base.to_string());
        }
    }
    if resolve {
        for (id, base) in &based_on {
            if !direct.contains_key(id) {
                if let Some(name) = direct.get(base) {
                    direct.insert(id.clone(), name.clone());
                }
            }
        }
    }
    direct
}

fn container_word_count(xml: &str) -> u32 {
    let Ok(doc) = XmlDoc::parse(xml) else {
        return 0;
    };
    doc.descendants()
        .filter(|n| n.is_element() && name(*n) == "p")
        .map(|p| paragraph_text(p).0.split_whitespace().count() as u32)
        .sum()
}

/// Read a `.docx` into the analysis-ready document. Classification of
/// spans happens in `pipeline::prepare`, not here.
/// Largest grid that fits the synthetic cell index: `base + row*1000 + col`.
/// Beyond this the ids of one table run into the next table's range, which
/// would silently restore the wrong decisions, so the document is refused
/// rather than merged.
pub const MAX_TABLE_ROWS: usize = 1000;
pub const MAX_TABLE_COLS: usize = 1000;
/// Element nesting the parser will read. `roxmltree` and the text walk are
/// both recursive, so a pathologically deep document would overflow the
/// stack; Word's own nesting is nowhere near this.
pub const MAX_XML_DEPTH: usize = 200;

/// Cheap nesting scan on the raw XML, before it is parsed. Returns the depth
/// that broke the limit, if any. Only well-formed markup is counted; anything
/// stranger fails at parse time anyway.
fn raw_depth_exceeded(xml: &str, limit: usize) -> Option<usize> {
    let bytes = xml.as_bytes();
    let mut depth = 0usize;
    let mut index = 0usize;
    while index < bytes.len() {
        if bytes[index] != b'<' {
            index += 1;
            continue;
        }
        match bytes.get(index + 1) {
            Some(b'?') => {
                index = match xml[index..].find("?>") {
                    Some(offset) => index + offset + 2,
                    None => bytes.len(),
                };
            }
            Some(b'!') => {
                let rest = &xml[index..];
                index = if rest.starts_with("<!--") {
                    rest.find("-->")
                        .map_or(bytes.len(), |offset| index + offset + 3)
                } else if rest.starts_with("<![CDATA[") {
                    rest.find("]]>")
                        .map_or(bytes.len(), |offset| index + offset + 3)
                } else {
                    rest.find('>')
                        .map_or(bytes.len(), |offset| index + offset + 1)
                };
            }
            Some(b'/') => {
                depth = depth.saturating_sub(1);
                index = match xml[index..].find('>') {
                    Some(offset) => index + offset + 1,
                    None => bytes.len(),
                };
            }
            _ => {
                let Some(offset) = xml[index..].find('>') else {
                    break;
                };
                let end = index + offset;
                let self_closing = end > index && bytes.get(end - 1) == Some(&b'/');
                if !self_closing {
                    depth += 1;
                    if depth > limit {
                        return Some(depth);
                    }
                }
                index = end + 1;
            }
        }
    }
    None
}

fn validate_depth(xml: &str, path: &Path) -> Result<()> {
    if let Some(depth) = raw_depth_exceeded(xml, MAX_XML_DEPTH) {
        return Err(CoreError::Invalid(format!(
            "{}: XML nesting exceeds {MAX_XML_DEPTH} levels (found {depth})",
            path.display()
        )));
    }
    Ok(())
}

fn validate_document(doc: &XmlDoc, path: &Path) -> Result<()> {
    for table in doc
        .descendants()
        .filter(|n| n.is_element() && name(*n) == "tbl")
    {
        let rows: Vec<Node<'_, '_>> = table
            .children()
            .filter(|n| n.is_element() && name(*n) == "tr")
            .collect();
        if rows.len() > MAX_TABLE_ROWS {
            return Err(CoreError::Invalid(format!(
                "{}: a table has {} rows; the safe limit is {MAX_TABLE_ROWS}",
                path.display(),
                rows.len()
            )));
        }
        for tr in rows {
            let cols: usize = tr
                .children()
                .filter(|n| n.is_element() && name(*n) == "tc")
                .map(|tc| {
                    child(tc, "tcPr")
                        .and_then(|p| child(p, "gridSpan"))
                        .and_then(|g| attr(g, "val"))
                        .and_then(|v| v.parse::<usize>().ok())
                        .unwrap_or(1)
                        .max(1)
                })
                .sum();
            if cols > MAX_TABLE_COLS {
                return Err(CoreError::Invalid(format!(
                    "{}: a table row spans {cols} columns; the safe limit is {MAX_TABLE_COLS}",
                    path.display()
                )));
            }
        }
    }
    Ok(())
}

/// Parse a `.docx`. The traversal is recursive, so it runs on its own thread
/// with a generous stack: a deeply nested (but still legal) table must not
/// take the app down. `MAX_XML_DEPTH` bounds what the walk will accept.
pub fn ingest(path: &Path, opts: ParseOptions) -> Result<Document> {
    let path = path.to_path_buf();
    let handle = std::thread::Builder::new()
        .name("qcaa-ingest".into())
        .stack_size(32 * 1024 * 1024)
        .spawn(move || ingest_on_stack(&path, opts))
        .map_err(|error| CoreError::Invalid(format!("cannot start the parser: {error}")))?;
    match handle.join() {
        Ok(result) => result,
        Err(_) => Err(CoreError::Invalid(
            "the parser stopped unexpectedly on this document".into(),
        )),
    }
}

fn ingest_on_stack(path: &Path, opts: ParseOptions) -> Result<Document> {
    let meta = std::fs::metadata(path).map_err(|e| CoreError::io(path, e))?;
    if meta.len() > MAX_DOCX_BYTES {
        return Err(CoreError::TooLarge {
            path: path.display().to_string(),
            bytes: meta.len(),
            limit: MAX_DOCX_BYTES,
        });
    }
    let file = File::open(path).map_err(|e| CoreError::io(path, e))?;
    let mut archive = zip::ZipArchive::new(file)
        .map_err(|e| CoreError::docx(path, format!("not a zip archive ({e})")))?;

    if archive.len() > MAX_ZIP_ENTRIES {
        return Err(CoreError::Invalid(format!(
            "{} zip entries (limit {MAX_ZIP_ENTRIES})",
            archive.len()
        )));
    }
    let mut uncompressed = 0u64;
    for i in 0..archive.len() {
        let entry = archive
            .by_index(i)
            .map_err(|e| CoreError::docx(path, format!("cannot list entries ({e})")))?;
        uncompressed += entry.size();
    }
    if uncompressed > MAX_UNCOMPRESSED_BYTES {
        return Err(CoreError::Invalid(format!(
            "uncompressed content is {uncompressed} bytes (limit {MAX_UNCOMPRESSED_BYTES})"
        )));
    }

    let document_xml = read_part(&mut archive, "word/document.xml")?
        .ok_or_else(|| CoreError::docx(path, "word/document.xml is missing"))?;
    let styles_xml = read_part(&mut archive, "word/styles.xml")?.unwrap_or_default();

    // `xml_doc` borrows `document_xml`; both are local, so the tree is freed
    // when this function returns. Leaking the XML here used to keep one full
    // copy of `word/document.xml` alive for every document ever opened.
    validate_depth(&document_xml, path)?;
    let xml_doc = parse_xml(&document_xml, "word/document.xml")?;
    validate_document(&xml_doc, path)?;

    let mut parser = Parser {
        styles: style_map(&styles_xml, opts.resolve_style_names),
        opts,
        document: Document {
            filename: path.file_name().map(|n| n.to_string_lossy().into_owned()),
            ..Default::default()
        },
        block_index: 0,
        table_index: 0,
    };

    if let Some(body) = xml_doc
        .descendants()
        .find(|n| n.is_element() && name(*n) == "body")
    {
        parser.walk(body);
    }

    // Drawings: count nodes, and how many expose alt text.
    for drawing in xml_doc
        .descendants()
        .filter(|n| n.is_element() && name(*n) == "drawing")
    {
        parser.document.drawings += 1;
        if drawing
            .descendants()
            .any(|n| n.is_element() && name(n) == "t" && !n.text().unwrap_or("").trim().is_empty())
        {
            parser.document.drawings_with_text += 1;
        }
    }

    scan_unread(&mut archive, &mut parser.document, path)?;

    Ok(parser.document)
}

fn scan_unread(
    archive: &mut zip::ZipArchive<File>,
    document: &mut Document,
    path: &Path,
) -> XmlResult<()> {
    let names: Vec<String> = archive.file_names().map(str::to_string).collect();
    let mut header_words = 0u32;
    let mut footer_words = 0u32;
    for part in &names {
        let is_header = part.starts_with("word/header") && part.ends_with(".xml");
        let is_footer = part.starts_with("word/footer") && part.ends_with(".xml");
        if !is_header && !is_footer {
            continue;
        }
        if let Some(xml) = read_part(archive, part)? {
            let words = container_word_count(&xml);
            if is_header {
                header_words += words;
            } else {
                footer_words += words;
            }
        }
    }
    if header_words > 0 {
        document.notices.push(format!(
            "{header_words} word(s) in headers were ignored (QCAA counts the response body, not page furniture)."
        ));
    }
    if footer_words > 0 {
        document.notices.push(format!(
            "{footer_words} word(s) in footers were ignored (page numbers and running heads do not count)."
        ));
    }

    if let Some(xml) = read_part(archive, "word/document.xml")? {
        let doc = parse_xml(&xml, "word/document.xml")?;
        let alt = doc
            .descendants()
            .filter(|n| n.is_element() && name(*n) == "altChunk")
            .count();
        if alt > 0 {
            document.notices.push(format!(
                "{alt} embedded (altChunk) block(s) were not read — pasted HTML/RTF content has no text in this file format."
            ));
        }
        let inks = doc
            .descendants()
            .filter(|n| n.is_element() && name(*n) == "ink")
            .count();
        if inks > 0 {
            document.notices.push(format!(
                "{inks} ink annotation(s) were ignored (no textual content)."
            ));
        }
    }
    let _ = path;
    Ok(())
}

pub fn note_kind_for(part: &str) -> NoteKind {
    if part.contains("endnotes") {
        NoteKind::Endnote
    } else {
        NoteKind::Footnote
    }
}

// Re-exported for table classification in `pipeline`.
pub fn classify_cell_text(cell: &Block) -> bool {
    tokenize(cell.text()).iter().any(|t| is_numeric_token(t))
}

pub fn default_answer() -> TableAnswer {
    TableAnswer::CountAll
}

#[cfg(test)]
mod grid_tests {
    use super::*;

    fn check(body: &str) -> Result<()> {
        let xml = format!(
            r#"<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">{body}</w:document>"#
        );
        validate_depth(&xml, Path::new("t.docx"))?;
        let doc = XmlDoc::parse(&xml).expect("xml");
        validate_document(&doc, Path::new("t.docx"))
    }

    fn rows(n: usize) -> String {
        let row = "<w:tr><w:tc/></w:tr>";
        format!("<w:tbl>{}</w:tbl>", row.repeat(n))
    }

    #[test]
    fn the_largest_safe_grid_is_accepted() {
        assert!(check(&rows(MAX_TABLE_ROWS)).is_ok());
        assert!(check(
            r#"<w:tbl><w:tr><w:tc><w:tcPr><w:gridSpan w:val="1000"/></w:tcPr></w:tc></w:tr></w:tbl>"#
        )
        .is_ok());
    }

    #[test]
    fn one_row_past_the_index_range_is_refused() {
        let error = check(&rows(MAX_TABLE_ROWS + 1)).unwrap_err().to_string();
        assert!(error.contains("1001 rows"), "{error}");
    }

    #[test]
    fn one_column_past_the_index_range_is_refused() {
        let error = check(
            r#"<w:tbl><w:tr><w:tc><w:tcPr><w:gridSpan w:val="1001"/></w:tcPr></w:tc></w:tr></w:tbl>"#,
        )
        .unwrap_err()
        .to_string();
        assert!(error.contains("1001 columns"), "{error}");
    }

    #[test]
    fn grids_inside_ordinary_documents_are_ignored() {
        assert!(check("<w:p><w:r><w:t>hello</w:t></w:r></w:p>").is_ok());
    }

    #[test]
    fn deep_nesting_is_refused_instead_of_overflowing_the_stack() {
        let mut body = String::from("<w:p/>");
        for _ in 0..MAX_XML_DEPTH {
            body = format!("<w:tbl><w:tr><w:tc>{body}</w:tc></w:tr></w:tbl>");
        }
        let error = check(&body).unwrap_err().to_string();
        assert!(error.contains("nesting"), "{error}");
    }
}
