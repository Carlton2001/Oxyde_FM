#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum ThemeId {
    #[default]
    Dark,
    Light,
    AyuLight,
    AyuDark,
    GithubLight,
    GithubDark,
    MonokaiLight,
    MonokaiDark,
    OneLight,
    OneDark,
    SolarizedLight,
    SolarizedDark,
    WindowsLight,
    WindowsDark,
}

impl ThemeId {
    pub const ALL: [Self; 14] = [
        Self::Light,
        Self::Dark,
        Self::AyuLight,
        Self::AyuDark,
        Self::GithubLight,
        Self::GithubDark,
        Self::MonokaiLight,
        Self::MonokaiDark,
        Self::OneLight,
        Self::OneDark,
        Self::SolarizedLight,
        Self::SolarizedDark,
        Self::WindowsLight,
        Self::WindowsDark,
    ];

    pub fn is_light(self) -> bool {
        matches!(
            self,
            Self::Light
                | Self::AyuLight
                | Self::GithubLight
                | Self::MonokaiLight
                | Self::OneLight
                | Self::SolarizedLight
                | Self::WindowsLight
        )
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Light | Self::Dark => "Oxyde",
            Self::AyuLight | Self::AyuDark => "Ayu",
            Self::GithubLight | Self::GithubDark => "GitHub",
            Self::MonokaiLight | Self::MonokaiDark => "Monokai",
            Self::OneLight | Self::OneDark => "One",
            Self::SolarizedLight | Self::SolarizedDark => "Solarized",
            Self::WindowsLight | Self::WindowsDark => "Windows",
        }
    }
    pub fn from_id(id: &str) -> Self {
        match id {
            "light" | "oxyde-light" => Self::Light,
            "ayu-light" => Self::AyuLight,
            "ayu-dark" => Self::AyuDark,
            "github-light" => Self::GithubLight,
            "github-dark" => Self::GithubDark,
            "monokai-light" => Self::MonokaiLight,
            // The only one at first.
            "monokai" => Self::MonokaiDark,
            "one-light" => Self::OneLight,
            "one-dark" => Self::OneDark,
            "solarized-light" => Self::SolarizedLight,
            "solarized-dark" => Self::SolarizedDark,
            "windows-light" => Self::WindowsLight,
            "windows-dark" => Self::WindowsDark,
            _ => Self::Dark,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Dark => "dark",
            Self::Light => "light",
            Self::AyuLight => "ayu-light",
            Self::AyuDark => "ayu-dark",
            Self::GithubLight => "github-light",
            Self::GithubDark => "github-dark",
            Self::MonokaiLight => "monokai-light",
            Self::MonokaiDark => "monokai",
            Self::OneLight => "one-light",
            Self::OneDark => "one-dark",
            Self::SolarizedLight => "solarized-light",
            Self::SolarizedDark => "solarized-dark",
            Self::WindowsLight => "windows-light",
            Self::WindowsDark => "windows-dark",
        }
    }
}

/// Color vision the interface adapts its colors to.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum ColorVision {
    #[default]
    Typical,
    /// Protan and deutan deficiencies: red, orange and green merge.
    RedGreen,
    /// Tritan deficiencies: blue and green, yellow and violet merge.
    BlueYellow,
}

impl ColorVision {
    pub const ALL: [Self; 3] = [Self::Typical, Self::RedGreen, Self::BlueYellow];

    pub fn from_id(id: &str) -> Self {
        match id {
            "red-green" => Self::RedGreen,
            "blue-yellow" => Self::BlueYellow,
            _ => Self::Typical,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Typical => "typical",
            Self::RedGreen => "red-green",
            Self::BlueYellow => "blue-yellow",
        }
    }
}

pub use oxyde_core::models::preferences::Language;
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum DateFormat {
    Us,
    #[default]
    European,
    Iso,
}
impl DateFormat {
    pub fn from_id(id: &str) -> Option<Self> {
        match id.to_ascii_lowercase().as_str() {
            "us" => Some(Self::Us),
            "european" => Some(Self::European),
            "iso" | "iso8601" | "iso 8601" => Some(Self::Iso),
            _ => None,
        }
    }
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Us => "US",
            Self::European => "European",
            Self::Iso => "ISO",
        }
    }
    pub fn for_locale(locale: &str) -> Self {
        if locale
            .split('.')
            .next()
            .unwrap_or("")
            .replace('_', "-")
            .eq_ignore_ascii_case("en-US")
        {
            Self::Us
        } else {
            Self::European
        }
    }
}

#[cfg(test)]
mod date_format_tests {
    use super::DateFormat;
    #[test]
    fn only_us_english_defaults_to_us() {
        for locale in ["en-US", "en_US.UTF-8", "EN-us"] {
            assert_eq!(DateFormat::for_locale(locale), DateFormat::Us);
        }
        for locale in ["en-GB", "en-CA", "en-AU", "fr-FR", "en", "", "C"] {
            assert_eq!(DateFormat::for_locale(locale), DateFormat::European);
        }
        for format in [DateFormat::Us, DateFormat::European, DateFormat::Iso] {
            assert_eq!(DateFormat::from_id(format.as_str()), Some(format));
        }
        assert_eq!(DateFormat::from_id("unknown"), None);
    }
}
