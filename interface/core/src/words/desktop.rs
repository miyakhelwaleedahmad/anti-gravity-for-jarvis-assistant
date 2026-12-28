//! Searches and videos on the owner's screen, and what is trending
//! (`core/desktopRouting.ts`). Work for the background goes to the agents.

use jarvis_base::numbers::trim;
use jarvis_base::pattern::{Hit, Pattern};
use jarvis_base::{found, hits, pattern, replaced};
use serde::Serialize;

#[rustfmt::skip]
const REGIONS: &[(&str, &str)] = &[
    ("us", "US"), ("usa", "US"), ("united states", "US"), ("america", "US"), ("uk", "GB"), ("britain", "GB"),
    ("united kingdom", "GB"), ("england", "GB"), ("pakistan", "PK"), ("india", "IN"), ("canada", "CA"),
    ("australia", "AU"), ("germany", "DE"), ("france", "FR"), ("japan", "JP"), ("uae", "AE"),
    ("saudi arabia", "SA"), ("turkey", "TR"), ("brazil", "BR"), ("spain", "ES"), ("italy", "IT"), ("mexico", "MX"),
    ("nigeria", "NG"), ("bangladesh", "BD"),
];
#[rustfmt::skip]
const CATEGORIES: &[(&str, &str)] = &[
    ("music", "music"), ("songs", "music"), ("gaming", "gaming"), ("games", "gaming"), ("news", "news"),
    ("sports", "sports"), ("movies", "film"), ("film", "film"), ("trailers", "film"), ("education", "education"),
    ("science", "science"), ("technology", "technology"), ("tech", "technology"), ("comedy", "comedy"),
];
const SITES: &str = r"(google|bing|duck ?duck ?go|wikipedia|amazon|reddit|stack ?overflow)";
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Desktop {
    YoutubeSearch {
        query: String,
        /// results, first or best
        open: &'static str,
    },
    YoutubePlay {
        action: &'static str,
    },
    SiteSearch {
        site: String,
        query: String,
    },
    YoutubeTrending {
        #[serde(skip_serializing_if = "Option::is_none")]
        region: Option<&'static str>,
        #[serde(skip_serializing_if = "Option::is_none")]
        category: Option<&'static str>,
    },
}

impl Desktop {
    pub fn kind(&self) -> &'static str {
        match self {
            Self::YoutubeSearch { .. } => "youtube_search",
            Self::YoutubePlay { .. } => "youtube_play",
            Self::SiteSearch { .. } => "site_search",
            Self::YoutubeTrending { .. } => "youtube_trending",
        }
    }
}

fn tidy(text: &str) -> String {
    let mut t = replaced!(&text.to_lowercase(), "[“”\"]", "g", "");
    t = replaced!(&t, r"[^a-z0-9\s'+#.-]", "g", " ");
    t = trim(&replaced!(&t, r"\s+", "g", " ")).to_owned();
    t = replaced!(&t, r"^(?:(?:hey|ok|okay) )?jarvis[\s,]+", "", "");
    t = replaced!(&t, r"^(?:please |can you |could you |would you )+", "", "");
    t = replaced!(&t, r"(?: please| for me| now| right now)+[.!?]*$", "", "");
    trim(&replaced!(&t, r"[.!?]+$", "", "")).to_owned()
}

