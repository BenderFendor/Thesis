//! IRS Form 990-PF grants from a configured XML filing, joined by recipient EIN only.

use std::collections::{BTreeMap, BTreeSet};

use reqwest::Client;
use serde_json::json;
use thesis_db::{stable_hash, Database, SpineDocument, SpineStatement, StatementObject};
use thesis_ingest::irs_990pf::parse_irs_990pf_xml;

use crate::jobs::JobError;

use super::http_cache::{request_cached, FundingCacheRequest};
use super::{
    allowed_https_url, materialize, normalize_ein, parse_positive_amount, retryable, Tally,
    ASSERTED_BY, EXTRACTOR, MAX_RESPONSE_BYTES, METHOD_VERSION,
};

const IRS_990PF_ENV: &str = "SCOOP_FUNDING_IRS_990PF_URL";
const IRS_990PF_SOURCE: &str = "irs_990pf";

struct IrsGrantRecord<'a> {
    recipient_id: &'a str,
    funder_id: &'a str,
    funder_name: &'a str,
    document_id: &'a str,
    source_url: &'a str,
    body: &'a [u8],
    tax_year: Option<&'a str>,
    index: usize,
    grant: &'a IrsGrant,
}

#[derive(Clone, Debug, PartialEq)]
struct IrsGrant {
    recipient_ein: Option<String>,
    recipient_name: String,
    amount: String,
    purpose: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
struct Irs990Pf {
    filer_ein: Option<String>,
    filer_name: Option<String>,
    tax_year: Option<String>,
    grants: Vec<IrsGrant>,
}

fn parse_irs_xml(body: &[u8]) -> Result<Irs990Pf, String> {
    let filing = parse_irs_990pf_xml(body)?;
    Ok(Irs990Pf {
        filer_ein: filing.filer_ein.and_then(|raw| normalize_ein(&raw)),
        filer_name: filing.filer_name,
        tax_year: filing.tax_year,
        grants: filing
            .grants
            .into_iter()
            .filter_map(parse_irs_grant)
            .collect(),
    })
}

fn parse_irs_grant(group: BTreeMap<String, String>) -> Option<IrsGrant> {
    let recipient_ein = group.get("RecipientEIN").and_then(|raw| normalize_ein(raw));
    let recipient_name = group
        .get("BusinessNameLine1Txt")
        .or_else(|| group.get("RecipientBusinessName"))
        .map(|name| {
            group
                .get("BusinessNameLine2Txt")
                .filter(|line| !line.trim().is_empty())
                .map_or_else(
                    || name.trim().to_owned(),
                    |line| format!("{} {}", name.trim(), line.trim()),
                )
        })
        .unwrap_or_default();
    let amount = ["Amt", "GrantOrContributionAmt"]
        .iter()
        .find_map(|field| group.get(*field))
        .and_then(|raw| parse_positive_amount(raw))?;
    let purpose = group
        .get("GrantOrContributionPurposeTxt")
        .or_else(|| group.get("PurposeTxt"))
        .map(|purpose| purpose.trim().to_owned())
        .filter(|purpose| !purpose.is_empty());
    Some(IrsGrant {
        recipient_ein,
        recipient_name,
        amount,
        purpose,
    })
}

async fn record_irs_grant(
    database: &Database,
    record: IrsGrantRecord<'_>,
    tally: &mut Tally,
) -> Result<(), JobError> {
    let IrsGrantRecord {
        recipient_id,
        funder_id,
        funder_name,
        document_id,
        source_url,
        body,
        tax_year,
        index,
        grant,
    } = record;
    let qualifiers = json!({
        "amount": grant.amount,
        "currency": "USD",
        "period": tax_year.map(|year| format!("FY{year}")),
        "purpose": grant.purpose,
    });
    let recorded = database
        .record_statement(&SpineStatement {
            document: SpineDocument {
                id: document_id.to_owned(),
                source_url: source_url.to_owned(),
                document_type: "irs_990pf_grants".to_owned(),
                source_class: "government_record".to_owned(),
                title: Some(format!("IRS Form 990-PF grant filing for {funder_name}")),
            },
            raw_snapshot: body.to_vec(),
            retriever: "funding_ingest.irs_990pf".to_owned(),
            retriever_version: METHOD_VERSION.to_owned(),
            content_type: Some("application/xml".to_owned()),
            locator: json!({"grant_group_index": index, "recipient_ein": grant.recipient_ein}),
            structured_value: json!({
                "recipient_name": grant.recipient_name,
                "recipient_ein": grant.recipient_ein,
                "amount": grant.amount,
                "currency": "USD",
                "tax_year": tax_year,
                "purpose": grant.purpose,
            }),
            extractor: EXTRACTOR.to_owned(),
            extractor_version: METHOD_VERSION.to_owned(),
            reviewed_by: Some(ASSERTED_BY.to_owned()),
            subject_entity_id: recipient_id.to_owned(),
            predicate: "funded_by".to_owned(),
            object: StatementObject::Entity(funder_id.to_owned()),
            qualifiers,
            asserted_by: ASSERTED_BY.to_owned(),
            evidence_class: "government_record".to_owned(),
            method_version: METHOD_VERSION.to_owned(),
        })
        .await
        .map_err(retryable)?;
    tally.statements += 1;
    if materialize(database, &recorded.claim_id).await? {
        tally.accepted += 1;
    } else {
        tally.candidates += 1;
    }
    Ok(())
}

pub(super) async fn run_irs_990pf(
    database: &Database,
    http: &Client,
    tally: &mut Tally,
) -> Result<Option<String>, JobError> {
    let Some(configured_url) = std::env::var(IRS_990PF_ENV)
        .ok()
        .filter(|value| !value.trim().is_empty())
    else {
        return Ok(Some(format!(
            "{IRS_990PF_ENV} is not configured; IRS 990-PF ingestion is blocked"
        )));
    };
    let url = match allowed_https_url(&configured_url, &["www.irs.gov", "apps.irs.gov"]) {
        Ok(url) => url,
        Err(error) => {
            return Ok(Some(format!(
                "IRS 990-PF configured source is blocked: {}",
                error.message
            )));
        }
    };
    let cache_key = stable_hash(&[json!(url.as_str())])[..32].to_owned();
    let fetched = match request_cached(
        database,
        http.get(url.clone()),
        FundingCacheRequest {
            source: IRS_990PF_SOURCE,
            cache_key: &cache_key,
            request_url: url.as_str(),
            license: "public_domain",
            max_bytes: MAX_RESPONSE_BYTES,
        },
    )
    .await
    {
        Ok(fetched) => fetched,
        Err(error) if !error.retryable => {
            return Ok(Some(format!(
                "IRS 990-PF source is blocked: {}",
                error.message
            )));
        }
        Err(error) => return Err(error),
    };
    tally.stale_cache += u64::from(fetched.stale);
    if fetched
        .content_type
        .as_deref()
        .is_some_and(|content_type| content_type.to_ascii_lowercase().contains("zip"))
        || url.path().to_ascii_lowercase().ends_with(".zip")
    {
        return Ok(Some("IRS 990-PF bulk ZIP is configured, but this adapter accepts direct XML filings only; configure an XML URL".to_owned()));
    }
    let filing = match parse_irs_xml(&fetched.body) {
        Ok(filing) => filing,
        Err(error) => return Ok(Some(format!("IRS 990-PF XML is unavailable: {error}"))),
    };
    let Some(filer_ein) = filing.filer_ein.as_deref() else {
        return Ok(Some(
            "IRS 990-PF filing has no exact filer EIN; no funder claim was created".to_owned(),
        ));
    };
    if filing.grants.is_empty() {
        return Ok(None);
    }
    let funder_name = filing
        .filer_name
        .as_deref()
        .filter(|name| !name.trim().is_empty())
        .unwrap_or(filer_ein);
    let funder_id = database
        .resolve_external_entity("ein", filer_ein, "organization", funder_name)
        .await
        .map_err(retryable)?;
    let recipient_eins = filing
        .grants
        .iter()
        .filter_map(|grant| grant.recipient_ein.clone())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect::<Vec<_>>();
    let recipients = database
        .funding_entities_by_external_ids("ein", &recipient_eins)
        .await
        .map_err(retryable)?;
    let document_id = format!("doc_irs_990pf_{}", &cache_key[..32]);
    for (index, grant) in filing.grants.iter().enumerate() {
        let Some(ein) = grant.recipient_ein.as_ref() else {
            tally.unresolved += 1;
            continue;
        };
        let Some(recipient_id) = recipients.get(ein) else {
            tally.unresolved += 1;
            continue;
        };
        record_irs_grant(
            database,
            IrsGrantRecord {
                recipient_id,
                funder_id: &funder_id,
                funder_name,
                document_id: &document_id,
                source_url: url.as_str(),
                body: &fetched.body,
                tax_year: filing.tax_year.as_deref(),
                index,
                grant,
            },
            tally,
        )
        .await?;
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::parse_irs_xml;

    #[test]
    fn irs_xml_fixture_joins_only_explicit_recipient_ein_and_preserves_grant_fields() {
        let xml = br#"<?xml version="1.0"?><Return><ReturnHeader><TaxYr>2024</TaxYr></ReturnHeader><ReturnData><IRS990PF><Filer><EIN>12-3456789</EIN><BusinessName><BusinessNameLine1Txt>Example Foundation</BusinessNameLine1Txt></BusinessName></Filer><SupplementaryInformationGrp><GrantOrContributionPdDurYrGrp><RecipientEIN>98-7654321</RecipientEIN><RecipientBusinessName><BusinessNameLine1Txt>News Outlet</BusinessNameLine1Txt><BusinessNameLine2Txt>Inc.</BusinessNameLine2Txt></RecipientBusinessName><Amt>25000.01</Amt><GrantOrContributionPurposeTxt>Local reporting</GrantOrContributionPurposeTxt></GrantOrContributionPdDurYrGrp><GrantOrContributionPdDurYrGrp><RecipientBusinessName><BusinessNameLine1Txt>Unknown Recipient</BusinessNameLine1Txt></RecipientBusinessName><Amt>1000</Amt></GrantOrContributionPdDurYrGrp></SupplementaryInformationGrp></IRS990PF></ReturnData></Return>"#;
        let parsed = parse_irs_xml(xml).expect("fixture parses");
        assert_eq!(parsed.filer_ein.as_deref(), Some("123456789"));
        assert_eq!(parsed.filer_name.as_deref(), Some("Example Foundation"));
        assert_eq!(parsed.tax_year.as_deref(), Some("2024"));
        assert_eq!(parsed.grants.len(), 2);
        assert_eq!(parsed.grants[0].recipient_ein.as_deref(), Some("987654321"));
        assert_eq!(parsed.grants[0].recipient_name, "News Outlet Inc.");
        assert_eq!(parsed.grants[0].amount, "25000.01");
        assert_eq!(parsed.grants[0].purpose.as_deref(), Some("Local reporting"));
        assert_eq!(
            parsed.grants[1].recipient_ein, None,
            "no name-only recipient join"
        );
    }

    #[test]
    fn irs_parser_rejects_entity_expansion_malformed_entities_and_tags() {
        assert!(parse_irs_xml(b"<!DOCTYPE x [<!ENTITY y 'z'>]><Return/>").is_err());
        assert!(parse_irs_xml(b"<Return><Filer></Return>").is_err());
        assert!(parse_irs_xml(b"<Return>&unlisted;</Return>").is_err());
        assert!(parse_irs_xml(b"<Return>&#0;</Return>").is_err());
        assert!(parse_irs_xml(b"<Return/><SecondRoot/>").is_err());
        assert!(parse_irs_xml(b"<Return>trailing").is_err());
        assert!(parse_irs_xml(br#"<Return attr="><Filer></Filer></Return>"#).is_err());
        assert!(parse_irs_xml(b"<Return>&unterminated</Return>").is_err());
        assert!(parse_irs_xml(b"<!-- filing comment --><Return/>").is_ok());
    }

    #[test]
    fn irs_parser_supports_documented_grant_field_aliases_and_drops_negative_amounts() {
        let xml = br#"<Return><PFGrntOrCntrbtnPdDrYr><RecipientEIN>98-7654321</RecipientEIN><GrantOrContributionAmt>125.5</GrantOrContributionAmt><PurposeTxt>Community journalism</PurposeTxt></PFGrntOrCntrbtnPdDrYr><GrantOrContributionPdDurYrGrp><RecipientEIN>12-3456789</RecipientEIN><Amt>-25</Amt></GrantOrContributionPdDurYrGrp></Return>"#;
        let parsed = parse_irs_xml(xml).expect("documented field aliases parse");
        assert_eq!(parsed.grants.len(), 1);
        assert_eq!(parsed.grants[0].recipient_ein.as_deref(), Some("987654321"));
        assert_eq!(parsed.grants[0].amount, "125.5");
        assert_eq!(
            parsed.grants[0].purpose.as_deref(),
            Some("Community journalism")
        );
    }
}
