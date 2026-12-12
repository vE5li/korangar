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

/// Text shown when hovering a skill: its name, its spell point cost and, for
/// skills that cannot be learned with skill points, a `[Not Available]` tag.
pub fn skill_tooltip_text(skill_name: &str, sp_cost: Option<u16>, acquisition: SkillAcquisition) -> String {
    let sp_cost = match sp_cost {
        Some(sp_cost) => format!("SP: {sp_cost}"),
        None => "SP: -".to_owned(),
    };

    match acquisition {
        SkillAcquisition::Job => format!("{skill_name}\n{sp_cost}"),
        SkillAcquisition::Quest | SkillAcquisition::SoulLink => {
            format!("{skill_name}\n{NOT_AVAILABLE_COLOR_CODE}[Not Available]{RESET_COLOR_CODE}\n{sp_cost}")
        }
    }
}

/// Text for the description window of a skill: a summary line and the
/// description.
///
/// A learned skill is described at its learned level and with the spell point
/// cost the server reported, a skill that is not learned with the description
/// and cost of its first level.
pub fn skill_description_text(
    skill_name: &str,
    learnable: (&str, Option<u16>, u16),
    learned: Option<(&str, u16, u16)>,
) -> (String, Option<String>, String) {
    let (learnable_description, learnable_sp_cost, maximum_level) = learnable;

    let (summary, description) = match learned {
        Some((learned_description, learned_level, learned_sp_cost)) => (
            skill_summary(Some(learned_level), maximum_level, Some(learned_sp_cost)),
            learned_description.to_owned(),
        ),
        None => (
            skill_summary(None, maximum_level, learnable_sp_cost),
            learnable_description.to_owned(),
        ),
    };

    (skill_name.to_owned(), Some(summary), description)
}

/// One line for the description window of a skill that sums up its level and
/// its spell point cost.
pub fn skill_summary(learned_level: Option<u16>, maximum_level: u16, sp_cost: Option<u16>) -> String {
    let level = match learned_level {
        Some(learned_level) => format!("Level {learned_level}/{maximum_level}"),
        None => format!("Not learned (maximum level {maximum_level})"),
    };
    let sp_cost = match sp_cost {
        Some(sp_cost) => format!("SP: {sp_cost}"),
        None => "SP: -".to_owned(),
    };

    format!("{level}   {sp_cost}")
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
        let text = skill_tooltip_text("Bash", Some(8), SkillAcquisition::Job);

        assert_eq!(text, "Bash\nSP: 8");
        assert!(!text.contains("[Not Available]"));
    }

    #[test]
    fn quest_skill_is_tagged() {
        let text = skill_tooltip_text("Quest", None, SkillAcquisition::Quest);

        assert!(text.contains("[Not Available]"));
        assert!(text.ends_with("SP: -"));
    }

    #[test]
    fn skill_summary_shows_level_and_cost() {
        assert_eq!(skill_summary(Some(3), 10, Some(15)), "Level 3/10   SP: 15");
        assert_eq!(skill_summary(None, 10, Some(8)), "Not learned (maximum level 10)   SP: 8");
    }

    #[test]
    fn item_tooltip_ends_with_detail_hint() {
        let text = item_tooltip_text("Red Potion", "Heals.");

        assert!(text.starts_with("Red Potion\nHeals.\n"));
        assert!(text.ends_with(&format!("{HIGHLIGHT_COLOR_CODE}{DETAIL_HINT}{RESET_COLOR_CODE}")));
    }
}
