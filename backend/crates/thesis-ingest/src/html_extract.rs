use std::collections::HashSet;

use scraper::{ElementRef, Html, Selector};

use crate::cleaner::clean_html;

/// Result of extracting structured content from an HTML article page.
#[derive(Debug, Default)]
pub struct ArticleExtraction {
    /// Full article body text, with paragraphs separated by double newlines.
    pub text: String,
    /// Article title from `<title>`, `og:title`, or `twitter:title`.
    pub title: Option<String>,
    /// Author names from `<meta>` author tags.
    pub authors: Vec<String>,
    /// Publication date from `article:published_time` or similar `<meta>`
    /// tags.
    pub publish_date: Option<String>,
    /// URL of the lead image from `og:image` or `twitter:image`.
    pub top_image: Option<String>,
    /// All `<img>` source URLs found in the document.
    pub images: Vec<String>,
    /// Meta description from `description`, `og:description`, or
    /// `twitter:description`.
    pub meta_description: Option<String>,
}

/// Result of extracting social-media image URLs from an HTML document.
#[derive(Debug, Default)]
pub struct OgImageExtraction {
    /// URL of the highest-priority image candidate.
    pub image_url: Option<String>,
    /// All image candidates found, ordered by source priority.
    pub candidates: Vec<ImageCandidate>,
}

/// One candidate image URL with its discovery source and priority rank.
#[derive(Debug, Clone)]
pub struct ImageCandidate {
    /// Absolute or relative URL of the image.
    pub url: String,
    /// Source tag from which the image was extracted (e.g. `og:image`,
    /// `twitter:image`, `link:image_src`).
    pub source: String,
    /// Priority rank (lower is better, 1 = og:image, 2 = twitter:image, 3 =
    /// link:image_src).
    pub priority: usize,
}

fn selector(selector: &str) -> Option<Selector> {
    Selector::parse(selector).ok()
}

fn meta_contents(document: &Html, selector_str: &str) -> Vec<String> {
    let Some(sel) = selector(selector_str) else {
        return Vec::new();
    };

    document
        .select(&sel)
        .filter_map(|el| el.value().attr("content").map(|val| val.to_string()))
        .filter(|val| !val.trim().is_empty())
        .collect()
}

fn first_meta_content(document: &Html, selectors: &[&str]) -> Option<String> {
    for selector_str in selectors {
        for value in meta_contents(document, selector_str) {
            let cleaned = value.trim();
            if !cleaned.is_empty() {
                return Some(cleaned.to_string());
            }
        }
    }
    None
}

fn collect_meta_contents(document: &Html, selectors: &[&str]) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut results = Vec::new();
    for selector_str in selectors {
        for value in meta_contents(document, selector_str) {
            let cleaned = value.trim();
            if cleaned.is_empty() {
                continue;
            }
            if seen.insert(cleaned.to_string()) {
                results.push(cleaned.to_string());
            }
        }
    }
    results
}

fn extract_title(document: &Html) -> Option<String> {
    if let Some(meta_title) = first_meta_content(
        document,
        &["meta[property='og:title']", "meta[name='twitter:title']"],
    ) {
        return Some(meta_title);
    }

    let sel = selector("title")?;
    document
        .select(&sel)
        .next()
        .map(|el| clean_html(&el.text().collect::<Vec<_>>().join(" ")))
        .filter(|val| !val.is_empty())
}

fn extract_meta_description(document: &Html) -> Option<String> {
    first_meta_content(
        document,
        &[
            "meta[name='description']",
            "meta[property='og:description']",
            "meta[name='twitter:description']",
        ],
    )
}

fn extract_publish_date(document: &Html) -> Option<String> {
    first_meta_content(
        document,
        &[
            "meta[property='article:published_time']",
            "meta[name='pubdate']",
            "meta[name='date']",
            "meta[itemprop='datePublished']",
            "meta[name='DC.date.issued']",
        ],
    )
}

