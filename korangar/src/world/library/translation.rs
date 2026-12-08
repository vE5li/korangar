use hashbrown::HashMap;
use korangar_loaders::FileLoader;
use ragnarok_packets::{ItemId, SkillId};

use super::{ItemInfo, ItemName, SkillListInformation};
use crate::loaders::GameFileLoader;

const SKILL_NAMES_PATH: &str = "data\\korangar\\translations\\skill_names.txt";
const ITEM_NAMES_PATH: &str = "data\\korangar\\translations\\item_names.txt";

/// Display name used for unidentified items whose identified name is
/// translated.
const UNIDENTIFIED_ITEM_NAME: &str = "Unidentified Item";

/// English display names for skills and items, keyed by their id.
///
/// The names come from plain text files in the `archive` folder, so they can be
/// extended without rebuilding the client.
#[derive(Default)]
pub struct Translations {
    skill_names: HashMap<SkillId, String>,
    item_names: HashMap<ItemId, String>,
}

impl Translations {
    pub fn load(game_file_loader: &GameFileLoader) -> Self {
        #[cfg(feature = "debug")]
        let timer = korangar_debug::logging::Timer::new("load translations");

        let skill_names = parse_names(&game_file_loader.get(SKILL_NAMES_PATH).unwrap_or_default());
        let item_names = parse_names(&game_file_loader.get(ITEM_NAMES_PATH).unwrap_or_default());

        #[cfg(feature = "debug")]
        {
            use korangar_debug::logging::{Colorize, print_debug};
            print_debug!(
                "loaded {} skill names and {} item names",
                skill_names.len().to_string().yellow(),
                item_names.len().to_string().yellow(),
            );
            timer.stop();
        }

        Self {
            skill_names: skill_names.into_iter().map(|(id, name)| (SkillId(id as u16), name)).collect(),
            item_names: item_names.into_iter().map(|(id, name)| (ItemId(id), name)).collect(),
        }
    }

    /// Replace the display names of all skills that have a translation.
    pub fn apply_to_skills(&self, skills: &mut HashMap<SkillId, SkillListInformation>) {
        for (skill_id, skill) in skills.iter_mut() {
            if let Some(name) = self.skill_names.get(skill_id) {
                skill.name = name.clone();
            }
        }
    }

    /// Replace the display names of all items that have a translation.
    ///
    /// Only the display names are changed. The resource names are left
    /// untouched because they refer to sprites in the game data.
    pub fn apply_to_items(&self, items: &mut HashMap<ItemId, ItemInfo>) {
        for (item_id, item) in items.iter_mut() {
            if let Some(name) = self.item_names.get(item_id) {
                item.identified_name = ItemName::from_option(Some(name.clone()));
                item.unidentified_name = ItemName::from_option(Some(UNIDENTIFIED_ITEM_NAME.to_owned()));
            }
        }
    }
}

/// Parse a file with one `id<TAB>name` pair per line.
fn parse_names(data: &[u8]) -> HashMap<u32, String> {
    let Ok(text) = std::str::from_utf8(data) else {
        return HashMap::new();
    };

    text.lines()
        .filter_map(|line| {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                return None;
            }

            let (id, name) = line.split_once('\t')?;
            Some((id.parse().ok()?, name.trim().to_owned()))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_names() {
        let names = parse_names(b"1\tBasic Skill\n# comment\n\n501\tRed Potion\t\nbroken\n999\t\n");

        assert_eq!(names.len(), 2);
        assert_eq!(names[&1], "Basic Skill");
        assert_eq!(names[&501], "Red Potion");
    }

    #[test]
    fn ignores_invalid_utf8() {
        assert!(parse_names(&[0xFF, 0xFE]).is_empty());
    }
}
