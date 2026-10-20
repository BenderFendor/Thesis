//! Parse IRS Form 990 e-file XML into typed, string-valued source records.

use std::collections::HashMap;

use quick_xml::events::{BytesRef, BytesStart, Event};
use quick_xml::Reader;
use serde_json::{json, Value};

/// Extract the supported financial fields from one IRS e-file return.
///
/// Malformed XML or an unknown entity reference returns an error. A well-formed
/// document without an EIN returns an empty record list.
pub fn parse_irs_990_xml(raw: &[u8]) -> Result<Vec<Value>, String> {
    let values = read_field_values(raw)?;

    let ein = first_value(&values, &["EIN"]);
    if ein.is_none() {
        return Ok(Vec::new());
    }
    let record = json!({
        "filing_type": "990",
        "ein": ein,
        "organization_name": first_value(&values, &["BusinessNameLine1Txt", "BusinessName"]),
        "tax_period": first_value(&values, &["TaxPeriodEndDt", "TaxYr"]),
        "revenue": first_value(&values, &["TotalRevenueCurrentYear", "CYTotalRevenueAmt"]),
        "contributions": first_value(&values, &["ContributionsGrantsCurrentYear", "CYContributionsGrantsAmt"]),
        "compensation": first_value(&values, &["CompensationCurrentYear", "CYCompensationOfOfficersAmt"]),
        "grants_paid": first_value(&values, &["GrantsAndSimilarAmntsCY", "CYGrantsAndSimilarPaidAmt"]),
    });
    Ok(vec![record])
}

struct ElementText {
    name: String,
    text: String,
    has_child: bool,
}

#[derive(Default)]
struct XmlFields {
    stack: Vec<ElementText>,
    values: HashMap<String, String>,
    root_seen: bool,
}

fn read_field_values(raw: &[u8]) -> Result<HashMap<String, String>, String> {
    let mut reader = Reader::from_reader(raw);
    reader.config_mut().check_comments = true;
    let mut buffer = Vec::new();
    let mut fields = XmlFields::default();
    loop {
        let event = reader
            .read_event_into(&mut buffer)
            .map_err(|error| error.to_string())?;
        if matches!(event, Event::Eof) {
            break;
        }
        fields.accept(event)?;
        buffer.clear();
    }
    if !fields.root_seen || !fields.stack.is_empty() {
        return Err("XML document must contain one complete root element".to_owned());
    }
    Ok(fields.values)
}

impl XmlFields {
    fn accept(&mut self, event: Event<'_>) -> Result<(), String> {
        match event {
            Event::Start(element) => self.start_element(&element)?,
            Event::Empty(element) => {
                self.start_element(&element)?;
                self.end_element();
            }
            Event::End(_) => self.end_element(),
            Event::Text(text) => {
                let decoded = text.xml10_content().map_err(|error| error.to_string())?;
                self.append_text(&decoded)?;
            }
            Event::CData(text) => {
                self.require_inside_root()?;
                let decoded = text.decode().map_err(|error| error.to_string())?;
                self.append_text(&decoded)?;
            }
            Event::GeneralRef(reference) => {
                self.require_inside_root()?;
                self.append_text(&reference_text(&reference)?)?;
            }
            _ => {}
        }
        Ok(())
    }

    fn start_element(&mut self, element: &BytesStart<'_>) -> Result<(), String> {
        for attribute in element.attributes() {
            attribute.map_err(|error| error.to_string())?;
        }
        if let Some(parent) = self.stack.last_mut() {
            parent.has_child = true;
        } else if self.root_seen {
            return Err("XML document contains multiple root elements".to_owned());
        } else {
            self.root_seen = true;
        }
        self.stack.push(ElementText {
            name: local_name(element.name().as_ref()),
            text: String::new(),
            has_child: false,
        });
        Ok(())
    }

    fn end_element(&mut self) {
        if let Some(element) = self.stack.pop() {
            if is_supported_field(&element.name) {
                self.values
                    .insert(element.name, element.text.trim().to_owned());
            }
        }
    }

    fn require_inside_root(&self) -> Result<(), String> {
        if self.stack.is_empty() {
            return Err("XML content appears outside the root element".to_owned());
        }
        Ok(())
    }

