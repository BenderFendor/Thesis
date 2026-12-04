//! Read the filer and the paid-grant groups of an IRS Form 990-PF e-file return.

use std::collections::BTreeMap;

use crate::irs_990::{for_each_element, ElementText};

const GRANT_GROUPS: [&str; 2] = ["GrantOrContributionPdDurYrGrp", "PFGrntOrCntrbtnPdDrYr"];
const GRANT_FIELDS: [&str; 8] = [
    "RecipientEIN",
    "RecipientBusinessName",
    "BusinessNameLine1Txt",
    "BusinessNameLine2Txt",
    "Amt",
    "GrantOrContributionAmt",
    "GrantOrContributionPurposeTxt",
    "PurposeTxt",
];

/// Trimmed source text of one 990-PF filing. Values are not normalized.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Irs990PfXml {
    /// First `EIN` inside `Filer`.
    pub filer_ein: Option<String>,
    /// First `BusinessNameLine1Txt` inside `Filer`.
    pub filer_name: Option<String>,
    /// First `TaxYr` or `TaxYear` anywhere in the return.
    pub tax_year: Option<String>,
    /// One map per paid-grant group, keyed by local element name. A field repeated inside a
    /// group is joined with a space.
    pub grants: Vec<BTreeMap<String, String>>,
}

/// Parse one 990-PF return. Malformed XML, an unknown entity, a document type declaration, or
/// a grant group nested in another is an error.
pub fn parse_irs_990pf_xml(raw: &[u8]) -> Result<Irs990PfXml, String> {
    let mut filing = Irs990PfXml::default();
    let mut current = BTreeMap::new();
    for_each_element(raw, |ancestors, element| {
        filing.accept(&mut current, ancestors, element)
    })?;
    Ok(filing)
}

fn has_ancestor(ancestors: &[ElementText], names: &[&str]) -> bool {
    ancestors
        .iter()
        .any(|ancestor| names.contains(&ancestor.name.as_str()))
}

impl Irs990PfXml {
    fn accept(
        &mut self,
        current: &mut BTreeMap<String, String>,
        ancestors: &[ElementText],
        element: ElementText,
    ) -> Result<(), String> {
        let in_group = has_ancestor(ancestors, &GRANT_GROUPS);
        if GRANT_GROUPS.contains(&element.name.as_str()) {
            if in_group {
                return Err("nested IRS grant groups are unsupported".to_owned());
            }
            self.grants.push(std::mem::take(current));
            return Ok(());
        }
        let text = element.text.trim();
        if text.is_empty() {
            return Ok(());
        }
        if matches!(element.name.as_str(), "TaxYr" | "TaxYear") && self.tax_year.is_none() {
            self.tax_year = Some(text.to_owned());
        }
        if in_group {
            add_grant_field(current, &element.name, text);
        } else if has_ancestor(ancestors, &["Filer"]) {
            self.capture_filer_field(&element.name, text);
        }
        Ok(())
    }

    fn capture_filer_field(&mut self, name: &str, text: &str) {
        let slot = match name {
            "EIN" => &mut self.filer_ein,
            "BusinessNameLine1Txt" => &mut self.filer_name,
            _ => return,
        };
        slot.get_or_insert_with(|| text.to_owned());
    }
}

fn add_grant_field(group: &mut BTreeMap<String, String>, name: &str, text: &str) {
    if !GRANT_FIELDS.contains(&name) {
        return;
    }
    group
        .entry(name.to_owned())
        .and_modify(|existing| {
            existing.push(' ');
            existing.push_str(text);
        })
        .or_insert_with(|| text.to_owned());
}

#[cfg(test)]
mod tests {
    use super::parse_irs_990pf_xml;

    #[test]
    fn cdata_fields_keep_their_own_text_and_neighbouring_fields() {
        let filing = parse_irs_990pf_xml(
            br#"<Return><GrantOrContributionPdDurYrGrp><RecipientBusinessName><![CDATA[Acme]]></RecipientBusinessName><Amt><![CDATA[5]]></Amt><PurposeTxt><![CDATA[a>b & c]]></PurposeTxt></GrantOrContributionPdDurYrGrp></Return>"#,
        )
        .expect("CDATA filing parses");
        let grant = &filing.grants[0];
        assert_eq!(grant["RecipientBusinessName"], "Acme");
        assert_eq!(grant["Amt"], "5");
        assert_eq!(grant["PurposeTxt"], "a>b & c");
    }

    #[test]
    fn filer_fields_come_only_from_filer_and_groups_close_in_order() {
        let filing = parse_irs_990pf_xml(
            br#"<Return xmlns="urn:irs"><TaxYr>2024</TaxYr><Filer><EIN>12-3456789</EIN><BusinessName><BusinessNameLine1Txt>Fund &amp; Co</BusinessNameLine1Txt></BusinessName></Filer><PFGrntOrCntrbtnPdDrYr><EIN>1</EIN><Amt>1</Amt></PFGrntOrCntrbtnPdDrYr><GrantOrContributionPdDurYrGrp/></Return>"#,
        )
        .expect("filing parses");
        assert_eq!(filing.filer_ein.as_deref(), Some("12-3456789"));
        assert_eq!(filing.filer_name.as_deref(), Some("Fund & Co"));
        assert_eq!(filing.tax_year.as_deref(), Some("2024"));
        assert_eq!(filing.grants.len(), 2);
        assert_eq!(filing.grants[0].get("EIN"), None);
        assert!(filing.grants[1].is_empty());
    }

    #[test]
    fn nested_groups_and_document_type_declarations_are_rejected() {
        assert!(parse_irs_990pf_xml(
            b"<Return><PFGrntOrCntrbtnPdDrYr><GrantOrContributionPdDurYrGrp/></PFGrntOrCntrbtnPdDrYr></Return>"
        )
        .is_err());
        assert!(
            parse_irs_990pf_xml(b"<!DOCTYPE x [<!ENTITY y 'z'>]><Return>&y;</Return>").is_err()
        );
    }
}
