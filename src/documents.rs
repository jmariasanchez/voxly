//! Local document import. No embedded links or resources are fetched.
use crate::audio::{MAX_BYTES, TOO_LONG};
use anyhow::{Context, Result, bail, ensure};
use std::{fs::File, io::Read, path::Path};

mod epub;
mod html;
#[cfg(test)]
mod tests;

const MAX_FILE: usize = 64 * 1024 * 1024;
const MAX_HTML: usize = 8 * 1024 * 1024;

fn bounded(reader: impl Read, limit: usize) -> Result<Vec<u8>> {
    let mut data = Vec::new();
    reader.take(limit as u64 + 1).read_to_end(&mut data)?;
    ensure!(
        data.len() <= limit,
        "Document exceeds the import size limit"
    );
    Ok(data)
}

fn utf8(bytes: &[u8]) -> Result<&str> {
    let text = std::str::from_utf8(bytes).context("Expected UTF-8 text")?;
    ensure!(!text.contains('\0'), "Unexpected binary data");
    Ok(text.trim_start_matches('\u{feff}'))
}

fn checked(text: String) -> Result<String> {
    ensure!(text.len() <= MAX_BYTES, TOO_LONG);
    ensure!(!text.trim().is_empty(), "No readable text found");
    Ok(text)
}

fn append(output: &mut String, content: &str) -> Result<()> {
    ensure!(content.len() <= MAX_BYTES - output.len(), TOO_LONG);
    output.push_str(content);
    Ok(())
}

pub fn open(path: &Path) -> Result<String> {
    ensure!(path.is_file(), "Choose a regular file");
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    let limit = match ext.as_str() {
        "txt" | "md" => MAX_BYTES,
        "html" | "htm" => MAX_HTML,
        "pdf" | "epub" => MAX_FILE,
        _ => bail!("Expected a TXT, MD, HTML, HTM, PDF or EPUB file"),
    };
    let file = File::open(path)?;
    let meta = file.metadata()?;
    ensure!(meta.is_file(), "Expected a regular file");
    ensure!(
        meta.len() <= limit as u64,
        "Document exceeds the import size limit"
    );
    if ext == "epub" {
        let result = epub::extract(&file, meta.len());
        ensure!(
            file.metadata()?.len() <= limit as u64,
            "Document exceeds the import size limit"
        );
        return checked(result?);
    }
    let data = bounded(file, limit)?;
    checked(match ext.as_str() {
        "pdf" => pdf(data)?,
        "html" | "htm" => return article(utf8(&data)?),
        _ => utf8(&data)?.to_owned(),
    })
}

pub fn article(html: &str) -> Result<String> {
    checked(html::extract(html, true)?)
}

pub fn for_reading(text: String, clean: bool) -> Result<String> {
    ensure!(text.len() <= MAX_BYTES, TOO_LONG);
    if !clean {
        return Ok(text);
    }
    let prefix = text
        .trim_start()
        .chars()
        .take(20)
        .collect::<String>()
        .to_ascii_lowercase();
    let text = if ["<!doctype html", "<html", "<article", "<main", "<body"]
        .iter()
        .any(|tag| prefix.starts_with(tag))
    {
        article(&text)?
    } else {
        text
    };
    let result = crate::cleanup::clean(&text);
    ensure!(
        !result.trim().is_empty(),
        "Nothing left to read. Turn off article cleanup and retry."
    );
    checked(result)
}

fn pdf(data: Vec<u8>) -> Result<String> {
    ensure!(
        data.starts_with(b"%PDF-") && data.trim_ascii_end().ends_with(b"%%EOF"),
        "Invalid or incomplete PDF"
    );
    let doc = pdf_oxide::PdfDocument::from_bytes(data)?;
    ensure!(!doc.is_encrypted(), "Encrypted PDFs are not supported");
    let count = doc.page_count()?;
    ensure!(count <= 4096, "PDF has too many pages");
    let mut text = String::new();
    for index in 0..count {
        if index != 0 {
            append(&mut text, "\x0c")?;
        }
        let page = doc
            .extract_text(index)
            .with_context(|| format!("Reading PDF page {}", index + 1))?;
        append(&mut text, page.trim())?;
    }
    Ok(text)
}