fn extract_authors(document: &Html) -> Vec<String> {
    collect_meta_contents(
        document,
        &[
            "meta[name='author']",
            "meta[property='article:author']",
            "meta[name='parsely-author']",
        ],
    )
}

fn extract_top_image(document: &Html) -> Option<String> {
    first_meta_content(
        document,
        &["meta[property='og:image']", "meta[name='twitter:image']"],
    )
}

fn extract_images(document: &Html) -> Vec<String> {
    let Some(sel) = selector("img") else {
        return Vec::new();
    };
    let mut seen = HashSet::new();
    let mut images = Vec::new();
    for img in document.select(&sel) {
        if let Some(src) = img.value().attr("src") {
            let cleaned = src.trim();
            if cleaned.is_empty() {
                continue;
            }
            if seen.insert(cleaned.to_string()) {
                images.push(cleaned.to_string());
            }
        }
    }
    images
}

/// Elements whose paragraphs are page controls, not story text.
const CONTROL_TAGS: [&str; 4] = ["button", "nav", "aside", "form"];
/// Class name segments (split on `-` and `_`) of share, save and sign-up widgets: Al Jazeera's
/// `rich-share` and `update-reading-list` put "Share" and "Save" labels in `<p>` elements.
const WIDGET_CLASS_WORDS: [&str; 6] = [
    "share",
    "sharing",
    "social",
    "newsletter",
    "reading",
    "bookmark",
];

/// Whether `paragraph` sits in a control or a share, save or sign-up widget.
fn is_page_control(paragraph: ElementRef<'_>) -> bool {
    std::iter::once(paragraph)
        .chain(paragraph.ancestors().filter_map(ElementRef::wrap))
        .any(|element| {
            let element = element.value();
            CONTROL_TAGS.contains(&element.name())
                || element.classes().any(|class| {
                    class.split(['-', '_']).any(|word| {
                        WIDGET_CLASS_WORDS.contains(&word.to_ascii_lowercase().as_str())
                    })
                })
        })
}

fn extract_text_from_selectors(document: &Html, selectors: &[&str]) -> String {
    for selector_str in selectors {
        let Some(sel) = selector(selector_str) else {
            continue;
        };
        let mut chunks = Vec::new();
        for el in document.select(&sel) {
            if is_page_control(el) {
                continue;
            }
            let text = el.text().collect::<Vec<_>>().join(" ");
            let cleaned = clean_html(&text);
            if !cleaned.is_empty() {
                chunks.push(cleaned);
            }
        }
        if !chunks.is_empty() {
            return chunks.join("\n\n");
        }
    }
    String::new()
}

/// Parses an HTML document and extracts article body text, title, authors,
/// publish date, lead image, all images, and meta description.
///
/// Body text extraction tries a prioritized list of article-specific CSS
/// selectors before falling back to generic paragraph selectors.
pub fn extract_article_from_html(html: &str) -> ArticleExtraction {
    let document = Html::parse_document(html);

    let text = extract_text_from_selectors(
        &document,
        &[
            "[itemprop='articleBody'] p",
            "[data-testid='article-body'] p",
            "[data-component='text-block'] p",
            "[role='article'] p",
            ".article-body p",
            ".article__body p",
            ".story-body p",
            ".caas-body p",
            "article p",
            "main p",
            "body p",
        ],
    );
    let title = extract_title(&document);
    let authors = extract_authors(&document);
    let publish_date = extract_publish_date(&document);
    let top_image = extract_top_image(&document);
    let images = extract_images(&document);
    let meta_description = extract_meta_description(&document);

    ArticleExtraction {
        text,
        title,
        authors,
        publish_date,
        top_image,
        images,
        meta_description,
    }
}

