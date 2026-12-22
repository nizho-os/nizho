//! "Sun times for": the place the changing Ribbon wallpaper takes its sunrise and sunset from.
//! The places come from /usr/share/nizho/cities.tsv (GeoNames, CC BY 4.0), read on this
//! computer; the choice is stored by `nizho-wallpaper place set`, so nothing goes online.

pub const CITIES: &str = "/usr/share/nizho/cities.tsv";
pub const TITLE: &str = "Sun times for";
pub const CREDIT: &str = "Places from GeoNames (CC BY 4.0), kept on this computer. Choosing one sends nothing over the network. Sunrise and sunset are estimated from it.";

#[derive(Clone, Debug, PartialEq)]
pub struct City {
    pub name: String,
    /// Lower-case ASCII names to match, besides the name itself.
    pub search: Vec<String>,
    pub region: String,
    pub country: String,
    /// Two-letter country code, as in the tz database's zone.tab.
    pub code: String,
    /// Two decimals, as nizho-wallpaper wants them.
    pub lat: String,
    pub lon: String,
}

impl City {
    /// "Chennai, Tamil Nadu, India"; a region equal to the name (Singapore) is left out.
    pub fn label(&self) -> String {
        let mut parts = vec![self.name.as_str()];
        if !self.region.is_empty() && self.region != self.name {
            parts.push(&self.region);
        }
        if !self.country.is_empty() && self.country != self.name {
            parts.push(&self.country);
        }
        parts.join(", ")
    }
}

fn two_decimals(v: &str, max: f64) -> bool {
    let Some((whole, frac)) = v.trim_start_matches('-').split_once('.') else { return false };
    !whole.is_empty() && whole.len() <= 3 && whole.bytes().all(|b| b.is_ascii_digit())
        && frac.len() == 2 && frac.bytes().all(|b| b.is_ascii_digit())
        && v.parse::<f64>().is_ok_and(|x| x.abs() <= max)
}

/// The list, in file order (most people first). Lines that do not have seven fields or valid
/// coordinates are skipped.
pub fn parse(text: &str) -> Vec<City> {
    text.lines()
        .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
        .filter_map(|l| {
            let f: Vec<&str> = l.split('\t').collect();
            if f.len() != 7 || f[0].is_empty() || !two_decimals(f[5], 90.0) || !two_decimals(f[6], 180.0) {
                return None;
            }
            Some(City {
                name: f[0].to_string(),
                search: f[1].split('|').filter(|s| !s.is_empty()).map(str::to_string).collect(),
                region: f[2].to_string(),
                country: f[3].to_string(),
                code: f[4].to_string(),
                lat: f[5].to_string(),
                lon: f[6].to_string(),
            })
        })
        .collect()
}

/// How well a place's names match `q`: 0 the name itself, 1 a name starting with it or an
/// other name (Madras) equal to it, 2 an other name starting with it.
fn tier(c: &City, q: &str) -> Option<usize> {
    let name = c.name.to_lowercase();
    if name == q {
        Some(0)
    } else if name.starts_with(q) || c.search.iter().any(|s| s == q) {
        Some(1)
    } else if c.search.iter().any(|s| s.starts_with(q)) {
        Some(2)
    } else {
        None
    }
}

fn ranked<'a>(cities: &'a [City], q: &str, place_words: &[&str], home: Option<&str>) -> Vec<&'a City> {
    // Each tier in two halves: the computer's own country first.
    let mut tiers: [Vec<&City>; 6] = Default::default();
    for c in cities {
        let Some(t) = tier(c, q) else { continue };
        if !place_words.is_empty() {
            let place = format!("{} {}", c.region, c.country).to_lowercase();
            if !place_words.iter().all(|w| place.contains(w)) {
                continue;
            }
        }
        let away = usize::from(home != Some(c.code.as_str()));
        tiers[t * 2 + away].push(c);
    }
    tiers.into_iter().flatten().collect()
}

