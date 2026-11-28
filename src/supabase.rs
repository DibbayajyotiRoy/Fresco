//! Minimal Supabase REST client for **anonymous, opt-in** feedback and
//! admin-pushed notifications. Talks to PostgREST over HTTPS with the
//! publishable key; Row-Level Security (see supabase/schema.sql) restricts the
//! anon role to inserting feedback and reading published notifications.
//!
//! These calls block, so callers run them on a background thread.

use anyhow::Result;
use serde::Deserialize;

/// Project URL and publishable (anon) key. Safe to ship in an open-source
/// client — RLS is what protects the data, not key secrecy.
pub(crate) const URL: &str = "https://mmoxgmvrpiaflfnsrynx.supabase.co";
pub(crate) const ANON_KEY: &str = "sb_publishable_eWKJzAuME5rstSxGyCBoHA_8hrTwkQM";

/// Add the anon `apikey` and `Authorization` headers every PostgREST call needs.
/// Callers set their own timeout, Content-Type and Prefer.
pub(crate) fn with_key(req: ureq::Request) -> ureq::Request {
    req.set("apikey", ANON_KEY)
        .set("Authorization", &format!("Bearer {ANON_KEY}"))
}

/// An admin-pushed notification (a row in the `notifications` table).
#[derive(Debug, Clone, Deserialize)]
pub struct Notification {
    pub id: String,
    pub title: String,
    pub body: String,
    #[serde(default)]
    pub url: Option<String>,
}

/// Submit one anonymous feedback row. `rating` is +1 (👍) or -1 (👎).
/// Sends only the rating, an optional comment, the app version, and the OS —
/// no identifiers.
///
/// `ticket` is the support ticket that makes the row replyable, and is Some
/// only when the user ticked "let the maintainer reply". Null means "do not
/// contact me": the admin UI shows no reply affordance on those rows, so the
/// absence is honoured rather than merely recorded. It is a support ticket and
/// not the telemetry install id, so it still identifies nobody — see
/// [`crate::support`].
pub fn submit_feedback(rating: i8, comment: Option<String>, ticket: Option<String>) -> Result<()> {
    let payload = serde_json::json!({
        "rating": rating,
        "comment": comment,
        "ticket": ticket,
        "app_version": env!("CARGO_PKG_VERSION"),
        "os": std::env::consts::OS,
        // Coarse "where are our users" signal — region-level only, still no
        // identifiers. Timezone gives geography; locale gives language+country.
        "timezone": system_timezone(),
        "locale": system_locale(),
    });
    with_key(ureq::post(&format!("{URL}/rest/v1/feedback")))
        .set("Content-Type", "application/json")
        .set("Prefer", "return=minimal")
        .send_json(payload)?;
    // One successful submission permanently silences the daemon's periodic
    // feedback reminder (see daemon/notifier.rs).
    let marker = feedback_sent_marker();
    if let Some(parent) = marker.parent() {
        std::fs::create_dir_all(parent).ok();
    }
    std::fs::write(&marker, b"").ok();
    Ok(())
}

/// Marker file written after one successful submission; the daemon's feedback
/// reminder stops for good once it exists.
pub fn feedback_sent_marker() -> std::path::PathBuf {
    crate::config::state_dir().join("feedback-sent")
}

/// IANA timezone name ("Asia/Kolkata"), from /etc/timezone or the
/// /etc/localtime symlink. None when neither is readable.
fn system_timezone() -> Option<String> {
    if let Ok(tz) = std::fs::read_to_string("/etc/timezone") {
        let tz = tz.trim();
        if !tz.is_empty() {
            return Some(tz.to_string());
        }
    }
    let link = std::fs::read_link("/etc/localtime").ok()?;
    let s = link.to_string_lossy();
    s.split("zoneinfo/").nth(1).map(|z| z.to_string())
}

/// The user's locale ("en_IN.UTF-8") — language plus country code.
fn system_locale() -> Option<String> {
    ["LC_ALL", "LC_MESSAGES", "LANG"]
        .iter()
        .find_map(|k| std::env::var(k).ok().filter(|v| !v.is_empty()))
}

/// Fetch published notifications, newest first.
pub fn fetch_notifications() -> Result<Vec<Notification>> {
    let resp = with_key(ureq::get(&format!(
        "{URL}/rest/v1/notifications\
         ?select=id,title,body,url&published=eq.true&order=created_at.desc&limit=20"
    )))
    .call()?;
    Ok(resp.into_json()?)
}
