//! v3 decisions file: save and load. The JSON next to the `.docx` stays
//! authoritative; SQLite is only an index.

use crate::count::compute_sections;
use crate::model::{Block, ChoiceRecord, Decision, Decisions, Document, Source, TableAnswer};
use crate::{CoreError, Result};
use serde_json::{json, Value};
use sha1::{Digest, Sha1};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

pub const SAVE_VERSION: u32 = 3;

pub fn default_save_path(docx: &Path) -> PathBuf {
    let stem = docx
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "document".into());
    docx.with_file_name(format!("{stem}_qcaa_decisions.json"))
}

fn hash_text(text: &str) -> String {
    let mut hasher = Sha1::new();
    hasher.update(text.as_bytes());
    let digest = hasher.finalize();
    digest
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>()[..16]
        .to_string()
}

fn table_hash(table: &crate::model::Table) -> String {
    let chunks: Vec<&str> = table.iter_cells().map(|c| c.text()).collect();
    hash_text(&chunks.join("||"))
}

fn mtime(path: &Path) -> f64 {
    std::fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0)
}

pub fn save_decisions(
    docx: &Path,
    document: &Document,
    decisions: &Decisions,
    total: u32,
    save_path: Option<&Path>,
) -> Result<PathBuf> {
    let path = save_path
        .map(Path::to_path_buf)
        .unwrap_or_else(|| default_save_path(docx));

    let mut occurrence_of: HashMap<u32, usize> = HashMap::new();
    let mut seen: HashMap<(String, String), usize> = HashMap::new();
    for block in &document.blocks {
        let key = (
            hash_text(block.text()),
            crate::regions::region_name(block.region).to_string(),
        );
        let count = seen.entry(key).or_insert(0);
        occurrence_of.insert(block.block_index, *count);
        *count += 1;
    }

    let blocks: Vec<Value> = document
        .blocks
        .iter()
        .filter_map(|block| {
            let choice = decisions.blocks.get(&block.block_index.to_string())?;
            Some(json!({
                "text_hash": hash_text(block.text()),
                "region": crate::regions::region_name(block.region),
                "occurrence": occurrence_of.get(&block.block_index).copied().unwrap_or(0),
                "decision": choice.decision,
                "rule_id": choice.rule_id,
                "reason": choice.reason,
            }))
        })
        .collect();

    let mut table_seen: HashMap<String, usize> = HashMap::new();
    let tables: Vec<Value> = document
        .tables
        .iter()
        .filter_map(|table| {
            let hash = table_hash(table);
            let occurrence = *table_seen.entry(hash.clone()).or_insert(0);
            *table_seen.get_mut(&hash).unwrap() += 1;
            let answer = decisions
                .tables
                .get(&table.table_index.to_string())
                .copied()
                .or(table.answer)?;
            Some(json!({
                "text_hash": hash,
                "occurrence": occurrence,
                "answer": answer,
            }))
        })
        .collect();

    let footnotes: Vec<Value> = document
        .footnotes
        .iter()
        .filter_map(|note| {
            let uid = note.uid();
            let choice = decisions.notes.get(&uid)?;
            Some(json!({
                "uid": uid,
                "footnote_id": note.footnote_id,
                "kind": note.kind,
                "text_hash": hash_text(&note.text),
                "answer": choice.decision,
            }))
        })
        .collect();

    let citations: Vec<Value> = document
        .citations
        .iter()
        .filter(|c| c.source == Source::Manual)
        .map(|c| json!({"text": c.text, "occurrences": c.occurrences}))
        .collect();

    let spans: BTreeMap<String, String> = decisions
        .spans
        .iter()
        .map(|(id, choice)| (id.clone(), decision_str(choice.decision).to_string()))
        .collect();

    let sections = compute_sections(document, decisions);
    let payload = json!({
        "version": SAVE_VERSION,
        "filename": document.filename,
        "docx_mtime": mtime(docx),
        "total_at_save": total,
        "blocks": blocks,
        "tables": tables,
        "footnotes": footnotes,
        "citations_manual": citations,
        "spans": spans,
        "sections": sections,
    });

    atomic_write(&path, &serde_json::to_string_pretty(&payload).unwrap())?;
    Ok(path)
}

