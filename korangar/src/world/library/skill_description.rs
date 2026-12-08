use std::borrow::Cow;

use hashbrown::HashMap;
use korangar_loaders::FileLoader;
use mlua::Lua;
use ragnarok_packets::{SkillId, SkillLevel};

use super::{HashMapExt, Library, Table, fix_encoding};
use crate::loaders::GameFileLoader;

/// Placeholder shown for skills that have no description in the game data.
const DEFAULT_STRING: &str = "No description available.";
static DEFAULT_VALUE: SkillDescription = SkillDescription(Cow::Borrowed(DEFAULT_STRING));

/// Paths that are tried in order to find the skill description file, each
/// together with the file that defines the `SKID` table it refers to.
const DESCRIPTION_FILE_PATHS: [(&str, &str); 4] = [
    (
        "data\\luafiles514\\lua files\\skillinfoz\\skilldescript.lua",
        "data\\luafiles514\\lua files\\skillinfoz\\skillid.lua",
    ),
    (
        "data\\luafiles514\\lua files\\skillinfoz\\skilldescript.lub",
        "data\\luafiles514\\lua files\\skillinfoz\\skillid.lub",
    ),
    ("data\\info\\skilldescript.lua", "data\\info\\skillid.lua"),
    ("data\\info\\skilldescript.lub", "data\\info\\skillid.lub"),
];

/// Description of a skill at a specific level, with one line per entry in the
/// skill description table.
///
/// Color codes like `^RRGGBB` are kept as they are and interpreted by the
/// text renderer.
#[derive(Debug, Clone)]
pub struct SkillDescription(Cow<'static, str>);

impl SkillDescription {
    pub(super) const fn not_found_value() -> Self {
        SkillDescription(Cow::Borrowed(DEFAULT_STRING))
    }
}

impl std::fmt::Display for SkillDescription {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl SkillDescription {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Join the lines of a description table, skipping empty lines.
fn join_lines(table: &mlua::Table) -> Option<String> {
    let lines: Vec<String> = table
        .sequence_values::<String>()
        .flatten()
        .map(fix_encoding)
        .map(|line| line.trim().to_owned())
        .filter(|line| !line.is_empty())
        .collect();

    match lines.is_empty() {
        true => None,
        false => Some(lines.join("\n")),
    }
}

/// Read the description table of one skill. The game data uses two forms:
///
/// * a flat list of strings, used when the description is the same for every
///   level,
/// * a table whose numeric keys hold the description of the matching level.
fn parse_descriptions(table: mlua::Table) -> Vec<SkillDescription> {
    if let Some(description) = join_lines(&table) {
        return vec![SkillDescription(Cow::Owned(description))];
    }

    table
        .pairs::<u16, mlua::Table>()
        .flatten()
        .filter(|(level, _)| *level > 0)
        .map(|(_, level_table)| match join_lines(&level_table) {
            Some(description) => SkillDescription(Cow::Owned(description)),
            None => SkillDescription::not_found_value(),
        })
        .collect()
}

impl Table for SkillDescription {
    type Key<'a> = SkillDescriptionKey;
    type Storage = HashMap<SkillId, Vec<SkillDescription>>;

    fn load(game_file_loader: &GameFileLoader) -> mlua::Result<Self::Storage> {
        let Some((description_path, skill_id_path)) = DESCRIPTION_FILE_PATHS.iter().find(|(description_path, skill_id_path)| {
            game_file_loader.file_exists(description_path) && game_file_loader.file_exists(skill_id_path)
        }) else {
            return Ok(HashMap::new());
        };

        let (skill_id_data, description_data) = match (game_file_loader.get(skill_id_path), game_file_loader.get(description_path)) {
            (Ok(skill_id_data), Ok(description_data)) => (skill_id_data, description_data),
            // The files disappeared between the existence check and the read,
            // which is treated the same as having no description file.
            _ => return Ok(HashMap::new()),
        };

        let state = Lua::new();
        state.load(&skill_id_data).exec()?;
        state.load(&description_data).exec()?;

        let mut result = HashMap::new();

        if let Ok(table) = state.globals().get::<mlua::Table>("SKILL_DESCRIPT") {
            for (skill_id, skill_table) in table.pairs::<u16, mlua::Table>().flatten() {
                let descriptions = parse_descriptions(skill_table);

                if !descriptions.is_empty() {
                    result.insert(SkillId(skill_id), descriptions);
                }
            }
        }

        Ok(result.compact())
    }

    fn try_get<'a, 'b>(library: &'a Library, key: Self::Key<'b>) -> Option<&'a Self>
    where
        Self: Sized,
    {
        let descriptions = library.skill_description_table.get(&key.skill_id)?;

        // A skill with a shared description has a single entry, which is used
        // for every level.
        match descriptions.len() {
            1 => descriptions.first(),
            _ => descriptions.get(key.skill_level.0.saturating_sub(1) as usize),
        }
    }

    fn get<'a, 'b>(library: &'a Library, key: Self::Key<'b>) -> &'a Self
    where
        Self: Sized,
    {
        Self::try_get(library, key).unwrap_or(&DEFAULT_VALUE)
    }
}

/// Key that identifies the description of a skill at a level.
#[derive(Debug, Clone, Copy)]
pub struct SkillDescriptionKey {
    pub skill_id: SkillId,
    pub skill_level: SkillLevel,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_flat_description() {
        let lua = mlua::Lua::new();
        let table = lua
            .load(r#"return { "Inflicts damage.", "", "^FF0000Damage:^000000 120%" }"#)
            .eval::<mlua::Table>()
            .unwrap();

        let descriptions = parse_descriptions(table);

        assert_eq!(descriptions.len(), 1);
        assert_eq!(descriptions[0].as_str(), "Inflicts damage.\n^FF0000Damage:^000000 120%");
    }

    #[test]
    fn parses_per_level_descriptions() {
        let lua = mlua::Lua::new();
        let table = lua
            .load(r#"return { [1] = { "Level one." }, MaxLv = 2, [2] = { "Level two." } }"#)
            .eval::<mlua::Table>()
            .unwrap();

        let descriptions = parse_descriptions(table);

        assert_eq!(descriptions.len(), 2);
        assert_eq!(descriptions[0].as_str(), "Level one.");
        assert_eq!(descriptions[1].as_str(), "Level two.");
    }
}
