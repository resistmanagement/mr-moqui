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

#[test]
fn an_ses_host_is_known_by_its_prefix() {
    assert!(is_ses_host("ses:us-west-2"));
    assert!(is_ses_host(" SES:us-west-2/plete-mail "));
    assert!(!is_ses_host("email-smtp.us-west-2.amazonaws.com"));
    assert!(!is_ses_host("se"));
    assert!(!is_ses_host(""));
}

#[test]
fn the_host_gives_the_region_and_the_configuration_set() {
    assert_eq!(parse_host("ses:us-west-2").unwrap(), ("us-west-2".to_string(), String::new()));
    assert_eq!(parse_host("ses:US-WEST-2/plete-mail").unwrap(), ("us-west-2".to_string(), "plete-mail".to_string()));
    for bad in ["ses:", "ses:west", "ses:us-west-2.evil.com", "ses:us-west-2/a b", "ses:../x-y-z"] {
        assert!(parse_host(bad).is_err(), "{bad} was taken");
    }
}

#[test]
fn a_failure_names_its_outcome() {
    let error = failure("permanent", "refused".into());
    assert_eq!(failure_outcome(&error), Some("permanent"));
    assert_eq!(failure_outcome(&Error::new("other")), None);
}

#[test]
fn credentials_come_from_the_file_in_either_spelling() {
    let dir = std::env::temp_dir().join(format!("ses-keys-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("aws.json");
    std::fs::write(&file, r#"{"access_key_id":"AKIDEXAMPLE","secret_access_key":"s3cr3t","session_token":"tok"}"#).unwrap();
    let keys = keys_from(file.to_str().unwrap()).unwrap();
    assert_eq!(keys.access_key, "AKIDEXAMPLE");
    assert_eq!(keys.session_token.as_deref().map(String::as_str), Some("tok"));
    std::fs::write(&file, r#"{"AccessKeyId":"AKIDEXAMPLE","SecretAccessKey":"s3cr3t"}"#).unwrap();
    assert!(keys_from(file.to_str().unwrap()).unwrap().session_token.is_none());
    std::fs::write(&file, r#"{"AccessKeyId":""}"#).unwrap();
    assert_eq!(failure_outcome(&keys_from(file.to_str().unwrap()).err().unwrap()), Some("retryable"));
    assert!(keys_from("").is_err());
    std::fs::remove_dir_all(&dir).ok();
}

/// A real send: MOQUI_SES_TEST_KEYS (a credentials file), MOQUI_SES_TEST_HOST (ses:REGION[/SET]),
/// MOQUI_SES_TEST_FROM and MOQUI_SES_TEST_TO. cargo test -p moqui-mail ses -- --ignored
#[test]
#[ignore = "sends a real message through Amazon SES"]
fn a_real_send() {
    let var = |name: &str| std::env::var(name).unwrap_or_else(|_| panic!("{name} is not set"));
    let (from, to) = (var("MOQUI_SES_TEST_FROM"), var("MOQUI_SES_TEST_TO"));
    let raw = format!(
        "From: plete <{from}>\r\nTo: {to}\r\nSubject: Amazon SES test\r\nMIME-Version: 1.0\r\n\
         Content-Type: text/plain; charset=utf-8\r\n\r\nA test of the SES sender, signed with a role's credentials.\r\n"
    );
    let id = send_raw_with(&keys_from(&var("MOQUI_SES_TEST_KEYS")).unwrap(), &var("MOQUI_SES_TEST_HOST"), &[to], raw.as_bytes())
        .unwrap();
    assert!(!id.is_empty());
    println!("message id {id}");
}
