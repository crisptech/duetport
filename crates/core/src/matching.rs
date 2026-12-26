//! Is this song on another service the same song?
//!
//! Used to play a song somewhere else when its own service cannot. The rule is strict on purpose:
//! `Sure` plays without asking, so title, artist and version (live, remix, cover...) must all
//! agree. Anything that only looks alike is `Close`, and the user picks.

use crate::search::{Hit, Kind};
use crate::svc::Svc;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Verdict {
    No,
    Close,
    Sure,
}

/// Words that make it another recording, or another take on the song.
const VERSIONS: [(&str, &str); 25] = [
    ("live", "live"),
    ("remix", "remix"),
    ("rmx", "remix"),
    ("mashup", "remix"),
    ("bootleg", "remix"),
    ("flip", "remix"),
    ("cover", "cover"),
    ("tribute", "cover"),
    ("acoustic", "acoustic"),
    ("unplugged", "acoustic"),
    ("instrumental", "instrumental"),
    ("karaoke", "karaoke"),
    ("remaster", "remaster"),
    ("remastered", "remaster"),
    ("nightcore", "sped up"),
    ("slowed", "slowed"),
    ("reverb", "slowed"),
    ("8d", "8d"),
    ("demo", "demo"),
    ("extended", "extended"),
    ("edit", "edit"),
    ("piano", "piano"),
    ("orchestral", "orchestral"),
    ("symphonic", "orchestral"),
    ("rerecorded", "rerecorded"),
];
/// Words that say nothing about the song itself once the versions are compared.
const FILLER: [&str; 6] = ["original", "album", "single", "version", "mix", "stereo"];

/// Bracketed parts that only describe the upload, not the song.
fn is_noise(part: &str) -> bool {
    let p = part.to_lowercase();
    let words = ["official", "video", "audio", "lyric", "visuali", "hd", "hq", "4k", "mv", "explicit", "clean", "premiere"];
    if ["free download", "free dl", "out now"].iter().any(|n| p.contains(n)) {
        return true;
    }
    p.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).any(|w| words.iter().any(|n| w.starts_with(n)))
}

/// Drops "(Official Video)", "[Lyrics]", "(feat. X)", a trailing "HD" and the like.
pub fn clean_title(title: &str) -> String {
    strip(title, true)
}

/// Without the featured artists, and without the upload's noise when asked.
fn strip(title: &str, noise: bool) -> String {
    let mut out = String::new();
    let mut rest = title;
    while let Some(i) = rest.find(['(', '[']) {
        let close = if rest[i..].starts_with('(') { ')' } else { ']' };
        let Some(j) = rest[i..].find(close).map(|j| i + j) else { break };
        let inner = &rest[i + 1..j];
        let feat = inner.trim_start().to_lowercase();
        let featured = feat.starts_with("feat") || feat.starts_with("ft.") || feat.starts_with("ft ") || feat.starts_with("with ");
        out.push_str(&rest[..i]);
        if !(noise && is_noise(inner)) && !featured {
            out.push_str(&rest[i..=j]);
        }
        rest = &rest[j + 1..];
    }
    out.push_str(rest);
    // "Song ft. Someone" / "Song feat. Someone" outside brackets.
    let lower = out.to_lowercase();
    for sep in [" ft. ", " feat. ", " ft ", " feat "] {
        if let Some(i) = lower.find(sep).filter(|i| out.is_char_boundary(*i)) {
            out.truncate(i);
            break;
        }
    }
    let mut words: Vec<&str> = out.split_whitespace().collect();
    while words.last().is_some_and(|w| matches!(w.to_lowercase().as_str(), "hd" | "hq" | "4k" | "-" | "|")) {
        words.pop();
    }
    words.join(" ")
}

/// An uploader name as the artist: "JenniferLopezVEVO" -> "JenniferLopez", "Band - Topic" -> "Band".
pub fn clean_artist(artist: &str) -> String {
    let first = artist.split([',', '&']).next().unwrap_or("").trim();
    let first = first.strip_suffix(" - Topic").unwrap_or(first);
    let first = first.strip_suffix("VEVO").unwrap_or(first);
    first.trim().to_string()
}

/// One letter without its accent, for comparing.
fn plain(c: char) -> char {
    match c {
        'à'..='å' | 'ā' | 'ă' | 'ą' => 'a',
        'ç' | 'ć' | 'č' => 'c',
        'è'..='ë' | 'ē' | 'ė' | 'ę' | 'ě' => 'e',
        'ì'..='ï' | 'ī' | 'ı' => 'i',
        'ñ' | 'ń' | 'ň' => 'n',
        'ò'..='ö' | 'ø' | 'ō' | 'ő' => 'o',
        'ù'..='ü' | 'ū' | 'ů' | 'ű' => 'u',
        'ý' | 'ÿ' => 'y',
        'š' | 'ś' | 'ş' => 's',
        'ž' | 'ź' | 'ż' => 'z',
        'ł' => 'l',
        'ğ' => 'g',
        c => c,
    }
}

