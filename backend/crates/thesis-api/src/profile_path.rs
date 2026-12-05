//! Frontend paths of the pages that show one entity, as `profile_path` fields carry them.
//!
//! Each page takes its entity from a query parameter so the frontend can be a static export
//! (`docs/plans/android/00-plan.md`, phase 5). `frontend/lib/routes.ts` builds the same paths;
//! values are encoded as `URLSearchParams` encodes them.

fn with_parameter(path: &str, name: &str, value: &str) -> String {
    let query = form_urlencoded::Serializer::new(String::new())
        .append_pair(name, value)
        .finish();
    format!("{path}?{query}")
}

/// The wiki page of a news source, by catalog name.
pub fn source(name: &str) -> String {
    with_parameter("/wiki/source", "name", name)
}

/// The wiki page of an evidence organization, by evidence entity id.
pub fn organization(entity_id: &str) -> String {
    with_parameter("/wiki/organization", "id", entity_id)
}

/// The wiki page of an evidence person, by evidence entity id.
pub fn person(entity_id: &str) -> String {
    with_parameter("/wiki/person", "id", entity_id)
}

/// The wiki page of a reporter, by reporter id.
pub fn reporter(reporter_id: &str) -> String {
    with_parameter("/wiki/reporter", "id", reporter_id)
}

#[cfg(test)]
mod tests {
    #[test]
    fn values_are_encoded_like_url_search_params() {
        assert_eq!(
            super::source("Daily Beacon & Co"),
            "/wiki/source?name=Daily+Beacon+%26+Co"
        );
        assert_eq!(
            super::organization("ent_org"),
            "/wiki/organization?id=ent_org"
        );
        assert_eq!(super::person("ent/1"), "/wiki/person?id=ent%2F1");
        assert_eq!(super::reporter("17"), "/wiki/reporter?id=17");
    }
}
