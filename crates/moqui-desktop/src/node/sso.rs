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

//! Sign-in through an identity provider (Google and the like) for the window of the node in process. Providers refuse
//! an app's own web view, and the window's origin (`http://moqui-node.localhost`) as a redirect URI, so the sign-in is
//! the system browser's (RFC 8252), as a client of a server has it (`moqui_client::sso`): the window's `/sso/login`
//! opens the node's `/sso/appLogin` in the browser, at its loopback port (`http://localhost:<port>`, whose
//! `/sso/callback` is the redirect URI registered at the provider). Once the user lets the app in there, the browser
//! opens the app's link `org.moqui.desktop:/sso` with a single-use code, and the host takes it, with the PKCE verifier
//! that never left the app, for a session of the window (`/sso/appToken` with `session`, which the node answers in
//! process only). The window's cookies are the host's ([`super::cookies`]), so it is then signed in.

use std::sync::Mutex;

use moqui_client::sso::Pending;
use tauri::http::{Response, StatusCode};
use tauri::{AppHandle, Manager, Url};

use super::scheme::{Local, NODE_HOST, NODE_ORIGIN};

/// The node's sign-in link, which the window's goes to the browser instead.
const LOGIN: &str = "/sso/login";
/// The window's page of a sign-in that failed; the host's own, not on the node.
const FAILED: &str = "/sso/appFailed";
/// Where a sign-in goes with no other place asked for.
const HOME: &str = "/qapps";

/// The sign-in under way, and why the last one failed, until its page is shown.
#[derive(Default)]
pub(crate) struct Waiting {
    pending: Mutex<Option<(Pending, String)>>,
    failed: Mutex<Option<String>>,
}

/// What a sign-in link asks for.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Wanted {
    flow: String,
    return_to: String,
}

/// The provider and the page after of `path` when it is the node's sign-in link with a provider.
pub(crate) fn wanted(path: &str) -> Option<Wanted> {
    let url = on_node(path)?;
    if url.path() != LOGIN {
        return None;
    }
    let value = |name: &str| {
        url.query_pairs()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.into_owned())
            .filter(|value| !value.is_empty())
    };
    Some(Wanted {
        flow: value("authFlowId")?,
        return_to: value("returnTo")
            .and_then(|to| on_node(&to))
            .map_or_else(|| HOME.to_string(), |url| path_of(&url)),
    })
}

/// `path` on the node, if it stays there.
fn on_node(path: &str) -> Option<Url> {
    let node = Url::parse(NODE_ORIGIN).ok()?;
    let url = node.join(path).ok()?;
    (url.origin() == node.origin()).then_some(url)
}

fn path_of(url: &Url) -> String {
    url.query()
        .map_or_else(|| url.path().to_string(), |query| format!("{}?{query}", url.path()))
}

/// The host's answer to a navigation of the window to `path` when it is about such a sign-in: started in the browser,
/// or the page of one that failed. None for the node's other pages.
pub(super) fn page(app: &AppHandle, local: &Local, path: &str) -> Option<Response<Vec<u8>>> {
    if path == FAILED {
        let reason = moqui_lib::sync::lock(&local.sso.failed).take();
        let reason = reason.unwrap_or_else(|| "No sign-in is under way.".to_string());
        return Some(html("The sign-in did not finish", &reason, None));
    }
    let wanted = wanted(path)?;
    Some(match start(app, local, wanted) {
        Ok(()) => html(
            "Finish signing in in your browser",
            "Your browser opened for the sign-in. When it is done there, this window signs in by itself.",
            Some(path),
        ),
        Err(reason) => html("The sign-in did not start", &reason, None),
    })
}

/// Open the node's sign-in in the system browser, and keep what its hand-back needs.
fn start(app: &AppHandle, local: &Local, wanted: Wanted) -> Result<(), String> {
    let port = crate::node_open_port(app).ok_or(
        "This sign-in uses your browser, which cannot reach this app while its ports are closed. Choose \u{201c}Open \
         ports for other devices\u{201d} in the app's menu bar or tray icon, then try again.",
    )?;
    let (pending, url) = moqui_client::sso::start(
        &format!("http://localhost:{port}"),
        &wanted.flow,
        moqui_client::sso::DESKTOP_REDIRECT,
        &crate::client::device_name(),
    )
    .map_err(|err| err.to_string())?;
    let url = Url::parse(&url).map_err(|err| err.to_string())?;
    *moqui_lib::sync::lock(&local.sso.pending) = Some((pending, wanted.return_to));
    crate::os::claim_app_scheme();
    crate::open_externally(&url);
    Ok(())
}