    fn append_text(&mut self, text: &str) -> Result<(), String> {
        if !text.chars().all(is_xml_character) {
            return Err("XML text contains an invalid character".to_owned());
        }
        if let Some(element) = self.stack.last_mut() {
            if !element.has_child {
                element.text.push_str(text);
            }
        } else if !text
            .chars()
            .all(|character| matches!(character, ' ' | '\t' | '\r' | '\n'))
        {
            return Err("XML text appears outside the root element".to_owned());
        }
        Ok(())
    }
}

fn is_xml_character(character: char) -> bool {
    matches!(
        character,
        '\t' | '\r' | '\n' | '\u{20}'..='\u{d7ff}' | '\u{e000}'..='\u{fffd}' | '\u{10000}'..='\u{10ffff}'
    )
}

fn local_name(name: &[u8]) -> String {
    String::from_utf8_lossy(name.rsplit(|byte| *byte == b':').next().unwrap_or(name)).into_owned()
}

fn reference_text(reference: &BytesRef<'_>) -> Result<String, String> {
    let decoded = reference.decode().map_err(|error| error.to_string())?;
    let character = reference
        .resolve_char_ref()
        .map_err(|error| error.to_string())?;
    let text = match character {
        Some(character) => character.to_string(),
        None => quick_xml::escape::resolve_predefined_entity(&decoded)
            .ok_or_else(|| format!("unsupported XML entity &{decoded};"))?
            .to_owned(),
    };
    Ok(text)
}

fn is_supported_field(name: &str) -> bool {
    matches!(
        name,
        "EIN"
            | "BusinessNameLine1Txt"
            | "BusinessName"
            | "TaxPeriodEndDt"
            | "TaxYr"
            | "TotalRevenueCurrentYear"
            | "CYTotalRevenueAmt"
            | "ContributionsGrantsCurrentYear"
            | "CYContributionsGrantsAmt"
            | "CompensationCurrentYear"
            | "CYCompensationOfOfficersAmt"
            | "GrantsAndSimilarAmntsCY"
            | "CYGrantsAndSimilarPaidAmt"
    )
}

fn first_value(values: &HashMap<String, String>, names: &[&str]) -> Option<String> {
    names
        .iter()
        .filter_map(|name| values.get(*name))
        .find(|value| !value.is_empty())
        .cloned()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::parse_irs_990_xml;

    #[test]
    fn parses_namespaced_xml_text_entities_and_field_precedence() {
        let records = parse_irs_990_xml(
            br#"<Return xmlns="urn:irs"><EIN>111</EIN><EIN>222</EIN><BusinessNameLine1Txt>News &amp; Media</BusinessNameLine1Txt><BusinessName>Fallback</BusinessName><TaxYr>2024</TaxYr><CYTotalRevenueAmt> 123.50 </CYTotalRevenueAmt></Return>"#,
        )
        .unwrap();

        assert_eq!(
            records,
            vec![json!({
                "filing_type": "990",
                "ein": "222",
                "organization_name": "News & Media",
                "tax_period": "2024",
                "revenue": "123.50",
                "contributions": null,
                "compensation": null,
                "grants_paid": null
            })]
        );
    }

    #[test]
    fn missing_ein_returns_no_records_and_malformed_xml_is_an_error() {
        assert!(
            parse_irs_990_xml(b"<Return><BusinessName>Missing EIN</BusinessName></Return>")
                .unwrap()
                .is_empty()
        );
        assert!(parse_irs_990_xml(b"<Return><EIN>123</Return>").is_err());
    }

    #[test]
    fn rejects_incomplete_documents_extra_roots_and_invalid_tokens() {
        let invalid: &[&[u8]] = &[
            b"",
            b"<Return><EIN>123</EIN>",
            b"<Return><EIN>123</EIN></Return><Return/>",
            b"junk<Return><EIN>123</EIN></Return>",
            b"<Return><EIN>123</EIN></Return>tail",
            b"<Return bad= ><EIN>123</EIN></Return>",
            b"<Return>\0<EIN>123</EIN></Return>",
        ];
        for raw in invalid {
            assert!(
                parse_irs_990_xml(raw).is_err(),
                "accepted malformed XML: {raw:?}"
            );
        }
    }

    #[test]
    fn allows_prolog_comments_and_trailing_xml_whitespace() {
        let records = parse_irs_990_xml(
            b"<?xml version=\"1.0\"?><!--before--><Return><EIN>123</EIN></Return><!--after-->\r\n\t",
        )
        .unwrap();

        assert_eq!(records[0]["ein"], "123");
        assert_eq!(
            parse_irs_990_xml(b"<Return/>").unwrap(),
            Vec::<serde_json::Value>::new()
        );
    }
}
