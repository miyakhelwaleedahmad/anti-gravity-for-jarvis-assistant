//! YouTube in JARVIS's own Chrome (`control/youtubeControl.ts`): the results in a
//! new tab, one of them opened there, and whether it really plays. A tab that
//! opened is not told as a video that plays.

use std::time::Duration;

use jarvis_base::numbers::fixed;
use jarvis_core::words::alike::alike;
use serde::{Deserialize, Serialize};
use tokio::time::{Instant, sleep};

use super::Browser;
use super::act::Did;
use super::line::{Done, Port, Target, escaped};
use super::page::{How, PAUSE, PLAY, READS, RESULTS, Script, VIDEO, evaluate};
use super::tabs::clean;

const TO_ANSWER: Duration = Duration::from_secs(4);

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Video {
    pub title: String,
    pub url: String,
    pub channel: String,
    pub meta: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct State {
    has_video: bool,
    paused: bool,
    ended: bool,
    current_time: f64,
    title: String,
    url: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pick {
    /// The list stays on the screen.
    None,
    First,
    Best,
}

#[derive(Clone, Debug, Default)]
pub struct Found {
    pub did: Did,
    /// `None`: the results were not looked at.
    pub videos: Option<Vec<Video>>,
    /// Which one was opened, and why.
    pub chosen: Option<(usize, String)>,
}

/// The one whose words fit best, and among those that fit as well the higher one.
#[allow(clippy::cast_precision_loss)]
pub fn best(query: &str, videos: &[Video]) -> (usize, String) {
    let mut best = (0, -1.0);
    for (i, video) in videos.iter().enumerate() {
        let higher = 0.1 * (1.0 - i as f64 / videos.len() as f64);
        let fits = alike(query, &format!("{} {}", video.title, video.channel)) + higher;
        if fits > best.1 + 1e-9 {
            best = (i, fits);
        }
    }
    let why = format!(
        "closest words to \"{}\" among the first {} results (rank {})",
        clean(query, 60),
        videos.len(),
        best.0 + 1
    );
    (best.0, why)
}

/// The address of the results.
pub fn results(base: &str, query: &str) -> String {
    let query = escaped(jarvis_base::numbers::trim(query)).replace("%20", "+");
    format!("{base}/results?search_query={query}")
}

impl Browser {
    async fn in_page<T: for<'d> Deserialize<'d>>(&self, at: &Port, tab: &Target, script: &Script, how: How) -> Done<T> {
        let _turn = self.turn(&tab.id).await;
        let line = at.line_to(tab).await?;
        let said = evaluate(&line, script, TO_ANSWER, how).await?;
        serde_json::from_value(said).map_err(|e| e.to_string().into())
    }

    /// Whether the video plays. One that does not begin by itself is asked to
    /// once, as a click would do it.
    async fn plays(&self, at: &Port, id: &str, limit: Duration) -> Done<(bool, String)> {
        let begun = Instant::now();
        let (mut has_video, mut asked) = (false, false);
        while begun.elapsed() < limit {
            let Some(tab) = at.page(id).await? else {
                return Ok((false, "the tab was closed".into()));
            };
            // The page may still be on its way.
            if let Ok(now) = self.in_page::<State>(at, &tab, &VIDEO, READS).await {
                has_video = now.has_video;
                if now.has_video && !now.paused && !now.ended {
                    sleep(Duration::from_millis(700)).await;
                    if let Ok(later) = self.in_page::<State>(at, &tab, &VIDEO, READS).await
                        && later.current_time > now.current_time
                    {
                        let (at, title) = (fixed(later.current_time, 1), clean(&later.title, 120));
                        return Ok((true, format!("the video is playing ({at} s in): {title}")));
                    }
                } else if now.has_video && !asked && begun.elapsed() > Duration::from_millis(2_500) {
                    asked = true;
                    let _ = self.play(at, &tab).await;
                }
            }
            sleep(Duration::from_millis(400)).await;
        }
        let why = if has_video {
            "the video is open but did not start (Chrome may be blocking autoplay); press play or say \"play the video\""
        } else {
            "no video player was found on the page"
        };
        Ok((false, why.into()))
    }

    async fn play(&self, at: &Port, tab: &Target) -> Done<()> {
        let as_a_click = How {
            reads: false,
            as_a_click: true,
            waits: true,
        };
        self.in_page::<serde_json::Value>(at, tab, &PLAY, as_a_click)
            .await
            .map(drop)
    }

    /// The results for `query` in a new tab. The other tabs are left alone.
    pub async fn youtube(&self, query: &str, pick: Pick) -> Done<Found> {
        let url = results(&self.youtube, query);
        let (opened, tab) = Box::pin(self.new_tab(&url)).await?;
        if !opened.good {
            return Ok(Found {
                did: opened,
                ..Found::default()
            });
        }
        let at = self.chrome.checked().await?;
        // YouTube fills the page after it has loaded.
        let begun = Instant::now();
        let mut videos: Vec<Video> = Vec::new();
        while videos.is_empty() && begun.elapsed() < self.to_fill {
            videos = self.in_page(&at, &tab, &RESULTS, READS).await.unwrap_or_default();
            if videos.is_empty() {
                sleep(Duration::from_millis(300)).await;
            }
        }
        let about = format!("opened YouTube results for \"{}\"", clean(query, 80));
        let (did, chosen) = match (videos.first(), pick) {
            (None, Pick::None) => {
                let seconds = self.to_fill.as_secs();
                let why = format!("the results page opened but showed no videos within {seconds} seconds");
                (opened.now(format!("{about} in a new tab"), false, &why), None)
            }
            (None, _) => {
                let why = "no videos were found on the results page, so none was opened";
                (opened.now(about, false, why), None)
            }
            (Some(first), Pick::None) => {
                let title = clean(&first.title, 100);
                let saw = format!("the tab shows {} videos; the first is \"{title}\"", videos.len());
                (opened.now(format!("{about} in a new tab"), true, &saw), None)
            }
            (Some(_), pick) => {
                let (n, why) = match pick {
                    Pick::Best => best(query, &videos),
                    _ => (0, "the first result".into()),
                };
                let video = &videos[n];
                let page = Box::pin(self.navigate("go", &video.url, &tab.id)).await?;
                let (plays, saw) = Box::pin(self.plays(&at, &tab.id, self.to_begin)).await?;
                let by = match clean(&video.channel, 60) {
                    none if none.is_empty() => none,
                    by => format!(" by {by}"),
                };
                let did = format!("opened \"{}\"{by}", clean(&video.title, 100));
                (page.now(did, plays, &saw), Some((n, why)))
            }
        };
        Ok(Found {
            did,
            videos: Some(videos),
            chosen,
        })
    }

    /// Plays or pauses the video in the tab that is named, or on the screen, or was used last.
    pub async fn playback(&self, pause: bool, name: &str) -> Done<Did> {
        let at = self.chrome.checked().await?;
        let pages = at.pages().await?;
        let watch = format!("{}/watch", self.youtube);
        let words = name.to_lowercase();
        let named = |page: &&Target| {
            !name.is_empty()
                && (page.id == name || page.title.to_lowercase().contains(&words) || page.url.contains(name))
        };
        let mut tab = pages.iter().find(named);
        if tab.is_none() {
            let shown = self.open_tabs(&at).await.ok().and_then(|open| open.visible_tab);
            let plays = |page: &&Target| page.url.starts_with(&watch);
            let is_shown = |page: &&Target| shown.as_ref().is_some_and(|shown| shown.id == page.id) && plays(page);
            tab = pages.iter().find(is_shown).or_else(|| pages.iter().find(plays));
        }
        let Some(tab) = tab else {
            return Err("No YouTube video is open in Chrome.".into());
        };
        if pause {
            self.in_page::<serde_json::Value>(&at, tab, &PAUSE, How::default())
                .await?;
            sleep(Duration::from_millis(300)).await;
            let now: State = self.in_page(&at, tab, &VIDEO, READS).await?;
            if !now.has_video {
                return Err(format!("There is no video in the tab \"{}\".", clean(&now.title, 100)).into());
            }
            let saw = if now.paused {
                "the video is paused"
            } else {
                "the video is still playing"
            };
            let did = format!("paused \"{}\"", clean(&now.title, 100));
            return Ok(Did::seen(did, now.paused, saw, (&now.url, &now.title)));
        }
        self.play(&at, tab).await?;
        let (plays, saw) = Box::pin(self.plays(&at, &tab.id, Duration::from_secs(6))).await?;
        let did = format!("asked \"{}\" to play", clean(&tab.title, 100));
        Ok(Did::seen(did, plays, &saw, (&tab.url, &tab.title)))
    }
}
