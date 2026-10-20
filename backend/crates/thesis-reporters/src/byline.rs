//! Byline parsing (plan 06 sections 5.1 to 5.3).
//!
//! A byline is the author text a feed or page gives for one article. It may hold several people,
//! an agency credit, a job title or an email address. Parsing never invents or drops a person
//! silently: the raw text stays with the caller, and anything not recognised stays attached.

/// Segments that name a wire agency or staff desk rather than a person (lowercase).
const AGENCY_SEGMENTS: [&str; 11] = [
    "associated press",
    "ap",
    "reuters",
    "afp",
    "agence france-presse",
    "agence france-press",
    "bloomberg",
    "bloomberg news",
    "agencies",
    "staff",
    "guardian staff",
];

/// Exact collective bylines (normalized): never people, never merged, never given an employer.
const WIRE_NAMES: [&str; 11] = [
    "ap",
    "rt",
    "sg",
    "afp",
    "reuters",
    "agencies",
    "bloomberg news",
    "associated press",
    "the associated press",
    "agence france-presse",
    "agence france-press",
];

/// Words that mark a comma piece as a job title, not a name.
const ROLE_WORDS: [&str; 24] = [
    "analyst",
    "anchor",
    "bureau",
    "chief",
    "columnist",
    "contributing",
    "contributor",
    "content",
    "correspondent",
    "desk",
    "director",
    "editor",
    "freelance",
    "manager",
    "photographer",
    "producer",
    "reporter",
    "senior",
    "special",
    "staff",
    "writer",
    "associate",
    "assistant",
    "managing",
];

/// Lowercase words inside a surname or given name (`von`, `de la`, `bin`).
const NAME_PARTICLES: [&str; 20] = [
    "von", "van", "der", "den", "de", "la", "le", "del", "della", "di", "da", "dos", "das", "do",
    "du", "el", "al", "bin", "ibn", "y",
];

/// Exact bylines that stand for no person: CMS defaults and desks (normalized). The list was
/// built from real feeds, where `Jane Doe` credited 442 articles at one outlet and `author` stood
/// in for the writer at 11 outlets. Like the wire list it is exact on purpose: a heuristic would
/// hide real journalists.
const PLACEHOLDER_NAMES: [&str; 22] = [
    "jane doe",
    "john doe",
    "author",
    "authors",
    "admin",
    "administrator",
    "webmaster",
    "newsroom",
    "news desk",
    "web desk",
    "online desk",
    "editorial team",
    "editorial board",
    "newswire editor",
    "staff",
    "staff writer",
    "staff reporter",
    "guest author",
    "guest",
    "anonymous",
    "unknown",
    "editor",
];

const NAME_SUFFIXES: [&str; 5] = ["jr", "sr", "ii", "iii", "iv"];

/// The people and agency context found in one byline.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ParsedByline {
    /// Cleaned author names in byline order. A collective byline such as `Reuters` is kept here
    /// as the only entry; test it with [`is_wire_name`].
    pub authors: Vec<String>,
    /// Agency named alongside the people, in its original spelling.
    pub agency_context: Option<String>,
    /// Whether the text held more than one author.
    pub was_split: bool,
}

