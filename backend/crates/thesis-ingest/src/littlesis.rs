//! LittleSis bulk data (<https://littlesis.org/database/public_data>, CC BY-SA 4.0): exact
//! identifiers that bridge LittleSis entities to known entities, and the ownership, hierarchy and
//! donation relationships that become candidate claims. Entities are never matched by name.

use std::fmt;
use std::io::Read;

use serde::de::{DeserializeOwned, SeqAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{json, Value};

use crate::source_url_guard::normalize_host;

/// Licence of the bulk data; every stored document records it.
pub const LICENSE: &str = "CC BY-SA 4.0";
/// Download location of the bulk files.
pub const BULK_BASE_URL: &str = "https://littlesis.org/database/public_data";
/// Entity bulk file name.
pub const ENTITIES_FILE: &str = "entities.json.gz";
/// Relationship bulk file name.
pub const RELATIONSHIPS_FILE: &str = "relationships.json.gz";

const DONATION: i64 = 5;
const OWNERSHIP: i64 = 10;
const HIERARCHY: i64 = 11;

/// One LittleSis entity, reduced to its name, kind and bridge identifiers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entity {
    /// LittleSis entity id.
    pub id: i64,
    /// Display name.
    pub name: String,
    /// Whether LittleSis types the entity as a person rather than an organization.
    pub person: bool,
    /// Website host, lowercased and without `www.`.
    pub website_host: Option<String>,
    /// SEC Central Index Key without leading zeros.
    pub sec_cik: Option<String>,
    /// IRS Employer Identification Number as nine digits, from an `IRS EIN` alias.
    pub ein: Option<String>,
}

#[derive(Deserialize)]
struct RawEntity {
    id: i64,
    name: Option<String>,
    website: Option<String>,
    primary_ext: Option<String>,
    #[serde(default)]
    aliases: Vec<String>,
    extensions: Option<Value>,
}

/// The fields of one LittleSis relationship that claims are built from.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
pub struct Relationship {
    /// LittleSis relationship id.
    pub id: i64,
    /// First entity; its role depends on the category.
    pub entity1_id: i64,
    /// Second entity.
    pub entity2_id: i64,
    /// LittleSis relationship category.
    pub category_id: i64,
    /// LittleSis's sentence for the relationship.
    pub description: Option<String>,
    /// Role of the first entity, as LittleSis words it.
    pub description1: Option<String>,
    /// Role of the second entity.
    pub description2: Option<String>,
    /// Donation amount, when recorded.
    pub amount: Option<Value>,
    /// Currency of `amount`.
    pub currency: Option<String>,
    /// Start date; LittleSis writes unknown parts as `00`.
    pub start_date: Option<String>,
    /// End date.
    pub end_date: Option<String>,
    /// Whether LittleSis marks the relationship as current.
    pub is_current: Option<bool>,
}

/// A relationship as a spine claim: `subject` is owned by, is part of, or is funded by `object`.
#[derive(Clone, Debug, PartialEq)]
pub struct ClaimEdge {
    /// LittleSis id of the owned, child or funded entity.
    pub subject: i64,
    /// LittleSis id of the owner, parent or donor.
    pub object: i64,
    /// Spine predicate.
    pub predicate: &'static str,
    /// Spine qualifiers.
    pub qualifiers: Value,
}

#[derive(Deserialize)]
struct Record<T> {
    attributes: T,
}

struct EachRecord<T, F> {
    each: F,
    marker: std::marker::PhantomData<T>,
}

impl<'de, T, F> Visitor<'de> for EachRecord<T, F>
where
    T: DeserializeOwned,
    F: FnMut(T),
{
    type Value = u64;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a JSON array of LittleSis records")
    }

    fn visit_seq<A: SeqAccess<'de>>(mut self, mut seq: A) -> Result<u64, A::Error> {
        let mut count = 0;
        while let Some(record) = seq.next_element::<Record<T>>()? {
            (self.each)(record.attributes);
            count += 1;
        }
        Ok(count)
    }
}