/// The words of a text: lower case, no accents, apostrophes and full stops gone, the rest of the
/// punctuation as spaces, "&" as "and".
fn words(s: &str) -> Vec<String> {
    let mut out = String::new();
    for c in s.to_lowercase().chars() {
        match c {
            '\'' | '’' | '‘' | '`' | '´' | '.' => {}
            '&' | '+' => out.push_str(" and "),
            '$' => out.push('s'),
            'ß' => out.push_str("ss"),
            'æ' => out.push_str("ae"),
            'œ' => out.push_str("oe"),
            c if c.is_alphanumeric() => out.push(plain(c)),
            _ => out.push(' '),
        }
    }
    out.split_whitespace().map(str::to_string).collect()
}

fn joined(s: &str) -> String {
    words(s).concat()
}

/// The version words in a title, sorted.
fn versions(title: &str) -> Vec<&'static str> {
    let w = words(&strip(title, false));
    let mut v: Vec<&'static str> = w.iter().filter_map(|x| VERSIONS.iter().find(|(a, _)| a == x).map(|(_, b)| *b)).collect();
    if w.windows(2).any(|p| (p[0] == "sped" || p[0] == "speed") && p[1] == "up") {
        v.push("sped up");
    }
    v.sort_unstable();
    v.dedup();
    v
}

/// The title without what the versions already say: "Song - 2011 Remaster" and
/// "Song (Remastered 2011)" are both "song".
fn core(title: &str) -> String {
    let w = words(&clean_title(title));
    let master = w.iter().any(|x| x.starts_with("remaster"));
    let year = |x: &str| x.len() == 4 && (x.starts_with("19") || x.starts_with("20")) && x.bytes().all(|b| b.is_ascii_digit());
    let kept: Vec<&String> = w.iter().enumerate().filter(|(i, x)| *i == 0 || !(x.starts_with("remaster") || FILLER.contains(&x.as_str()) || (master && year(x)))).map(|(_, x)| x).collect();
    kept.into_iter().map(String::as_str).collect()
}

/// The names in an artist line, each as one compared word: the whole line, and its parts.
fn names(artist: &str) -> Vec<String> {
    let a = artist.trim().strip_suffix(" - Topic").unwrap_or(artist.trim());
    let a = a.strip_suffix("VEVO").unwrap_or(a).replace('_', " ");
    let mut out: Vec<String> = Vec::new();
    let mut add = |s: &str| {
        let mut w = words(s);
        if w.len() > 1 && w[0] == "the" {
            w.remove(0);
        }
        while w.len() > 1 && matches!(w.last().map(String::as_str), Some("official" | "music")) {
            w.pop();
        }
        let n = w.concat();
        if !n.is_empty() && !out.contains(&n) {
            out.push(n);
        }
    };
    add(&a);
    for part in a.split([',', '&', ';', '/']) {
        for p in part.split(" x ").flat_map(|p| p.split(" and ")).flat_map(|p| p.split(" feat. ")).flat_map(|p| p.split(" ft. ")) {
            add(p);
        }
    }
    out
}

/// How a title can be read: the song's name, and who it says made it ("Artist - Song").
fn readings(title: &str) -> Vec<(String, Vec<String>)> {
    let mut out = vec![(core(title), Vec::new())];
    let t = clean_title(title).replace([' ', '\u{a0}'], " ").replace(" – ", " - ").replace(" — ", " - ");
    if let Some((left, right)) = t.split_once(" - ") {
        let (l, r) = (names(left), core(right));
        if !l.is_empty() && !r.is_empty() {
            out.push((r, l));
        }
    }
    out.retain(|(s, _)| !s.is_empty());
    out
}

fn share(a: &[String], b: &[String]) -> bool {
    a.iter().any(|x| b.contains(x))
}

