use super::*;
use std::io::{Cursor, Write};

fn import(ext: &str, bytes: &[u8]) -> Result<String> {
    let mut file = tempfile::Builder::new().suffix(ext).tempfile()?;
    file.write_all(bytes)?;
    open(file.path())
}

#[test]
fn article_keeps_headings_and_inline_spacing_without_chrome() -> Result<()> {
    let page = r#"<html><head><title>Site</title></head><body><header>Site</header>
        <main><article>Teaser</article><article><header><h1>News &amp; Views</h1></header>
        <nav>Menu</nav><p>It’s <em>sunny</em>!</p><script>alert(1)</script>
        <div hidden>hidden</div><p style="display: none !important">secret</p><aside>Subscribe</aside><p>More<br>tomorrow.</p>
        <footer>Share</footer></article></main></body></html>"#;
    let expected = "News & Views\nIt’s sunny!\nMore\ntomorrow.";
    assert_eq!(article(page)?, expected);
    assert_eq!(import(".HTM", page.as_bytes())?, expected);
    assert_eq!(article("<nav>Menu</nav><main>Hello</main>Other")?, "Hello");
    Ok(())
}

#[test]
fn text_is_not_cleaned_or_truncated() -> Result<()> {
    assert_eq!(
        import(".MD", b"\xef\xbb\xbf# Title\n\n**bold**")?,
        "# Title\n\n**bold**"
    );
    assert_eq!(import(".txt", &vec![b'a'; MAX_BYTES])?.len(), MAX_BYTES);
    assert!(import(".txt", &vec![b'a'; MAX_BYTES + 1]).is_err());
    assert!(article(&format!("<p>{}</p>", "a".repeat(MAX_BYTES + 1))).is_err());
    Ok(())
}

#[test]
fn rejects_invalid_empty_and_deep_inputs() {
    for ext in [".pdf", ".epub", ".html", ".txt", ".md", ".bin"] {
        assert!(import(ext, b"\xff\0").is_err());
        assert!(import(ext, b"  \n").is_err());
    }
    assert!(article("<nav>Menu</nav><script>hidden</script>").is_err());
    assert!(article(&"<div>deep".repeat(150)).is_err());
}

#[test]
fn pdf_preserves_page_breaks_and_rejects_encryption() -> Result<()> {
    use pdf_oxide::writer::{DocumentBuilder, PageSize};
    let build = || {
        let mut doc = DocumentBuilder::new();
        for text in ["First page", "Second page"] {
            doc.page(PageSize::Letter).at(72., 720.).text(text).done();
        }
        doc
    };
    assert_eq!(
        import(".pdf", &build().build()?)?,
        "First page\x0cSecond page"
    );
    assert!(import(".pdf", &build().to_bytes_encrypted("user", "owner")?).is_err());
    Ok(())
}

fn book(second: &str) -> Result<Vec<u8>> {
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (name, body) in [
        (
            "META-INF/container.xml",
            r#"<container><rootfiles><rootfile full-path="OPS/book.opf"/></rootfiles></container>"#,
        ),
        (
            "OPS/book.opf",
            r#"<package xmlns="http://www.idpf.org/2007/opf"><manifest>
        <item id="b" href="../part%202.xhtml" media-type="application/xhtml+xml"/>
        <item id="a" href="./a.xhtml" media-type="application/xhtml+xml"/>
        </manifest><spine><itemref idref="a"/><itemref idref="b"/><itemref linear="no" idref="a"/></spine></package>"#,
        ),
        ("part 2.xhtml", second),
        (
            "OPS/a.xhtml",
            "<html><body><h1>First</h1><p>Chapter one</p></body></html>",
        ),
    ] {
        zip.start_file(
            name,
            zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Deflated),
        )?;
        zip.write_all(body.as_bytes())?;
    }
    Ok(zip.finish()?.into_inner())
}

#[test]
fn epub_uses_spine_not_manifest_or_zip_order_and_limits_expansion() -> Result<()> {
    assert_eq!(
        import(".epub", &book("<p>Second</p>")?)?,
        "First\nChapter one\n\nSecond"
    );
    let compressed = book(&"x".repeat(MAX_HTML + 1))?;
    assert!(compressed.len() < MAX_BYTES);
    assert!(import(".epub", &compressed).is_err());
    Ok(())
}

#[test]
fn epub_cannot_seek_into_appended_data() -> Result<()> {
    let mut file = tempfile::Builder::new().suffix(".epub").tempfile()?;
    file.write_all(&book("<p>Second</p>")?)?;
    let len = file.as_file().metadata()?.len();
    // Simulate the final ZIP record arriving after the metadata check.
    let reader = File::open(file.path())?;
    assert_eq!(
        epub::extract(&reader, len - 22).unwrap_err().to_string(),
        "Invalid EPUB archive"
    );
    file.as_file().set_len(MAX_FILE as u64 + 1)?;
    assert_eq!(
        open(file.path()).unwrap_err().to_string(),
        "Document exceeds the import size limit"
    );
    Ok(())
}

#[test]
fn large_epub_skips_media_and_respects_the_checked_extent() -> Result<()> {
    let mut zip = zip::ZipWriter::new_append(Cursor::new(book("<p>Second</p>")?))?;
    zip.start_file(
        "cover.jpg",
        zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored),
    )?;
    zip.write_all(&vec![0; 1024 * 1024])?;
    let bytes = zip.finish()?.into_inner();
    let mut file = tempfile::Builder::new().suffix(".epub").tempfile()?;
    file.write_all(&bytes)?;
    assert_eq!(open(file.path())?, "First\nChapter one\n\nSecond");
    assert!(epub::extract(&File::open(file.path())?, bytes.len() as u64 - 22).is_err());
    Ok(())
}

#[test]
fn epub_validates_chapter_text_before_html_extraction() -> Result<()> {
    assert_eq!(
        import(".EPUB", &book("\u{feff}<p>Second</p>")?)?,
        "First\nChapter one\n\nSecond"
    );
    assert_eq!(
        import(".epub", &book("<p>bad\0text</p>")?)
            .unwrap_err()
            .to_string(),
        "Unexpected binary data"
    );
    Ok(())
}
