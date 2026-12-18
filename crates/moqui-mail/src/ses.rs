/*
 * This software is in the public domain under CC0 1.0 Universal plus a
 * Grant of Patent License.
 *
 * To the extent possible under law, the author(s) have dedicated all
 * copyright and related and neighboring rights to this software to the
 * public domain worldwide. This software is distributed without any
 * warranty.
 *
 * You should have received a copy of the CC0 Public Domain Dedication
 * along with this software (see the LICENSE.md file). If not, see
 * <http://creativecommons.org/publicdomain/zero/1.0/>.
 */

//! Outbound mail by the Amazon SES API, signed with a role's short-lived credentials: for a host whose policy allows no
//! long-lived keys, where SES SMTP (which needs an IAM user's key) cannot be used.
//!
//! An `EmailServer` whose `smtpHost` is `ses:REGION` (or `ses:REGION/CONFIGURATION-SET`) sends each message, as lettre
//! formatted it, by `POST /v2/email/outbound-emails` with `Content.Raw`; no SMTP session is opened and the server's
//! user name and password are not used. The credentials are read from the JSON file the conf's on-disk
//! `email-client@ses-credentials` names (`AccessKeyId`/`access_key_id`, `SecretAccessKey`/`secret_access_key`,
//! `Token`/`session_token`), at each send, so a file renewed in place (as a container's role credentials are) is
//! followed. The path is never taken from the database or a live conf override: a person who may edit an email server
//! cannot point the server at another file. The identity's default configuration set applies unless the host names one.

use std::time::Duration;

use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use moqui_core::context::{Error, ExecutionContext};
use moqui_lib::sigv4;
use serde_json::{json, Value as Json};
use zeroize::Zeroizing;

const PREFIX: &str = "ses:";

/// Whether `host` is an SES API host (`ses:REGION[/CONFIGURATION-SET]`).
pub fn is_ses_host(host: &str) -> bool {
    host.trim().get(..PREFIX.len()).is_some_and(|start| start.eq_ignore_ascii_case(PREFIX))
}

/// The region and the configuration set (empty for the identity's default) of an SES host.
pub(crate) fn parse_host(host: &str) -> Result<(String, String), Error> {
    let rest = host.trim().get(PREFIX.len()..).unwrap_or_default();
    let (region, set) = rest.split_once('/').unwrap_or((rest, ""));
    let region = region.trim().to_ascii_lowercase();
    let set = set.trim().to_string();
    let region_ok = !region.is_empty()
        && region.len() <= 32
        && region.split('-').count() >= 3
        && region.chars().all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '-');
    if !region_ok {
        return Err(Error::new(format!("{host:?} is not an SES host: give it as ses:REGION, such as ses:us-west-2")));
    }
    if !set.chars().all(|ch| ch.is_ascii_alphanumeric() || ch == '-' || ch == '_') || set.len() > 64 {
        return Err(Error::new(format!("{set:?} is not an SES configuration set name")));
    }
    Ok((region, set))
}

/// Why an SES call did not send, and whether the message may have gone: `retryable` (nothing was sent: refused for a
/// rate, Amazon's own trouble before taking it, or not reached), `permanent` (refused as it is), `uncertain` (no answer).
#[derive(Debug)]
pub(crate) struct SesFailure {
    pub(crate) outcome: &'static str,
    text: String,
}

impl std::fmt::Display for SesFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.text)
    }
}

impl std::error::Error for SesFailure {}

fn failure(outcome: &'static str, text: String) -> Error {
    let failure = SesFailure { outcome, text: text.clone() };
    Error::new(text).with_source(failure)
}

/// The outcome an [`SesFailure`] in `error`'s chain names, if any.
pub(crate) fn failure_outcome(error: &Error) -> Option<&'static str> {
    let mut current: Option<&(dyn std::error::Error + 'static)> = Some(error);
    while let Some(source) = current {
        if let Some(found) = source.downcast_ref::<SesFailure>() {
            return Some(found.outcome);
        }
        current = source.source();
    }
    None
}

struct Keys {
    access_key: String,
    secret_key: Zeroizing<String>,
    session_token: Option<Zeroizing<String>>,
}

fn credentials_path() -> String {
    ExecutionContext::with_current(|ec| ec.factory().conf_setting_on_disk("email-client", "ses-credentials"))
        .unwrap_or_default()
}

fn keys() -> Result<Keys, Error> {
    keys_from(&credentials_path())
}

fn keys_from(path: &str) -> Result<Keys, Error> {
    if path.is_empty() {
        return Err(failure("retryable", "email-client@ses-credentials is not set: SES has no credentials".into()));
    }
    let text = Zeroizing::new(std::fs::read_to_string(path).map_err(|err| {
        failure("retryable", format!("email-client@ses-credentials: {path} could not be read: {err}"))
    })?);
    let value: Json = serde_json::from_str(&text)
        .map_err(|_| failure("retryable", format!("email-client@ses-credentials: {path} is not JSON")))?;
    let field = |names: &[&str]| names.iter().find_map(|name| value[*name].as_str()).unwrap_or_default().to_string();
    let access_key = field(&["AccessKeyId", "access_key_id"]);
    let secret_key = Zeroizing::new(field(&["SecretAccessKey", "secret_access_key"]));
    let token = Zeroizing::new(field(&["Token", "session_token", "SessionToken"]));
    if access_key.is_empty() || secret_key.is_empty() {
        return Err(failure("retryable", format!("email-client@ses-credentials: {path} has no access key id or secret")));
    }
    Ok(Keys {
        access_key,
        secret_key,
        session_token: if token.is_empty() { None } else { Some(token) },
    })
}