/// Compares our song (`title` by `artist`, as its own service names them) with one search result.
/// `their_artist` is the first part of the result's second line.
pub fn judge(title: &str, artist: &str, kind: Kind, their_title: &str, their_artist: &str) -> Verdict {
    if !matches!(kind, Kind::Song | Kind::Video) {
        return Verdict::No;
    }
    let (ours, theirs) = (readings(title), readings(their_title));
    let (our_names, their_names) = (names(artist), names(their_artist));
    let same_version = versions(title) == versions(their_title);
    let mut best = Verdict::No;
    for (a, by_a) in &ours {
        for (b, by_b) in &theirs {
            if a != b {
                continue;
            }
            // Who made ours: the artist line, or the name in front of the title.
            let mine: Vec<String> = our_names.iter().chain(by_a).cloned().collect();
            // The other side's artist line has to say so itself: a title that merely names the
            // artist can be anyone's upload.
            let v = if same_version && share(&mine, &their_names) {
                Verdict::Sure
            } else if share(&mine, &their_names) || share(&mine, by_b) {
                Verdict::Close
            } else {
                Verdict::No
            };
            best = best.max(v);
        }
    }
    // The same artist and the one title inside the other: worth offering.
    if best == Verdict::No && share(&our_names, &their_names) {
        let (a, b) = (joined(&clean_title(title)), joined(&clean_title(their_title)));
        if a.chars().count().min(b.chars().count()) >= 4 && (a.contains(&b) || b.contains(&a)) {
            best = Verdict::Close;
        }
    }
    best
}

/// The results worth something, best first, each service's own order kept.
pub fn rank(title: &str, artist: &str, hits: &[Hit]) -> Vec<(Verdict, Hit)> {
    let mut out: Vec<(Verdict, Hit)> = hits
        .iter()
        .filter(|h| h.link.is_some())
        .map(|h| (judge(title, artist, h.kind, &h.title, first_artist(&h.subtitle)), h.clone()))
        .filter(|(v, _)| *v != Verdict::No)
        .collect();
    out.sort_by_key(|(v, _)| std::cmp::Reverse(*v));
    out
}

/// The artist part of a result's second line ("Artist · Album · 3:12").
pub fn first_artist(subtitle: &str) -> &str {
    subtitle.split(" · ").next().unwrap_or("").trim()
}

/// Which services to look in for a song that `not` cannot play: the ones on, in the usual order.
pub fn others(not: Svc, on: impl Fn(Svc) -> bool) -> Vec<Svc> {
    not.others().filter(|s| on(*s)).collect()
}

#[cfg(test)]
mod tests {
    use super::Verdict::{Close, No, Sure};
    use super::*;

