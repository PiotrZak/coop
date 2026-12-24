//! Table-backed country aliases and legal-form suffixes.

/// Default ISO/code → display name mapping used by OCDS / procurement sinks.
pub const DEFAULT_COUNTRIES: &[(&str, &str)] = &[
    ("UR", "Uruguay"),
    ("UY", "Uruguay"),
    ("IT", "Italy"),
    ("PL", "Poland"),
    ("US", "United States"),
    ("USA", "United States"),
    ("DE", "Germany"),
    ("HR", "Croatia"),
    ("AR", "Argentina"),
    ("MX", "Mexico"),
    ("PE", "Peru"),
    ("KE", "Kenya"),
    ("GH", "Ghana"),
    ("NG", "Nigeria"),
    ("ZM", "Zambia"),
    ("RW", "Rwanda"),
    ("TZ", "Tanzania"),
    ("TH", "Thailand"),
    ("AL", "Albania"),
    ("XK", "Kosovo"),
    ("LR", "Liberia"),
    ("GT", "Guatemala"),
    ("HN", "Honduras"),
    ("DO", "Dominican Republic"),
];

/// Table-backed [`CountryResolver`].
#[derive(Clone, Copy, Debug)]
pub struct TableCountryResolver<'a> {
    entries: &'a [(&'a str, &'a str)],
}

impl<'a> TableCountryResolver<'a> {
    pub const fn new(entries: &'a [(&'a str, &'a str)]) -> Self {
        Self { entries }
    }

    pub fn alias(&self, raw: &str) -> Option<String> {
        let upper = raw.trim().to_ascii_uppercase();
        self.entries
            .iter()
            .find(|(code, _)| code.eq_ignore_ascii_case(&upper))
            .map(|(_, name)| (*name).to_string())
    }

    pub fn normalize(&self, raw: &str) -> Option<String> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return None;
        }
        self.alias(trimmed).or_else(|| {
            if trimmed.eq_ignore_ascii_case("XX") {
                None
            } else if trimmed.len() == 2 && trimmed.chars().all(|ch| ch.is_ascii_alphabetic()) {
                Some(trimmed.to_ascii_uppercase())
            } else {
                Some(trimmed.to_string())
            }
        })
    }
}

impl Default for TableCountryResolver<'static> {
    fn default() -> Self {
        Self::new(DEFAULT_COUNTRIES)
    }
}

/// Default trailing legal-form suffixes stripped for fuzzy fallback searches.
pub const DEFAULT_LEGAL_SUFFIXES: &[&str] = &[
    " sp. z o.o.",
    " sp. z o. o.",
    " s.r.l.",
    " srl",
    " gmbh",
    " llc",
    " ltd",
    " limited",
    " ag",
    " sa",
    " sas",
    " bv",
    " plc",
    " inc",
    " inc.",
    " co.",
];

/// Suffix-table-backed [`NameNormalizer`].
#[derive(Clone, Copy, Debug)]
pub struct SuffixNameNormalizer<'a> {
    suffixes: &'a [&'a str],
    min_len: usize,
}

impl<'a> SuffixNameNormalizer<'a> {
    pub const fn new(suffixes: &'a [&'a str], min_len: usize) -> Self {
        Self { suffixes, min_len }
    }

    pub fn short_name(&self, name: &str) -> Option<String> {
        let trimmed = name.trim();
        let lower = trimmed.to_ascii_lowercase();
        for suffix in self.suffixes {
            if lower.ends_with(suffix) {
                let short = trimmed[..trimmed.len() - suffix.len()].trim();
                if short.len() >= self.min_len {
                    return Some(short.to_string());
                }
            }
        }
        None
    }
}

impl Default for SuffixNameNormalizer<'static> {
    fn default() -> Self {
        Self::new(DEFAULT_LEGAL_SUFFIXES, 3)
    }
}
