//! Topic-scoped mentions on official publisher pages, not verification of policy compliance.

use std::sync::LazyLock;

use regex::Regex;
use scraper::{ElementRef, Html, Selector};
use serde::Serialize;
use url::Url;

/// A cited mention found in visible text within a policy-topic context.
#[derive(Clone, Debug, Serialize)]
pub struct PolicyMention {
    /// Stable signal identifier.
    pub id: &'static str,
    /// Human-readable signal name.
    pub label: &'static str,
    /// Matched text from the original page.
    pub matched_term: String,
    /// Short visible excerpt containing the match.
    pub excerpt: String,
}

/// Visible page text and its topic-scoped mentions.
pub struct PolicyPageScan {
    /// Whitespace-normalized visible text, excluding navigation and hidden markup.
    pub text: String,
    /// Mentions; these do not establish that a policy exists or is followed.
    pub mentions: Vec<PolicyMention>,
}

struct Signal {
    id: &'static str,
    label: &'static str,
    pattern: Regex,
}

static SIGNALS: LazyLock<Vec<Signal>> = LazyLock::new(|| {
    [
        ("editorial_independence", "Editorial independence", r"editorial(?:ly)?[\s-]+independen(?:ce|t)|independent[\s-]+(?:journalism|newsroom)"),
        ("ethics_standards", "Ethics or standards", r"ethics|code[\s-]+of[\s-]+conduct|editorial[\s-]+(?:standards|guidelines)|journalistic[\s-]+standards"),
        ("corrections_process", "Corrections process", r"corrections?|correct[\s-]+errors|clarifications?"),
        ("ownership_disclosure", "Ownership disclosure", r"ownership|owned[\s-]+by|parent[\s-]+(?:company|organization)|subsidiar(?:y|ies)"),
        ("funding_disclosure", "Funding disclosure", r"funded[\s-]+by|funding|donors?|grants?|advertising[\s-]+revenue"),
        ("staff_or_bylines", "Staff or byline disclosure", r"masthead|staff|authors?|reporters?|bylines?"),
        ("anonymous_sources_policy", "Anonymous sources policy", r"(?:anonymous|unnamed|confidential)[\s-]+sources?|on[\s-]+background"),
        ("ai_or_synthetic_media_policy", "AI or synthetic media policy", r"artificial[\s-]+intelligence|generative[\s-]+ai|ai[\s-]+generated|synthetic[\s-]+media"),
        ("conflicts_policy", "Conflicts disclosure", r"conflicts?[\s-]+of[\s-]+interest|recusal"),
    ]
    .into_iter()
    .map(|(id, label, pattern)| Signal {
        id,
        label,
        pattern: Regex::new(&format!(r"(?i)\b(?:{pattern})\b")).expect("static policy expression"),
    })
    .collect()
});

#[derive(Default)]
struct Sections {
    headings: Vec<(u8, String)>,
    text: String,
    sections: Vec<(String, String)>,
}

impl Sections {
    fn flush(&mut self) {
        if self.text.is_empty() {
            return;
        }
        let scope = self
            .headings
            .iter()
            .map(|(_, text)| text.as_str())
            .collect::<Vec<_>>()
            .join(" ");
        self.sections.push((scope, std::mem::take(&mut self.text)));
    }

    fn visit(&mut self, element: ElementRef<'_>) {
        if excluded(element) {
            return;
        }
        if let Some(level) = heading_level(element.value().name()) {
            self.flush();
            self.headings.retain(|(parent, _)| *parent < level);
            self.headings.push((level, visible_text(element)));
        }
        for child in element.children() {
            if let Some(element) = ElementRef::wrap(child) {
                self.visit(element);
            } else if let Some(text) = child.value().as_text() {
                append_text(&mut self.text, text);
            }
        }
    }
}

fn excluded(element: ElementRef<'_>) -> bool {
    matches!(
        element.value().name(),
        "head" | "script" | "style" | "nav" | "footer" | "header" | "noscript" | "template"
    ) || element.attr("hidden").is_some()
        || element.attr("aria-hidden") == Some("true")
}

