//! Footnote/endnote extraction and bibliographic scoring.

use crate::model::{Footnote, NoteKind, NoteSuggestion};
use crate::{CoreError, Result};
use regex::Regex;
use roxmltree::{Document as XmlDoc, Node};
use std::fs::File;
use std::io::Read;
use std::path::Path;
use std::sync::OnceLock;

fn hints() -> &'static Vec<Regex> {
    static HINTS: OnceLock<Vec<Regex>> = OnceLock::new();
    HINTS.get_or_init(|| {
        vec![
            Regex::new(r"(?:19|20)\d{2}").unwrap(),
            Regex::new(r"(?i)\b(pp?\.|vol\.|no\.|ed\.|doi|isbn|issn)\b").unwrap(),
            Regex::new(
                r"(?i)\b(press|journal|university|thesis|phd|edition|trans\.|vols?|pub\.|publishing|http|www\.|accessed)\b",
            )
            .unwrap(),
            Regex::new(r"(?i)\bet\s+al\.").unwrap(),
            Regex::new(
                r"(?i)\b(?:retrieved|available\s+(?:at|from)|last\s+accessed|reprinted|revised)\b",
            )
            .unwrap(),
        ]
    })
}

fn prose_sentence_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"[a-z]{3,}\s+[a-z]{3,}\s+[a-z]{3,}").unwrap())
}

pub fn classify_footnote(text: &str) -> (NoteSuggestion, f32) {
    let score = hints().iter().filter(|r| r.is_match(text)).count();
    let prose = prose_sentence_re().find_iter(text).count();
    if score >= 2 && prose <= 1 {
        (NoteSuggestion::Bibliographic, 0.85)
    } else if score <= 1 && prose >= 2 {
        (NoteSuggestion::Commentary, 0.75)
    } else {
        (NoteSuggestion::Ambiguous, 0.4)
    }
}

fn note_text(note: Node<'_, '_>) -> String {
    let mut parts = String::new();
    for n in note.descendants() {
        if !n.is_element() {
            continue;
        }
        match n.tag_name().name() {
            "t" => parts.push_str(n.text().unwrap_or("")),
            "tab" => parts.push(' '),
            "br" | "cr" => parts.push('\n'),
            _ => {}
        }
    }
    parts.trim().to_string()
}

fn note_children<'a, 'input>(
    doc: &'a XmlDoc<'input>,
    tag: &'a str,
) -> impl Iterator<Item = Node<'a, 'input>> + 'a {
    doc.descendants()
        .filter(move |n| n.is_element() && n.tag_name().name() == tag)
}

fn read_part(path: &Path, part: &str) -> Result<Option<String>> {
    let file = File::open(path).map_err(|e| CoreError::io(path, e))?;
    let mut archive = zip::ZipArchive::new(file)
        .map_err(|e| CoreError::docx(path, format!("not a zip archive ({e})")))?;
    let result = match archive.by_name(part) {
        Ok(mut entry) => {
            let mut text = String::new();
            entry
                .read_to_string(&mut text)
                .map_err(|e| CoreError::Invalid(format!("cannot read {part}: {e}")))?;
            Ok(Some(text))
        }
        Err(zip::result::ZipError::FileNotFound) => Ok(None),
        Err(e) => Err(CoreError::Invalid(format!("cannot read {part}: {e}"))),
    };
    result
}

pub fn read_footnotes(path: &Path) -> Result<Vec<Footnote>> {
    let mut out = Vec::new();
    for (part, tag, kind) in [
        ("word/footnotes.xml", "footnote", NoteKind::Footnote),
        ("word/endnotes.xml", "endnote", NoteKind::Endnote),
    ] {
        let Some(xml) = read_part(path, part)? else {
            continue;
        };
        let doc = XmlDoc::parse(&xml).map_err(|e| CoreError::Xml {
            part: part.to_string(),
            detail: e.to_string(),
        })?;
        for note in note_children(&doc, tag) {
            let ntype = note.attribute("type");
            if matches!(
                ntype,
                Some("separator" | "continuationSeparator" | "continuationNotice")
            ) {
                continue;
            }
            let id = note.attribute("id").unwrap_or("").to_string();
            let text = note_text(note);
            if text.is_empty() {
                continue;
            }
            let (suggestion, confidence) = classify_footnote(&text);
            out.push(Footnote {
                footnote_id: id,
                text,
                kind,
                suggestion,
                suggestion_confidence: confidence,
            });
        }
    }
    Ok(out)
}