    /// (our title, our artist, their title, their artist line, what it should be)
    const PAIRS: &[(&str, &str, &str, &str, Verdict)] = &[
        // The same song, written differently.
        ("Get Lucky (feat. Pharrell Williams and Nile Rodgers)", "Daft Punk", "Get Lucky", "Daft Punk, Pharrell Williams, Nile Rodgers", Sure),
        ("Bohemian Rhapsody", "Queen", "Bohemian Rhapsody", "Queen Official", Sure),
        ("Bohemian Rhapsody - 2011 Remaster", "Queen", "Bohemian Rhapsody (Remastered 2011)", "Queen", Sure),
        ("On The Floor ft. Pitbull", "Jennifer Lopez", "On The Floor - Radio Edit", "Jennifer Lopez, Pitbull", Close),
        ("On The Floor (Official Video) ft. Pitbull", "JenniferLopezVEVO", "On the Floor", "Jennifer Lopez, Pitbull", Sure),
        ("Jennifer Lopez - On The Floor (Official Video) HD", "JenniferLopezVEVO", "On The Floor", "Jennifer Lopez", Sure),
        ("Don't Stop Believin'", "Journey", "Don’t Stop Believin’", "Journey", Sure),
        ("Déjà Vu", "Beyoncé", "Deja Vu", "Beyonce", Sure),
        ("Mr. Brightside", "The Killers", "Mr Brightside", "The Killers", Sure),
        ("Mr. Brightside", "The Killers", "Mr. Brightside (Official Music Video)", "Killers", Sure),
        ("Shut Up and Dance", "WALK THE MOON", "Shut Up & Dance", "Walk The Moon", Sure),
        ("The Sound of Silence", "Simon & Garfunkel", "The Sound of Silence", "Simon and Garfunkel", Sure),
        ("HUMBLE.", "Kendrick Lamar", "HUMBLE", "Kendrick Lamar", Sure),
        ("TiK ToK", "Ke$ha", "TiK ToK", "Kesha", Sure),
        ("Call Me Every Day (feat. Wizkid)", "Chris_Brown", "Call Me Every Day", "Chris Brown, WizKid", Sure),
        ("Starboy", "The Weeknd, Daft Punk", "Starboy (Audio) ft. Daft Punk", "The Weeknd", Sure),
        ("Levels - Original Mix", "Avicii", "Levels", "Avicii", Sure),
        ("Live Forever", "Oasis", "Live Forever", "Oasis", Sure),
        ("Cover Me", "Bruce Springsteen", "Cover Me", "Bruce Springsteen", Sure),
        ("Around the World", "Daft Punk", "Around The World (Official Audio)", "Daft Punk - Topic", Sure),
        ("Rule the World [FREE DOWNLOAD]", "Some DJ", "Rule The World", "Some DJ", Sure),
        ("Some Band - Song [OUT NOW]", "A Label", "Song", "Some Band", Sure),
        ("1999", "Prince", "1999", "Prince", Sure),
        ("Dream On (Skrillex Remix)", "Aerosmith", "Dream On - Skrillex Remix", "Aerosmith", Sure),
        // Another recording, or another take: the user decides.
        ("Bohemian Rhapsody", "Queen", "Bohemian Rhapsody (Live Aid)", "Queen Official", Close),
        ("Bohemian Rhapsody", "Queen", "Bohemian Rhapsody - Remastered 2011", "Queen", Close),
        ("Creep", "Radiohead", "Creep (Acoustic)", "Radiohead", Close),
        ("Creep (Official Live Video)", "Radiohead", "Creep", "Radiohead", Close),
        ("Levels", "Avicii", "Levels - Skrillex Remix", "Avicii, Skrillex", Close),
        ("Bad Guy", "Billie Eilish", "bad guy (Instrumental)", "Billie Eilish", Close),
        ("Heat Waves", "Glass Animals", "Heat Waves (Slowed + Reverb)", "Glass Animals", Close),
        ("Heat Waves", "Glass Animals", "Heat Waves - Sped Up", "Glass Animals", Close),
        ("Around the World", "Daft Punk", "Around the World / Harder, Better, Faster, Stronger", "Daft Punk", Close),
        ("Get Lucky", "Daft Punk", "Daft Punk - Get Lucky (Lyrics)", "7clouds", Close),
        ("Dream On (Skrillex Remix)", "Aerosmith", "Dream On (Tiesto Remix)", "Aerosmith", No),
        // Not the song.
        ("Hello", "Adele", "Hello", "Lionel Richie", No),
        ("Hallelujah", "Jeff Buckley", "Hallelujah", "Leonard Cohen", No),
        ("Creep", "Radiohead", "Karma Police", "Radiohead", No),
        ("Get Lucky", "Daft Punk", "Get Lucky", "Halestorm", No),
        ("Get Lucky", "Daft Punk", "Get Lucky (Daft Punk Cover)", "Some Singer", No),
        ("Wonderwall", "Oasis", "Wonderwall (Karaoke Version)", "Sing King", No),
        ("Time", "Pink Floyd", "Time", "Hans Zimmer", No),
        ("One", "Metallica", "One", "U2", No),
        ("Yesterday", "The Beatles", "Yesterday Once More", "Carpenters", No),
        ("Song 2", "Blur", "Song", "Blur Tribute", No),
    ];

    #[test]
    fn pairs_from_the_sites() {
        assert!(PAIRS.len() >= 40);
        let wrong: Vec<_> = PAIRS.iter().map(|p| (p, judge(p.0, p.1, Kind::Song, p.2, p.3))).filter(|(p, v)| p.4 != *v).collect();
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    #[test]
    fn a_different_song_is_different_the_other_way_round_too() {
        for (t, a, tt, ta, _) in PAIRS.iter().filter(|p| p.4 == No) {
            assert_eq!(judge(tt, ta, Kind::Song, t, a), No, "{t} by {a} from {tt} by {ta}");
        }
        // A channel's copy leads to the artist's own song, though not back.
        assert_eq!(judge("Daft Punk - Get Lucky (Lyrics)", "7clouds", Kind::Video, "Get Lucky", "Daft Punk"), Sure);
    }

    #[test]
    fn only_songs_with_a_link_count_and_the_best_comes_first() {
        let h = |title: &str, sub: &str, kind, link: bool, idx| Hit { kind, title: title.into(), subtitle: sub.into(), art: None, explicit: false, link: link.then(|| format!("/track/{idx}")), paid: false, idx };
        let hits = [
            h("Creep (Acoustic)", "Radiohead · Album", Kind::Song, true, 0),
            h("Creep", "Radiohead · Pablo Honey · 3:58", Kind::Song, false, 1),
            h("Creep", "Radiohead", Kind::Album, true, 2),
            h("Creep", "TLC", Kind::Song, true, 3),
            h("Creep", "Radiohead · Pablo Honey · 3:58", Kind::Song, true, 4),
        ];
        let r: Vec<_> = rank("Creep", "Radiohead", &hits).into_iter().map(|(v, h)| (v, h.idx)).collect();
        assert_eq!(r, [(Sure, 4), (Close, 0)]);
    }

    #[test]
    fn looks_only_where_a_service_is_on() {
        assert_eq!(others(Svc::Ytm, |s| s != Svc::Spotify), [Svc::SoundCloud]);
    }
}
