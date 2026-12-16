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

use super::*;

fn waiting(return_to: &str) -> (Waiting, Pending) {
    let (pending, url) = moqui_client::sso::start(
        "http://localhost:18432",
        "100000",
        moqui_client::sso::DESKTOP_REDIRECT,
        "Mac",
    )
    .unwrap();
    assert!(
        url.starts_with("http://localhost:18432/sso/appLogin?authFlowId=100000&"),
        "{url}"
    );
    let waiting = Waiting::default();
    *moqui_lib::sync::lock(&waiting.pending) = Some((pending.clone(), return_to.to_string()));
    (waiting, pending)
}

#[test]
fn only_the_sign_in_link_with_a_provider_goes_to_the_browser() {
    let home = Wanted {
        flow: "100000".to_string(),
        return_to: "/qapps".to_string(),
    };
    assert_eq!(wanted("/sso/login?authFlowId=100000"), Some(home));
    for path in [
        "/sso/login",
        "/sso/login?authFlowId=",
        "/sso/logout",
        "/Login?authFlowId=1",
        "/sso/login/x?authFlowId=1",
    ] {
        assert_eq!(wanted(path), None, "{path}");
    }
}

#[test]
fn the_page_after_the_sign_in_stays_on_the_node() {
    let after = |to: &str| {
        wanted(&format!("/sso/login?authFlowId=1&returnTo={to}"))
            .unwrap()
            .return_to
    };
    assert_eq!(after("/qapps/plete/Home%3Fa%3D1"), "/qapps/plete/Home?a=1");
    for to in [
        "https%3A%2F%2Fevil.example%2Fx",
        "%2F%2Fevil.example%2Fx",
        "javascript%3Aalert(1)",
        "%5C%5Cevil.example",
    ] {
        assert_eq!(after(to), "/qapps", "{to}");
    }
}

#[test]
fn a_hand_back_is_taken_once_and_only_by_its_own_state() {
    let (waiting, pending) = waiting("/qapps/plete");
    assert!(waiting.take("org.moqui.desktop:/sso?code=c&state=other").is_none());
    assert!(waiting.take("org.moqui.desktop:/sso?code=c").is_none());
    let link = format!("org.moqui.desktop:/sso?code=c&state={}", pending.state);
    let (_, to) = waiting.take(&link).expect("the sign-in under way is still there");
    assert_eq!(to, "/qapps/plete");
    assert!(waiting.take(&link).is_none(), "taken once");
}

#[test]
fn the_code_is_taken_for_a_session_with_the_verifier() {
    let (_, pending) = waiting("/qapps");
    let form = token_form(&pending, "a b&c");
    assert!(form.starts_with("code=a+b%26c&"), "{form}");
    assert!(form.contains(&format!("codeVerifier={}", pending.verifier)), "{form}");
    assert!(
        form.ends_with("redirectUri=org.moqui.desktop%3A%2Fsso&session=true"),
        "{form}"
    );
}

#[test]
fn a_page_of_the_window_escapes_what_it_shows() {
    let page = html("T", "<b>\"x\"", Some("/sso/login?authFlowId=1&returnTo=\"><script>"));
    let body = String::from_utf8(page.into_body()).unwrap();
    assert!(
        body.contains("&lt;b&gt;&quot;x&quot;") && !body.contains("<script>"),
        "{body}"
    );
}
