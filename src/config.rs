use std::path::PathBuf;

use serde::Deserialize;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Appearance {
    #[default]
    Auto,
    Light,
    Dark,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Folders {
    pub pictures: Option<String>,
    pub videos: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(default)]
pub struct Video {
    pub fps: u32,
    pub quality: u32,
}

impl Default for Video {
    fn default() -> Self {
        Self {
            fps: 60,
            quality: 20,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Gif {
    pub fps: u32,
    pub max_width: u32,
}

impl Default for Gif {
    fn default() -> Self {
        Self {
            fps: 15,
            max_width: 960,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(default)]
pub struct Ocr {
    pub enable: bool,
    pub languages: Vec<String>,
}

impl Default for Ocr {
    fn default() -> Self {
        Self {
            enable: true,
            languages: vec!["eng".into()],
        }
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(default)]
pub struct Qr {
    pub enable: bool,
}

impl Default for Qr {
    fn default() -> Self {
        Self { enable: true }
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Scroll {
    pub interval: u32,
    pub max_height: u32,
}

impl Default for Scroll {
    fn default() -> Self {
        Self {
            interval: 150,
            max_height: 30000,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct ThemeOverrides {
    #[serde(flatten)]
    pub common: std::collections::BTreeMap<String, String>,
    pub light: std::collections::BTreeMap<String, String>,
    pub dark: std::collections::BTreeMap<String, String>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Config {
    pub appearance: Appearance,
    pub folders: Folders,
    pub video: Video,
    pub gif: Gif,
    pub ocr: Ocr,
    pub qr: Qr,
    pub scroll: Scroll,
    pub theme: ThemeOverrides,
}

impl Config {
    pub fn path() -> PathBuf {
        dirs::config_dir()
            .unwrap_or_else(|| PathBuf::from(".config"))
            .join("screepy")
            .join("config.toml")
    }

    pub fn parse(text: &str) -> Result<Self, toml::de::Error> {
        toml::from_str(text)
    }

    pub fn load() -> Self {
        let Ok(text) = std::fs::read_to_string(Self::path()) else {
            return Self::default();
        };
        Self::parse(&text).unwrap_or_else(|e| {
            eprintln!("screepy: ignoring invalid config: {e}");
            Self::default()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_is_default() {
        assert_eq!(Config::parse("").unwrap(), Config::default());
        assert_eq!(Config::default().video.fps, 60);
        assert_eq!(Config::default().scroll.max_height, 30000);
    }

    #[test]
    fn partial_tables_keep_defaults() {
        let c = Config::parse(
            r##"
appearance = "light"
[folders]
pictures = "Shots"
[gif]
maxWidth = 640
[ocr]
languages = ["eng", "tur"]
[theme]
accent = "#112233"
[theme.dark]
bar = "#F2151C25"
"##,
        )
        .unwrap();
        assert_eq!(c.appearance, Appearance::Light);
        assert_eq!(c.folders.pictures.as_deref(), Some("Shots"));
        assert_eq!(
            c.gif,
            Gif {
                fps: 15,
                max_width: 640
            }
        );
        assert!(c.ocr.enable);
        assert_eq!(c.ocr.languages, ["eng", "tur"]);
        assert_eq!(
            c.theme.common.get("accent").map(String::as_str),
            Some("#112233")
        );
        assert_eq!(
            c.theme.dark.get("bar").map(String::as_str),
            Some("#F2151C25")
        );
    }

    #[test]
    fn rejects_wrong_types() {
        assert!(Config::parse("[video]\nfps = \"fast\"").is_err());
    }
}
