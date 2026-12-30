use super::*;
use crate::tests::support::{key, plain, typed};

struct Fixture {
    target: Target,
    brief: CallBrief,
    contacts: Contacts,
}

fn fixture(listed: bool) -> Fixture {
    let mut contacts = Contacts::default();
    contacts.set("Lin", "+442071234567");
    Fixture {
        target: Target {
            number: "+15559870000".into(),
            name: Some("Grace".into()),
            is_owner: false,
            listed,
        },
        brief: CallBrief {
            purpose: "the staging database".into(),
            tldr: "We need to reset staging tonight to test the migration.".into(),
            questions: vec![
                "Can staging be reset tonight?".into(),
                "Who should be told?".into(),
            ],
            context: None,
        },
        contacts,
    }
}

impl Fixture {
    fn card(&self) -> ConfirmCard<'_> {
        ConfirmCard::new(ConfirmRequest {
            target: &self.target,
            brief: &self.brief,
            contacts: &self.contacts,
        })
    }
}

fn press(card: &mut ConfirmCard, input: &KeyInput) -> Option<ConfirmChoice> {
    card.key(input, &SelectKeys::default())
}

fn text(card: &ConfirmCard) -> String {
    plain(&card.draw(&Paint::default(), 80))
}

#[test]
fn shows_who_why_the_tldr_and_the_questions() {
    let fixture = fixture(false);
    let output = text(&fixture.card());
    for expected in [
        "Call Grace (+1 555-987-0000)?",
        "not in contacts",
        "About   the staging database",
        "TLDR    We need to reset staging tonight",
        "Ask     1. Can staging be reset tonight?",
        "        2. Who should be told?",
        "enter call · s call and save contact · esc don't call",
    ] {
        assert!(output.contains(expected), "{expected}\n{output}");
    }
}

#[test]
fn text_from_the_agent_cannot_redraw_the_card() {
    let mut fixture = fixture(false);
    fixture.target.name = Some("Ada\x1b[1000D\x1b[2K".into());
    fixture.brief.purpose = "a\x1b[Aprank".into();
    fixture.brief.tldr = "first\rsecond".into();
    let lines = fixture.card().draw(&Paint::default(), 80).join("\n");
    for sequence in ["\x1b[1000D", "\x1b[2K", "\x1b[A", "\r"] {
        assert!(!lines.contains(sequence), "{sequence:?}");
    }
    assert!(lines.contains("+1 555-987-0000"));
}

#[test]
fn calls_on_enter_and_cancels_on_escape() {
    let fixture = fixture(false);
    let call = press(&mut fixture.card(), &key("enter"));
    assert_eq!(call, Some(ConfirmChoice::Call));
    let cancel = press(&mut fixture.card(), &key("escape"));
    assert_eq!(cancel, Some(ConfirmChoice::Cancel));
}

#[test]
fn saves_the_number_as_a_contact_before_calling() {
    let fixture = fixture(false);
    let mut card = fixture.card();
    assert_eq!(press(&mut card, &typed("s")), None);
    assert!(text(&card).contains("Save as"));
    let save = press(&mut card, &key("enter"));
    assert_eq!(save, Some(ConfirmChoice::Save("Grace".into())));
}

#[test]
fn refuses_a_contact_name_that_is_taken() {
    let fixture = fixture(false);
    let mut card = fixture.card();
    press(&mut card, &typed("s"));
    press(&mut card, &typed("\x15"));
    press(&mut card, &typed("lin"));
    assert_eq!(press(&mut card, &key("enter")), None);
    assert!(text(&card).contains("✕ Lin is already a contact."));
}

#[test]
fn offers_no_save_for_a_listed_number() {
    let fixture = fixture(true);
    let mut card = fixture.card();
    assert!(!text(&card).contains("save contact"));
    assert_eq!(press(&mut card, &typed("s")), None);
    assert_eq!(press(&mut card, &key("enter")), Some(ConfirmChoice::Call));
}