/// Places for what was typed, best first (see `tier`); inside each tier the places of `home`
/// (the computer's country code) first, then more people first. Nothing typed: the biggest
/// places of `home`.
/// Words after a comma narrow by region or country ("Salem, Oregon"); without a comma, a
/// text that names no place is tried as a name and then region or country ("salem india").
/// At most `limit`.
pub fn search<'a>(cities: &'a [City], typed: &str, limit: usize, home: Option<&str>) -> Vec<&'a City> {
    let typed = typed.trim().to_lowercase();
    let mut parts = typed.splitn(2, ',');
    let name = parts.next().unwrap_or("").trim().to_string();
    if name.is_empty() {
        return match home {
            Some(h) => cities.iter().filter(|c| c.code == h).take(limit).collect(),
            None => Vec::new(),
        };
    }
    let rest: Vec<&str> = parts.next().map(|r| r.split_whitespace().collect()).unwrap_or_default();
    let mut found = ranked(cities, &name, &rest, home);
    if found.is_empty() && rest.is_empty() {
        let words: Vec<&str> = name.split_whitespace().collect();
        if words.len() > 1 {
            found = ranked(cities, words[0], &words[1..], home);
        }
    }
    found.truncate(limit);
    found
}

/// The subtitle: the chosen place, or the time zone it falls back to.
pub fn subtitle(chosen: Option<&str>, zone: Option<&str>) -> String {
    // UTC and the like name no place, so there is nothing to work out sun times from.
    let zone = zone.filter(|z| !z.starts_with("Etc/") && !["UTC", "UCT", "GMT", "Zulu", "Universal", "Greenwich"].contains(z));
    match (chosen, zone) {
        (Some(name), _) => name.to_string(),
        (None, Some(z)) => format!("From your time zone ({}). Choose your city so sunrise and sunset match yours.", zone_city(z)),
        (None, None) => "No place yet. Choose your city for sunrise and sunset.".to_string(),
    }
}

/// The country code of a time zone from the tz database's zone.tab text ("IN" for Asia/Kolkata).
pub fn zone_country(zone_tab: &str, zone: &str) -> Option<String> {
    zone_tab.lines().filter(|l| !l.starts_with('#')).find_map(|l| {
        let f: Vec<&str> = l.split('\t').collect();
        (f.len() >= 3 && f[2] == zone && f[0].len() == 2).then(|| f[0].to_string())
    })
}

/// "Asia/Kolkata" -> "Kolkata", "America/Argentina/Buenos_Aires" -> "Buenos Aires".
pub fn zone_city(zone: &str) -> String {
    zone.rsplit('/').next().unwrap_or(zone).replace('_', " ")
}

