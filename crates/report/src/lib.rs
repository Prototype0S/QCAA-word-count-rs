//! Self-contained HTML audit report.
//!
//! One function, no assets, no network: the output opens offline in any
//! browser and prints to a sensible PDF. It is the human-readable record of
//! *why* each stretch of text did or did not count.

use qcaa_core::citations::citation_ranges;
use qcaa_core::count::effective_span;
use qcaa_core::model::{
    Block, CountResult, Decision, DecisionRecord, Decisions, Document, Table, TableAnswer,
};

pub struct Audit<'a> {
    pub document: &'a Document,
    pub decisions: &'a Decisions,
    pub result: &'a CountResult,
}

fn esc(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

fn word_class(record: &DecisionRecord) -> &'static str {
    match record.decision {
        Decision::Count => "w-count",
        Decision::Flag => "w-flag",
        Decision::Exclude => "w-exclude",
        Decision::Undecided => "w-flag",
    }
}

fn word_title(record: &DecisionRecord) -> String {
    let rule = record.rule_id.as_deref().unwrap_or("unclassified");
    match &record.reason {
        Some(reason) => format!("{rule}: {reason}"),
        None => rule.to_string(),
    }
}

fn block_html(
    document: &Document,
    decisions: &Decisions,
    ranges: &std::collections::BTreeMap<u32, Vec<qcaa_core::citations::CitationRange>>,
    block: &Block,
) -> String {
    let mut out = String::new();
    let block_record = qcaa_core::count::block_decision(document, decisions, block);
    let region = qcaa_core::regions::region_name(block.region);
    let class = word_class(&block_record);
    out.push_str(&format!(
        "<div class=\"block {}\"><div class=\"meta\"><span class=\"tag\">{}</span>\
         <span class=\"tag rule\">{}</span></div><p class=\"text\">",
        class,
        esc(region),
        esc(block_record.rule_id.as_deref().unwrap_or(""))
    ));
    if block.spans.is_empty() {
        out.push_str(&esc(block.text()));
    }
    for span in &block.spans {
        let record = effective_span(document, decisions, ranges, span, Some(block), None);
        out.push_str(&format!(
            "<span class=\"{}\" title=\"{}\">{}</span>",
            word_class(&record),
            esc(&word_title(&record)),
            esc(&span.text)
        ));
        out.push(' ');
    }
    out.push_str("</p></div>\n");
    out
}

fn table_html(
    document: &Document,
    decisions: &Decisions,
    ranges: &std::collections::BTreeMap<u32, Vec<qcaa_core::citations::CitationRange>>,
    table: &Table,
) -> String {
    let answer = qcaa_core::pipeline::table_answer_for(decisions, table);
    let label = match answer {
        TableAnswer::CountAll => "count all cells",
        TableAnswer::ExcludeAll => "exclude whole table",
        TableAnswer::HeadersOnly => "count header row only",
    };
    let mut out = format!(
        "<div class=\"table-card\"><div class=\"table-head\">Table {} \
         <span class=\"tag\">{}</span> <span class=\"tag rule\">{}</span>\
         <span class=\"tag\">{}</span></div><table>",
        table.table_index + 1,
        esc(qcaa_core::regions::region_name(table.region)),
        esc(label),
        esc(&format!(
            "suggested: {:?} ({:.0}%)",
            table.suggestion,
            table.suggestion_confidence * 100.0
        ))
    );
    for (row_index, row) in table.rows.iter().enumerate() {
        out.push_str("<tr>");
        for cell in row {
            out.push_str("<td>");
            for span in &cell.spans {
                let record = effective_span(
                    document,
                    decisions,
                    ranges,
                    span,
                    Some(cell),
                    Some((table, row_index)),
                );
                out.push_str(&format!(
                    "<span class=\"{}\" title=\"{}\">{}</span> ",
                    word_class(&record),
                    esc(&word_title(&record)),
                    esc(&span.text)
                ));
            }
            out.push_str("</td>");
        }
        out.push_str("</tr>");
    }
    out.push_str("</table></div>\n");
    out
}

