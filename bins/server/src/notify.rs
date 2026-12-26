//! Where an alert goes: the browser's own notifications.
//! The watchers, the screener and the flow hand a message here and never ask
//! which.

use std::sync::Arc;

use axum::extract::State;
use axum::http::HeaderMap;
use axum::Json;
use serde_json::{json, Value};
use centra_core::format::{format_price, price_precision};
use centra_core::time::iso_minute;
use centra_venues::MarketRef;

use crate::api::{owner, short_owner, ApiError, ApiResult, AppState};
use crate::push::Push;

pub struct Notifier {
    pub push: Option<Arc<Push>>,
    /// Messages each browser may still be sent, by owner: the queues are
    /// shared, so no one browser's alerts, however many fire or however a page
    /// reports them, may hold up everyone else's.
    budget: std::sync::Mutex<std::collections::HashMap<String, (f64, std::time::Instant)>>,
}

/// Messages a browser may be sent at once, and how many more a minute after.
pub const BURST: f64 = 30.0;
pub const PER_MIN: f64 = 10.0;
/// Owners remembered before the full ones are let go.
const KEPT: usize = 20_000;

impl Notifier {
    /// One when at least one way of telling is set up on this server.
    pub fn new(push: Option<Arc<Push>>) -> Option<Arc<Self>> {
        push.is_some().then(|| Arc::new(Self { push, budget: Default::default() }))
    }

    /// Queue a message to every place this browser has turned on.
    pub async fn send_to_owner(&self, owner: &str, text: impl Fn(i32) -> String) {
        if !self.spend(owner) {
            tracing::warn!(owner = short_owner(owner), "nothing told: this browser was sent too many messages of late");
            return;
        }
        let mut told = false;
        if let Some(push) = self.push.as_ref() {
            told |= push.send_to_owner(owner, &text).await;
        }
        if !told {
            // Silence here is what makes a missing link hard to see: an alert
            // fires, nothing arrives, and no line says why.
            tracing::info!(owner = short_owner(owner), "nothing told: this browser has no place turned on to tell");
        }
    }

    /// Take one message from the owner's budget: false when it is spent.
    fn spend(&self, owner: &str) -> bool {
        let now = std::time::Instant::now();
        let mut budget = self.budget.lock().unwrap_or_else(|e| e.into_inner());
        if budget.len() > KEPT {
            budget.retain(|_, (left, at)| *left + at.elapsed().as_secs_f64() / 60.0 * PER_MIN < BURST);
        }
        let (left, at) = budget.entry(owner.to_string()).or_insert((BURST, now));
        *left = (*left + now.duration_since(*at).as_secs_f64() / 60.0 * PER_MIN).min(BURST);
        *at = now;
        if *left < 1.0 {
            return false;
        }
        *left -= 1.0;
        true
    }

    /// Whether this browser connected anywhere an alert can reach.
    pub async fn linked(&self, owner: &str) -> ApiResult<bool> {
        if let Some(push) = &self.push {
            if push.devices(owner).await?.iter().any(|d| !d.muted) {
                return Ok(true);
            }
        }
        Ok(false)
    }
}

/// What became of one message, for the status page's counts.
#[derive(Clone, Copy)]
pub enum Outcome {
    Sent,
    Failed,
    /// The place no longer exists (a push subscription the browser dropped).
    Expired,
}

