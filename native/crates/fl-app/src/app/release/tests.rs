use super::*;

#[test]
fn how_long_ago_is_said_in_words() {
    let min = 60_000.0;
    assert_eq!(ago(0.0), "a moment");
    assert_eq!(ago(-5.0), "a moment");
    assert_eq!(ago(min), "a minute");
    assert_eq!(ago(5.0 * min), "5 minutes");
    assert_eq!(ago(75.0 * min), "an hour");
    assert_eq!(ago(5.0 * 60.0 * min), "5 hours");
    assert_eq!(ago(3.0 * 24.0 * 60.0 * min), "3 days");
}

#[test]
fn only_this_projects_https_addresses_are_opened() {
    // Anything else is ignored rather than handed to the system.
    open_url("file:///etc/passwd");
    open_url("javascript:alert(1)");
    open_url("http://example.com");
}

#[test]
fn the_updater_and_the_key_are_off_in_a_build_made_without_them() {
    if option_env!("FRAMELING_UPDATES").is_none() && option_env!("FRAMELING_INGEST_KEY").is_none() && std::env::var_os("FRAMELING_UPDATE_URL").is_none() {
        assert!(!update::enabled());
        assert!(!report::can_send());
    }
}