fn push_image_candidates(
    candidates: &mut Vec<ImageCandidate>,
    urls: Vec<String>,
    source: &str,
    priority: usize,
) {
    for url in urls {
        candidates.push(ImageCandidate {
            url,
            source: source.to_string(),
            priority,
        });
    }
}

fn push_link_image_candidates(document: &Html, candidates: &mut Vec<ImageCandidate>) {
    let Some(sel) = selector("link[rel='image_src']") else {
        return;
    };
    for link in document.select(&sel) {
        if let Some(href) = link.value().attr("href") {
            let cleaned = href.trim();
            if cleaned.is_empty() {
                continue;
            }
            candidates.push(ImageCandidate {
                url: cleaned.to_string(),
                source: "link:image_src".to_string(),
                priority: 3,
            });
        }
    }
}

/// Extracts Open Graph and Twitter image URLs from an HTML document, along
/// with link-rel image references, ranked by source priority.
pub fn extract_og_image_from_html(html: &str) -> OgImageExtraction {
    let document = Html::parse_document(html);
    let mut candidates = Vec::new();

    push_image_candidates(
        &mut candidates,
        meta_contents(&document, "meta[property='og:image']"),
        "og:image",
        1,
    );
    push_image_candidates(
        &mut candidates,
        meta_contents(&document, "meta[name='twitter:image']"),
        "twitter:image",
        2,
    );
    push_link_image_candidates(&document, &mut candidates);

    let image_url = candidates.first().map(|candidate| candidate.url.clone());

    OgImageExtraction {
        image_url,
        candidates,
    }
}

#[cfg(test)]
// What would be a cool idea here is that we make some test that take real articles like 20
// different articles from all different sources as different as you can get. Then test those real
// articles to make sure it pass, it would also be cool if this articles where to be different each
// type the test was ran so that you couldn't hardcode to match it making it's as univerisal as
// possible. Future Feature.
mod tests {
    use super::extract_article_from_html;

    #[test]
    fn extracts_itemprop_article_body_paragraphs() {
        let html = r#"
        <html>
            <head><title>Example</title></head>
            <body>
                <div itemprop="articleBody">
                    <p>First paragraph.</p>
                    <p>Second paragraph.</p>
                </div>
            </body>
        </html>
        "#;

        let extracted = extract_article_from_html(html);

        assert_eq!(extracted.text, "First paragraph.\n\nSecond paragraph.");
    }

    #[test]
    fn prefers_article_body_wrappers_over_generic_body_paragraphs() {
        let html = r#"
        <html>
            <head><title>Example</title></head>
            <body>
                <p>Navigation blurb.</p>
                <section class="article-body">
                    <p>Primary story paragraph.</p>
                </section>
            </body>
        </html>
        "#;

        let extracted = extract_article_from_html(html);

        assert_eq!(extracted.text, "Primary story paragraph.");
    }

    /// Al Jazeera's markup (2026-12): the "Save" and "Share" labels are `<p>` elements in the
    /// share bar inside `<main>`.
    #[test]
    fn share_and_save_labels_are_not_story_text() {
        let html = r#"
        <html><body><main>
            <div class="rich-share">
                <div class="rich-share__divider">
                    <div class="rich-share__wrapper"><div class="rich-share__button-wrapper">
                        <button aria-label="Share">icon</button>
                        <p class="rich-share__social-text">Share</p>
                    </div></div>
                    <div class="rich-share__update-reading-list-wrapper">
                        <div class="update-reading-list">
                            <p class="update-reading-list__button-text">Save</p>
                        </div>
                    </div>
                </div>
            </div>
            <p>The story's first paragraph.</p>
            <aside><p>Related: another story</p></aside>
            <form><p>Sign up for the newsletter</p></form>
            <p class="shared-history">Shareholders met on Monday.</p>
        </main></body></html>
        "#;

        let extracted = extract_article_from_html(html);

        assert_eq!(
            extracted.text,
            "The story's first paragraph.\n\nShareholders met on Monday."
        );
    }
}
