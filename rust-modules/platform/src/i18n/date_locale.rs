//! The pinned Jellyfin NativeShell date and time locale choices. Locale identifiers are stored
//! instead of option positions so older preference records remain readable after list updates.
use serde::{Deserialize, Deserializer, Serialize, Serializer};

const OPTIONS: &[(&str, &str)] = &[
    ("", "Auto"),
    ("af", "Afrikaans"),
    ("ar", "العربية"),
    ("be-BY", "Беларуская"),
    ("bg-BG", "Български"),
    ("bn-BD", "বাংলা (বাংলাদেশ)"),
    ("ca", "Català"),
    ("cs", "Čeština"),
    ("cy", "Cymraeg"),
    ("da", "Dansk"),
    ("de", "Deutsch"),
    ("el", "Ελληνικά"),
    ("en-GB", "English (United Kingdom)"),
    ("en-US", "English"),
    ("eo", "Esperanto"),
    ("es", "Español"),
    ("es-419", "Español americano"),
    ("es-AR", "Español (Argentina)"),
    ("es-DO", "Español (Dominicana)"),
    ("es-MX", "Español (México)"),
    ("et", "Eesti"),
    ("fa", "فارسی"),
    ("fi", "Suomi"),
    ("fil", "Filipino"),
    ("fr", "Français"),
    ("fr-CA", "Français (Canada)"),
    ("gl", "Galego"),
    ("gsw", "Schwiizerdütsch"),
    ("he", "עִבְרִית"),
    ("hi-IN", "हिन्दी"),
    ("hr", "Hrvatski"),
    ("hu", "Magyar"),
    ("id", "Bahasa Indonesia"),
    ("is-IS", "Íslenska"),
    ("it", "Italiano"),
    ("ja", "日本語"),
    ("kk", "Qazaqşa"),
    ("ko", "한국어"),
    ("lt-LT", "Lietuvių"),
    ("lv", "Latviešu"),
    ("mk", "Македонски"),
    ("ml", "മലയാളം"),
    ("mr", "मराठी"),
    ("ms", "Bahasa Melayu"),
    ("nb", "Norsk bokmål"),
    ("ne", "नेपाली"),
    ("nl", "Nederlands"),
    ("nn", "Norsk nynorsk"),
    ("pa", "ਪੰਜਾਬੀ"),
    ("pl", "Polski"),
    ("pr", "Pirate"),
    ("pt", "Português"),
    ("pt-BR", "Português (Brasil)"),
    ("pt-PT", "Português (Portugal)"),
    ("ro", "Românește"),
    ("ru", "Русский"),
    ("sk", "Slovenčina"),
    ("sl-SI", "Slovenščina"),
    ("sq", "Shqip"),
    ("sr", "Српски"),
    ("sv", "Svenska"),
    ("ta", "தமிழ்"),
    ("te", "తెలుగు"),
    ("th", "ภาษาไทย"),
    ("tr", "Türkçe"),
    ("uk", "Українська"),
    ("ur-PK", "اُردُو"),
    ("vi", "Tiếng Việt"),
    ("zh-CN", "汉语 (简化字)"),
    ("zh-TW", "漢語 (繁体字)"),
    ("zh-HK", "廣東話 (香港)"),
];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DateLocale(u8);

impl DateLocale {
    pub fn options() -> impl Iterator<Item = Self> {
        (0..OPTIONS.len()).map(|index| Self(index as u8))
    }

    pub fn from_tag(tag: &str) -> Self {
        let normalized = tag.replace('_', "-");
        OPTIONS
            .iter()
            .position(|(id, _)| id.eq_ignore_ascii_case(&normalized))
            .map_or_else(Self::default, |index| Self(index as u8))
    }

    pub fn tag(self) -> &'static str {
        OPTIONS[self.0 as usize].0
    }

    pub fn label(self) -> &'static str {
        if self.is_auto() {
            super::msg::settings_playback_auto()
        } else {
            OPTIONS[self.0 as usize].1
        }
    }

    pub fn is_auto(&self) -> bool {
        self.0 == 0
    }
}

impl Serialize for DateLocale {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.tag())
    }
}

impl<'de> Deserialize<'de> for DateLocale {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = serde_json::Value::deserialize(deserializer)?;
        Ok(Self::from_tag(value.as_str().unwrap_or_default()))
    }
}
