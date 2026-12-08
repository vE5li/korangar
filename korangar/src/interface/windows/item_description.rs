use korangar_interface::window::{CustomWindow, Window};

use crate::graphics::Color;
use crate::loaders::{FontSize, OverflowBehavior};
use crate::state::theme::InterfaceThemeType;

/// Window that shows the name and the description of an item.
///
/// It is opened with a secondary click on an item box. Since all windows of
/// this class share one class, opening it for another item replaces the
/// window that is already open.
pub struct ItemDescriptionWindow {
    name: String,
    description: String,
}

impl ItemDescriptionWindow {
    pub fn new(name: String, description: String) -> Self {
        Self { name, description }
    }
}

impl CustomWindow<crate::state::ClientState> for ItemDescriptionWindow {
    fn window_class() -> Option<crate::interface::windows::WindowClass> {
        Some(crate::interface::windows::WindowClass::ItemDescription)
    }

    fn to_window<'a>(self) -> impl Window<crate::state::ClientState> + 'a {
        use korangar_interface::prelude::*;

        window! {
            title: self.name.clone(),
            class: Self::window_class(),
            theme: InterfaceThemeType::InGame,
            closable: true,
            elements: (
                text! {
                    text: self.name,
                    color: Color::rgb_u8(255, 200, 120),
                    font_size: FontSize(20.0),
                    overflow_behavior: OverflowBehavior::LineBreak,
                },
                text! {
                    text: self.description,
                    overflow_behavior: OverflowBehavior::LineBreak,
                },
            ),
        }
    }
}