/// The value whose name stands in the text, as `before` + name.
fn named(list: &'static [(&str, &str)], before: &str, t: &str) -> Option<&'static str> {
    list.iter()
        .find(|(name, _)| Pattern::new(&format!(r"\b{before}{name}\b"), "").is_ok_and(|rule| rule.hits(t)))
        .map(|(_, value)| *value)
}

pattern!(
    SITE_THEN,
    format!("^(?:open |go to )?{SITES} and search (?:for )?(.+)$")
);
pattern!(SEARCH_SITE, format!("^search {SITES} for (.+)$"));
pattern!(SEARCH_ON, format!("^(?:search|look up) (.+?) on {SITES}$"));

pub fn desktop(text: &str) -> Option<Desktop> {
    let t = tidy(text);
    let t = t.as_str();
    if t.is_empty() {
        return None;
    }
    let background = hits!(
        r"\b(in the background|while i (?:work|am working)|without (?:disturbing|interrupting) me)\b",
        t
    );
    // What is trending is only read, and needs no screen.
    if hits!(r"\b(trending|popular|top)\b", t)
        && hits!(r"\b(you ?tube|videos?)\b", t)
        && !hits!(r"^(?:open|play|watch)\b", t)
        && !background
    {
        return Some(Desktop::YoutubeTrending {
            region: named(REGIONS, "in (?:the )?", t),
            category: named(CATEGORIES, "", t),
        });
    }
    if background {
        return None;
    }
    if hits!(
        r"^(?:play|resume|start|unpause|continue) (?:this|the|that) video$|^(?:play|resume) it$|^(?:continue|resume) playing$|^play the video again$",
        t
    ) {
        return Some(Desktop::YoutubePlay { action: "play" });
    }
    if hits!(
        r"^(?:pause|stop|hold) (?:this|the|that) video$|^pause it$|^pause youtube$",
        t
    ) {
        return Some(Desktop::YoutubePlay { action: "pause" });
    }
    let video = |hit: Hit<'_>, open| {
        Some(Desktop::YoutubeSearch {
            query: trim(hit.text(1)).to_owned(),
            open,
        })
    };
    let first = found!(
        r"^(?:search|look) (?:youtube |on youtube )?for (.+?)(?: on youtube)? and (?:play|open|watch) (?:the )?(first|best|top)(?: matching)?(?: result| video| one)?$",
        t
    )
    .or_else(|| {
        found!(
            r"^(?:find|search for|look for) (.+?) on youtube and (?:play|open|watch) (?:the )?(first|best|top)(?: matching)?(?: result| video| one)?$",
            t
        )
    })
    .or_else(|| {
        found!(
            r"^(?:open|go to) youtube and (?:search|look) (?:for )?(.+?) and (?:play|open|watch) (?:the )?(first|best|top)(?: matching)?(?: result| video| one)?$",
            t
        )
    });
    if let Some(hit) = first {
        let open = if hit.text(2) == "best" { "best" } else { "first" };
        return video(hit, open);
    }
    let play = found!(r"^(?:play|watch) (?!this\b|the video\b|it\b)(.+?) on youtube$", t)
        .or_else(|| found!(r"^(?:open|go to) youtube and play (.+)$", t))
        // "Play the song Sanam Re": YouTube is the player.
        .or_else(|| {
            found!(
                r"^play (?:a |the |some )?(?:song|songs|music|track|video)s? (?:of|by|from|called|named) (.+)$",
                t
            )
        })
        .or_else(|| found!(r"^play (?:the )?(?:song|track) (?!again$)(.+)$", t))
        .or_else(|| {
            found!(
                r"^play (?!the video$|this$|it$|music$)(.+?) (?:song|songs|music|track|video)$",
                t
            )
        });
    if let Some(hit) = play {
        return video(hit, "best");
    }
    let search = found!(r"^(?:open |go to )?youtube and (?:search|look) (?:for )?(.+)$", t)
        .or_else(|| found!(r"^search (?:on )?youtube for (.+)$", t))
        .or_else(|| found!(r"^youtube search (?:for )?(.+)$", t))
        .or_else(|| found!(r"^(?:search|look) (?:for )?(.+?) on youtube$", t))
        .or_else(|| found!(r"^(?:find|show)(?: me)? (.+?) on youtube$", t));
    if let Some(hit) = search {
        return video(hit, "results");
    }
    let site = |site: &str, query: &str| {
        Some(Desktop::SiteSearch {
            site: site.replace(' ', ""),
            query: trim(query).to_owned(),
        })
    };
    if let Some(hit) = SITE_THEN.find(t).or_else(|| SEARCH_SITE.find(t)) {
        return site(hit.text(1), hit.text(2));
    }
    if let Some(hit) = SEARCH_ON.find(t) {
        return site(hit.text(2), hit.text(1));
    }
    // GitHub only when the owner asks to open it: a search stays with the research agent.
    let hit = found!(r"^(?:open|go to) github and search (?:for )?(.+)$", t)?;
    site("github", hit.text(1))
}
