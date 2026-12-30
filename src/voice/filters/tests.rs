use super::*;

fn voice(id: &str, name: &str, language: &str, gender: Option<&str>) -> Voice {
    Voice {
        id: id.into(),
        name: name.into(),
        provider: id.split('.').next().unwrap().into(),
        language: Some(language.into()),
        gender: gender.map(str::to_owned),
        ..Voice::default()
    }
}

fn voices() -> Vec<Voice> {
    vec![
        voice("Telnyx.Ultra.u1", "Clara", "en-US", Some("Female")),
        voice("Telnyx.Ultra.u2", "Asher", "en", Some("male")),
        voice(
            "Telnyx.KokoroTTS.af_heart",
            "Heart",
            "en-US",
            Some("female"),
        ),
        voice(
            "minimax.speech-2.8-turbo.English_ReservedYoungMan",
            "Reserved Young Man",
            "en",
            Some("male"),
        ),
        voice("minimax.speech-2.8-turbo.Goldie", "Goldie", "es", None),
    ]
}

fn values(choices: &[FacetChoice]) -> Vec<(&str, usize)> {
    let pairs = choices.iter().map(|c| (c.value.as_str(), c.count));
    pairs.collect()
}

#[test]
fn groups_languages_across_regions_and_telnyx_voices_by_model() {
    let (voices, none) = (voices(), VoiceFilter::default());
    let languages = none.choices(&voices, Facet::Language);
    assert_eq!(values(&languages), [("English", 4), ("Spanish", 1)]);
    let providers = none.choices(&voices, Facet::Provider);
    assert_eq!(
        values(&providers),
        [("MiniMax", 2), ("Telnyx Ultra", 2), ("Telnyx KokoroTTS", 1)]
    );
    let genders = none.choices(&voices, Facet::Gender);
    assert_eq!(
        values(&genders),
        [("female", 2), ("male", 2), ("not stated", 1)]
    );
}

#[test]
fn reads_an_age_only_from_whole_words_or_from_telnyx() {
    let ages: Vec<String> = voices().iter().map(|voice| Facet::Age.of(voice)).collect();
    let unknown = "not stated";
    assert_eq!(ages, [unknown, unknown, unknown, "young", unknown]);
    let stated = Voice {
        age: Some("Middle-Aged".into()),
        ..voice("a.b", "Ada", "en", None)
    };
    assert_eq!(Facet::Age.of(&stated), "middle-aged");
}

#[test]
fn offers_only_values_that_the_other_filters_leave() {
    let voices = voices();
    let mut filter = VoiceFilter::default();
    filter.set(Facet::Provider, Some("Telnyx Ultra".into()));
    filter.set(Facet::Gender, Some("male".into()));
    let genders = filter.choices(&voices, Facet::Gender);
    assert_eq!(values(&genders), [("female", 1), ("male", 1)]);
    let matching = voices.iter().filter(|voice| filter.matches(voice));
    let names: Vec<&str> = matching.map(|voice| voice.name.as_str()).collect();
    assert_eq!(names, ["Asher"]);
}

#[test]
fn describes_the_filters_that_are_on() {
    let mut filter = VoiceFilter::default();
    assert!(filter.is_empty());
    filter.set(Facet::Gender, Some("female".into()));
    filter.set(Facet::Age, Some("not stated".into()));
    assert_eq!(filter.describe(), "female · age not stated");
}

#[test]
fn names_languages_it_does_not_know_by_their_code() {
    assert_eq!(language_name(Some("yue-HK")), "Cantonese");
    assert_eq!(language_name(Some("xx")), "XX");
    assert_eq!(language_name(Some("multilingual")), "Multilingual");
    assert_eq!(language_name(None), "not stated");
}