/// Count one message on `channel` for today, UTC. A count that cannot be
/// written is only logged: it never holds up the next message.
pub async fn count(pool: &deadpool_postgres::Pool, channel: &str, outcome: Outcome) {
    let day = centra_store::now_ms().div_euclid(86_400_000) * 86_400_000;
    let column = match outcome {
        Outcome::Sent => "sent",
        Outcome::Failed => "failed",
        Outcome::Expired => "expired",
    };
    let sql = format!("INSERT INTO notify_sent (channel, day, {column}) VALUES ($1, $2, 1) ON CONFLICT (channel, day) DO UPDATE SET {column} = notify_sent.{column} + 1");
    let result = async {
        let client = pool.get().await?;
        client.execute(sql.as_str(), &[&channel, &day]).await?;
        anyhow::Ok(())
    };
    if let Err(e) = result.await {
        tracing::warn!(error = %e, channel, "counting a message sent");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_browser_told_too_often_waits_and_others_do_not() {
        let n = Notifier { push: None, budget: Default::default() };
        let sent = (0..100).filter(|_| n.spend("abuser")).count();
        assert_eq!(sent, BURST as usize, "a burst, then nothing");
        assert!(n.spend("someone else"), "another browser keeps its own");
        // A minute later, a minute's worth more.
        n.budget.lock().unwrap().get_mut("abuser").unwrap().1 -= std::time::Duration::from_secs(60);
        assert_eq!((0..100).filter(|_| n.spend("abuser")).count(), PER_MIN as usize);
    }
}

/// `POST /api/notify/me`: `{text, push?}`, a message the
/// page itself raises (the order system's liquidation protection, its fills), to
/// the places this browser turned on, less any kind the page says false to. Only
/// its own: the owner header names who is told. Plain text, 500 characters at
/// most, inside the same budget as every other alert. For the order system's
/// accounts (`may_trade`).
pub async fn me(State(state): State<AppState>, headers: HeaderMap, Json(body): Json<Value>) -> ApiResult<Json<Value>> {
    let owner = owner(&headers)?;
    if !crate::presence::may_trade(&state, &headers, None).await {
        return Err(ApiError::forbidden("sign in to use the order system"));
    }
    let text: String = body["text"].as_str().unwrap_or_default().trim().chars().filter(|c| !c.is_control() || *c == '\n').take(500).collect();
    if text.is_empty() {
        return Err(ApiError::bad_request("text is the message to send"));
    }
    let Some(notify) = state.notify.clone() else { return Ok(Json(json!({ "sent": false }))) };
    // Left unsaid, a kind of place is told.
    let wants = |place: &str| body[place].as_bool().unwrap_or(true);
    let told = wants("push");
    let sent = if told { notify.send_to_owner(&owner, |_| text.clone()).await; true } else { false };
    Ok(Json(json!({ "sent": sent })))
}

// ---------------------------------------------------------------- the message's wording

/// Longest a message may be, in characters.
const MAX_TEXT: usize = 3500;
const MAX_OFFSET: i32 = 14 * 60;

/// Minutes east of UTC as the page writes them: `UTC`, `UTC+8`, `UTC-3:30`.
pub fn offset_label(minutes: i32) -> String {
    if minutes == 0 {
        return "UTC".to_string();
    }
    let (sign, m) = if minutes < 0 { ('-', -minutes) } else { ('+', minutes) };
    match (m / 60, m % 60) {
        (h, 0) => format!("UTC{sign}{h}"),
        (h, rest) => format!("UTC{sign}{h}:{rest:02}"),
    }
}

/// A time in the reader's own hours, named so there is no guessing which.
pub fn stamp(at: i64, offset: i32) -> String {
    let offset = offset.clamp(-MAX_OFFSET, MAX_OFFSET);
    format!("{} {}", iso_minute(at + i64::from(offset) * 60_000), offset_label(offset))
}

/// What an alert says when it fires, in the page's own wording and hours. The
/// chart at the front says which way the price came to the level, since a
/// message carries no colour of its own.
pub fn alert_text(market: &str, condition: &str, level: f64, value: f64, start: Option<f64>, message: Option<&str>, at: i64, offset: i32) -> String {
    let digits = Some(price_precision([level, value]));
    let way = match crate::alerts::rose(condition, level, start) {
        Some(true) => "🟢 ",
        Some(false) => "🔴 ",
        None => "",
    };
    let mut text = format!("{way}{} {} {}\nfired at {} — {}", tv_name(market), condition_label(condition), format_price(level, digits), format_price(value, digits), stamp(at, offset));
    if let Some(note) = message.map(str::trim).filter(|m| !m.is_empty()) {
        text.push('\n');
        text.push_str(note);
    }
    text.truncate(MAX_TEXT);
    text
}

/// A rule alert as the message reads it: the market and timeframe, what the rule
/// is, and the close of the bar it fired on.
pub fn rule_text(market: &str, title: &str, timeframe: &str, close: f64, message: Option<&str>, at: i64, offset: i32) -> String {
    let digits = Some(price_precision([close]));
    let mut text = format!("{} {timeframe} · {title}\nclose {} — {}", tv_name(market), format_price(close, digits), stamp(at, offset));
    if let Some(note) = message.map(str::trim).filter(|m| !m.is_empty()) {
        text.push('\n');
        text.push_str(note);
    }
    text.truncate(MAX_TEXT);
    text
}

/// A script's text and the alert's own message, a line each, where there are any.
pub fn joined(text: Option<&str>, message: Option<&str>) -> Option<String> {
    let parts: Vec<String> = [text, message].into_iter().flatten().map(str::trim).filter(|t| !t.is_empty()).map(unlinked).collect();
    (!parts.is_empty()).then(|| parts.join("\n"))
}

/// A reader's own words with every address taken out: a message goes out under
/// the server's name, and text pasted in from anywhere must not become a way to
/// send someone a link they would trust.
pub fn unlinked(text: &str) -> String {
    text.lines()
        .map(|line| line.split(' ').map(|w| if crate::messenger::has_link(w) { "[link removed]" } else { w }).collect::<Vec<_>>().join(" "))
        .collect::<Vec<_>>()
        .join("\n")
}

/// A rule alert the server fired at a close, for the one message about that close.
pub struct RuleFired {
    pub market: String,
    pub title: String,
    pub timeframe: String,
    pub close: f64,
    pub message: Option<String>,
}

/// What one reader's rule alerts that fired at one close say, as one message: a
/// move across the market is a message to the reader, not one an alert.
pub fn rule_batch_text(fired: &[RuleFired], at: i64, offset: i32) -> String {
    if let [one] = fired {
        return rule_text(&one.market, &one.title, &one.timeframe, one.close, one.message.as_deref(), at, offset);
    }
    let mut text = format!("{} alerts — {}", fired.len(), stamp(at, offset));
    for f in fired {
        let digits = Some(price_precision([f.close]));
        text += &format!("\n\n{} {} · {}\nclose {}", tv_name(&f.market), f.timeframe, f.title, format_price(f.close, digits));
        if let Some(note) = f.message.as_deref().map(str::trim).filter(|m| !m.is_empty()) {
            text.push('\n');
            text.push_str(note);
        }
    }
    if text.len() > MAX_TEXT {
        let mut cut = MAX_TEXT;
        while !text.is_char_boundary(cut) {
            cut -= 1;
        }
        text.truncate(cut);
    }
    text
}

/// A market as traders write it: `BTCUSDT.P` for a perpetual.
fn tv_name(market: &str) -> String {
    match MarketRef::parse(market) {
        Some(m) if m.venue.id().ends_with("perp") => format!("{}.P", m.symbol),
        Some(m) => m.symbol,
        None => market.to_string(),
    }
}

fn condition_label(condition: &str) -> &str {
    match condition {
        "crossing" => "Crossing",
        "crossing_up" => "Crossing Up",
        "crossing_down" => "Crossing Down",
        "greater" => "Greater Than",
        "less" => "Less Than",
        other => other,
    }
}

/// Tell the reader an alert fired, wherever they asked to be told: `market` is
/// the one it fired on, a watchlist alert's own; `text` what a script's alert(…) said.
#[allow(clippy::too_many_arguments)]
pub async fn notify_fired(notify: Option<&Arc<Notifier>>, owner: &str, alert: &tokio_postgres::Row, market: &str, value: f64, at: i64, approach: Option<f64>, text: Option<&str>) {
    let Some(notify) = notify else { return };
    let (market, condition): (String, String) = (market.to_string(), alert.get(2));
    if crate::alerts::on_close(&condition) {
        let title = crate::alerts::title_of(alert).unwrap_or_else(|| "Indicator alert".into());
        let timeframe = alert.get::<_, Option<String>>(12).unwrap_or_default();
        let note = joined(text, alert.get::<_, Option<String>>(4).as_deref());
        notify.send_to_owner(owner, |offset| rule_text(&market, &title, &timeframe, value, note.as_deref(), at, offset)).await;
        return;
    }
    let (level, note, start): (f64, Option<String>, Option<f64>) = (alert.get(3), alert.get::<_, Option<String>>(4).map(|n| unlinked(&n)), alert.get(9));
    let from = start.or(approach);
    notify.send_to_owner(owner, |offset| alert_text(&market, &condition, level, value, from, note.as_deref(), at, offset)).await;
}

/// The clock a request carries: `{offsetMinutes, zone}`, both optional.
pub fn clock(body: &Value) -> (i32, Option<&str>) {
    let offset = body["offsetMinutes"].as_i64().unwrap_or(0).clamp(i64::from(-MAX_OFFSET), i64::from(MAX_OFFSET)) as i32;
    let zone = body["zone"].as_str().filter(|z| !z.is_empty() && z.len() <= 64);
    (offset, zone)
}