fn heading_level(name: &str) -> Option<u8> {
    match name {
        "h1" => Some(1),
        "h2" => Some(2),
        "h3" => Some(3),
        "h4" => Some(4),
        "h5" => Some(5),
        "h6" => Some(6),
        _ => None,
    }
}

fn append_text(output: &mut String, text: &str) {
    for word in text.split_whitespace() {
        if !output.is_empty() {
            output.push(' ');
        }
        output.push_str(word);
    }
}

fn visible_text(element: ElementRef<'_>) -> String {
    let mut output = String::new();
    for node in element.descendants() {
        if node.ancestors().filter_map(ElementRef::wrap).any(excluded) {
            continue;
        }
        if let Some(text) = node.value().as_text() {
            append_text(&mut output, text);
        }
    }
    output
}

fn excerpt(text: &str, start: usize, end: usize) -> String {
    let left = text[..start]
        .char_indices()
        .rev()
        .nth(70)
        .map_or(0, |(index, _)| index);
    let right = text[end..]
        .char_indices()
        .nth(130)
        .map_or(text.len(), |(index, _)| end + index);
    text[left..right].to_owned()
}

/// Scan an official page using its path, document title, or heading hierarchy as topic scope.
/// Callers must independently validate the URL and bound the fetched HTML size.
pub fn scan_policy_page(url: &str, html: &str) -> PolicyPageScan {
    let document = Html::parse_document(html);
    let title_selector = Selector::parse("title").expect("static title selector");
    let title = document
        .select(&title_selector)
        .next()
        .map(|element| element.text().collect::<Vec<_>>().join(" "))
        .unwrap_or_default();
    let path = Url::parse(url)
        .ok()
        .map(|url| url.path().replace(['/', '_', '-'], " "))
        .unwrap_or_default();
    let global_scope = format!("{path} {title}");
    let mut sections = Sections::default();
    sections.visit(document.root_element());
    sections.flush();
    let mut mentions = Vec::new();
    for signal in SIGNALS.iter() {
        for (scope, text) in &sections.sections {
            if !signal.pattern.is_match(&global_scope) && !signal.pattern.is_match(scope) {
                continue;
            }
            if let Some(found) = signal.pattern.find(text) {
                mentions.push(PolicyMention {
                    id: signal.id,
                    label: signal.label,
                    matched_term: found.as_str().to_owned(),
                    excerpt: excerpt(text, found.start(), found.end()),
                });
                break;
            }
        }
    }
    PolicyPageScan {
        text: sections
            .sections
            .into_iter()
            .map(|(_, text)| text)
            .collect::<Vec<_>>()
            .join(" "),
        mentions,
    }
}

#[cfg(test)]
mod tests {
    use super::scan_policy_page;

    #[test]
    fn generic_about_copy_and_hidden_topics_are_not_policy_evidence() {
        let scan = scan_policy_page("https://example.org/about", "<title>About us</title><nav>Corrections policy</nav><script>ethics</script><h2 hidden>Funding</h2><p>Updated hourly. Contact staff. We make corrections.</p>");
        assert!(scan.mentions.is_empty());
        assert!(!scan.text.contains("policy"));
    }

    #[test]
    fn heading_scope_survives_long_pages_but_not_a_sibling_heading() {
        let html = format!("<p>{}</p><h2>Corrections</h2><p>We correct errors promptly.</p><h2>Products</h2><p>Funding and staff services.</p>", "Intro ".repeat(200));
        let scan = scan_policy_page("https://example.org/about", &html);
        assert_eq!(scan.mentions.len(), 1);
        assert_eq!(scan.mentions[0].id, "corrections_process");
        assert!(scan.mentions[0].excerpt.contains("correct"));
    }

    #[test]
    fn path_and_title_scope_require_visible_mentions_with_unicode_safe_excerpts() {
        let scan = scan_policy_page("https://example.org/corrections-policy", "<title>Editorial independence</title><p>İ新聞: Our corrections are listed here; editorial independence matters.</p>");
        assert_eq!(scan.mentions.len(), 2);
        assert!(scan
            .mentions
            .iter()
            .all(|mention| mention.excerpt.contains("İ新聞")));
        assert!(scan_policy_page(
            "https://example.org/corrections",
            "<p>No details published.</p>"
        )
        .mentions
        .is_empty());
    }
}