/// Lowercase and collapse whitespace; the key for matching names.
pub fn normalize_name(name: &str) -> String {
    name.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

/// Whether the exact name is a collective wire byline.
pub fn is_wire_name(name: &str) -> bool {
    WIRE_NAMES.contains(&normalize_name(name).as_str())
}

/// Whether the exact name is a CMS placeholder or desk rather than a person.
pub fn is_placeholder_name(name: &str) -> bool {
    PLACEHOLDER_NAMES.contains(&normalize_name(name).as_str())
}

fn is_agency_segment(text: &str) -> bool {
    AGENCY_SEGMENTS.contains(&normalize_name(text).as_str())
}

/// One to four tokens, each starting with an uppercase letter and holding only letters and
/// `'`, `.`, `-`; not an agency, job title or name suffix.
pub fn looks_like_person(text: &str) -> bool {
    let tokens: Vec<&str> = text.split_whitespace().collect();
    if tokens.is_empty() || tokens.len() > 4 || is_agency_segment(text) || is_suffix(text) {
        return false;
    }
    let last = tokens.len() - 1;
    tokens.iter().enumerate().all(|(index, token)| {
        let particle = index > 0 && index < last && NAME_PARTICLES.contains(token);
        let first = token.chars().next();
        // Uppercase, or a script without case (Arabic, Devanagari, CJK).
        let starts_like_a_name = first.is_some_and(|c| c.is_alphabetic() && !c.is_lowercase());
        (particle || starts_like_a_name)
            && token
                .chars()
                .all(|c| c.is_alphabetic() || matches!(c, '\'' | '.' | '-' | '’'))
            && !is_role_word(token)
    })
}

fn is_role_word(token: &str) -> bool {
    ROLE_WORDS.contains(&token.to_lowercase().trim_end_matches('.'))
}

fn is_suffix(text: &str) -> bool {
    NAME_SUFFIXES.contains(&text.trim().trim_end_matches('.').to_lowercase().as_str())
}

/// Parse a byline into people and agency context.
pub fn parse_byline(raw: &str) -> ParsedByline {
    let text = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    if text.is_empty() {
        return ParsedByline::default();
    }
    let mut parts = split_authors(&text);
    let mut agency = None;
    // "A and in collaboration with B": the partner is context, not an author.
    if let Some(partner) = parts.last().and_then(|part| collaboration_partner(part)) {
        parts.pop();
        agency = Some(partner);
    }
    if let (None, Some(last)) = (&agency, parts.last_mut()) {
        if is_agency_segment(last) {
            agency = parts.pop();
        } else if let Some((names, tail)) = last.rsplit_once(',') {
            if is_agency_segment(tail) {
                agency = Some(tail.trim().to_owned());
                *last = names.trim().to_owned();
            }
        }
    }
    let mut authors: Vec<String> = parts.iter().flat_map(|part| split_commas(part)).collect();
    authors = authors
        .iter()
        .map(|name| clean_name(name))
        .filter(|name| !name.is_empty())
        .collect();
    if authors.is_empty() {
        // The whole byline was an agency credit: a collective byline, not a missing author.
        return ParsedByline {
            authors: agency.into_iter().collect(),
            agency_context: None,
            was_split: false,
        };
    }
    ParsedByline {
        was_split: authors.len() > 1,
        authors,
        agency_context: agency,
    }
}

const COLLABORATION_PREFIXES: [&str; 3] = [
    "in collaboration with ",
    "in cooperation with ",
    "in partnership with ",
];

fn collaboration_partner(part: &str) -> Option<String> {
    let lowered = part.to_ascii_lowercase();
    COLLABORATION_PREFIXES
        .iter()
        .find(|prefix| lowered.starts_with(**prefix))
        .map(|prefix| part[prefix.len()..].trim().to_owned())
        .filter(|partner| !partner.is_empty())
}

/// Split on ` and ` (any case), `&`, `|` and `;`.
fn split_authors(text: &str) -> Vec<String> {
    let lowered = text.to_ascii_lowercase();
    let mut parts = Vec::new();
    let mut start = 0;
    let mut cursor = 0;
    while cursor < text.len() {
        let separator = if lowered[cursor..].starts_with(" and ") {
            Some(5)
        } else if lowered[cursor..].starts_with(['&', '|', ';']) {
            Some(1)
        } else {
            None
        };
        match separator {
            Some(width) => {
                parts.push(text[start..cursor].trim().to_owned());
                cursor += width;
                start = cursor;
            }
            None => cursor += text[cursor..].chars().next().map_or(1, char::len_utf8),
        }
    }
    parts.push(text[start..].trim().to_owned());
    parts.retain(|part| !part.is_empty());
    parts
}

/// Split one part on commas only when every piece is a person; otherwise keep the first person
/// and treat what follows as a title.
fn split_commas(part: &str) -> Vec<String> {
    let pieces: Vec<&str> = part
        .split(',')
        .map(str::trim)
        .filter(|piece| !piece.is_empty())
        .collect();
    if pieces.len() < 2 {
        return vec![part.trim().to_owned()];
    }
    if pieces.iter().all(|piece| looks_like_person(piece)) {
        return pieces.into_iter().map(str::to_owned).collect();
    }
    if looks_like_person(pieces[0]) && pieces[1..].iter().all(|piece| is_suffix(piece)) {
        return vec![part.trim().to_owned()];
    }
    if looks_like_person(pieces[0]) {
        return vec![pieces[0].to_owned()];
    }
    vec![part.trim().to_owned()]
}

/// Conservative name cleaning (plan 06 section 5.2). Cleaning a clean name changes nothing.
pub fn clean_name(name: &str) -> String {
    let mut text = decode_latex_accents(name)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    text = strip_prefix_ignore_case(&text, "by ");
    for marker in ["(earlier)", "(later)"] {
        text = strip_prefix_ignore_case(&text, marker);
    }
    let mut tokens: Vec<&str> = text.split_whitespace().collect();
    let had_email = tokens.last().is_some_and(|token| is_email(token));
    if had_email {
        tokens.pop();
    }
    // `Name Name Job Title email` is the shape some outlets print. The email marks the tail as
    // a signature, so a trailing job-title word lets us keep the two name tokens.
    if had_email && tokens.len() >= 3 && tokens.last().is_some_and(|token| is_role_word(token)) {
        tokens.truncate(2);
    }
    trim_affiliation_and_place(&mut tokens);
    let caps_run = tokens.iter().take_while(|token| is_all_caps(token)).count();
    if caps_run >= 2 && caps_run < tokens.len() {
        tokens.truncate(caps_run);
    }
    tokens.join(" ")
}

/// Tails some outlets append to a name: `(University of X)`, `in Delhi`, and the Guardian's
/// `Name Name Beat editor`. Only shapes seen in real feeds; anything else is left alone.
fn trim_affiliation_and_place(tokens: &mut Vec<&str>) {
    if let Some(open) = tokens.iter().position(|token| token.starts_with('(')) {
        let tail = tokens[open..].join(" ");
        let single_trailing_group =
            tail.matches(')').count() <= 1 && (tail.ends_with(')') || !tail.contains(')'));
        if open >= 2 && single_trailing_group {
            tokens.truncate(open);
        }
    }
    if let Some(at) = tokens.iter().position(|token| *token == "in") {
        let place = &tokens[at + 1..];
        let is_place = !place.is_empty()
            && place.len() <= 2
            && place
                .iter()
                .all(|word| word.chars().next().is_some_and(char::is_uppercase));
        if at >= 2 && is_place {
            tokens.truncate(at);
        }
    }
    let beat_title = tokens.len() >= 4
        && tokens.last().is_some_and(|word| {
            ["editor", "correspondent", "reporter", "columnist"].contains(word)
        });
    if beat_title && tokens[..2].iter().all(|word| looks_like_person(word)) {
        tokens.truncate(2);
    }
}

/// Decode the TeX accents arXiv-style feeds put in names (`Mart\'inez`, `Benzm\"uller`,
/// `Lic\v{a}`, `S{\l}uszniak`) into ordinary Unicode.
fn decode_latex_accents(text: &str) -> String {
    use unicode_normalization::UnicodeNormalization;
    if !text.contains('\\') {
        return text.to_owned();
    }
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < chars.len() {
        if chars[i] != '\\' || i + 1 >= chars.len() {
            out.push(chars[i]);
            i += 1;
            continue;
        }
        let command = chars[i + 1];
        let accent = match command {
            '\'' => Some('\u{301}'),
            '`' => Some('\u{300}'),
            '"' => Some('\u{308}'),
            '~' => Some('\u{303}'),
            '^' => Some('\u{302}'),
            '=' => Some('\u{304}'),
            '.' => Some('\u{307}'),
            'v' => Some('\u{30C}'),
            'c' => Some('\u{327}'),
            'u' => Some('\u{306}'),
            'H' => Some('\u{30B}'),
            _ => None,
        };
        if let Some(mark) = accent {
            let (letter, used) = accent_target(&chars, i + 2);
            if let Some(letter) = letter {
                out.push(letter);
                out.push(mark);
                i = used;
                continue;
            }
        }
        let letters: String = chars[i + 1..]
            .iter()
            .take_while(|c| c.is_ascii_alphabetic())
            .collect();
        let (replacement, consumed) = match letters.as_str() {
            s if s.starts_with("ss") => ("ß", 2),
            s if s.starts_with("aa") => ("å", 2),
            s if s.starts_with('l') => ("ł", 1),
            s if s.starts_with('L') => ("Ł", 1),
            s if s.starts_with('o') => ("ø", 1),
            s if s.starts_with('O') => ("Ø", 1),
            _ => ("", 0),
        };
        if consumed > 0 {
            out.push_str(replacement);
            i += 1 + consumed;
        } else {
            out.push(chars[i]);
            i += 1;
        }
    }
    out.retain(|c| c != '{' && c != '}');
    out.nfc().collect()
}

/// The letter an accent applies to: `{x}`, `{\i}`, or the next character.
fn accent_target(chars: &[char], at: usize) -> (Option<char>, usize) {
    match chars.get(at) {
        Some('{') => {
            let inner: Vec<&char> = chars[at + 1..].iter().take_while(|c| **c != '}').collect();
            let used = at + 1 + inner.len() + 1;
            match inner.as_slice() {
                [letter] if letter.is_alphabetic() => (Some(**letter), used),
                ['\\', 'i'] => (Some('i'), used),
                _ => (None, at),
            }
        }
        Some('\\') if chars.get(at + 1) == Some(&'i') => (Some('i'), at + 2),
        Some(letter) if letter.is_alphabetic() => (Some(*letter), at + 1),
        _ => (None, at),
    }
}

fn strip_prefix_ignore_case(text: &str, prefix: &str) -> String {
    let matches = text
        .get(..prefix.len())
        .is_some_and(|head| head.eq_ignore_ascii_case(prefix));
    if matches {
        text[prefix.len()..].trim().to_owned()
    } else {
        text.to_owned()
    }
}

fn is_email(token: &str) -> bool {
    token
        .split_once('@')
        .is_some_and(|(local, domain)| !local.is_empty() && domain.contains('.'))
}

/// An all-caps word of at least two letters; single initials such as `J.` do not count.
fn is_all_caps(token: &str) -> bool {
    let letters: Vec<char> = token.chars().filter(|c| c.is_alphabetic()).collect();
    letters.len() >= 2 && letters.iter().all(|c| c.is_uppercase())
}

#[cfg(test)]
mod tests {
    use super::{
        clean_name, is_placeholder_name, is_wire_name, looks_like_person, normalize_name,
        parse_byline,
    };

    fn names(raw: &str) -> Vec<String> {
        parse_byline(raw).authors
    }

    #[test]
    fn two_people_with_a_comma_attached_agency() {
        let parsed = parse_byline("ALANNA DURKIN RICHER and GENE JOHNSON, Associated Press");
        assert_eq!(parsed.authors, ["ALANNA DURKIN RICHER", "GENE JOHNSON"]);
        assert_eq!(parsed.agency_context.as_deref(), Some("Associated Press"));
        assert!(parsed.was_split);
    }

    #[test]
    fn three_names_are_three_people() {
        assert_eq!(
            names("Ana Ruiz, Ben Cole and Cy Dunn"),
            ["Ana Ruiz", "Ben Cole", "Cy Dunn"]
        );
        assert_eq!(names("Ana Ruiz & Ben Cole"), ["Ana Ruiz", "Ben Cole"]);
    }

    #[test]
    fn pipes_and_semicolons_separate_authors() {
        assert_eq!(
            names("Alannah Hill | Anton Sokolin | NK News"),
            ["Alannah Hill", "Anton Sokolin", "NK News"]
        );
        assert_eq!(names("Ana Ruiz; Ben Cole"), ["Ana Ruiz", "Ben Cole"]);
    }

    #[test]
    fn titles_stay_out_of_names_and_one_author_is_not_split() {
        let parsed = parse_byline("John Smith, Senior Correspondent");
        assert_eq!(parsed.authors, ["John Smith"]);
        assert!(!parsed.was_split);
        let with_agency = parse_byline("Gene Johnson, Associated Press");
        assert_eq!(with_agency.authors, ["Gene Johnson"]);
        assert_eq!(
            with_agency.agency_context.as_deref(),
            Some("Associated Press")
        );
        assert!(!with_agency.was_split);
        assert_eq!(names("John Smith, Jr"), ["John Smith, Jr"]);
    }

    #[test]
    fn a_trailing_agencies_part_is_context() {
        let parsed = parse_byline("Anna Betts and agencies");
        assert_eq!(parsed.authors, ["Anna Betts"]);
        assert_eq!(parsed.agency_context.as_deref(), Some("agencies"));
    }

    #[test]
    fn a_collective_byline_is_kept_as_the_only_author() {
        let parsed = parse_byline("Reuters");
        assert_eq!(parsed.authors, ["Reuters"]);
        assert!(parsed.agency_context.is_none());
        assert!(is_wire_name(&parsed.authors[0]));
        assert!(parse_byline("   ").authors.is_empty());
        assert!(parse_byline("").authors.is_empty());
    }

    #[test]
    fn cleaning_handles_prefixes_emails_and_trailing_roles() {
        assert_eq!(
            clean_name(
                "BY DASHAN HENDRICKS Business content manager hendricksd@jamaicaobserver.com"
            ),
            "DASHAN HENDRICKS"
        );
        assert_eq!(clean_name("(earlier) Lucy Campbell"), "Lucy Campbell");
        assert_eq!(clean_name("(Later) Lucy Campbell"), "Lucy Campbell");
        assert_eq!(clean_name("By Lucy Campbell lucy@e.org"), "Lucy Campbell");
        for untouched in [
            "Lucy Campbell",
            "Van Der Berg",
            "JANE DOE",
            "Mary-Jane O'Neil",
        ] {
            assert_eq!(clean_name(untouched), untouched);
            assert_eq!(clean_name(&clean_name(untouched)), untouched);
        }
    }

    #[test]
    fn full_pipeline_on_a_dirty_composite() {
        assert_eq!(
            names("BY DASHAN HENDRICKS Business content manager hendricksd@jamaicaobserver.com"),
            ["DASHAN HENDRICKS"]
        );
        assert_eq!(
            names("(earlier) Lucy Campbell and Sam Lee"),
            ["Lucy Campbell", "Sam Lee"]
        );
    }

    #[test]
    fn initials_are_not_an_all_caps_run() {
        assert_eq!(clean_name("J. H. Webster Clayeh"), "J. H. Webster Clayeh");
        assert_eq!(clean_name("BY SETH J. FRANTZMAN"), "SETH J. FRANTZMAN");
    }

    #[test]
    fn a_signature_with_an_email_keeps_only_the_name() {
        assert_eq!(
            clean_name("Miguel Thomas Opinion Editor thomasm@jamaicaobserver.com"),
            "Miguel Thomas"
        );
        assert_eq!(
            clean_name("Alayne Richards Reporter AlayneR@jamaicaobserver.com"),
            "Alayne Richards"
        );
        // No email, no cut: a mixed-case name is never trimmed on a guess.
        assert_eq!(
            clean_name("Rachid Parchment Sports Writer"),
            "Rachid Parchment Sports Writer"
        );
        assert!(parse_byline("shoshana.gordon@propublica.org")
            .authors
            .is_empty());
    }

    #[test]
    fn a_collaboration_partner_is_context_not_an_author() {
        let parsed = parse_byline("BY ELLIOT HELLER AND IN COLLABORATION WITH ISDF");
        assert_eq!(parsed.authors, ["ELLIOT HELLER"]);
        assert_eq!(parsed.agency_context.as_deref(), Some("ISDF"));
        assert!(!parsed.was_split);
    }

    #[test]
    fn latex_accents_from_arxiv_feeds_are_decoded() {
        for (raw, decoded) in [
            ("Raquel Mart\\'inez-Espa\\~na", "Raquel Martínez-España"),
            ("Christoph Benzm\\\"uller", "Christoph Benzmüller"),
            ("Mircea Lic\\v{a}", "Mircea Licǎ"),
            ("Ond\\v{r}ej Ku\\v{z}elka", "Ondřej Kuželka"),
            ("Mateusz S{\\l}uszniak", "Mateusz Słuszniak"),
            (
                "\\c{S}aziye Bet\\\"ul \\\"Ozate\\c{s}",
                "Şaziye Betül Özateş",
            ),
            ("Dmitrij \\.Zatuchin", "Dmitrij Żatuchin"),
            ("Mariano P\\'erez", "Mariano Pérez"),
            ("Jos\\'{e} Garc\\'{\\i}a", "José García"),
        ] {
            assert_eq!(clean_name(raw), decoded, "{raw}");
        }
        assert_eq!(clean_name("Plain Name"), "Plain Name");
    }

    #[test]
    fn affiliations_places_and_beat_titles_are_trimmed_narrowly() {
        for (raw, cleaned) in [
            ("Chi Zhang (Qwen DianJin Team", "Chi Zhang"),
            ("Weibo Gao (Hong Kong Polytechnic University)", "Weibo Gao"),
            ("Shah Meer Baloch in Islamabad", "Shah Meer Baloch"),
            ("Aakash Hassan in Delhi", "Aakash Hassan"),
            (
                "Jason Burke International security correspondent",
                "Jason Burke",
            ),
            ("Andrew Gregory Health editor", "Andrew Gregory"),
            // Left alone: the parenthesis is inside the name, and short names are never cut.
            ("Lifan (Eric) Guo", "Lifan (Eric) Guo"),
            ("Anna Editor", "Anna Editor"),
            ("Mary-Jane Smith", "Mary-Jane Smith"),
        ] {
            assert_eq!(clean_name(raw), cleaned, "{raw}");
        }
    }

    #[test]
    fn particles_and_caseless_scripts_look_like_people() {
        for name in [
            "Maximilian von Klinski",
            "Juan de la Cruz",
            "गोपाल दाहाल",
            "جريدة الراية",
            "Mary-Jane O'Neil",
        ] {
            assert!(looks_like_person(name), "{name}");
        }
        for not in [
            "von Klinski",
            "Maximilian von",
            "emil_sorensen",
            "FRANCE24",
            "NK News Desk Team Staff",
        ] {
            assert!(!looks_like_person(not), "{not}");
        }
    }

    #[test]
    fn placeholders_are_exact_names_not_a_heuristic() {
        for placeholder in [
            "Jane Doe",
            "  AUTHOR ",
            "Webmaster",
            "Newswire Editor",
            "Newsroom",
        ] {
            assert!(is_placeholder_name(placeholder), "{placeholder}");
        }
        for person in [
            "Jane Doe-Smith",
            "Janet Doe",
            "Author Smith",
            "Editor Chen",
            "Admin Ali",
        ] {
            assert!(!is_placeholder_name(person), "{person}");
        }
    }

    #[test]
    fn wire_names_are_exact_not_heuristic() {
        for wire in [
            "AP",
            "The Associated Press",
            "  agence   France-Presse ",
            "RT",
        ] {
            assert!(is_wire_name(wire), "{wire}");
        }
        for person in [
            "Anne Pressley",
            "Reuters Staff Writer Jo Kim",
            "Ap Dijksterhuis",
        ] {
            assert!(!is_wire_name(person), "{person}");
        }
        assert_eq!(normalize_name("  The  AP "), "the ap");
    }
}
