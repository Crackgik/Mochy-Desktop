// asks the music services for things, waiting when they're busy and turning failures into words

use super::Trouble;
use reqwest::header::{HeaderMap, HeaderName, HeaderValue, RETRY_AFTER};
use reqwest::{redirect, Client, RequestBuilder};
use serde_json::Value;
use std::time::Duration;

// the browser the players' own requests come from
pub(super) const DESKTOP: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/136.0.0.0 Safari/537.36";
const TRIES: u32 = 5;
const LONGEST_WAIT: u64 = 30;

pub(super) struct Http {
    client: Client,
}

pub(super) struct Answer {
    pub status: u16,
    pub body: String,
    wait: Option<u64>,
}

impl Answer {
    pub fn is_ok(&self) -> bool {
        (200..300).contains(&self.status)
    }

    pub fn json(&self) -> Option<Value> {
        serde_json::from_str(&self.body).ok()
    }

    // how long a busy service wants to be left alone
    pub fn pause(&self, otherwise: u64) -> Duration {
        Duration::from_secs(self.wait.unwrap_or(otherwise).clamp(2, LONGEST_WAIT))
    }
}

impl Http {
    pub fn new() -> Self {
        // the session goes along with every request, so a redirect may never carry it to another site
        let same_site = redirect::Policy::custom(|attempt| {
            let from = attempt.previous().first().and_then(|url| url.host_str().map(str::to_string));
            if attempt.previous().len() < 5 && attempt.url().host_str().map(str::to_string) == from { attempt.follow() } else { attempt.stop() }
        });
        let client = Client::builder().connect_timeout(Duration::from_secs(15)).timeout(Duration::from_secs(30)).redirect(same_site).build();
        Self { client: client.expect("the http client starts") }
    }

    pub async fn get(&self, url: &str, headers: &HeaderMap, service: &str) -> Result<Answer, Trouble> {
        send(self.client.get(url).headers(headers.clone()), service).await
    }

    pub async fn post(&self, url: &str, headers: &HeaderMap, body: &Value, service: &str) -> Result<Answer, Trouble> {
        send(self.client.post(url).headers(headers.clone()).json(body), service).await
    }

    // reads a part of the library, none when it isn't there, which some services say for an empty list
    pub async fn read(&self, url: &str, headers: &HeaderMap, service: &str) -> Result<Option<Value>, Trouble> {
        for attempt in 0..TRIES {
            let answer = self.get(url, headers, service).await?;
            match answer.status {
                404 => return Ok(None),
                429 | 502 | 503 => tokio::time::sleep(answer.pause(2 << attempt)).await,
                _ if answer.is_ok() => return answer.json().map(Some).ok_or_else(|| Trouble::Other(format!("{service} sent something Mochy couldn't read."))),
                status => return Err(refused(service, status)),
            }
        }
        Err(busy(service))
    }
}

pub(super) fn busy(service: &str) -> Trouble {
    Trouble::Other(format!("{service} is busy right now. Try again in a minute."))
}

pub(super) fn refused(service: &str, status: u16) -> Trouble {
    match status {
        401 => Trouble::SignedOut(format!("{service} signed you out. Sign in again.")),
        403 => Trouble::Other(format!("{service} won't let Mochy read this.")),
        _ => Trouble::Other(format!("{service} answered with an error ({status}).")),
    }
}

async fn send(request: RequestBuilder, service: &str) -> Result<Answer, Trouble> {
    let lost = |_| Trouble::Offline(format!("Couldn't reach {service}. Check your connection and try again."));
    let answer = request.send().await.map_err(lost)?;
    let status = answer.status().as_u16();
    let wait = answer.headers().get(RETRY_AFTER).and_then(|v| v.to_str().ok()?.trim().parse().ok());
    Ok(Answer { status, body: answer.text().await.map_err(lost)?, wait })
}

// anything that can't be a header is simply left out
pub(super) fn headers<'a>(pairs: impl IntoIterator<Item = (&'a str, &'a str)>) -> HeaderMap {
    let pair = |(name, value): (&str, &str)| {
        let mut value = HeaderValue::from_str(value).ok()?;
        // keeps the session out of anything that prints a request
        value.set_sensitive(true);
        Some((HeaderName::from_bytes(name.as_bytes()).ok()?, value))
    };
    pairs.into_iter().filter_map(pair).collect()
}

// a text field, treating an empty one as missing
pub(super) fn text<'a>(value: &'a Value, path: &str) -> Option<&'a str> {
    value.pointer(path)?.as_str().filter(|text| !text.trim().is_empty())
}

// ids come as numbers from some services and as text from others
pub(super) fn id_text(value: &Value, path: &str) -> Option<String> {
    match value.pointer(path)? {
        Value::String(id) if !id.is_empty() => Some(id.clone()),
        Value::Number(id) => Some(id.to_string()),
        _ => None,
    }
}

pub(super) fn count(value: &Value, path: &str) -> Option<usize> {
    value.pointer(path)?.as_u64().map(|n| n as usize)
}

pub(super) fn items<'a>(value: &'a Value, path: &str) -> &'a [Value] {
    value.pointer(path).and_then(Value::as_array).map_or(&[], Vec::as_slice)
}

// the names in a list of artists, joined the way they're written
pub(super) fn names(list: &[Value], path: &str) -> String {
    list.iter().filter_map(|artist| text(artist, path)).collect::<Vec<_>>().join(", ")
}
