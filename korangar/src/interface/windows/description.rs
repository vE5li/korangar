use korangar_interface::application::Size;
use korangar_interface::element::Element;
use korangar_interface::element::store::{ElementStore, ElementStoreMut};
use korangar_interface::layout::area::Area;
use korangar_interface::layout::{Resolvers, WindowLayout, with_single_resolver};
use korangar_interface::prelude::{HorizontalAlignment, VerticalAlignment};
use korangar_interface::window::{CustomWindow, Window};
use rust_state::State;

use crate::graphics::Color;
use crate::loaders::{FontSize, OverflowBehavior};
use crate::state::ClientState;
use crate::state::theme::InterfaceThemeType;

/// A line of text that takes no space at all when it has no text.
struct OptionalText {
    text: Option<String>,
    font_size: FontSize,
    color: Color,
}

impl Element<ClientState> for OptionalText {
    type LayoutInfo = (Area, FontSize);

    fn create_layout_info(
        &mut self,
        _state: &State<ClientState>,
        _store: ElementStoreMut,
        resolvers: &mut dyn Resolvers<ClientState>,
    ) -> Self::LayoutInfo {
        with_single_resolver(resolvers, |resolver| {
            let Some(text) = &self.text else {
                return (resolver.with_height(0.0), self.font_size);
            };

            let (size, font_size) = resolver.get_text_dimensions(
                text,
                self.color,
                Color::TRANSPARENT,
                self.font_size,
                HorizontalAlignment::Left { offset: 0.0, border: 0.0 },
                OverflowBehavior::LineBreak,
            );

            (resolver.with_height(size.height()), font_size)
        })
    }

    fn lay_out<'a>(
        &'a self,
        _state: &'a State<ClientState>,
        _store: ElementStore<'a>,
        layout_info: &'a Self::LayoutInfo,
        layout: &mut WindowLayout<'a, ClientState>,
    ) {
        let Some(text) = &self.text else {
            return;
        };

        layout.add_text(
            layout_info.0,
            text,
            layout_info.1,
            self.color,
            Color::TRANSPARENT,
            HorizontalAlignment::Left { offset: 0.0, border: 0.0 },
            VerticalAlignment::Top { offset: 0.0 },
            OverflowBehavior::LineBreak,
        );
    }
}

/// Window that shows the name, an optional summary and the description of an
/// item or a skill.
///
/// It is opened with a secondary click on an item box or a skill box. Since
/// all windows of this class share one class, opening it for something else
/// replaces the window that is already open.
pub struct DescriptionWindow {
    name: String,
    summary: Option<String>,
    description: String,
}

impl DescriptionWindow {
    pub fn new(name: String, summary: Option<String>, description: String) -> Self {
        Self {
            name,
            summary,
            description,
        }
    }
}

impl CustomWindow<ClientState> for DescriptionWindow {
    fn window_class() -> Option<crate::interface::windows::WindowClass> {
        Some(crate::interface::windows::WindowClass::Description)
    }

    fn to_window<'a>(self) -> impl Window<ClientState> + 'a {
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
                OptionalText {
                    text: self.summary,
                    font_size: FontSize(16.0),
                    color: Color::rgb_u8(160, 200, 255),
                },
                text! {
                    text: self.description,
                    overflow_behavior: OverflowBehavior::LineBreak,
                },
            ),
        }
    }
}
