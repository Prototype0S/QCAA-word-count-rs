//! Minimal `.docx` writer for ingest tests.
//!
//! Only the parts `qcaa_core::ingest` actually reads are written, so a test
//! can state the exact WordprocessingML it cares about instead of dragging in
//! a document-authoring library.

#![allow(dead_code)] // each test binary uses a different subset of these helpers

use std::io::Write;
use std::path::PathBuf;

pub struct TempDocx {
    pub path: PathBuf,
}

impl Drop for TempDocx {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

const CONTENT_TYPES: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
<Default Extension="xml" ContentType="application/xml"/>
<Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/>
</Types>"#;

const ROOT_RELS: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/>
</Relationships>"#;

/// Namespace soup Word emits; the ingest side matches local names, but the
/// XML has to parse.
const OPEN: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"
 xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006"
 xmlns:wps="http://schemas.microsoft.com/office/word/2010/wordprocessingShape"
 xmlns:v="urn:schemas-microsoft-com:vml"
 xmlns:m="http://schemas.openxmlformats.org/officeDocument/2006/math"><w:body>"#;

/// Build a document whose body is `body_xml`.
pub fn build_docx(name: &str, body_xml: &str) -> TempDocx {
    build_docx_parts(name, body_xml, &[])
}

/// As [`build_docx`], plus extra zip parts (headers, footnotes, styles).
pub fn build_docx_parts(name: &str, body_xml: &str, extra: &[(&str, &str)]) -> TempDocx {
    let document = format!("{OPEN}{body_xml}</w:body></w:document>");
    let path = std::env::temp_dir().join(format!("qcaa-test-{}-{}.docx", name, std::process::id()));

    let file = std::fs::File::create(&path).expect("create docx");
    let mut zip = zip::ZipWriter::new(file);
    let options =
        zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    let mut parts = vec![
        ("[Content_Types].xml", CONTENT_TYPES),
        ("_rels/.rels", ROOT_RELS),
        ("word/document.xml", document.as_str()),
    ];
    parts.extend(extra.iter().copied());
    for (part, content) in parts {
        zip.start_file(part, options).expect("zip entry");
        zip.write_all(content.as_bytes()).expect("zip write");
    }
    zip.finish().expect("zip finish");
    TempDocx { path }
}

/// A paragraph with one run per supplied text chunk. Adjacent runs are what
/// Word produces when formatting changes mid-word.
pub fn paragraph(runs: &[&str]) -> String {
    let mut out = String::from("<w:p>");
    for run in runs {
        out.push_str("<w:r>");
        out.push_str(&format!(r#"<w:t xml:space="preserve">{run}</w:t>"#));
        out.push_str("</w:r>");
    }
    out.push_str("</w:p>");
    out
}

pub fn run(text: &str) -> String {
    format!(r#"<w:r><w:t xml:space="preserve">{text}</w:t></w:r>"#)
}

pub fn cell(text: &str) -> String {
    format!("<w:tc>{}</w:tc>", paragraph(&[text]))
}

pub fn table(rows: &[Vec<String>]) -> String {
    let mut out = String::from("<w:tbl>");
    for row in rows {
        out.push_str("<w:tr>");
        for c in row {
            out.push_str(c);
        }
        out.push_str("</w:tr>");
    }
    out.push_str("</w:tbl>");
    out
}