fn decision_str(decision: Decision) -> &'static str {
    match decision {
        Decision::Count => "count",
        Decision::Exclude => "exclude",
        Decision::Flag => "flag",
        Decision::Undecided => "undecided",
    }
}

fn atomic_write(path: &Path, text: &str) -> Result<()> {
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    let unique = format!(
        ".{}.{}.tmp",
        path.file_name().unwrap_or_default().to_string_lossy(),
        std::process::id()
    );
    let tmp = parent.join(unique);
    std::fs::write(&tmp, text).map_err(|e| CoreError::io(&tmp, e))?;
    match std::fs::rename(&tmp, path) {
        Ok(()) => Ok(()),
        Err(_) => {
            let _ = std::fs::remove_file(path);
            std::fs::rename(&tmp, path).map_err(|e| CoreError::io(path, e))
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct LoadStats {
    pub restored: u32,
    pub skipped: u32,
    pub mismatched: u32,
    pub loaded: bool,
    pub docx_changed: bool,
}

/// Restore decisions into `document` (manual citations are appended) and
/// return the decision set.
pub fn load_decisions(
    document: &mut Document,
    docx: &Path,
    load_path: Option<&Path>,
) -> Result<(Decisions, LoadStats)> {
    let path = load_path
        .map(Path::to_path_buf)
        .unwrap_or_else(|| default_save_path(docx));
    let mut stats = LoadStats::default();
    let Ok(text) = std::fs::read_to_string(&path) else {
        return Ok((Decisions::default(), stats));
    };
    let Ok(payload) = serde_json::from_str::<Value>(&text) else {
        return Ok((Decisions::default(), stats));
    };
    let Some(version) = payload.get("version").and_then(Value::as_u64) else {
        return Ok((Decisions::default(), stats));
    };
    if !(1..=3).contains(&version) {
        return Ok((Decisions::default(), stats));
    }
    stats.loaded = true;

    let saved_mtime = payload
        .get("docx_mtime")
        .and_then(Value::as_f64)
        .unwrap_or(0.0);
    if saved_mtime > 0.0 {
        let current = mtime(docx);
        if (current - saved_mtime).abs() > 1.0 {
            stats.docx_changed = true;
        }
    }

    let mut decisions = Decisions::default();

    // Blocks: v1 hash-only, v2/v3 (hash, region, occurrence).
    let mut by_key: HashMap<(String, String), Vec<&Block>> = HashMap::new();
    let mut by_hash: HashMap<String, Vec<&Block>> = HashMap::new();
    for block in &document.blocks {
        by_key
            .entry((
                hash_text(block.text()),
                crate::regions::region_name(block.region).to_string(),
            ))
            .or_default()
            .push(block);
        by_hash
            .entry(hash_text(block.text()))
            .or_default()
            .push(block);
    }
    if let Some(saved_blocks) = payload.get("blocks").and_then(Value::as_array) {
        for saved in saved_blocks {
            let Some(hash) = saved.get("text_hash").and_then(Value::as_str) else {
                stats.skipped += 1;
                continue;
            };
            let block = if version == 1 {
                by_hash.get(hash).and_then(|v| v.first()).copied()
            } else {
                let region = saved.get("region").and_then(Value::as_str).unwrap_or("");
                let occurrence =
                    saved.get("occurrence").and_then(Value::as_u64).unwrap_or(0) as usize;
                by_key
                    .get(&(hash.to_string(), region.to_string()))
                    .and_then(|v| v.get(occurrence))
                    .copied()
            };
            let Some(block) = block else {
                stats.skipped += 1;
                continue;
            };
            let Some(decision) = saved
                .get("decision")
                .and_then(Value::as_str)
                .and_then(parse_decision)
            else {
                stats.skipped += 1;
                continue;
            };
            decisions.blocks.insert(
                block.block_index.to_string(),
                ChoiceRecord {
                    decision,
                    rule_id: saved
                        .get("rule_id")
                        .and_then(Value::as_str)
                        .map(str::to_string),
                    reason: saved
                        .get("reason")
                        .and_then(Value::as_str)
                        .map(str::to_string),
                    source: Source::Manual,
                },
            );
            stats.restored += 1;
        }
    }

    // Tables by hash + occurrence.
    let mut tables_by_hash: HashMap<String, Vec<&crate::model::Table>> = HashMap::new();
    for table in &document.tables {
        tables_by_hash
            .entry(table_hash(table))
            .or_default()
            .push(table);
    }
    if let Some(saved_tables) = payload.get("tables").and_then(Value::as_array) {
        for saved in saved_tables {
            let Some(hash) = saved.get("text_hash").and_then(Value::as_str) else {
                stats.skipped += 1;
                continue;
            };
            let occurrence = saved.get("occurrence").and_then(Value::as_u64).unwrap_or(0) as usize;
            let Some(table) = tables_by_hash.get(hash).and_then(|v| v.get(occurrence)) else {
                stats.skipped += 1;
                continue;
            };
            let Some(answer) = saved.get("answer").and_then(Value::as_str) else {
                stats.skipped += 1;
                continue;
            };
            let answer = match answer {
                "count_all" => TableAnswer::CountAll,
                "exclude_all" => TableAnswer::ExcludeAll,
                "headers_only" => TableAnswer::HeadersOnly,
                _ => {
                    stats.skipped += 1;
                    continue;
                }
            };
            decisions
                .tables
                .insert(table.table_index.to_string(), answer);
            stats.restored += 1;
        }
    }

    // Footnotes by uid + text hash.
    let notes_by_uid: HashMap<String, &crate::model::Footnote> =
        document.footnotes.iter().map(|n| (n.uid(), n)).collect();
    if let Some(saved_notes) = payload.get("footnotes").and_then(Value::as_array) {
        for saved in saved_notes {
            let uid = saved
                .get("uid")
                .and_then(Value::as_str)
                .map(str::to_string)
                .or_else(|| {
                    let kind = saved
                        .get("kind")
                        .and_then(Value::as_str)
                        .unwrap_or("footnote");
                    let id = saved.get("footnote_id").and_then(Value::as_str)?;
                    Some(format!("{kind}:{id}"))
                });
            let Some(uid) = uid else {
                stats.skipped += 1;
                continue;
            };
            let Some(note) = notes_by_uid.get(&uid) else {
                stats.skipped += 1;
                continue;
            };
            if saved
                .get("text_hash")
                .and_then(Value::as_str)
                .is_some_and(|h| h != hash_text(&note.text))
            {
                stats.mismatched += 1;
                continue;
            }
            let Some(decision) = saved
                .get("answer")
                .and_then(Value::as_str)
                .and_then(parse_decision)
            else {
                stats.skipped += 1;
                continue;
            };
            decisions.notes.insert(
                uid,
                ChoiceRecord {
                    decision,
                    rule_id: Some("F-USER".into()),
                    reason: Some("Restored from saved decisions".into()),
                    source: Source::Manual,
                },
            );
            stats.restored += 1;
        }
    }

    if let Some(saved_citations) = payload.get("citations_manual").and_then(Value::as_array) {
        for saved in saved_citations {
            let Some(text) = saved.get("text").and_then(Value::as_str) else {
                continue;
            };
            document.citations.push(crate::model::Citation {
                text: text.to_string(),
                occurrences: saved
                    .get("occurrences")
                    .and_then(Value::as_u64)
                    .unwrap_or(0) as u32,
                source: Source::Manual,
                pattern_name: None,
            });
        }
    }

    if let Some(saved_spans) = payload.get("spans").and_then(Value::as_object) {
        for (id, value) in saved_spans {
            let Some(decision) = value.as_str().and_then(parse_decision) else {
                stats.skipped += 1;
                continue;
            };
            decisions.spans.insert(
                id.clone(),
                ChoiceRecord {
                    decision,
                    rule_id: Some("I-USER-OVERRIDE".into()),
                    reason: Some("Restored per-word toggle from the HTML preview".into()),
                    source: Source::Manual,
                },
            );
            stats.restored += 1;
        }
    }

    Ok((decisions, stats))
}

fn parse_decision(value: &str) -> Option<Decision> {
    match value {
        "count" => Some(Decision::Count),
        "exclude" => Some(Decision::Exclude),
        "flag" => Some(Decision::Flag),
        "undecided" => Some(Decision::Undecided),
        _ => None,
    }
}
