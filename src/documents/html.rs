use super::{MAX_HTML, Result, ensure};
use scraper::{ElementRef, Html};
use std::ops::Range;

pub(super) fn extract(html: &str, article: bool) -> Result<String> {
    ensure!(html.len() <= MAX_HTML, "HTML exceeds the import size limit");
    ensure!(
        !html.contains('\0') && html.contains('<') && html.contains('>'),
        "Expected HTML markup"
    );
    ensure!(
        html.bytes().filter(|b| *b == b'<').count() <= 150_000,
        "HTML is too complex"
    );
    let doc = Html::parse_document(html);
    let mut page = Page::default();
    page.visit(doc.root_element(), 0, !article)?;
    let range = if article {
        page.article.or(page.main)
    } else {
        None
    };
    let text = range.map_or(page.text.as_str(), |range| &page.text[range]);
    Ok(text.trim().to_owned())
}

#[derive(Default)]
struct Page {
    text: String,
    article: Option<Range<usize>>,
    main: Option<Range<usize>>,
}

impl Page {
    fn newline(&mut self) {
        if self.text.ends_with(' ') {
            self.text.pop();
        }
        if !self.text.is_empty() && !self.text.ends_with('\n') {
            self.text.push('\n');
        }
    }

    fn visit(&mut self, el: ElementRef<'_>, depth: usize, in_story: bool) -> Result<()> {
        ensure!(depth <= 128, "HTML is nested too deeply");
        let name = el.value().name();
        let role = el.attr("role").unwrap_or_default();
        if matches!(
            name,
            "head"
                | "script"
                | "style"
                | "noscript"
                | "template"
                | "svg"
                | "canvas"
                | "nav"
                | "aside"
                | "footer"
                | "form"
                | "button"
                | "iframe"
                | "dialog"
                | "menu"
                | "select"
                | "textarea"
        ) || (name == "header" && !in_story)
            || matches!(
                role,
                "navigation" | "banner" | "contentinfo" | "complementary" | "dialog" | "search"
            )
            || el.attr("hidden").is_some()
            || el.attr("aria-hidden") == Some("true")
            || el.attr("style").is_some_and(|style| {
                style
                    .split(';')
                    .filter_map(|rule| rule.split_once(':'))
                    .any(|(key, value)| {
                        let value = value.split('!').next().unwrap_or_default().trim();
                        (key.trim().eq_ignore_ascii_case("display")
                            && value.eq_ignore_ascii_case("none"))
                            || (key.trim().eq_ignore_ascii_case("visibility")
                                && value.eq_ignore_ascii_case("hidden"))
                    })
            })
            || el.value().classes().chain(el.attr("id")).any(|class| {
                matches!(
                    class,
                    "ad" | "ads"
                        | "advertisement"
                        | "sidebar"
                        | "nav"
                        | "navigation"
                        | "site-header"
                        | "site-footer"
                        | "cookie-consent"
                        | "share-buttons"
                        | "menu"
                        | "comments"
                        | "share"
                        | "social"
                        | "related"
                        | "cookie-banner"
                        | "newsletter"
                        | "breadcrumb"
                        | "breadcrumbs"
                )
            })
        {
            return Ok(());
        }
        let article = name == "article" || role == "article";
        let main = name == "main" || role == "main";
        let block = matches!(
            name,
            "h1" | "h2"
                | "h3"
                | "h4"
                | "h5"
                | "h6"
                | "p"
                | "div"
                | "section"
                | "li"
                | "br"
                | "hr"
                | "blockquote"
                | "pre"
                | "header"
                | "td"
                | "th"
                | "figure"
                | "figcaption"
                | "dt"
                | "dd"
        ) || article
            || main;
        if block {
            self.newline();
        }
        let start = self.text.len();
        for node in el.children() {
            if let Some(child) = ElementRef::wrap(node) {
                self.visit(child, depth + 1, in_story || article || main)?;
            } else if let Some(text) = node.value().as_text() {
                for c in text.chars() {
                    if !c.is_whitespace() {
                        self.text.push(c);
                    } else if !self.text.is_empty() && !self.text.ends_with([' ', '\n']) {
                        self.text.push(' ');
                    }
                }
            }
        }
        if block {
            self.newline();
        }
        // Keep ranges instead of copying nested candidates. EPUB chapters use the entire body.
        if article || main {
            let candidate = start..self.text.len();
            let best = if article {
                &mut self.article
            } else {
                &mut self.main
            };
            if candidate.len() > best.as_ref().map_or(0, Range::len) {
                *best = Some(candidate);
            }
        }
        Ok(())
    }
}