impl Waiting {
    /// The sign-in the hand-back `link` is of, taken. One of another state (any page can open such a link) takes
    /// nothing, and leaves the sign-in under way.
    fn take(&self, link: &str) -> Option<(Pending, String)> {
        let state = moqui_client::sso::link_state(link)?;
        let mut slot = moqui_lib::sync::lock(&self.pending);
        if slot.as_ref().is_some_and(|(pending, _)| pending.state == state) {
            slot.take()
        } else {
            None
        }
    }
}

/// The browser's hand-back of a sign-in: the window signed in and sent on, or to the page that says why not.
pub(crate) fn returned(app: &AppHandle, link: &Url) {
    let Some(local) = app.try_state::<Local>() else {
        return;
    };
    let Some((pending, return_to)) = local.sso.take(link.as_str()) else {
        tracing::warn!("An SSO sign-in came back that this app is not waiting for; it is passed over");
        return;
    };
    let app = app.clone();
    let link = link.to_string();
    // the node's answer is waited for: never on the main thread
    tauri::async_runtime::spawn_blocking(move || {
        let Some(local) = app.try_state::<Local>() else {
            return;
        };
        let to = match finish(&local, &pending, &link) {
            Ok(()) => return_to,
            Err(reason) => {
                tracing::warn!("The window's SSO sign-in did not finish: {reason}");
                *moqui_lib::sync::lock(&local.sso.failed) = Some(reason);
                FAILED.to_string()
            }
        };
        let (Some(main), Some(url)) = (app.get_webview("main"), on_node(&to)) else {
            return;
        };
        if let Err(err) = main.navigate(url) {
            tracing::warn!("Could not open {to} after the sign-in: {err}");
        }
    });
}

/// Take the code of `link` for a session, whose cookie goes to the window's jar.
fn finish(local: &Local, pending: &Pending, link: &str) -> Result<(), String> {
    if pending.stale() {
        return Err("That sign-in took too long; sign in again.".to_string());
    }
    let code = moqui_client::sso::callback(link, pending).map_err(|err| err.to_string())?;
    let node = local.node().ok_or("The node is not running")?;
    let mut headers: Vec<(String, String)> = [
        ("Host", NODE_HOST),
        ("Origin", NODE_ORIGIN),
        ("Sec-Fetch-Site", "same-origin"),
        ("Accept", "application/json"),
        ("Content-Type", "application/x-www-form-urlencoded"),
    ]
    .iter()
    .map(|(name, value)| (name.to_string(), value.to_string()))
    .collect();
    if let Some(cookie) = local.jar.header() {
        headers.push(("Cookie".to_string(), cookie));
    }
    let answer = node
        .request(
            "POST",
            "/sso/appToken",
            &headers,
            token_form(pending, &code).into_bytes(),
        )
        .map_err(|err| err.to_string())?;
    if answer.status >= 400 {
        return Err("The node did not take the sign-in; sign in again.".to_string());
    }
    local.jar.take(
        answer
            .headers
            .iter()
            .filter(|(name, _)| name.eq_ignore_ascii_case("set-cookie"))
            .map(|(_, value)| value.as_str()),
    );
    Ok(())
}

/// The form that takes the code for a session.
fn token_form(pending: &Pending, code: &str) -> String {
    url::form_urlencoded::Serializer::new(String::new())
        .append_pair("code", code)
        .append_pair("codeVerifier", &pending.verifier)
        .append_pair("redirectUri", &pending.redirect)
        .append_pair("session", "true")
        .finish()
}

/// A small page of the window: its title and text, a link that opens the browser again (`again`), and one back.
fn html(title: &str, text: &str, again: Option<&str>) -> Response<Vec<u8>> {
    let again = again.map_or_else(String::new, |path| {
        format!("<p><a href=\"{}\">Open the browser again</a></p>", escape(path))
    });
    let page = format!(
        "<!DOCTYPE html><html lang=\"en\"><head><meta charset=\"utf-8\"><title>{title}</title></head>\
         <body style=\"font-family:sans-serif;max-width:32em;margin:12vh auto;padding:0 1em\">\
         <h1 style=\"font-size:1.4em\">{title}</h1><p>{}</p>{again}<p><a href=\"/Login\">Back to sign in</a></p></body></html>",
        escape(text)
    );
    Response::builder()
        .status(StatusCode::OK)
        .header("Content-Type", "text/html; charset=utf-8")
        .header("Cache-Control", "no-store")
        .body(page.into_bytes())
        .unwrap_or_else(|_| crate::scheme::plain(StatusCode::INTERNAL_SERVER_ERROR, "Not answered"))
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

#[cfg(test)]
#[path = "sso_tests.rs"]
mod tests;
