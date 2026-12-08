pub mod item_box;
pub mod skill_box;

use crate::state::skills::SkillAcquisition;

const NOT_AVAILABLE_COLOR_CODE: &str = "^FF6060";
/// Color code for the text of the highlight color, followed by the code that
/// resets the text to the tooltip color.
const HIGHLIGHT_COLOR_CODE: &str = "^000001";
const RESET_COLOR_CODE: &str = "^000000";

/// Hint in the item tooltip that tells how the description window is opened.
#[cfg(target_os = "macos")]
const DETAIL_HINT: &str = "[+ Option Click]";
#[cfg(not(target_os = "macos"))]
const DETAIL_HINT: &str = "[+ Right Click]";

/// Text shown when hovering an item: its name, its description and a hint on
/// how to open its description window.
pub fn item_tooltip_text(name: &str, description: &str) -> String {
    format!("{name}\n{description}\n{HIGHLIGHT_COLOR_CODE}{DETAIL_HINT}{RESET_COLOR_CODE}")
}

/// Text shown when hovering a skill: its name, an optional `[Not Available]`
/// tag and its description.
///
/// The description is always shown, also for skills that cannot be learned
/// with skill points.
pub fn skill_tooltip_text(skill_name: &str, description: &str, acquisition: SkillAcquisition) -> String {
    match acquisition {
        SkillAcquisition::Job => format!("{skill_name}\n{description}"),
        SkillAcquisition::Quest | SkillAcquisition::SoulLink => {
            format!("{skill_name}\n{NOT_AVAILABLE_COLOR_CODE}[Not Available]{RESET_COLOR_CODE}\n{description}")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn item_tooltip_has_name_and_description() {
        assert_eq!(item_tooltip_text("Red Potion", "Heals.").lines().take(2).collect::<Vec<_>>(), [
            "Red Potion",
            "Heals."
        ]);
    }

    #[test]
    fn learnable_skill_has_no_tag() {
        assert_eq!(skill_tooltip_text("Bash", "Hits.", SkillAcquisition::Job), "Bash\nHits.");
    }

    #[test]
    fn quest_skill_is_tagged_and_keeps_description() {
        let text = skill_tooltip_text("Quest", "Does.", SkillAcquisition::Quest);

        assert!(text.contains("[Not Available]"));
        assert!(text.ends_with("\nDoes."));
    }

    #[test]
    fn item_tooltip_ends_with_detail_hint() {
        let text = item_tooltip_text("Red Potion", "Heals.");

        assert!(text.starts_with("Red Potion\nHeals.\n"));
        assert!(text.ends_with(&format!("{HIGHLIGHT_COLOR_CODE}{DETAIL_HINT}{RESET_COLOR_CODE}")));
    }
}
