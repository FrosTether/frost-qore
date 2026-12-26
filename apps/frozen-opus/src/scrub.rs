//! Swap identifying details for believable stand-ins before a prompt leaves
//! the device, and swap them back in the answer.
//!
//! What it finds: things on the owner's private list, and patterns such as
//! emails, phone numbers, cards and "my name is". What it can miss: names and
//! places not on the list, rare facts, and writing style. It lowers risk; it
//! doesn't make a prompt anonymous.
use crate::{random, R};
use regex::Regex;

const FIRST: [&str; 12] = [
    "Riley", "Jordan", "Casey", "Morgan", "Avery", "Quinn", "Rowan", "Skyler", "Emerson", "Finley",
    "Harper", "Reese",
];
const LAST: [&str; 12] = [
    "Calloway",
    "Whitlock",
    "Marlowe",
    "Ellery",
    "Hartwell",
    "Lockridge",
    "Pemberton",
    "Ashby",
    "Winslow",
    "Thorne",
    "Kestrel",
    "Bramwell",
];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    Email,
    Link,
    Secret,
    Card,
    Ssn,
    Ip,
    Phone,
    Street,
    Date,
    Name,
    Other,
}
/// The prompt to send, and what is needed to undo it. The map never leaves the device.
#[derive(Debug)]
pub struct Scrubbed {
    pub text: String,
    swaps: Vec<(String, String)>, // (original, stand-in)
}