/// The chosen place from `nizho-wallpaper place` output: its first line, when the command
/// printed a name and a coordinates line.
pub fn chosen_from_output(out: &str) -> Option<String> {
    let mut lines = out.lines();
    let name = lines.next()?.trim();
    let coords = lines.next()?.trim();
    (!name.is_empty() && coords.split(' ').count() == 2).then(|| name.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIST: &str = "# GeoNames\n\
        Chengdu\t\tSichuan\tChina\tCN\t30.67\t104.07\n\
        Mumbai\tbombay|mumbai\tMaharashtra\tIndia\tIN\t19.07\t72.88\n\
        Chennai\tmadras\tTamil Nadu\tIndia\tIN\t13.09\t80.28\n\
        New Delhi\t\tDelhi\tIndia\tIN\t28.64\t77.22\n\
        Salem\t\tTamil Nadu\tIndia\tIN\t11.65\t78.16\n\
        Salem\t\tOregon\tUnited States\tUS\t44.94\t-123.04\n\
        Chennimalai\t\tTamil Nadu\tIndia\tIN\t11.16\t77.60\n\
        Singapore\t\tSingapore\tSingapore\tSG\t1.29\t103.85\n\
        Bad line\n\
        Nowhere\t\tX\tY\tXX\t95.00\t10.00\n\
        Pollachi\t\tTamil Nadu\tIndia\tIN\t10.66\t77.01\n";

    fn names(v: Vec<&City>) -> Vec<String> { v.into_iter().map(City::label).collect() }

    #[test]
    fn reads_the_list_and_skips_broken_lines() {
        let c = parse(LIST);
        assert_eq!(c.len(), 9);
        assert_eq!(c[2].label(), "Chennai, Tamil Nadu, India");
        assert_eq!(c[7].label(), "Singapore");
        assert!(!c.iter().any(|x| x.name == "Nowhere"), "a latitude past 90 is not a place");
    }

    #[test]
    fn the_name_wins_then_names_starting_with_it_then_old_names() {
        let c = parse(LIST);
        assert_eq!(names(search(&c, "chenn", 10, Some("IN"))), ["Chennai, Tamil Nadu, India", "Chennimalai, Tamil Nadu, India"]);
        assert_eq!(names(search(&c, "Madras", 10, Some("IN"))), ["Chennai, Tamil Nadu, India"]);
        assert_eq!(names(search(&c, "bombay", 10, Some("IN"))), ["Mumbai, Maharashtra, India"]);
        assert_eq!(names(search(&c, " POLLACHI ", 10, Some("IN"))), ["Pollachi, Tamil Nadu, India"]);
        assert_eq!(names(search(&c, "new delhi", 10, Some("IN"))), ["New Delhi, Delhi, India"]);
        assert!(search(&c, "", 10, None).is_empty() && search(&c, "  ", 10, None).is_empty());
        assert!(search(&c, "zzz", 10, Some("IN")).is_empty());
    }

    #[test]
    fn a_region_or_country_after_the_name_narrows_it() {
        let c = parse(LIST);
        assert_eq!(names(search(&c, "salem", 10, Some("IN"))).len(), 2);
        assert_eq!(names(search(&c, "Salem, Oregon", 10, Some("IN"))), ["Salem, Oregon, United States"]);
        assert_eq!(names(search(&c, "salem india", 10, Some("IN"))), ["Salem, Tamil Nadu, India"]);
        assert_eq!(names(search(&c, "salem, tamil", 10, Some("IN"))), ["Salem, Tamil Nadu, India"]);
    }

    #[test]
    fn the_computers_own_country_comes_first() {
        let c = parse(LIST);
        assert_eq!(names(search(&c, "chen", 3, Some("IN")))[0], "Chennai, Tamil Nadu, India");
        assert_eq!(names(search(&c, "chen", 3, Some("CN")))[0], "Chengdu, Sichuan, China");
        assert_eq!(names(search(&c, "chen", 3, None))[0], "Chengdu, Sichuan, China", "no country: most people first");
        assert_eq!(names(search(&c, "", 2, Some("IN"))), ["Mumbai, Maharashtra, India", "Chennai, Tamil Nadu, India"]);
        let tab = "# comment\nIN\t+2232+08822\tAsia/Kolkata\nUS\t+404251-0740023\tAmerica/New_York\tEastern\n";
        assert_eq!(zone_country(tab, "Asia/Kolkata").as_deref(), Some("IN"));
        assert_eq!(zone_country(tab, "America/New_York").as_deref(), Some("US"));
        assert_eq!(zone_country(tab, "UTC"), None);
    }

    #[test]
    fn at_most_the_limit() {
        let c = parse(LIST);
        assert_eq!(search(&c, "s", 1, Some("IN")).len(), 1);
    }

    #[test]
    fn subtitles_say_where_the_sun_times_come_from() {
        assert_eq!(subtitle(Some("Chennai, Tamil Nadu, India"), Some("Asia/Kolkata")), "Chennai, Tamil Nadu, India");
        for no_place in ["UTC", "Etc/UTC", "Etc/GMT+5"] {
            assert_eq!(subtitle(None, Some(no_place)), "No place yet. Choose your city for sunrise and sunset.");
        }
        assert_eq!(subtitle(None, Some("Asia/Kolkata")), "From your time zone (Kolkata). Choose your city so sunrise and sunset match yours.");
        assert_eq!(zone_city("America/Argentina/Buenos_Aires"), "Buenos Aires");
        assert_eq!(chosen_from_output("Chennai, Tamil Nadu, India\n13.09 80.28\n").as_deref(), Some("Chennai, Tamil Nadu, India"));
        assert_eq!(chosen_from_output(""), None);
        assert_eq!(chosen_from_output("Only a name\n"), None);
    }

    #[test]
    fn the_shipped_list_reads_whole_when_present() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../desktop/wallpapers/dynamic/cities.tsv");
        let Ok(text) = std::fs::read_to_string(path) else { return };
        let c = parse(&text);
        let lines = text.lines().filter(|l| !l.starts_with('#')).count();
        assert_eq!(c.len(), lines, "every line of the shipped list is a place");
        assert_eq!(names(search(&c, "Chennai", 1, Some("IN"))), ["Chennai, Tamil Nadu, India"]);
        assert_eq!(names(search(&c, "madras", 1, Some("IN"))), ["Chennai, Tamil Nadu, India"]);
        assert_eq!(names(search(&c, "Coimbatore", 1, Some("IN"))), ["Coimbatore, Tamil Nadu, India"]);
    }
}
