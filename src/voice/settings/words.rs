//! What each setting is called and what it does.

use super::VoiceSetting;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingGroup {
    Voice,
    Sound,
    Recording,
    Conversation,
}

impl SettingGroup {
    pub fn title(self) -> &'static str {
        match self {
            Self::Voice => "Voice",
            Self::Sound => "Sound",
            Self::Recording => "Recording",
            Self::Conversation => "Conversation",
        }
    }
}

impl VoiceSetting {
    pub fn group(self) -> SettingGroup {
        match self {
            Self::Voice
            | Self::Speed
            | Self::Expressive
            | Self::ElevenSpeed
            | Self::Stability
            | Self::Similarity
            | Self::Style
            | Self::SpeakerBoost
            | Self::ElevenKey
            | Self::LanguageBoost => SettingGroup::Voice,
            Self::Noise | Self::NoiseLevel | Self::NoiseLimit | Self::Background => {
                SettingGroup::Sound
            }
            Self::Recording | Self::Redaction | Self::Channels | Self::Format => {
                SettingGroup::Recording
            }
            _ => SettingGroup::Conversation,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Voice => "Voice",
            Self::Speed | Self::ElevenSpeed => "Speed",
            Self::Expressive => "Expressive",
            Self::Stability => "Stability",
            Self::Similarity => "Similarity",
            Self::Style => "Style",
            Self::SpeakerBoost => "Speaker boost",
            Self::ElevenKey => "ElevenLabs key",
            Self::LanguageBoost => "Language boost",
            Self::Noise => "Noise cancelling",
            Self::NoiseLevel | Self::NoiseLimit => "Strength",
            Self::Background => "Background sound",
            Self::Recording => "Record calls",
            Self::Redaction => "Silence in recordings",
            Self::Channels => "Tracks",
            Self::Format => "File type",
            Self::Interrupt => "Can be interrupted",
            Self::Greeting => "Finish the greeting",
            Self::Patience => "Waits before replying",
            Self::CheckIn => "Checks in after",
            Self::HangUp => "Hangs up after",
            Self::Transcriber => "Speech to text",
            Self::Language => "Listens for",
            Self::Keyterms => "Words to expect",
        }
    }

    pub fn help(self) -> &'static str {
        match self {
            Self::Voice => "Who people hear. Telnyx Ultra voices reply fastest.",
            Self::Speed | Self::ElevenSpeed => "How fast it talks.",
            Self::Expressive => {
                "Lets the voice sound excited, sorry, or amused when the words call for it."
            }
            Self::Stability => "Low varies the tone more. High stays even.",
            Self::Similarity => "How closely it keeps to the original speaker.",
            Self::Style => "Exaggerates the speaker's style. Above 0% it takes longer to reply.",
            Self::SpeakerBoost => {
                "Sounds closer to the original speaker and takes slightly longer to reply."
            }
            Self::ElevenKey => {
                "The name of the integration secret in Telnyx that holds your ElevenLabs API key."
            }
            Self::LanguageBoost => "Helps MiniMax voices pronounce one language.",
            Self::Noise => {
                "Cleans up the other person's audio, so the voice agent hears them over traffic or a fan. Telnyx recommends ai-coustics."
            }
            Self::NoiseLevel | Self::NoiseLimit => {
                "Higher removes more noise. Too high can clip quiet speech."
            }
            Self::Background => "Plays quiet office noise behind the voice.",
            Self::Recording => {
                "Telnyx keeps the audio. Change the recording notice in /telnyx settings."
            }
            Self::Redaction => "Cuts these details out of the audio. Works on English only.",
            Self::Channels => "Separate keeps each speaker on their own side of the stereo file.",
            Self::Format => "MP3 files are smaller. WAV files are not compressed.",
            Self::Interrupt => "It stops talking when the other person starts.",
            Self::Greeting => "Says the whole greeting even if the person talks over it.",
            Self::Patience => "Patient cuts people off less. Quick replies sooner.",
            Self::CheckIn => {
                "How long it waits in silence before asking if the person is still there."
            }
            Self::HangUp => "How long the silence can last before it ends the call.",
            Self::Transcriber => {
                "The model that writes down what the person says. Flux is best at knowing when they have finished."
            }
            Self::Language => "The language the other person speaks.",
            Self::Keyterms => "Names and jargon it should recognize, separated by commas.",
        }
    }
}
