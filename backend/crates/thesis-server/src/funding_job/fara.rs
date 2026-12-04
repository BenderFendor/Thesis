//! Reviewed FARA payment records from a curated, licensed manifest.

use std::io::Read;

use reqwest::Client;
use serde_json::{json, Value};
use thesis_db::{
    stable_hash, Database, FundingSourceCacheWrite, SpineDocument, SpineStatement, StatementObject,
};

use crate::jobs::JobError;

use super::http_cache::{request_cached, FundingCacheRequest};
use super::usaspending::normalize_uei;
use super::{
    allowed_https_url, materialize, normalize_ein, parse_amount, retryable, string_field, Tally,
    ASSERTED_BY, EXTRACTOR, MAX_RESPONSE_BYTES, METHOD_VERSION,
};

const MAX_FARA_RECORDS: usize = 12;
const FARA_CURATED_ENV: &str = "SCOOP_FUNDING_FARA_CURATED_FILE";
const FARA_SOURCE: &str = "fara_curated";

#[derive(Clone, Debug, PartialEq)]
struct FaraPayment {
    registration_number: String,
    principal_name: String,
    recipient_scheme: &'static str,
    recipient_id: String,
    recipient_name: String,
    amount: String,
    currency: String,
    period_start: String,
    period_end: String,
    purpose: String,
    source_url: String,
    source_record_id: String,
}

#[derive(Clone, Debug, PartialEq)]
struct CuratedFara {
    curated_by: String,
    license: String,
    payments: Vec<FaraPayment>,
}

fn parse_curated_fara(value: &Value) -> Result<CuratedFara, String> {
    let curated_by = value["curated_by"]
        .as_str()
        .filter(|value| !value.trim().is_empty())
        .ok_or_else(|| "curated FARA data must name a human curator".to_owned())?
        .to_owned();
    let license = value["license"]
        .as_str()
        .ok_or_else(|| "curated FARA data must declare its source licence".to_owned())?
        .to_owned();
    if !matches!(
        license.as_str(),
        "public_domain" | "government_public_record"
    ) {
        return Err(
            "curated FARA source licence is not an approved public-record licence".to_owned(),
        );
    }
    let rows = value["payments"]
        .as_array()
        .ok_or_else(|| "curated FARA data needs a payments array".to_owned())?;
    if rows.len() > MAX_FARA_RECORDS {
        return Err(format!(
            "curated FARA payments exceed the per-run limit of {MAX_FARA_RECORDS}"
        ));
    }
    let mut payments = Vec::new();
    for row in rows {
        let registration_number = string_field(row, &["registration_number"])
            .filter(|value| !value.is_empty())
            .ok_or_else(|| "FARA payment lacks a registration number".to_owned())?;
        let principal_name = string_field(row, &["principal_name"])
            .filter(|value| !value.trim().is_empty())
            .ok_or_else(|| "FARA payment lacks a principal name".to_owned())?;
        let recipient_ein =
            string_field(row, &["recipient_ein"]).and_then(|value| normalize_ein(&value));
        let recipient_uei =
            string_field(row, &["recipient_uei"]).and_then(|value| normalize_uei(&value));
        let (recipient_scheme, recipient_id) = match (recipient_ein, recipient_uei) {
            (Some(ein), _) => ("ein", ein),
            (None, Some(uei)) => ("uei", uei),
            (None, None) => {
                return Err("FARA payment needs an exact recipient EIN or UEI".to_owned())
            }
        };
        let source_url = string_field(row, &["source_url"])
            .filter(|value| !value.is_empty())
            .ok_or_else(|| "FARA payment lacks its official source PDF URL".to_owned())?;
        let source_url_parsed =
            allowed_https_url(&source_url, &["efile.fara.gov"]).map_err(|error| error.message)?;
        if !source_url_parsed
            .path()
            .to_ascii_lowercase()
            .ends_with(".pdf")
        {
            return Err(
                "curated FARA evidence URL must be an official efile.fara.gov PDF".to_owned(),
            );
        }
        let currency = string_field(row, &["currency"])
            .filter(|value| {
                value.len() == 3 && value.bytes().all(|byte| byte.is_ascii_alphabetic())
            })
            .ok_or_else(|| "FARA payment currency must be a three-letter code".to_owned())?
            .to_ascii_uppercase();
        let amount = parse_amount(&row["amount"])
            .ok_or_else(|| "FARA payment amount must be positive".to_owned())?;
        let period_start = string_field(row, &["period_start"])
            .filter(|value| !value.is_empty())
            .ok_or_else(|| "FARA payment lacks a period start".to_owned())?;
        let period_end = string_field(row, &["period_end"])
            .filter(|value| !value.is_empty())
            .ok_or_else(|| "FARA payment lacks a period end".to_owned())?;
        let purpose = string_field(row, &["purpose"])
            .filter(|value| !value.trim().is_empty())
            .ok_or_else(|| "FARA payment lacks a purpose".to_owned())?;
        let source_record_id = string_field(row, &["source_record_id"])
            .filter(|value| !value.trim().is_empty())
            .ok_or_else(|| "FARA payment lacks a source record locator".to_owned())?;
        payments.push(FaraPayment {
            registration_number,
            principal_name,
            recipient_scheme,
            recipient_id,
            recipient_name: string_field(row, &["recipient_name"]).unwrap_or_default(),
            amount,
            currency,
            period_start,
            period_end,
            purpose,
            source_url,
            source_record_id,
        });
    }
    Ok(CuratedFara {
        curated_by,
        license,
        payments,
    })
}

