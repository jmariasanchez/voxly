use super::{MAX_FILE, MAX_HTML, append, bounded, html, utf8};
use anyhow::{Context, Result, ensure};
use roxmltree::{Document, ParsingOptions};
use std::{
    collections::HashMap,
    fs::File,
    io::{BufReader, Cursor, Read, Seek},
};
use zip::ZipArchive;

fn xml(input: &str) -> Result<Document<'_>> {
    Ok(Document::parse_with_options(
        input,
        ParsingOptions {
            nodes_limit: 100_000,
            ..Default::default()
        },
    )?)
}

// Resolve URI references inside the archive only, never on the filesystem.
fn resolve(package: &str, href: &str) -> Result<String> {
    let href = href.split(['#', '?']).next().unwrap_or_default();
    let path = percent_encoding::percent_decode_str(href).decode_utf8()?;
    ensure!(
        !path.starts_with('/') && !path.contains([':', '\\']) && !path.is_empty(),
        "Invalid EPUB reference"
    );
    let mut parts = package.split('/').collect::<Vec<_>>();
    parts.pop();
    for part in path.split('/') {
        match part {
            "" | "." => (),
            ".." => {
                parts.pop().context("EPUB reference escapes archive")?;
            }
            _ => parts.push(part),
        }
    }
    Ok(parts.join("/"))
}

pub(super) fn extract(file: &File, len: u64) -> Result<String> {
    // Keep ZIP seeks within the checked extent even if the file grows.
    let reader = file.take(len);
    // Small books with many chapters cost more to seek through than to read once.
    if len <= 1024 * 1024 {
        return archive(Cursor::new(bounded(reader, len as usize)?));
    }
    archive(BufReader::new(reader))
}

fn archive(reader: impl Read + Seek) -> Result<String> {
    let mut book = ZipArchive::new(reader).context("Invalid EPUB archive")?;
    ensure!(book.len() <= 16_384, "EPUB has too many files");
    ensure!(
        book.index_for_name("META-INF/encryption.xml").is_none(),
        "Encrypted EPUBs are not supported"
    );
    // Charge every read, including repeated spine references, against the same budget.
    let mut remaining = MAX_FILE;
    let mut read = |name: &str| -> Result<String> {
        let file = book
            .by_name(name)
            .with_context(|| format!("Cannot read EPUB entry {name}"))?;
        let limit = remaining.min(MAX_HTML);
        ensure!(
            file.size() <= limit as u64,
            "EPUB expands beyond the import size limit"
        );
        let bytes = bounded(file, limit)?;
        remaining -= bytes.len();
        Ok(utf8(&bytes)?.to_owned())
    };
    let container = read("META-INF/container.xml")?;
    let container = xml(&container)?;
    let package = container
        .descendants()
        .find(|n| n.has_tag_name("rootfile"))
        .and_then(|n| n.attribute("full-path"))
        .context("Missing EPUB package path")?;
    let opf = read(package)?;
    let doc = xml(&opf)?;
    let root = doc.root_element();
    ensure!(root.has_tag_name("package"), "Invalid EPUB package");
    let manifest = root
        .children()
        .find(|n| n.has_tag_name("manifest"))
        .context("Missing EPUB manifest")?;
    let spine = root
        .children()
        .find(|n| n.has_tag_name("spine"))
        .context("Missing EPUB spine")?;
    let mut items = HashMap::new();
    for item in manifest.children().filter(|n| n.has_tag_name("item")) {
        let id = item.attribute("id").context("Missing EPUB item ID")?;
        ensure!(items.insert(id, item).is_none(), "Duplicate EPUB item ID");
    }
    let mut text = String::new();
    for (index, entry) in spine
        .children()
        .filter(|n| n.has_tag_name("itemref"))
        .enumerate()
    {
        ensure!(index < 4096, "EPUB has too many chapters");
        if entry.attribute("linear") == Some("no") {
            continue;
        }
        let id = entry.attribute("idref").context("Missing EPUB spine ID")?;
        let item = items.get(id).context("Unknown EPUB spine ID")?;
        if item
            .attribute("properties")
            .is_some_and(|s| s.split_whitespace().any(|p| p == "nav"))
            || item
                .attribute("media-type")
                .is_some_and(|m| !matches!(m, "application/xhtml+xml" | "text/html"))
        {
            continue;
        }
        let href = item
            .attribute("href")
            .context("Missing EPUB chapter path")?;
        let chapter = read(&resolve(package, href)?)?;
        let body = html::extract(&chapter, false)?;
        if body.is_empty() {
            continue;
        }
        if !text.is_empty() {
            append(&mut text, "\n\n")?;
        }
        append(&mut text, &body)?;
    }
    Ok(text)
}
