//! Derived ownership category (plan 05 section 4.8): the category of an outlet's ultimate owner,
//! computed from what Wikidata says that owner is. A pure function; callers decide whether the
//! chain that led to the owner is complete enough to use it.
//!
//! Class identifiers are Wikidata items, each confirmed against Wikidata labels when added.

/// Wikidata "instance of" classes that make an owner a government.
const GOVERNMENT: [&str; 7] = [
    "Q327333",  // government agency
    "Q7188",    // government
    "Q6256",    // country
    "Q3624078", // sovereign state
    "Q2659904", // government organization
    "Q192350",  // ministry
    "Q1006644", // federal government
];
const PRIVATE_EQUITY: [&str; 1] = ["Q5418962"]; // private equity firm
const MEDIA_CONGLOMERATE: [&str; 1] = ["Q1916382"]; // media conglomerate
const PRIVATE_INDIVIDUAL: [&str; 2] = [
    "Q5",    // human
    "Q8436", // family
];
const CORPORATE: [&str; 5] = [
    "Q4830453",  // business
    "Q783794",   // company
    "Q891723",   // public company
    "Q6881511",  // enterprise
    "Q21980538", // commercial organization
];

fn has_any(classes: &[String], wanted: &[&str]) -> bool {
    classes.iter().any(|class| wanted.contains(&class.as_str()))
}

/// The category of an ultimate owner, or `None` when its classes say nothing the categories cover.
/// A government outranks a private equity firm, which outranks a media conglomerate, then an
/// individual, then any other business. Independence is never derived here: an absent owner is
/// missing data, not proof that none exists.
#[must_use]
pub fn ownership_category(is_person: bool, classes: &[String]) -> Option<&'static str> {
    if has_any(classes, &GOVERNMENT) {
        Some("government")
    } else if has_any(classes, &PRIVATE_EQUITY) {
        Some("private_equity")
    } else if has_any(classes, &MEDIA_CONGLOMERATE) {
        Some("media_conglomerate")
    } else if is_person || has_any(classes, &PRIVATE_INDIVIDUAL) {
        Some("wealthy_private_owner")
    } else if has_any(classes, &CORPORATE) {
        Some("other_corporate")
    } else {
        None
    }
}

/// An interest link from an owned entity to its owner. `accepted` is false for a cited candidate.
#[derive(Clone, Copy, Debug)]
pub struct OwnerLink<'a> {
    pub owned: &'a str,
    pub owner: &'a str,
    pub percentage: Option<f64>,
    pub accepted: bool,
}

/// The owner at the top of an ownership chain.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UltimateOwner<'a> {
    pub owner: &'a str,
    /// Every link on the way up is an accepted fact (otherwise a cited link was needed).
    pub all_accepted: bool,
    pub depth: usize,
}

/// An owner somewhere above an entity, with how it was reached.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChainOwner<'a> {
    pub owner: &'a str,
    /// Links between the entity and this owner on the best path.
    pub depth: usize,
    /// Some path to this owner uses only accepted links.
    pub all_accepted: bool,
}

/// Every owner reachable above `start` (breadth first, nearest first, cycles ignored), each with the
/// shortest depth at which it was reached and whether any path to it is fully accepted.
#[must_use]
pub fn chain_owners<'a>(
    start: &str,
    links: &[OwnerLink<'a>],
    max_depth: usize,
) -> Vec<ChainOwner<'a>> {
    let mut found: Vec<ChainOwner<'a>> = Vec::new();
    let mut frontier: Vec<(&str, bool)> = vec![(start, true)];
    for depth in 1..=max_depth {
        let mut next: Vec<(&str, bool)> = Vec::new();
        for (current, path_accepted) in frontier {
            for link in links
                .iter()
                .filter(|link| link.owned == current && link.owner != start)
            {
                let accepted = path_accepted && link.accepted;
                if let Some(known) = found.iter_mut().find(|known| known.owner == link.owner) {
                    known.all_accepted |= accepted;
                    continue;
                }
                found.push(ChainOwner {
                    owner: link.owner,
                    depth,
                    all_accepted: accepted,
                });
                next.push((link.owner, accepted));
            }
        }
        if next.is_empty() {
            break;
        }
        frontier = next;
    }
    found
}

/// Walk up from `start` through the best link of each owned entity (the higher percentage wins,
/// the first listed on a tie) until no owner is known, a cycle would close, or `max_depth` links
/// are taken. `None` when `start` has no owner at all.
#[must_use]
pub fn ultimate_owner<'a>(
    start: &str,
    links: &[OwnerLink<'a>],
    max_depth: usize,
) -> Option<UltimateOwner<'a>> {
    let mut visited = vec![start];
    let mut current = start;
    let mut all_accepted = true;
    let mut top = None;
    while visited.len() <= max_depth {
        let mut best: Option<&OwnerLink<'a>> = None;
        for link in links.iter().filter(|link| link.owned == current) {
            let better = best
                .is_none_or(|held| link.percentage.unwrap_or(0.0) > held.percentage.unwrap_or(0.0));
            if better {
                best = Some(link);
            }
        }
        let Some(link) = best else {
            break;
        };
        if visited.contains(&link.owner) {
            break;
        }
        all_accepted &= link.accepted;
        visited.push(link.owner);
        current = link.owner;
        top = Some(UltimateOwner {
            owner: link.owner,
            all_accepted,
            depth: visited.len() - 1,
        });
    }
    top
}

