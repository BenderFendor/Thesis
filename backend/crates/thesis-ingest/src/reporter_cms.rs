//! Publisher CMS author discovery and cited candidate records.

use serde::Serialize;
use serde_json::Value;
use url::Url;

/// A public CMS endpoint supported by author discovery.
#[derive(Clone, Copy, Debug)]
pub enum Platform {
    /// WordPress REST users endpoint.
    Wordpress,
    /// Drupal JSON:API users endpoint.
    Drupal,
}

impl Platform {
    /// Construct the query without allowing the name to alter endpoint parameters.
    pub fn search_url(self, base: &Url, name: &str) -> Option<Url> {
        if !matches!(base.scheme(), "http" | "https")
            || base.host_str().is_none()
            || !base.username().is_empty()
            || base.password().is_some()
            || name.trim().is_empty()
        {
            return None;
        }
        let mut url = base.clone();
        let suffix = match self {
            Self::Wordpress => "/wp-json/wp/v2/users",
            Self::Drupal => "/jsonapi/user/user",
        };
        url.set_path(&format!("{}{suffix}", base.path().trim_end_matches('/')));
        url.set_query(None);
        url.set_fragment(None);
        match self {
            Self::Wordpress => {
                url.query_pairs_mut()
                    .append_pair("search", name)
                    .append_pair("per_page", "3");
            }
            Self::Drupal => {
                url.query_pairs_mut().append_pair("filter[name]", name);
            }
        }
        Some(url)
    }
}

/// A publisher-provided assertion about a matching display name, not verified identity.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Claim {
    /// Legacy reporter claim category (`bio` or `sameAs`).
    pub claim_type: &'static str,
    /// Publisher-provided description or author URL.
    pub claim_value: String,
    /// CMS that supplied the assertion.
    pub source_type: &'static str,
    /// Exact endpoint response citation, including encoded query parameters.
    pub source_url: String,
    /// Captured legacy confidence; not an evidence-policy acceptance decision.
    pub confidence: f64,
}

/// Normalize matching records from a captured CMS response.
///
/// Case-insensitive substring matching preserves the legacy discovery rule. A match
/// remains a candidate and must not link same-name people or upgrade identity tiers.
pub fn parse_claims(
    platform: Platform,
    payload: &Value,
    base: &Url,
    name: &str,
    source_url: &str,
) -> Vec<Claim> {
    let name = name.to_lowercase();
    if name.trim().is_empty() {
        return Vec::new();
    }
    let rows = match platform {
        Platform::Wordpress => payload.as_array(),
        Platform::Drupal => payload.get("data").and_then(Value::as_array),
    };
    rows.into_iter()
        .flatten()
        .flat_map(|row| match platform {
            Platform::Wordpress => wordpress_claims(row, base, &name, source_url),
            Platform::Drupal => drupal_claims(row, &name, source_url),
        })
        .collect()
}

fn text<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value
        .get(key)?
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

fn claim(kind: &'static str, value: &str, source: &'static str, url: &str) -> Claim {
    Claim {
        claim_type: kind,
        claim_value: value.to_owned(),
        source_type: source,
        source_url: url.to_owned(),
        confidence: if kind == "sameAs" { 0.8 } else { 0.7 },
    }
}

fn wordpress_claims(row: &Value, base: &Url, name: &str, url: &str) -> Vec<Claim> {
    if !text(row, "name").is_some_and(|display| display.to_lowercase().contains(name)) {
        return Vec::new();
    }
    let mut claims = Vec::new();
    if let Some(bio) = text(row, "description") {
        claims.push(claim("bio", bio, "cms_wordpress", url));
    }
    let author_url = text(row, "link").map(str::to_owned).or_else(|| {
        let slug = text(row, "slug")?;
        let mut author = base.clone();
        author.set_query(None);
        author.set_fragment(None);
        author
            .path_segments_mut()
            .ok()?
            .pop_if_empty()
            .push("author")
            .push(slug);
        Some(author.to_string())
    });
    if let Some(author_url) = author_url {
        claims.push(claim("sameAs", &author_url, "cms_wordpress", url));
    }
    claims
}