fn pick<'a>(v: &[&'a str]) -> &'a str {
    v[u32::from_be_bytes(random()) as usize % v.len()]
}
fn digits(n: usize) -> String {
    (0..n)
        .map(|_| char::from(b'0' + (u32::from_be_bytes(random()) % 10) as u8))
        .collect()
}
fn luhn(s: &str) -> bool {
    let d: Vec<u32> = s.chars().filter_map(|c| c.to_digit(10)).collect();
    let sum: u32 = d
        .iter()
        .rev()
        .enumerate()
        .map(|(i, &x)| if i % 2 == 0 { x } else { x * 2 % 10 + x / 5 })
        .sum();
    (13..=19).contains(&d.len()) && sum.is_multiple_of(10)
}
/// Stand-ins use ranges reserved for examples, so they never point at a real person.
fn stand_in(kind: Kind, original: &str) -> String {
    match kind {
        Kind::Email => format!("{}{}@example.com", pick(&FIRST).to_lowercase(), digits(4)),
        Kind::Link => format!("https://example.com/{}", digits(6)),
        Kind::Secret => format!("SECRET{}", digits(8)),
        Kind::Card => format!("4000 0000 {} {}", digits(4), digits(4)),
        Kind::Ssn => format!("000-{}-{}", digits(2), digits(4)),
        Kind::Ip => format!("192.0.2.{}", 1 + u32::from_be_bytes(random()) % 254),
        Kind::Phone => format!(
            "({}) 555-01{}",
            200 + u32::from_be_bytes(random()) % 700,
            digits(2)
        ),
        Kind::Street => format!(
            "{} {} Street",
            100 + u32::from_be_bytes(random()) % 9000,
            pick(&LAST)
        ),
        Kind::Date => format!(
            "19{}-0{}-1{}",
            50 + u32::from_be_bytes(random()) % 50,
            1 + random::<1>()[0] % 9,
            digits(1)
        ),
        Kind::Name => {
            let n = original.split_whitespace().count();
            let first = pick(&FIRST).to_string();
            if n < 2 {
                first
            } else {
                format!("{first} {}", pick(&LAST))
            }
        }
        Kind::Other => format!("Item{}", digits(5)),
    }
}
fn looks_like_name(s: &str) -> bool {
    let w: Vec<_> = s.split_whitespace().collect();
    (1..=4).contains(&w.len())
        && w.iter().all(|w| {
            w.starts_with(char::is_uppercase)
                && w.chars().all(|c| c.is_alphabetic() || ".'-".contains(c))
        })
}
fn classify(s: &str) -> Kind {
    for (k, r) in patterns() {
        if r.find(s).is_some_and(|m| m.len() == s.len()) && (k != Kind::Card || luhn(s)) {
            return k;
        }
    }
    if looks_like_name(s) {
        Kind::Name
    } else {
        Kind::Other
    }
}
fn patterns() -> Vec<(Kind, Regex)> {
    [
        (Kind::Email, r"(?i)\b[a-z0-9._%+-]+@[a-z0-9-]+(?:\.[a-z0-9-]+)+\b"),
        (Kind::Link, r#"(?i)\bhttps?://[^\s<>"')\]]+"#),
        (Kind::Secret, r"\b(?:0x)?[0-9a-fA-F]{32,}\b|\b(?:sk|pk|ghp|xox[bp]|AKIA)[-_A-Za-z0-9]{16,}\b"),
        (Kind::Card, r"\b\d(?:[ -]?\d){12,18}\b"),
        (Kind::Ssn, r"\b\d{3}-\d{2}-\d{4}\b"),
        (Kind::Ip, r"\b(?:(?:25[0-5]|2[0-4]\d|1?\d?\d)\.){3}(?:25[0-5]|2[0-4]\d|1?\d?\d)\b"),
        (Kind::Phone, r"(?:\+\d{1,3}[ .-]?)?(?:\(\d{3}\) ?|\b\d{3}[ .-])\d{3}[ .-]\d{4}\b|\+\d{8,15}\b"),
        (Kind::Street, r"\b\d{1,5} (?:[A-Z][\w']+ ){1,3}(?:Street|St|Avenue|Ave|Road|Rd|Lane|Ln|Drive|Dr|Boulevard|Blvd|Court|Ct|Way|Place|Pl)\b\.?"),
    ]
    .into_iter()
    .map(|(k, r)| (k, Regex::new(r).expect("fixed pattern")))
    .collect()
}
/// Patterns where only the first group is the private part.
fn phrases() -> Vec<(Kind, Regex)> {
    const NAME: &str = r"([A-Z][\w'-]+(?: [A-Z][\w'-]+){0,2})";
    [
        (Kind::Name, format!(r"\b(?:[Mm]y name is|[Mm]y name's|[Cc]all me|[Ss]igned,?|[Ss]incerely,?|[Rr]egards,?)\s+{NAME}")),
        (Kind::Name, format!(r"\b(?:Mr|Mrs|Ms|Mx|Dr|Prof)\.? {NAME}")),
        (Kind::Name, format!(r"\b[Mm]y (?:wife|husband|partner|boss|son|daughter|child|kid|mother|father|mom|dad|brother|sister|friend|doctor|landlord|manager),? {NAME}")),
        (Kind::Date, r"(?i)\b(?:born(?: on)?|dob:?|date of birth:?|birthday(?: is)?)\s+((?:\d{1,4}[/.-]){2}\d{1,4}|[a-z]+ \d{1,2},? \d{4})".into()),
    ]
    .into_iter()
    .map(|(k, r)| (k, Regex::new(&r).expect("fixed pattern")))
    .collect()
}

/// `private` holds the owner's own list; `found` holds extras, such as what a
/// model on this same device picked out.
pub fn scrub(prompt: &str, private: &[String], found: &[String]) -> Scrubbed {
    let mut hits: Vec<(String, Kind)> = vec![];
    for w in private
        .iter()
        .chain(found)
        .map(|w| w.trim())
        .filter(|w| w.chars().count() > 1)
    {
        hits.push((w.into(), classify(w)));
    }
    for (k, r) in patterns() {
        hits.extend(
            r.find_iter(prompt)
                .filter(|m| k != Kind::Card || luhn(m.as_str()))
                .map(|m| (m.as_str().into(), k)),
        );
    }
    for (k, r) in phrases() {
        hits.extend(r.captures_iter(prompt).map(|c| (c[1].to_string(), k)));
    }
    // Longest first, so "Jacob Frost" is replaced before "Jacob".
    hits.sort_by(|a, b| b.0.len().cmp(&a.0.len()).then(a.0.cmp(&b.0)));
    hits.dedup_by(|a, b| a.0 == b.0);
    let mut swaps: Vec<(String, String)> = vec![];
    for (old, kind) in hits {
        if swaps.iter().any(|(o, _)| o.eq_ignore_ascii_case(&old)) {
            continue;
        }
        let known = |s: &str| swaps.iter().find(|(o, _)| o == s).map(|x| x.1.clone());
        let taken = |s: &str| {
            prompt.contains(s) || swaps.iter().any(|(o, n)| n.contains(s) || o.contains(s))
        };
        let new = loop {
            let s = stand_in(kind, &old);
            if !taken(&s) && !s.split(' ').any(|w| kind == Kind::Name && taken(w)) {
                break s;
            }
            if kind == Kind::Name && swaps.len() >= FIRST.len() - 2 {
                break format!("Person{}", digits(4));
            }
        };
        // A full name also covers its first and last word on their own.
        let parts: Vec<_> = old.split(' ').collect();
        let halves: Vec<_> = new.split(' ').collect();
        let mut extra = vec![];
        if kind == Kind::Name && parts.len() > 1 && halves.len() == 2 {
            for (o, n) in [(parts[0], halves[0]), (parts[parts.len() - 1], halves[1])] {
                if o.chars().count() > 2 && known(o).is_none() {
                    extra.push((o.to_string(), n.to_string()));
                }
            }
        }
        swaps.push((old, new));
        swaps.extend(extra);
    }
    swaps.sort_by_key(|s| std::cmp::Reverse(s.0.len()));
    let text = replace(
        prompt,
        swaps
            .iter()
            .map(|(a, b)| (a.as_str(), b.as_str()))
            .collect(),
        true,
    );
    swaps.retain(|(_, new)| text.contains(new.as_str()));
    Scrubbed { text, swaps }
}
/// Replace everything in one pass, so a stand-in is never itself replaced.
fn replace(text: &str, map: Vec<(&str, &str)>, any_case: bool) -> String {
    if map.is_empty() {
        return text.into();
    }
    let edge = |c: Option<char>| {
        if c.is_some_and(|c| c.is_alphanumeric() || c == '_') {
            r"\b"
        } else {
            ""
        }
    };
    let all: Vec<_> = map
        .iter()
        .map(|(a, _)| {
            format!(
                "{}{}{}",
                edge(a.chars().next()),
                regex::escape(a),
                edge(a.chars().last())
            )
        })
        .collect();
    let r = Regex::new(&format!(
        "{}{}",
        if any_case { "(?i)" } else { "" },
        all.join("|")
    ))
    .expect("escaped pattern");
    r.replace_all(text, |c: &regex::Captures| {
        let hit = &c[0];
        let exact = map.iter().find(|(a, _)| *a == hit);
        let found = exact.or_else(|| {
            map.iter()
                .find(|(a, _)| a.to_lowercase() == hit.to_lowercase())
        });
        found.map_or(hit, |(_, b)| b).to_string()
    })
    .into_owned()
}
impl Scrubbed {
    pub fn count(&self) -> usize {
        self.swaps.len()
    }
    /// Put the real details back into an answer.
    pub fn restore(&self, answer: &str) -> String {
        let mut map: Vec<_> = self
            .swaps
            .iter()
            .map(|(old, new)| (new.as_str(), old.as_str()))
            .collect();
        map.sort_by_key(|m| std::cmp::Reverse(m.0.len()));
        replace(answer, map, false)
    }
}

/// Question for a model on this device: which parts identify someone?
pub fn detector_prompt(prompt: &str) -> String {
    format!(
        "List every name, place, employer, account or other detail in the text that could identify a person. \
         Copy each one exactly, one per line, nothing else. If there are none, write NONE.\n\nText:\n{prompt}"
    )
}
/// Keep only answers that really occur in the prompt; a small model invents things.
pub fn parse_detected(prompt: &str, answer: &str) -> R<Vec<String>> {
    let v: Vec<String> = answer
        .lines()
        .map(|l| {
            l.trim()
                .trim_start_matches(['-', '*', '•', ' '])
                .trim_matches(['"', '\'', '.'])
                .to_string()
        })
        .filter(|l| l.chars().count() > 2 && l.len() < 80 && prompt.contains(l.as_str()))
        .collect();
    if v.is_empty() && !answer.to_uppercase().contains("NONE") {
        return Err("the local model gave no usable list".into());
    }
    Ok(v)
}

#[cfg(test)]
mod tests {
    use super::*;
    const PROMPT: &str = "Hi, my name is Dana Whitfield, born on 03/14/1985. I live at 42 Maple Hollow Road. \
        Email dana.w@corp.example.org or call (415) 867-5309. Card 4111 1111 1111 1111, SSN 123-45-6789, \
        server 10.20.30.40. My boss, Priya Raman, said Dana should write to Acme Robotics. Order 1234567890123 is late.";
    #[test]
    fn nothing_known_leaves_and_everything_returns() {
        for _ in 0..50 {
            let s = scrub(PROMPT, &["Acme Robotics".into()], &[]);
            for secret in [
                "Dana",
                "Whitfield",
                "03/14/1985",
                "Maple",
                "dana.w",
                "867-5309",
                // Both groups: one alone can turn up by chance in a random stand-in.
                "4111 1111",
                "123-45-6789",
                "10.20.30.40",
                "Priya",
                "Raman",
                "Acme",
            ] {
                assert!(!s.text.contains(secret), "{secret} leaked: {}", s.text);
            }
            assert!(
                s.text.contains("Order 1234567890123 is late"),
                "an ordinary number stays: {}",
                s.text
            );
            assert_eq!(s.restore(&s.text), PROMPT);
        }
    }
    #[test]
    fn partial_names_and_fresh_stand_ins() {
        let me = ["Jacob Frost".to_string()];
        let s = scrub("Write a bio for Jacob Frost. JACOB likes frost.", &me, &[]);
        assert!(!s.text.to_lowercase().contains("jacob"));
        let first = s
            .text
            .split("for ")
            .nth(1)
            .unwrap()
            .split(' ')
            .next()
            .unwrap();
        assert_eq!(s.restore(&format!("{first} is great.")), "Jacob is great.");
        let texts: std::collections::HashSet<_> = (0..20)
            .map(|_| scrub("I am Jacob Frost", &me, &[]).text)
            .collect();
        assert!(texts.len() > 5, "two prompts shouldn't share a stand-in");
        let plain = scrub("What is 2 + 2?", &me, &[]);
        assert_eq!((plain.text.as_str(), plain.count()), ("What is 2 + 2?", 0));
    }
    #[test]
    fn what_it_misses_is_known() {
        // Documented limit: an unlisted name with no cue is not found by patterns.
        assert!(scrub("Tell Marguerite I'm late", &[], &[])
            .text
            .contains("Marguerite"));
        // A local model can supply it. Inventions are ignored.
        let p = "Tell Marguerite I'm late";
        let found = parse_detected(p, "- Marguerite\n- Bob Smith").unwrap();
        assert_eq!(found, ["Marguerite"]);
        assert!(!scrub(p, &[], &found).text.contains("Marguerite"));
        assert!(parse_detected(p, "Sure! Here you go").is_err());
        assert!(parse_detected(p, "NONE").unwrap().is_empty());
    }
}
