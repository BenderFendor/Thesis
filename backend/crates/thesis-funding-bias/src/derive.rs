//! Derived ownership category per outlet, from the evidence spine (plan 05 sections 4.4 and 4.8).
//! The chain rule and the class mapping are the ones the Atlas dossier uses.

use std::collections::HashMap;

use thesis_db::OwnershipInputs;
use thesis_evidence::category::{ownership_category, ultimate_owner, OwnerLink};

const MAX_DEPTH: usize = 12;

/// A category and the weakest tier of the links that decided it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Derived {
    pub category: &'static str,
    /// `verified` when every link is an accepted fact, `cited` when a cited link was needed.
    pub tier: &'static str,
}

/// The category of the ultimate owner of each entity in `entity_ids`. Entities with no owner, or
/// whose ultimate owner's kind is unknown, are absent: nothing is inferred from a partial chain.
pub fn derive_categories(
    entity_ids: &[String],
    inputs: &OwnershipInputs,
) -> HashMap<String, Derived> {
    let links: Vec<OwnerLink<'_>> = inputs
        .links
        .iter()
        .map(|link| OwnerLink {
            owned: &link.owned,
            owner: &link.owner,
            percentage: link.percentage,
            accepted: link.accepted,
        })
        .collect();
    entity_ids
        .iter()
        .filter_map(|id| {
            let top = ultimate_owner(id, &links, MAX_DEPTH)?;
            let classes = inputs.classes.get(top.owner).map_or(&[][..], Vec::as_slice);
            let category = ownership_category(inputs.person_ids.contains(top.owner), classes)?;
            let tier = if top.all_accepted {
                "verified"
            } else {
                "cited"
            };
            Some((id.clone(), Derived { category, tier }))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use thesis_db::{OwnershipInputs, OwnershipLinkRow};

    use super::{derive_categories, Derived};

    fn link(owned: &str, owner: &str, accepted: bool) -> OwnershipLinkRow {
        OwnershipLinkRow {
            owned: owned.to_owned(),
            owner: owner.to_owned(),
            percentage: None,
            accepted,
        }
    }

    #[test]
    fn the_category_follows_the_chain_to_the_top_owner_and_names_the_weakest_tier() {
        let mut inputs = OwnershipInputs {
            links: vec![
                link("outlet", "company", true),
                link("company", "state", false),
                link("lonely", "unknown", true),
            ],
            ..OwnershipInputs::default()
        };
        inputs
            .classes
            .insert("state".to_owned(), vec!["Q6256".to_owned()]);
        inputs.person_ids.insert("tycoon".to_owned());
        let ids = ["outlet", "lonely", "unowned"].map(str::to_owned);
        let found = derive_categories(&ids, &inputs);
        assert_eq!(
            found["outlet"],
            Derived {
                category: "government",
                tier: "cited"
            }
        );
        assert!(
            !found.contains_key("lonely"),
            "an owner of unknown kind gives no category"
        );
        assert!(!found.contains_key("unowned"));
    }
}