fn client() -> moqui_lib::http::RestClient {
    moqui_lib::http::RestClient::new()
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(30))
        .redirects(0, false)
        .https_only(true)
        .max_response_bytes(64 * 1024)
}

/// One signed SES v2 call (`path` under `/v2/email/`), its status and JSON answer.
fn call(region: &str, method: &str, path: &str, body: &str) -> Result<(u16, Json), Error> {
    call_with(&keys()?, region, method, path, body)
}

fn call_with(keys: &Keys, region: &str, method: &str, path: &str, body: &str) -> Result<(u16, Json), Error> {
    let host = format!("email.{region}.amazonaws.com");
    let full_path = format!("/v2/email/{path}");
    let amz_date = jiff::Timestamp::now().strftime("%Y%m%dT%H%M%SZ").to_string();
    let mut headers = vec![("host".to_string(), host.clone()), ("x-amz-date".to_string(), amz_date.clone())];
    if !body.is_empty() {
        headers.push(("content-type".to_string(), "application/json".to_string()));
    }
    if let Some(token) = &keys.session_token {
        headers.push(("x-amz-security-token".to_string(), token.to_string()));
    }
    let payload_hash = sigv4::sha256_hex(body.as_bytes());
    let authorization = sigv4::authorization(
        &sigv4::Request {
            method,
            path: &sigv4::uri_encode(&full_path, false),
            query: "",
            headers: &headers,
            payload_hash: &payload_hash,
        },
        &sigv4::Credentials {
            access_key: &keys.access_key,
            secret_key: &keys.secret_key,
        },
        sigv4::Scope { region, service: "ses" },
        &amz_date,
    );
    let http = client();
    let url = format!("https://{host}{full_path}");
    let mut request = if method == "POST" { http.post(url) } else { http.get(url) };
    for (name, value) in headers.iter().filter(|(name, _)| name != "host" && name != "content-type") {
        request = request.header(name.as_str(), value.as_str());
    }
    request = request.header("authorization", authorization);
    if !body.is_empty() {
        request = request.text("application/json", body.to_string());
    }
    let response = request.send(false).map_err(|err| {
        let outcome = if moqui_lib::http::never_sent(&err) { "retryable" } else { "uncertain" };
        failure(outcome, format!("Amazon SES could not be reached: {err}"))
    })?;
    let answer: Json = serde_json::from_str(response.body()).unwrap_or(Json::Null);
    Ok((response.status(), answer))
}

/// Amazon's error of an answer: its type and message, never the request.
fn said(status: u16, answer: &Json) -> String {
    let kind = answer["__type"]
        .as_str()
        .or_else(|| answer["code"].as_str())
        .unwrap_or_default()
        .rsplit('#')
        .next()
        .unwrap_or_default()
        .to_string();
    let message: String = answer["message"]
        .as_str()
        .or_else(|| answer["Message"].as_str())
        .unwrap_or_default()
        .chars()
        .take(300)
        .collect();
    match (kind.is_empty(), message.is_empty()) {
        (true, true) => format!("Amazon SES answered {status}"),
        (false, true) => format!("Amazon SES answered {status}: {kind}"),
        (true, false) => format!("Amazon SES answered {status}: {message}"),
        (false, false) => format!("Amazon SES answered {status}: {kind}: {message}"),
    }
}

/// Send `raw` (a whole RFC 5322 message; its From must be on a verified identity) to the envelope `to`. Answers the
/// message id Amazon gave.
pub(crate) fn send_raw(host: &str, to: &[String], raw: &[u8]) -> Result<String, Error> {
    send_raw_with(&keys()?, host, to, raw)
}

fn send_raw_with(keys: &Keys, host: &str, to: &[String], raw: &[u8]) -> Result<String, Error> {
    let (region, set) = parse_host(host)?;
    let mut body = json!({
        "Destination": { "ToAddresses": to },
        "Content": { "Raw": { "Data": STANDARD.encode(raw) } },
    });
    if !set.is_empty() {
        body["ConfigurationSetName"] = json!(set);
    }
    let (status, answer) = call_with(keys, &region, "POST", "outbound-emails", &body.to_string())?;
    match status {
        200..=299 => Ok(answer["MessageId"].as_str().unwrap_or_default().to_string()),
        // a rate or Amazon's own trouble: the message was not taken
        429 | 500..=599 => Err(failure("retryable", said(status, &answer))),
        // credentials refused or expired: they are renewed, so the next try may pass
        401 | 403 => Err(failure("retryable", said(status, &answer))),
        _ => Err(failure("permanent", said(status, &answer))),
    }
}

/// The server test: the account, whether it may send, out of the sandbox, and its quota.
pub(crate) fn test(host: &str) -> Result<String, Error> {
    let (region, _) = parse_host(host)?;
    let (status, answer) = call(&region, "GET", "account", "")?;
    if !(200..300).contains(&status) {
        return Err(Error::new(said(status, &answer)));
    }
    if answer["SendingEnabled"].as_bool() != Some(true) {
        return Err(Error::new("Amazon SES has stopped this account's sending"));
    }
    let quota = &answer["SendQuota"];
    let number = |name: &str| quota[name].as_f64().unwrap_or(0.0).round() as i64;
    Ok(format!(
        "Mail goes out through Amazon SES in {region}{}: {} of {} emails used in the last 24 hours",
        if answer["ProductionAccessEnabled"].as_bool() == Some(true) { "" } else { " (sandbox: only to verified addresses)" },
        number("SentLast24Hours"),
        number("Max24HourSend")
    ))
}

#[cfg(test)]
#[path = "ses_tests.rs"]
mod tests;