#[cfg(test)]
mod tests {
    use super::{chain_owners, ownership_category, ultimate_owner, OwnerLink};

    fn link<'a>(
        owned: &'a str,
        owner: &'a str,
        percentage: Option<f64>,
        accepted: bool,
    ) -> OwnerLink<'a> {
        OwnerLink {
            owned,
            owner,
            percentage,
            accepted,
        }
    }

    #[test]
    fn chain_owners_lists_every_owner_nearest_first_and_prefers_accepted_paths() {
        let links = [
            link("a", "b", None, false),
            link("a", "c", None, true),
            link("b", "d", None, true),
            link("c", "d", None, true),
            link("d", "a", None, true),
        ];
        let owners = chain_owners("a", &links, 12);
        let names: Vec<_> = owners
            .iter()
            .map(|owner| (owner.owner, owner.depth))
            .collect();
        assert_eq!(
            names,
            [("b", 1), ("c", 1), ("d", 2)],
            "the start is never its own owner"
        );
        assert!(!owners[0].all_accepted && owners[1].all_accepted);
        assert!(
            owners[2].all_accepted,
            "d is reachable through an accepted path"
        );
        assert!(chain_owners("a", &links, 1)
            .iter()
            .all(|owner| owner.depth == 1));
        assert!(chain_owners("z", &links, 12).is_empty());
    }

    #[test]
    fn the_walk_reaches_the_top_owner_and_notes_whether_every_link_was_accepted() {
        let links = [link("a", "b", Some(60.0), true), link("b", "c", None, true)];
        let top = ultimate_owner("a", &links, 12).expect("owner");
        assert_eq!((top.owner, top.all_accepted, top.depth), ("c", true, 2));
        let cited = [link("a", "b", None, true), link("b", "c", None, false)];
        assert!(!ultimate_owner("a", &cited, 12).expect("owner").all_accepted);
    }

    #[test]
    fn the_higher_percentage_wins_cycles_stop_and_no_owner_gives_none() {
        let links = [
            link("a", "small", Some(10.0), true),
            link("a", "big", Some(80.0), true),
        ];
        assert_eq!(ultimate_owner("a", &links, 12).expect("owner").owner, "big");
        let cycle = [link("a", "b", None, true), link("b", "a", None, true)];
        assert_eq!(ultimate_owner("a", &cycle, 12).expect("owner").owner, "b");
        assert_eq!(ultimate_owner("a", &[], 12), None);
        let deep = [
            link("a", "b", None, true),
            link("b", "c", None, true),
            link("c", "d", None, true),
        ];
        assert_eq!(
            ultimate_owner("a", &deep, 2).expect("owner").owner,
            "c",
            "depth is capped"
        );
    }

    fn classes(ids: &[&str]) -> Vec<String> {
        ids.iter().map(|id| (*id).to_owned()).collect()
    }

    #[test]
    fn each_owner_class_maps_to_its_category() {
        assert_eq!(
            ownership_category(false, &classes(&["Q327333"])),
            Some("government")
        );
        assert_eq!(
            ownership_category(false, &classes(&["Q5418962", "Q4830453"])),
            Some("private_equity")
        );
        assert_eq!(
            ownership_category(false, &classes(&["Q1762059", "Q1916382", "Q891723"])),
            Some("media_conglomerate")
        );
        assert_eq!(
            ownership_category(false, &classes(&["Q5"])),
            Some("wealthy_private_owner")
        );
        assert_eq!(ownership_category(true, &[]), Some("wealthy_private_owner"));
        assert_eq!(
            ownership_category(false, &classes(&["Q891723"])),
            Some("other_corporate")
        );
    }

    #[test]
    fn the_stronger_category_wins_when_an_owner_has_several_classes() {
        assert_eq!(
            ownership_category(false, &classes(&["Q1916382", "Q7188"])),
            Some("government")
        );
        assert_eq!(
            ownership_category(false, &classes(&["Q4830453", "Q5418962"])),
            Some("private_equity")
        );
    }

    #[test]
    fn an_owner_of_unknown_kind_has_no_category_rather_than_a_guess() {
        assert_eq!(ownership_category(false, &[]), None);
        assert_eq!(ownership_category(false, &classes(&["Q484170"])), None);
    }
}
