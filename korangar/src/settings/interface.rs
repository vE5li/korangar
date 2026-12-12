#[cfg(feature = "debug")]
use korangar_debug::logging::{Colorize, print_debug};
use korangar_interface::element::StateElement;
use korangar_networking::MessageChannel;
use ron::ser::PrettyConfig;
use rust_state::RustState;
use serde::{Deserialize, Serialize};

use crate::loaders::Scaling;
use crate::state::localization::Language;

/// This theme name includes a zero byte so that it can not point to an actual
/// file. This is guaranteed to fail to load which will automatically fall back
/// to the default theme. The only issue is that loading the default theme will
/// cause an error to appear when running Korangar with debug features.
pub const DEFAULT_THEME_NAME: &str = "^000001default^000000\0";
pub const MENU_THEMES_PATH: &str = "client/menu_themes";
pub const IN_GAME_THEMES_PATH: &str = "client/in_game_themes";
pub const WORLD_THEMES_PATH: &str = "client/world_themes";
pub const MAX_CHAT_TABS: usize = 10;

#[derive(Clone, Debug, Serialize, Deserialize, RustState, StateElement)]
#[serde(default)]
pub struct ChatTabSettings {
    pub title: String,
    pub filter_mask: u16,
    #[serde(skip)]
    pub unread_count: usize,
}

impl ChatTabSettings {
    pub fn general() -> Self {
        Self {
            title: "General".to_owned(),
            filter_mask: MessageChannel::all_chat(),
            unread_count: 0,
        }
    }

    pub fn new(title: String) -> Self {
        Self {
            title,
            filter_mask: MessageChannel::Public.bit() | MessageChannel::System.bit(),
            unread_count: 0,
        }
    }

    pub fn accepts(&self, channel: MessageChannel) -> bool {
        self.filter_mask & channel.bit() != 0
    }

    pub fn toggle_channel(&mut self, channel: MessageChannel) {
        self.filter_mask ^= channel.bit();
    }
}

impl Default for ChatTabSettings {
    fn default() -> Self {
        Self::general()
    }
}

#[derive(Clone, Serialize, Deserialize, RustState, StateElement)]
pub struct InterfaceSettings {
    pub language: Language,
    pub scaling: Scaling,
    pub menu_theme: String,
    pub in_game_theme: String,
    pub world_theme: String,
    #[serde(default)]
    pub chat_tabs: Vec<ChatTabSettings>,
}

impl Default for InterfaceSettings {
    fn default() -> Self {
        Self {
            language: Language::English,
            scaling: Scaling::new(1.0),
            menu_theme: DEFAULT_THEME_NAME.to_string(),
            in_game_theme: DEFAULT_THEME_NAME.to_string(),
            world_theme: DEFAULT_THEME_NAME.to_string(),
            chat_tabs: vec![ChatTabSettings::general()],
        }
    }
}

impl InterfaceSettings {
    const FILE_NAME: &'static str = "client/interface_settings.ron";

    pub fn new() -> Self {
        Self::load().unwrap_or_else(|| {
            #[cfg(feature = "debug")]
            print_debug!("failed to load interface settings from {}", Self::FILE_NAME.magenta());

            Default::default()
        })
    }

    pub fn load() -> Option<Self> {
        #[cfg(feature = "debug")]
        print_debug!("loading interface settings from {}", Self::FILE_NAME.magenta());

        std::fs::read_to_string(Self::FILE_NAME)
            .ok()
            .and_then(|data| ron::from_str(&data).ok())
            .map(|mut settings: Self| {
                settings.normalize_chat_tabs();
                settings
            })
    }

    fn normalize_chat_tabs(&mut self) {
        if self.chat_tabs.is_empty() {
            self.chat_tabs.push(ChatTabSettings::general());
        }

        self.chat_tabs.truncate(MAX_CHAT_TABS);
        self.chat_tabs[0].title = "General".to_owned();
    }

    pub fn save(&self) {
        #[cfg(feature = "debug")]
        print_debug!("saving interface settings to {}", Self::FILE_NAME.magenta());

        let data = ron::ser::to_string_pretty(self, PrettyConfig::new()).unwrap();

        if let Err(_error) = std::fs::write(Self::FILE_NAME, data) {
            #[cfg(feature = "debug")]
            print_debug!(
                "failed to save interface settings to {}: {:?}",
                Self::FILE_NAME.magenta(),
                _error.red()
            );
        }
    }
}

impl Drop for InterfaceSettings {
    fn drop(&mut self) {
        self.save();
    }
}

#[derive(RustState, StateElement)]
pub struct InterfaceSettingsCapabilities {
    languages: Vec<Language>,
    scalings: Vec<Scaling>,
    menu_themes: Vec<String>,
    in_game_themes: Vec<String>,
    world_themes: Vec<String>,
}

impl InterfaceSettingsCapabilities {
    fn load_themes(directory: &str) -> Vec<String> {
        let mut themes = vec![DEFAULT_THEME_NAME.to_string()];

        if let Ok(entries) = std::fs::read_dir(directory) {
            themes.extend(
                entries
                    .filter_map(|entry| entry.ok())
                    .filter_map(|entry| entry.file_name().to_string_lossy().strip_suffix(".ron").map(ToOwned::to_owned)),
            );

            // Sort themes excluding the default since we always want that to be first.
            themes[1..].sort_unstable();
        }

        themes
    }
}

impl Default for InterfaceSettingsCapabilities {
    fn default() -> Self {
        Self {
            // TODO: Don't hardcode this, load it from the disk instead.
            languages: vec![Language::English, Language::German],
            scalings: vec![
                Scaling::new(0.5),
                Scaling::new(0.6),
                Scaling::new(0.7),
                Scaling::new(0.8),
                Scaling::new(0.9),
                Scaling::new(1.0),
                Scaling::new(1.1),
                Scaling::new(1.2),
                Scaling::new(1.3),
                Scaling::new(1.4),
                Scaling::new(1.5),
                Scaling::new(1.6),
                Scaling::new(1.7),
                Scaling::new(1.8),
                Scaling::new(1.9),
                Scaling::new(2.0),
            ],
            menu_themes: Self::load_themes(MENU_THEMES_PATH),
            in_game_themes: Self::load_themes(IN_GAME_THEMES_PATH),
            world_themes: Self::load_themes(WORLD_THEMES_PATH),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn general_tab_defaults_to_chat_without_log_channels() {
        let general = ChatTabSettings::general();

        assert!(MessageChannel::ALL[..6].iter().all(|channel| general.accepts(*channel)));
        assert!(!general.accepts(MessageChannel::ItemLog));
        assert!(!general.accepts(MessageChannel::BattleLog));
    }

    #[test]
    fn custom_tabs_default_to_public_and_system() {
        let tab = ChatTabSettings::new("Tab 2".to_owned());

        assert!(tab.accepts(MessageChannel::Public));
        assert!(tab.accepts(MessageChannel::System));
        assert!(!tab.accepts(MessageChannel::Shout));
        assert!(!tab.accepts(MessageChannel::ItemLog));
    }

    #[test]
    fn channel_filter_can_be_toggled_independently() {
        let mut tab = ChatTabSettings::general();

        tab.toggle_channel(MessageChannel::Party);

        assert!(!tab.accepts(MessageChannel::Party));
        assert!(tab.accepts(MessageChannel::Guild));
        tab.toggle_channel(MessageChannel::Party);
        assert!(tab.accepts(MessageChannel::Party));
    }
}
