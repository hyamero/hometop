use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FishKind {
    Koi,
    Goldfish,
    Medaka,
    Turtles,
    Frogs,
    Catfish,
    Ducks,
    Axolotls,
    Mixed,
}

impl FishKind {
    pub const ALL: [FishKind; 9] = [
        FishKind::Koi,
        FishKind::Goldfish,
        FishKind::Medaka,
        FishKind::Turtles,
        FishKind::Frogs,
        FishKind::Catfish,
        FishKind::Ducks,
        FishKind::Axolotls,
        FishKind::Mixed,
    ];

    pub fn as_str(self) -> &'static str {
        self.setting().as_str()
    }

    pub fn setting(self) -> FishSetting {
        match self {
            FishKind::Koi => FishSetting::Koi,
            FishKind::Goldfish => FishSetting::Goldfish,
            FishKind::Medaka => FishSetting::Medaka,
            FishKind::Turtles => FishSetting::Turtles,
            FishKind::Frogs => FishSetting::Frogs,
            FishKind::Catfish => FishSetting::Catfish,
            FishKind::Ducks => FishSetting::Ducks,
            FishKind::Axolotls => FishSetting::Axolotls,
            FishKind::Mixed => FishSetting::Mixed,
        }
    }
}

/// `auto` stocks each place with the fish drawn for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FishSetting {
    Auto,
    Koi,
    Goldfish,
    Medaka,
    Turtles,
    Frogs,
    Catfish,
    Ducks,
    Axolotls,
    Mixed,
}

impl FishSetting {
    pub const ALL: [FishSetting; 10] = [
        FishSetting::Auto,
        FishSetting::Koi,
        FishSetting::Goldfish,
        FishSetting::Medaka,
        FishSetting::Turtles,
        FishSetting::Frogs,
        FishSetting::Catfish,
        FishSetting::Ducks,
        FishSetting::Axolotls,
        FishSetting::Mixed,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            FishSetting::Auto => "auto",
            FishSetting::Koi => "koi",
            FishSetting::Goldfish => "goldfish",
            FishSetting::Medaka => "medaka",
            FishSetting::Turtles => "turtles",
            FishSetting::Frogs => "frogs",
            FishSetting::Catfish => "catfish",
            FishSetting::Ducks => "ducks",
            FishSetting::Axolotls => "axolotls",
            FishSetting::Mixed => "mixed",
        }
    }

    pub fn from_name(name: &str) -> Option<FishSetting> {
        FishSetting::ALL
            .into_iter()
            .find(|setting| setting.as_str() == name)
    }

    /// The kind this setting names; `None` for `auto`.
    pub fn kind(self) -> Option<FishKind> {
        FishKind::ALL
            .into_iter()
            .find(|kind| kind.setting() == self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_and_settings_line_up() {
        assert_eq!(FishSetting::ALL[0], FishSetting::Auto);
        for (kind, setting) in FishKind::ALL.into_iter().zip(&FishSetting::ALL[1..]) {
            assert_eq!(kind.setting(), *setting);
            assert_eq!(setting.kind(), Some(kind));
        }
        assert_eq!(FishSetting::Auto.kind(), None);
        assert_eq!(FishKind::Axolotls.as_str(), "axolotls");
    }
}