pub fn render_html(audit: Audit<'_>) -> String {
    let Audit {
        document,
        decisions,
        result,
    } = audit;
    let ranges = citation_ranges(document);
    let title = document
        .filename
        .clone()
        .unwrap_or_else(|| "document".to_string());
    let mut body = String::new();

    body.push_str("<h1>QCAA word count</h1>");
    body.push_str(&format!("<p class=\"file\">{}</p>", esc(&title)));
    body.push_str(&format!(
        "<div class=\"total\"><span class=\"num\">{}</span><span class=\"lbl\">words counted</span></div>",
        result.total
    ));
    if let Some(stated) = result.stated_count {
        body.push_str(&format!(
            "<p class=\"stated\">Document states {stated} words.</p>"
        ));
    }

    body.push_str("<h2>Where the words went</h2><table class=\"summary\"><thead><tr><th>Bucket</th><th class=\"n\">Words</th></tr></thead><tbody>");
    for (bucket, words) in &result.buckets {
        body.push_str(&format!(
            "<tr><td>{}</td><td class=\"n\">{}</td></tr>",
            esc(bucket),
            words
        ));
    }
    body.push_str("</tbody></table>");

    let sections = qcaa_core::count::compute_sections(document, decisions);
    if !sections.is_empty() {
        body.push_str("<h2>By section</h2><table class=\"summary\"><thead><tr><th>Heading</th><th class=\"n\">Words</th><th class=\"n\">Tables</th></tr></thead><tbody>");
        for section in &sections {
            body.push_str(&format!(
                "<tr><td>{}</td><td class=\"n\">{}</td><td class=\"n\">{}</td></tr>",
                esc(&section.heading),
                section.words,
                section.tables
            ));
        }
        body.push_str("</tbody></table>");
    }

    body.push_str("<h2>Document</h2>");
    for block in &document.blocks {
        body.push_str(&block_html(document, decisions, &ranges, block));
    }
    if !document.tables.is_empty() {
        body.push_str("<h2>Tables</h2>");
        for table in &document.tables {
            body.push_str(&table_html(document, decisions, &ranges, table));
        }
    }

    if !document.footnotes.is_empty() {
        body.push_str("<h2>Footnotes</h2><ul class=\"notes\">");
        for note in &document.footnotes {
            let counted = decisions
                .notes
                .get(&note.uid())
                .map(|c| c.decision == Decision::Count)
                .unwrap_or(note.suggestion != qcaa_core::model::NoteSuggestion::Bibliographic);
            body.push_str(&format!(
                "<li class=\"{}\">{} <em>{:?}</em></li>",
                if counted { "w-count" } else { "w-exclude" },
                esc(&note.text),
                note.suggestion
            ));
        }
        body.push_str("</ul>");
    }

    if !document.notices.is_empty() {
        body.push_str("<h2>Notices</h2><ul class=\"notes\">");
        for notice in &document.notices {
            body.push_str(&format!("<li>{}</li>", esc(notice)));
        }
        body.push_str("</ul>");
    }

    format!(
        "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\">\
<meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">\
<title>QCAA word count — {title}</title><style>{css}</style></head>\
<body><main>{body}</main>\
<footer>Generated offline by QCAA Word Count. No document text leaves this machine.</footer>\
</body></html>",
        title = esc(&title),
        css = CSS,
        body = body
    )
}

const CSS: &str = r#"
:root { color-scheme: light dark; }
* { box-sizing: border-box; }
body { margin: 0; font: 16px/1.6 "Segoe UI", system-ui, sans-serif;
       background: #f6f7f9; color: #16181d; }
main { max-width: 820px; margin: 0 auto; padding: 48px 32px 80px; }
h1 { font-size: 15px; letter-spacing: .12em; text-transform: uppercase;
     color: #5b6474; margin: 0; font-weight: 600; }
h2 { font-size: 13px; letter-spacing: .08em; text-transform: uppercase;
     color: #5b6474; margin: 40px 0 12px; font-weight: 600; }
.file { font-size: 26px; font-weight: 650; margin: 4px 0 24px; }
.total { display: flex; align-items: baseline; gap: 12px; padding: 20px 24px;
         background: #fff; border: 1px solid #e2e5ea; border-radius: 12px; }
.total .num { font-size: 52px; font-weight: 700; font-variant-numeric: tabular-nums; }
.total .lbl { color: #5b6474; }
.stated { color: #8a6d1f; }
table.summary { width: 100%; border-collapse: collapse; background: #fff;
                border: 1px solid #e2e5ea; border-radius: 12px; overflow: hidden; }
table.summary th, table.summary td { text-align: left; padding: 8px 14px;
                border-bottom: 1px solid #eef0f3; font-size: 14px; }
table.summary th { color: #5b6474; font-weight: 600; background: #fafbfc; }
table.summary tr:last-child td { border-bottom: 0; }
.n { text-align: right; font-variant-numeric: tabular-nums; }
.block { background: #fff; border: 1px solid #e2e5ea; border-radius: 12px;
         padding: 14px 18px; margin: 0 0 12px; }
.block .meta { display: flex; gap: 8px; margin-bottom: 6px; }
.tag { font-size: 11px; letter-spacing: .06em; text-transform: uppercase;
       color: #5b6474; background: #f1f3f6; border-radius: 5px; padding: 1px 7px; }
.block .text { margin: 0; white-space: pre-wrap; }
.w-count { background: #dff3e3; }
.w-flag { background: #fdf0cd; }
.w-exclude { color: #8b929e; text-decoration: line-through;
             text-decoration-color: #c3c8d0; }
.table-card { background: #fff; border: 1px solid #e2e5ea; border-radius: 12px;
              padding: 14px 18px; margin: 0 0 12px; overflow-x: auto; }
.table-head { display: flex; gap: 8px; align-items: center; margin-bottom: 10px;
              font-size: 13px; color: #5b6474; }
.table-card table { border-collapse: collapse; width: 100%; font-size: 14px; }
.table-card td { border: 1px solid #eef0f3; padding: 6px 10px; vertical-align: top; }
ul.notes { padding-left: 20px; }
ul.notes li { margin-bottom: 6px; }
footer { max-width: 820px; margin: 0 auto; padding: 24px 32px 48px;
         color: #8b929e; font-size: 12px; }
@media (prefers-color-scheme: dark) {
  body { background: #14161a; color: #e6e8ec; }
  .total, .block, table.summary, .table-card { background: #1b1e24; border-color: #2a2f38; }
  table.summary th { background: #16191e; }
  table.summary td, .table-card td { border-color: #262b33; }
  .tag { background: #23272f; color: #9aa3b2; }
  .w-count { background: #1e3a26; }
  .w-flag { background: #3d341a; }
  .w-exclude { color: #707886; }
}
@media print {
  body { background: #fff; color: #000; }
  .block, .total, table.summary, .table-card { border-color: #ccc; box-shadow: none; }
  .w-count { background: #e8f5ea; }
  footer { display: none; }
}
"#;
