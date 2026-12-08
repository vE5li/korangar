use std::borrow::Cow;

use ragnarok_packets::ItemId;

use super::item_info::ItemInfo;
use super::{Library, Table};

/// Placeholder shown for items that have no description in the game data.
const DEFAULT_STRING: &str = "No description available.";
static DEFAULT_VALUE: ItemDescription = ItemDescription(Cow::Borrowed(DEFAULT_STRING));

/// Description of an item, with one line per entry in the item info table.
///
/// Color codes like `^RRGGBB` are kept as they are and interpreted by the
/// text renderer.
#[derive(Debug, Clone)]
pub struct ItemDescription(Cow<'static, str>);

impl ItemDescription {
    pub(super) const fn not_found_value() -> Self {
        ItemDescription(Cow::Borrowed(DEFAULT_STRING))
    }

    /// Join the lines of the `identifiedDescriptionName` or
    /// `unidentifiedDescriptionName` table.
    pub(super) fn from_lines(value: Option<mlua::Table>) -> Self {
        let Some(table) = value else {
            return Self::not_found_value();
        };

        let lines: Vec<String> = table
            .sequence_values::<String>()
            .flatten()
            .map(super::fix_encoding)
            .map(|line| line.trim().to_owned())
            .filter(|line| !line.is_empty())
            .collect();

        match lines.is_empty() {
            true => Self::not_found_value(),
            false => ItemDescription(Cow::Owned(lines.join("\n"))),
        }
    }
}

impl std::fmt::Display for ItemDescription {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl Table for ItemDescription {
    type Key<'a> = ItemDescriptionKey;
    type Storage = ();

    fn load(_game_file_loader: &crate::loaders::GameFileLoader) -> mlua::Result<Self::Storage> {
        Ok(())
    }

    fn try_get<'a, 'b>(library: &'a Library, key: Self::Key<'b>) -> Option<&'a Self> {
        let item_info = ItemInfo::try_get(library, key.item_id)?;
        Some(if key.is_identified {
            &item_info.identified_description
        } else {
            &item_info.unidentified_description
        })
    }

    fn get<'a, 'b>(library: &'a Library, key: Self::Key<'b>) -> &'a Self {
        Self::try_get(library, key).unwrap_or(&DEFAULT_VALUE)
    }
}

#[derive(Debug, Clone, Copy)]
pub struct ItemDescriptionKey {
    pub item_id: ItemId,
    pub is_identified: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn joins_lines() {
        let lua = mlua::Lua::new();
        let table = lua
            .load(r#"return { "A healing potion.", "", "^FF0000Recovery:^000000 45 HP" }"#)
            .eval::<mlua::Table>()
            .unwrap();

        assert_eq!(
            ItemDescription::from_lines(Some(table)).to_string(),
            "A healing potion.\n^FF0000Recovery:^000000 45 HP"
        );
    }

    #[test]
    fn falls_back_to_placeholder() {
        let lua = mlua::Lua::new();

        assert_eq!(ItemDescription::from_lines(None).to_string(), DEFAULT_STRING);
        assert_eq!(
            ItemDescription::from_lines(Some(lua.load("return {}").eval().unwrap())).to_string(),
            DEFAULT_STRING
        );
    }
}