/// Stream the `attributes` of every record in a bulk file's JSON array, one at a time, so a
/// file never has to fit in memory. Returns the number of records read.
fn for_each_record<T, F>(reader: impl Read, each: F) -> Result<u64, String>
where
    T: DeserializeOwned,
    F: FnMut(T),
{
    let mut deserializer = serde_json::Deserializer::from_reader(std::io::BufReader::new(reader));
    let count = deserializer
        .deserialize_seq(EachRecord {
            each,
            marker: std::marker::PhantomData,
        })
        .map_err(|error| error.to_string())?;
    deserializer.end().map_err(|error| error.to_string())?;
    Ok(count)
}

/// Stream every entity of an (already decompressed) entity bulk file.
pub fn for_each_entity(reader: impl Read, mut each: impl FnMut(Entity)) -> Result<u64, String> {
    for_each_record(reader, |raw: RawEntity| {
        if let Some(entity) = entity_from_raw(raw) {
            each(entity);
        }
    })
}

/// Stream every relationship of an (already decompressed) relationship bulk file.
pub fn for_each_relationship(
    reader: impl Read,
    each: impl FnMut(Relationship),
) -> Result<u64, String> {
    for_each_record(reader, each)
}

fn entity_from_raw(raw: RawEntity) -> Option<Entity> {
    let name = raw.name?.trim().to_owned();
    if name.is_empty() {
        return None;
    }
    let sec_cik = raw
        .extensions
        .as_ref()
        .and_then(|extensions| extensions.pointer("/PublicCompany/sec_cik"))
        .and_then(|cik| match cik {
            Value::Number(number) => Some(number.to_string()),
            Value::String(text) => Some(text.clone()),
            _ => None,
        })
        .and_then(|cik| normalize_cik(&cik));
    Some(Entity {
        id: raw.id,
        name,
        person: raw.primary_ext.as_deref() == Some("Person"),
        website_host: raw.website.as_deref().and_then(website_host),
        sec_cik,
        ein: raw.aliases.iter().find_map(|alias| ein_alias(alias)),
    })
}

/// The host of a LittleSis `website` value, which may lack a scheme.
pub fn website_host(website: &str) -> Option<String> {
    let website = website.trim();
    if website.is_empty() {
        return None;
    }
    let with_scheme = if website.contains("://") {
        website.to_owned()
    } else {
        format!("https://{website}")
    };
    let host = url::Url::parse(&with_scheme).ok()?.host_str()?.to_owned();
    let host = normalize_host(&host);
    host.contains('.').then_some(host)
}

fn normalize_cik(raw: &str) -> Option<String> {
    let digits = raw.trim().trim_start_matches('0');
    (!digits.is_empty() && digits.len() <= 10 && digits.bytes().all(|b| b.is_ascii_digit()))
        .then(|| digits.to_owned())
}

/// The EIN in an alias of the form `IRS EIN 12-3456789`.
fn ein_alias(alias: &str) -> Option<String> {
    let digits: String = alias
        .strip_prefix("IRS EIN ")?
        .chars()
        .filter(|character| *character != '-')
        .collect();
    (digits.len() == 9 && digits.bytes().all(|b| b.is_ascii_digit())).then_some(digits)
}