fn read_bounded_file(path: &str, max_bytes: usize) -> std::io::Result<Option<Vec<u8>>> {
    let mut bounded = std::fs::File::open(path)?.take((max_bytes as u64).saturating_add(1));
    let mut bytes = Vec::new();
    bounded.read_to_end(&mut bytes)?;
    Ok((bytes.len() <= max_bytes).then_some(bytes))
}

async fn read_fara_curated(
    database: &Database,
    tally: &mut Tally,
) -> Result<Result<(Vec<u8>, CuratedFara), String>, JobError> {
    let Some(path) = std::env::var(FARA_CURATED_ENV)
        .ok()
        .filter(|value| !value.trim().is_empty())
    else {
        return Ok(Err(format!(
            "{FARA_CURATED_ENV} is not configured; curated FARA ingestion is blocked"
        )));
    };
    let cache_key = stable_hash(&[json!(path)])[..32].to_owned();
    let source_url = format!("file://{}", path);
    let bytes = match read_bounded_file(&path, MAX_RESPONSE_BYTES) {
        Ok(Some(bytes)) => bytes,
        Ok(None) => {
            return Ok(Err(format!(
                "curated FARA file exceeds {MAX_RESPONSE_BYTES} bytes"
            )))
        }
        Err(error) => {
            if let Some(cached) = database
                .funding_source_cache(FARA_SOURCE, &cache_key)
                .await
                .map_err(retryable)?
            {
                tally.stale_cache += 1;
                cached.body
            } else {
                return Ok(Err(format!("curated FARA file is unavailable: {error}")));
            }
        }
    };
    if bytes.len() > MAX_RESPONSE_BYTES {
        return Ok(Err(format!(
            "cached curated FARA file exceeds {MAX_RESPONSE_BYTES} bytes"
        )));
    }
    let value: Value = match serde_json::from_slice(&bytes) {
        Ok(value) => value,
        Err(error) => return Ok(Err(format!("curated FARA file is invalid JSON: {error}"))),
    };
    let curated = match parse_curated_fara(&value) {
        Ok(curated) => curated,
        Err(error) => return Ok(Err(error)),
    };
    let sha = thesis_db::sha256_hex(&bytes);
    let provenance = json!({"license": curated.license, "curated_by": curated.curated_by});
    database
        .store_funding_source_cache(&FundingSourceCacheWrite {
            source: FARA_SOURCE,
            cache_key: &cache_key,
            request_url: &source_url,
            response_status: 200,
            content_type: Some("application/json"),
            etag: None,
            last_modified: None,
            sha256_raw: &sha,
            body: &bytes,
            provenance: &provenance,
        })
        .await
        .map_err(retryable)?;
    Ok(Ok((bytes, curated)))
}