fn drupal_claims(row: &Value, name: &str, url: &str) -> Vec<Claim> {
    let Some(attrs) = row.get("attributes") else {
        return Vec::new();
    };
    let display = text(attrs, "display_name").or_else(|| text(attrs, "name"));
    if !display.is_some_and(|display| display.to_lowercase().contains(name)) {
        return Vec::new();
    }
    text(attrs, "field_biography")
        .or_else(|| text(attrs, "bio"))
        .map(|bio| vec![claim("bio", bio, "cms_drupal", url)])
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn wordpress_matches_names_and_keeps_cited_bio_and_author_links() {
        let base = Url::parse("https://publisher.test/news/").unwrap();
        let query = Platform::Wordpress.search_url(&base, "Ana & Bo").unwrap();
        let payload = json!([
            {"name":"ANA & BO, editor", "description":" A biography ", "link":"https://publisher.test/people/ana"},
            {"name":"Other Name", "description":"Not this author"},
            {"name":"Ana & Bo", "slug":"ana bo"},
            null, {"name":23, "description":"Invalid name"}
        ]);
        let claims = parse_claims(
            Platform::Wordpress,
            &payload,
            &base,
            "Ana & Bo",
            query.as_str(),
        );
        assert_eq!(
            claims
                .iter()
                .map(|c| (c.claim_type, c.claim_value.as_str()))
                .collect::<Vec<_>>(),
            [
                ("bio", "A biography"),
                ("sameAs", "https://publisher.test/people/ana"),
                ("sameAs", "https://publisher.test/news/author/ana%20bo"),
            ]
        );
        assert_eq!(claims[0].confidence, 0.7);
        assert_eq!(claims[1].confidence, 0.8);
        assert!(claims
            .iter()
            .all(|c| c.source_url == query.as_str() && c.source_type == "cms_wordpress"));
        assert!(
            parse_claims(Platform::Wordpress, &payload, &base, "  ", query.as_str()).is_empty()
        );
    }

    #[test]
    fn drupal_uses_display_and_bio_precedence_without_unrelated_people() {
        let base = Url::parse("https://publisher.test/").unwrap();
        let query = Platform::Drupal.search_url(&base, "Ana").unwrap();
        let payload = json!({"data":[
            {"attributes":{"display_name":"Ana Smith", "name":"Wrong", "field_biography":"Primary bio", "bio":"Fallback"}},
            {"attributes":{"name":"Ana Jones", "bio":"Fallback bio"}},
            {"attributes":{"display_name":"Other", "name":"Ana", "bio":"Must not match fallback"}},
            {"attributes":{"name":"Ana"}}, null, {"attributes":false}
        ]});
        let claims = parse_claims(Platform::Drupal, &payload, &base, "ANA", query.as_str());
        assert_eq!(
            claims
                .iter()
                .map(|c| c.claim_value.as_str())
                .collect::<Vec<_>>(),
            ["Primary bio", "Fallback bio"]
        );
        assert!(claims
            .iter()
            .all(|c| c.claim_type == "bio" && c.source_type == "cms_drupal"));
        assert!(
            parse_claims(Platform::Drupal, &json!([]), &base, "Ana", query.as_str()).is_empty()
        );
    }

    #[test]
    fn queries_preserve_base_paths_and_encode_names_without_parameter_injection() {
        let base = Url::parse("https://publisher.test/news/?old=1#fragment").unwrap();
        let query = Platform::Wordpress
            .search_url(&base, "Zoë &per_page=500")
            .unwrap();
        assert_eq!(query.path(), "/news/wp-json/wp/v2/users");
        assert_eq!(
            query.query_pairs().collect::<Vec<_>>(),
            [
                ("search".into(), "Zoë &per_page=500".into()),
                ("per_page".into(), "3".into())
            ]
        );
        assert!(query.fragment().is_none());
        let drupal = Platform::Drupal.search_url(&base, "A+B").unwrap();
        assert_eq!(
            drupal.query_pairs().collect::<Vec<_>>(),
            [("filter[name]".into(), "A+B".into())]
        );
        assert!(Platform::Wordpress
            .search_url(&Url::parse("https://user@publisher.test").unwrap(), "Ana")
            .is_none());
        assert!(Platform::Wordpress.search_url(&base, "").is_none());
    }
}
