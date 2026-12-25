// what a video is called by whoever uploaded it, since youtube hands the app a translated name for some of them

use serde_json::Value;
use std::time::Duration;

const ASK_TIMEOUT: Duration = Duration::from_secs(5);

pub async fn original(http: &reqwest::Client, video_id: &str) -> Option<String> {
    let video = format!("https://www.youtube.com/watch?v={video_id}");
    let request = http.get("https://www.youtube.com/oembed").query(&[("format", "json"), ("url", &video)]).timeout(ASK_TIMEOUT);
    let answer: Value = request.send().await.ok()?.error_for_status().ok()?.json().await.ok()?;
    answer.get("title")?.as_str().map(str::to_string).filter(|title| !title.trim().is_empty())
}