/// The claim a relationship supports, if its category is one the spine records. LittleSis words
/// ownership as "entity1 is an owner of entity2", hierarchy as "entity1 (the child) and entity2
/// (the parent)", and donations as "entity1 gave money to entity2".
pub fn claim_edge(relationship: &Relationship) -> Option<ClaimEdge> {
    if relationship.entity1_id == relationship.entity2_id {
        return None;
    }
    let (subject, object, predicate, mut qualifiers) = match relationship.category_id {
        OWNERSHIP => (
            relationship.entity2_id,
            relationship.entity1_id,
            "directly_owns",
            json!({ "direct": true, "interest": "economic" }),
        ),
        HIERARCHY => (
            relationship.entity1_id,
            relationship.entity2_id,
            "directly_owns",
            json!({ "direct": true, "interest": "organizational_hierarchy" }),
        ),
        DONATION => (
            relationship.entity2_id,
            relationship.entity1_id,
            "funded_by",
            json!({}),
        ),
        _ => return None,
    };
    if let Some(amount) = relationship
        .amount
        .as_ref()
        .filter(|amount| !amount.is_null())
    {
        qualifiers["amount"] = amount.clone();
    }
    for (key, value) in [
        ("currency", &relationship.currency),
        ("start_date", &relationship.start_date),
        ("end_date", &relationship.end_date),
    ] {
        if let Some(value) = value.as_deref().filter(|value| !value.trim().is_empty()) {
            qualifiers[key] = json!(value);
        }
    }
    if let Some(current) = relationship.is_current {
        qualifiers["is_current"] = json!(current);
    }
    Some(ClaimEdge {
        subject,
        object,
        predicate,
        qualifiers,
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{claim_edge, for_each_entity, for_each_relationship, website_host, Relationship};

    fn relationship(category_id: i64) -> Relationship {
        Relationship {
            id: 9,
            entity1_id: 1,
            entity2_id: 2,
            category_id,
            description: None,
            description1: None,
            description2: None,
            amount: None,
            currency: None,
            start_date: None,
            end_date: None,
            is_current: None,
        }
    }

    #[test]
    fn each_category_points_from_the_owned_child_or_funded_entity_to_its_counterpart() {
        let owner = claim_edge(&relationship(10)).expect("ownership");
        assert_eq!(
            (owner.subject, owner.object, owner.predicate),
            (2, 1, "directly_owns")
        );
        let parent = claim_edge(&relationship(11)).expect("hierarchy");
        assert_eq!(
            (parent.subject, parent.object),
            (1, 2),
            "entity1 is the child"
        );
        assert_eq!(parent.qualifiers["interest"], "organizational_hierarchy");
        let mut gift = relationship(5);
        gift.amount = Some(json!(250000));
        gift.currency = Some("usd".to_owned());
        gift.start_date = Some("2019-00-00".to_owned());
        gift.end_date = Some(" ".to_owned());
        let funder = claim_edge(&gift).expect("donation");
        assert_eq!(
            (funder.subject, funder.object, funder.predicate),
            (2, 1, "funded_by")
        );
        assert_eq!(
            funder.qualifiers,
            json!({ "amount": 250000, "currency": "usd", "start_date": "2019-00-00" })
        );
        assert!(
            claim_edge(&relationship(1)).is_none(),
            "positions are not claims"
        );
        let mut own = relationship(10);
        own.entity2_id = 1;
        assert!(claim_edge(&own).is_none(), "a self-relationship is dropped");
    }

    #[test]
    fn entities_stream_with_exact_bridge_identifiers() {
        let bulk = br#"[
            {"type":"entities","id":1,"attributes":{"id":1,"name":"Example Media Inc.","website":"https://WWW.Example.org/about","primary_ext":"Org","aliases":["Example","IRS EIN 12-3456789"],"extensions":{"PublicCompany":{"ticker":"EX","sec_cik":"0000104169"}}}},
            {"type":"entities","id":2,"attributes":{"id":2,"name":"A. Person","website":null,"primary_ext":"Person","aliases":[],"extensions":{}}},
            {"type":"entities","id":3,"attributes":{"id":3,"name":"  ","website":"example.net","primary_ext":"Org"}}
        ]"#;
        let mut entities = Vec::new();
        let read = for_each_entity(&bulk[..], |entity| entities.push(entity)).expect("stream");
        assert_eq!(read, 3);
        assert_eq!(entities.len(), 2, "a nameless entity is skipped");
        assert_eq!(entities[0].website_host.as_deref(), Some("example.org"));
        assert_eq!(entities[0].sec_cik.as_deref(), Some("104169"));
        assert_eq!(entities[0].ein.as_deref(), Some("123456789"));
        assert!(!entities[0].person && entities[1].person);
        assert_eq!(entities[1].website_host, None);
        assert_eq!(
            website_host("example.net/path").as_deref(),
            Some("example.net")
        );
        assert_eq!(website_host("localhost"), None);
    }

    #[test]
    fn relationships_stream_and_malformed_files_are_errors() {
        let bulk = br#"[{"type":"relationships","id":7,"attributes":{"id":7,"entity1_id":3,"entity2_id":4,"category_id":5,"amount":10,"description":"A gave money to B","extra":{"nested":[1,2]}},"self":"https://littlesis.org/relationships/7"}]"#;
        let mut relationships = Vec::new();
        assert_eq!(
            for_each_relationship(&bulk[..], |relationship| relationships.push(relationship)),
            Ok(1)
        );
        assert_eq!(relationships[0].amount, Some(json!(10)));
        assert!(for_each_relationship(&b"[{\"attributes\":"[..], |_| {}).is_err());
        assert!(for_each_relationship(&b"[] trailing"[..], |_| {}).is_err());
    }
}