async fn record_fara_payment(
    database: &Database,
    http: &Client,
    manifest_bytes: &[u8],
    curator: &str,
    license: &str,
    payment: &FaraPayment,
    tally: &mut Tally,
) -> Result<Option<String>, JobError> {
    let target = database
        .funding_entities_by_external_ids(
            payment.recipient_scheme,
            std::slice::from_ref(&payment.recipient_id),
        )
        .await
        .map_err(retryable)?;
    let Some(recipient_id) = target.get(&payment.recipient_id) else {
        tally.unresolved += 1;
        return Ok(None);
    };
    let pdf_url = match allowed_https_url(&payment.source_url, &["efile.fara.gov"]) {
        Ok(url) => url,
        Err(error) => {
            return Ok(Some(format!(
                "FARA source record {} is blocked: {}",
                payment.source_record_id, error.message
            )));
        }
    };
    let cache_key = format!("pdf:{}", &stable_hash(&[json!(pdf_url.as_str())])[..28]);
    let cached = match request_cached(
        database,
        http.get(pdf_url.clone()),
        FundingCacheRequest {
            source: FARA_SOURCE,
            cache_key: &cache_key,
            request_url: pdf_url.as_str(),
            license,
            max_bytes: MAX_RESPONSE_BYTES,
        },
    )
    .await
    {
        Ok(cached) => cached,
        Err(error) if !error.retryable => {
            return Ok(Some(format!(
                "FARA source record {} is blocked: {}",
                payment.source_record_id, error.message
            )));
        }
        Err(error) => return Err(error),
    };
    tally.stale_cache += u64::from(cached.stale);
    let is_pdf_content_type = cached.content_type.as_deref().is_some_and(|content_type| {
        content_type
            .split(';')
            .next()
            .is_some_and(|media_type| media_type.trim().eq_ignore_ascii_case("application/pdf"))
    });
    if !is_pdf_content_type || !cached.body.starts_with(b"%PDF-") {
        return Ok(Some(format!(
            "FARA source record {} is blocked because its official URL did not return a PDF",
            payment.source_record_id
        )));
    }
    let funder_id = database
        .resolve_external_entity(
            "fara_registration",
            &payment.registration_number,
            "organization",
            &payment.principal_name,
        )
        .await
        .map_err(retryable)?;
    let qualifiers = json!({
        "amount": payment.amount,
        "currency": payment.currency,
        "period_start": payment.period_start,
        "period_end": payment.period_end,
        "purpose": payment.purpose,
        "fara_registration": payment.registration_number,
    });
    let doc_key = stable_hash(&[json!(payment.source_url)])[..32].to_owned();
    let recorded = database
        .record_statement(&SpineStatement {
            document: SpineDocument {
                id: format!("doc_fara_payment_{doc_key}"),
                source_url: payment.source_url.clone(),
                document_type: "fara_supplemental_payment".to_owned(),
                source_class: "government_record".to_owned(),
                title: Some(format!(
                    "FARA supplemental statement, registration {}",
                    payment.registration_number
                )),
            },
            raw_snapshot: cached.body,
            retriever: "funding_ingest.fara_curated".to_owned(),
            retriever_version: METHOD_VERSION.to_owned(),
            content_type: Some("application/pdf".to_owned()),
            locator: json!({
                "registration_number": payment.registration_number,
                "source_record_id": payment.source_record_id,
                "curator": curator,
                "curated_manifest_sha256": thesis_db::sha256_hex(manifest_bytes),
            }),
            structured_value: json!({
                "principal_name": payment.principal_name,
                "recipient_name": payment.recipient_name,
                "recipient_id_scheme": payment.recipient_scheme,
                "recipient_id": payment.recipient_id,
                "amount": payment.amount,
                "currency": payment.currency,
                "period_start": payment.period_start,
                "period_end": payment.period_end,
                "purpose": payment.purpose,
                "source_record_id": payment.source_record_id,
                "curator": curator,
            }),
            extractor: EXTRACTOR.to_owned(),
            extractor_version: METHOD_VERSION.to_owned(),
            reviewed_by: Some(curator.to_owned()),
            subject_entity_id: recipient_id.to_owned(),
            predicate: "funded_by".to_owned(),
            object: StatementObject::Entity(funder_id),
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
    Ok(None)
}

pub(super) async fn run_fara(
    database: &Database,
    http: &Client,
    tally: &mut Tally,
) -> Result<Option<String>, JobError> {
    let (manifest_bytes, curated) = match read_fara_curated(database, tally).await? {
        Ok(value) => value,
        Err(reason) => return Ok(Some(reason)),
    };
    let mut blocked = None;
    for payment in &curated.payments {
        if let Some(reason) = record_fara_payment(
            database,
            http,
            &manifest_bytes,
            &curated.curated_by,
            &curated.license,
            payment,
            tally,
        )
        .await?
        {
            blocked.get_or_insert(reason);
        }
    }
    Ok(blocked)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::parse_curated_fara;

    #[test]
    fn curated_fara_requires_human_provenance_approved_license_and_official_pdf() {
        let manifest = json!({
            "curated_by":"reviewer@example.test",
            "license":"public_domain",
            "payments":[{
                "registration_number":"3457","principal_name":"Example Foreign Principal",
                "recipient_ein":"12-3456789","recipient_name":"News Outlet",
                "amount":"15000.25","currency":"USD","period_start":"2025-01-01","period_end":"2025-06-30",
                "purpose":"advertising","source_url":"https://efile.fara.gov/docs/3457/payment.pdf",
                "source_record_id":"supplemental-statement-2025-1"
            }]
        });
        let parsed = parse_curated_fara(&manifest).expect("valid curated fixture");
        assert_eq!(parsed.payments.len(), 1);
        assert_eq!(parsed.payments[0].recipient_scheme, "ein");
        assert_eq!(parsed.payments[0].registration_number, "3457");
        assert_eq!(parsed.payments[0].amount, "15000.25");
        let mut prohibited = manifest.clone();
        prohibited["license"] = json!("unlicensed");
        assert!(parse_curated_fara(&prohibited).is_err());
        let mut non_official = manifest.clone();
        non_official["payments"][0]["source_url"] = json!("https://example.org/payment.pdf");
        assert!(parse_curated_fara(&non_official).is_err());
        let mut credentialed = manifest;
        credentialed["payments"][0]["source_url"] =
            json!("https://user:pass@efile.fara.gov/docs/3457/payment.pdf");
        assert!(parse_curated_fara(&credentialed).is_err());
    }
}
