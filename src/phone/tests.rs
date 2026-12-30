use super::*;

fn config() -> CallConfig {
    let mut config = CallConfig {
        owner: Owner {
            name: Some("Ada Lovelace".into()),
            number: Some("+15551230000".into()),
        },
        ..CallConfig::default()
    };
    config.contacts.set("Grace", "+15559870000");
    config.contacts.set("Front desk", "+442071234567");
    config
}

fn target(number: &str, name: Option<&str>, is_owner: bool, listed: bool) -> Target {
    Target {
        number: number.into(),
        name: name.map(str::to_owned),
        is_owner,
        listed,
    }
}

#[test]
fn strips_formatting_from_numbers() {
    assert_eq!(
        parse_e164(" +1 (555) 123-4567 ").as_deref(),
        Some("+15551234567")
    );
    assert_eq!(
        parse_e164("+44 20.7123.4567").as_deref(),
        Some("+442071234567")
    );
}

#[test]
fn rejects_numbers_without_a_country_code_and_short_ones() {
    for input in [
        "5551234567",
        "+0123456789",
        "+1-555-CALL-NOW",
        "+911",
        "911",
        "+1234567890123456",
        "",
    ] {
        assert_eq!(parse_e164(input), None, "{input}");
    }
}

#[test]
fn formats_north_american_numbers_and_leaves_others_alone() {
    assert_eq!(format_number("+15551234567"), "+1 555-123-4567");
    assert_eq!(format_number("+442071234567"), "+442071234567");
}

#[test]
fn calls_the_owner_by_default() {
    let config = config();
    let owner = target("+15551230000", Some("Ada Lovelace"), true, true);
    for to in [
        None,
        Some(""),
        Some("me"),
        Some("ME"),
        Some("ada lovelace"),
        Some("+1 555 123 0000"),
    ] {
        assert_eq!(resolve_target(to, &config).unwrap(), owner, "{to:?}");
    }
}

#[test]
fn finds_contacts_by_name_in_any_case_and_by_number() {
    let config = config();
    assert_eq!(
        resolve_target(Some("front DESK"), &config).unwrap(),
        target("+442071234567", Some("Front desk"), false, true)
    );
    assert_eq!(
        resolve_target(Some("+1 555 987 0000"), &config).unwrap(),
        target("+15559870000", Some("Grace"), false, true)
    );
    assert_eq!(
        resolve_target(Some("+15550001111"), &config).unwrap(),
        target("+15550001111", None, false, false)
    );
}

#[test]
fn explains_what_is_wrong() {
    let error = |to, config: &CallConfig| resolve_target(to, config).unwrap_err().to_string();
    assert!(error(Some("me"), &CallConfig::default()).starts_with("No owner number is set."));
    assert_eq!(
        error(Some("Bob"), &config()),
        "\"Bob\" is not a saved contact or an E.164 number such as +15551234567."
    );
}

#[test]
fn describes_a_target_for_dialogs() {
    let ada = target("+15551230000", Some("Ada"), true, true);
    assert_eq!(ada.describe(), "Ada (+1 555-123-0000)");
    let unknown = target("+442071234567", None, false, false);
    assert_eq!(unknown.describe(), "+442071234567");
}

#[test]
fn knows_which_numbers_are_in_the_48_states() {
    assert!(is_us48("+13125550100"));
    for number in ["+14165550100", "+18085550100", "+442071234567", "+1312555"] {
        assert!(!is_us48(number), "{number}");
    }
}
