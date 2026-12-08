use korangar_interface::application::Size;
use korangar_interface::components::text_box::DefaultHandler;
use korangar_interface::element::store::{ElementStore, ElementStoreMut};
use korangar_interface::element::{Element, StateElement};
use korangar_interface::event::{ClickHandler, EventQueue};
use korangar_interface::layout::area::Area;
use korangar_interface::layout::{MouseButton, Resolvers, WindowLayout, with_single_resolver};
use korangar_interface::prelude::{HorizontalAlignment, VerticalAlignment};
use korangar_interface::window::{CustomWindow, Window};
use korangar_networking::{MessageChannel, MessageColor};
use rust_state::{Path, RustState, State};

use super::WindowClass;
use crate::graphics::Color;
use crate::input::InputEvent;
use crate::loaders::{FontSize, OverflowBehavior};
use crate::settings::{ChatTabSettings, InterfaceSettings, InterfaceSettingsPathExt, MAX_CHAT_TABS};
use crate::state::localization::LocalizationPathExt;
use crate::state::theme::{ChatThemePathExt, InterfaceThemePathExt, InterfaceThemeType};
use crate::state::{ChatMessage, ClientState, ClientStatePathExt, client_state, client_theme};

const MAXIMUM_CHAT_MESSAGE_LENGTH: usize = 80;
const CHAT_CHANNELS: [MessageChannel; 8] = MessageChannel::ALL;

/// ZST for getting the focus id of the chat text box. This is only needed to
/// focus the chat when pressing enter.
pub struct ChatTextBox;

struct ChatLayoutInfo {
    area: Area,
    // TODO: Don't allocate this every frame.
    message_heights: Vec<f32>,
}

struct ChatElement<A, B, C> {
    chat_messages_path: A,
    active_tab_path: B,
    chat_tabs_path: C,
}

impl<A, B, C> ChatElement<A, B, C> {
    fn new(chat_messages_path: A, active_tab_path: B, chat_tabs_path: C) -> Self {
        Self {
            chat_messages_path,
            active_tab_path,
            chat_tabs_path,
        }
    }
}

impl<A, B, C> Element<ClientState> for ChatElement<A, B, C>
where
    A: Path<ClientState, Vec<ChatMessage>>,
    B: Path<ClientState, usize>,
    C: Path<ClientState, Vec<ChatTabSettings>>,
{
    type LayoutInfo = ChatLayoutInfo;

    fn create_layout_info(
        &mut self,
        state: &State<ClientState>,
        _: ElementStoreMut,
        resolvers: &mut dyn Resolvers<ClientState>,
    ) -> Self::LayoutInfo {
        with_single_resolver(resolvers, |resolver| {
            let chat_messages = state.get(&self.chat_messages_path);
            let active_tab = *state.get(&self.active_tab_path);
            let chat_tabs = state.get(&self.chat_tabs_path);
            let active_tab = chat_tabs
                .get(active_tab)
                .or_else(|| chat_tabs.first())
                .expect("chat always has a General tab");
            // TODO: Theme this.
            let message_spacing = 5.0;

            let mut total_height = 0.0;
            let message_heights = chat_messages
                .iter()
                .filter(|chat_message| active_tab.accepts(chat_message.channel))
                .map(|chat_message| {
                    let color = message_color(chat_message.color);

                    let (size, _) = resolver.get_text_dimensions(
                        &chat_message.text,
                        color,
                        Color::rgb_u8(255, 160, 60),
                        // TODO: Theme this.
                        FontSize(14.0),
                        HorizontalAlignment::Left { offset: 5.0, border: 3.0 },
                        OverflowBehavior::LineBreak,
                    );

                    if total_height != 0.0 {
                        total_height += message_spacing;
                    }

                    total_height += size.height();

                    size.height()
                })
                .collect();

            let area = resolver.with_height(total_height);

            Self::LayoutInfo { area, message_heights }
        })
    }

    fn lay_out<'a>(
        &'a self,
        state: &'a State<ClientState>,
        _: ElementStore<'a>,
        layout_info: &'a Self::LayoutInfo,
        layout: &mut WindowLayout<'a, ClientState>,
    ) {
        let chat_messages = state.get(&self.chat_messages_path);
        let active_tab = *state.get(&self.active_tab_path);
        let chat_tabs = state.get(&self.chat_tabs_path);
        let active_tab = chat_tabs
            .get(active_tab)
            .or_else(|| chat_tabs.first())
            .expect("chat always has a General tab");
        // TODO: Theme this.
        let message_spacing = 5.0;

        let mut offset = 0.0;
        chat_messages
            .iter()
            .filter(|chat_message| active_tab.accepts(chat_message.channel))
            .zip(layout_info.message_heights.iter())
            .for_each(|(chat_message, message_height)| {
                let color = message_color(chat_message.color);

                if offset != 0.0 {
                    offset += message_spacing;
                }

                let text_area = Area {
                    left: layout_info.area.left,
                    top: layout_info.area.top + offset,
                    width: layout_info.area.width,
                    height: *message_height,
                };

                layout.add_text(
                    text_area,
                    &chat_message.text,
                    // TODO: Theme this.
                    FontSize(14.0),
                    color,
                    Color::rgb_u8(255, 160, 60),
                    HorizontalAlignment::Left { offset: 5.0, border: 3.0 },
                    VerticalAlignment::Center { offset: 0.0 },
                    OverflowBehavior::LineBreak,
                );

                offset += message_height;
            });
    }
}

fn message_color(message_color: MessageColor) -> Color {
    match message_color {
        MessageColor::Rgb { red, green, blue } => Color::rgb_u8(red, green, blue),
        // TODO: Make the color right.
        MessageColor::Broadcast | MessageColor::Server | MessageColor::Error | MessageColor::Information => Color::monochrome_u8(255),
    }
}

struct ChatActionHandler(InputEvent);

impl ClickHandler<ClientState> for ChatActionHandler {
    fn handle_click(&self, _: &State<ClientState>, queue: &mut EventQueue<ClientState>) {
        queue.queue(self.0.clone());
    }
}

struct ChatControlsLayoutInfo {
    tabs_area: Area,
    filters_area: Area,
    channel_labels: [String; 8],
}

struct ChatControls<A, B> {
    chat_window_state_path: A,
    interface_settings_path: B,
    select_handlers: [ChatActionHandler; MAX_CHAT_TABS],
    close_handlers: [ChatActionHandler; MAX_CHAT_TABS],
    filter_handlers: [[ChatActionHandler; 8]; MAX_CHAT_TABS],
    add_handler: ChatActionHandler,
}

impl<A, B> ChatControls<A, B> {
    fn new(chat_window_state_path: A, interface_settings_path: B) -> Self {
        let select_handlers = std::array::from_fn(|index| ChatActionHandler(InputEvent::SelectChatTab { index }));
        let close_handlers = std::array::from_fn(|index| ChatActionHandler(InputEvent::CloseChatTab { index }));
        let filter_handlers = std::array::from_fn(|_| {
            std::array::from_fn(|channel| {
                ChatActionHandler(InputEvent::ToggleChatChannel {
                    channel: CHAT_CHANNELS[channel],
                })
            })
        });

        Self {
            chat_window_state_path,
            interface_settings_path,
            select_handlers,
            close_handlers,
            filter_handlers,
            add_handler: ChatActionHandler(InputEvent::CreateChatTab),
        }
    }
}

impl<A, B> Element<ClientState> for ChatControls<A, B>
where
    A: Path<ClientState, ChatWindowState>,
    B: Path<ClientState, InterfaceSettings>,
{
    type LayoutInfo = ChatControlsLayoutInfo;

    fn create_layout_info(
        &mut self,
        state: &State<ClientState>,
        _: ElementStoreMut,
        resolvers: &mut dyn Resolvers<ClientState>,
    ) -> Self::LayoutInfo {
        let localization_path = client_state().localization();
        let channel_labels = state.get(&localization_path).chat_channel_labels().map(ToOwned::to_owned);

        with_single_resolver(resolvers, |resolver| ChatControlsLayoutInfo {
            tabs_area: resolver.with_height(22.0),
            filters_area: resolver.with_height(20.0),
            channel_labels,
        })
    }

    fn lay_out<'a>(
        &'a self,
        state: &'a State<ClientState>,
        _: ElementStore<'a>,
        layout_info: &'a Self::LayoutInfo,
        layout: &mut WindowLayout<'a, ClientState>,
    ) {
        let settings = state.get(&self.interface_settings_path);
        let active_tab_index = (*state.get(&self.chat_window_state_path.active_tab())).min(settings.chat_tabs.len().saturating_sub(1));
        let panel_background_path = client_theme().chat().window_color();
        let panel_background = *state.get(&panel_background_path);

        layout.with_clip(layout_info.tabs_area, |layout| {
            let mut left = layout_info.tabs_area.left;

            for (index, tab) in settings.chat_tabs.iter().take(MAX_CHAT_TABS).enumerate() {
                let close_width = if index == 0 { 0.0 } else { 16.0 };
                let badge_width = if tab.unread_count == 0 { 0.0 } else { 22.0 };
                let tab_width = (tab.title.chars().count() as f32 * 8.0 + close_width + badge_width + 14.0).max(38.0);
                let tab_area = Area {
                    left,
                    top: layout_info.tabs_area.top,
                    width: tab_width,
                    height: layout_info.tabs_area.height,
                };
                let active = index == active_tab_index;

                layout.add_rectangle(
                    tab_area,
                    crate::graphics::CornerDiameter::default(),
                    if active {
                        Color::rgba(0.25, 0.25, 0.25, 0.9)
                    } else if tab.unread_count > 0 {
                        Color::rgba(0.35, 0.24, 0.12, 0.9)
                    } else {
                        Color::rgba(0.12, 0.12, 0.12, 0.7)
                    },
                    Color::rgba(0.0, 0.0, 0.0, 0.0),
                    crate::graphics::ShadowPadding::uniform(0.0),
                );

                let content_right = left + tab_width - close_width;
                let title_right = content_right - badge_width;
                let content_area = Area {
                    left: left + 4.0,
                    top: tab_area.top,
                    width: (title_right - left - 4.0).max(0.0),
                    height: tab_area.height,
                };
                if content_area.check().run(layout) {
                    layout.register_click_handler(MouseButton::Left, &self.select_handlers[index]);
                }

                layout.add_text(
                    content_area,
                    &tab.title,
                    FontSize(13.0),
                    if active || tab.unread_count > 0 {
                        Color::monochrome_u8(255)
                    } else {
                        Color::monochrome_u8(180)
                    },
                    Color::monochrome_u8(255),
                    HorizontalAlignment::Left { offset: 0.0, border: 0.0 },
                    VerticalAlignment::Center { offset: 0.0 },
                    OverflowBehavior::Shrink,
                );

                if tab.unread_count > 0 {
                    let badge = match tab.unread_count {
                        1 => "(1)",
                        2 => "(2)",
                        3 => "(3)",
                        4 => "(4)",
                        5 => "(5)",
                        6 => "(6)",
                        7 => "(7)",
                        8 => "(8)",
                        9 => "(9)",
                        _ => "(+)",
                    };
                    let badge_area = Area {
                        left: title_right,
                        top: tab_area.top,
                        width: badge_width,
                        height: tab_area.height,
                    };
                    layout.add_text(
                        badge_area,
                        badge,
                        FontSize(10.0),
                        Color::rgb_u8(255, 190, 90),
                        Color::monochrome_u8(255),
                        HorizontalAlignment::Center { offset: 0.0, border: 0.0 },
                        VerticalAlignment::Center { offset: 0.0 },
                        OverflowBehavior::Shrink,
                    );
                }

                if index > 0 {
                    let close_area = Area {
                        left: left + tab_width - close_width,
                        top: tab_area.top,
                        width: close_width,
                        height: tab_area.height,
                    };
                    if close_area.check().run(layout) {
                        layout.register_click_handler(MouseButton::Left, &self.close_handlers[index]);
                    }
                    layout.add_text(
                        close_area,
                        "x",
                        FontSize(13.0),
                        Color::monochrome_u8(200),
                        Color::monochrome_u8(255),
                        HorizontalAlignment::Center { offset: 0.0, border: 0.0 },
                        VerticalAlignment::Center { offset: 0.0 },
                        OverflowBehavior::Shrink,
                    );
                }

                left += tab_width + 2.0;
            }

            if settings.chat_tabs.len() < MAX_CHAT_TABS {
                let add_area = Area {
                    left,
                    top: layout_info.tabs_area.top,
                    width: 22.0,
                    height: layout_info.tabs_area.height,
                };
                if add_area.check().run(layout) {
                    layout.register_click_handler(MouseButton::Left, &self.add_handler);
                }
                layout.add_text(
                    add_area,
                    "+",
                    FontSize(16.0),
                    Color::monochrome_u8(255),
                    Color::monochrome_u8(255),
                    HorizontalAlignment::Center { offset: 0.0, border: 0.0 },
                    VerticalAlignment::Center { offset: 0.0 },
                    OverflowBehavior::Shrink,
                );
            }
        });

        let active_tab = settings.chat_tabs.get(active_tab_index).or_else(|| settings.chat_tabs.first());
        if let Some(active_tab) = active_tab {
            layout.with_clip(layout_info.filters_area, |layout| {
                let mut left = layout_info.filters_area.left;

                for (index, (channel, label)) in CHAT_CHANNELS.iter().zip(&layout_info.channel_labels).enumerate() {
                    let width = label.chars().count() as f32 * 7.0 + 18.0;
                    let area = Area {
                        left,
                        top: layout_info.filters_area.top + 1.0,
                        width,
                        height: layout_info.filters_area.height - 2.0,
                    };
                    let is_hovered = area.check().run(layout);
                    if is_hovered {
                        layout.register_click_handler(MouseButton::Left, &self.filter_handlers[active_tab_index][index]);
                    }

                    let is_enabled = active_tab.accepts(*channel);
                    let emerald_primary = Color::rgb_u8(66, 127, 45);
                    let emerald_dark = Color::rgb_u8(38, 72, 21);
                    let emerald_light = Color::rgb_u8(102, 165, 81);
                    let emerald_lime = Color::rgb_u8(219, 225, 56);
                    let border_color = if is_hovered {
                        emerald_lime
                    } else if is_enabled {
                        emerald_light
                    } else {
                        emerald_dark
                    };

                    // Draw a border, then inset the selected fill (or the chat
                    // panel color when disabled) to create a pill outline.
                    layout.add_rectangle(
                        area,
                        crate::graphics::CornerDiameter::uniform(8.0),
                        border_color,
                        Color::rgba(0.0, 0.0, 0.0, 0.0),
                        crate::graphics::ShadowPadding::uniform(0.0),
                    );
                    let inner_area = Area {
                        left: area.left + 1.5,
                        top: area.top + 1.5,
                        width: area.width - 3.0,
                        height: area.height - 3.0,
                    };
                    layout.add_rectangle(
                        inner_area,
                        crate::graphics::CornerDiameter::uniform(6.5),
                        if is_enabled { emerald_primary } else { panel_background },
                        Color::rgba(0.0, 0.0, 0.0, 0.0),
                        crate::graphics::ShadowPadding::uniform(0.0),
                    );
                    layout.add_text(
                        area,
                        label,
                        FontSize(12.0),
                        if is_hovered {
                            emerald_lime
                        } else if is_enabled {
                            Color::monochrome_u8(255)
                        } else {
                            emerald_light
                        },
                        Color::monochrome_u8(255),
                        HorizontalAlignment::Center { offset: 0.0, border: 0.0 },
                        VerticalAlignment::Center { offset: 0.0 },
                        OverflowBehavior::Shrink,
                    );
                    left += width;
                }
            });
        }
    }
}

/// Internal state of the chat window.
#[derive(Default, RustState, StateElement)]
pub struct ChatWindowState {
    current_text: String,
    active_tab: usize,
}

pub struct ChatWindow<A, B, C> {
    chat_window_state: A,
    chat_messages_path: B,
    interface_settings_path: C,
}

impl<A, B, C> ChatWindow<A, B, C> {
    pub fn new(chat_window_state: A, chat_messages_path: B, interface_settings_path: C) -> Self {
        Self {
            chat_window_state,
            chat_messages_path,
            interface_settings_path,
        }
    }
}

impl<A, B, C> CustomWindow<ClientState> for ChatWindow<A, B, C>
where
    A: Path<ClientState, ChatWindowState>,
    B: Path<ClientState, Vec<ChatMessage>>,
    C: Path<ClientState, InterfaceSettings>,
{
    fn window_class() -> Option<WindowClass> {
        Some(WindowClass::Chat)
    }

    fn to_window<'a>(self) -> impl Window<ClientState> + 'a {
        use korangar_interface::prelude::*;

        let current_text_path = self.chat_window_state.current_text();
        let active_tab_path = self.chat_window_state.active_tab();
        let chat_tabs_path = self.interface_settings_path.chat_tabs();
        let send_action = move |state: &State<ClientState>, queue: &mut EventQueue<ClientState>| {
            let text = state.get(&current_text_path);

            if !text.is_empty() {
                // Clear the text box.
                state.update_value_with(current_text_path, |current_text| current_text.clear());
                queue.queue(InputEvent::SendMessage { text: text.clone() });
                queue.queue(Event::Unfocus);
            }
        };

        window! {
            title: client_state().localization().chat_window_title(),
            class: Self::window_class(),
            theme: InterfaceThemeType::InGame,
            background_color: client_theme().chat().window_color(),
            resizable: true,
            border: 3.0,
            gaps: 2.0,
            title_gap: 0.0,
            minimum_height: 150.0,
            minimum_width: 420.0,
            maximum_height: 800.0,
            elements: (
                text_box! {
                    ghost_text: client_state().localization().chat_text_box_message(),
                    state: current_text_path,
                    input_handler: DefaultHandler::<_, _, MAXIMUM_CHAT_MESSAGE_LENGTH>::new(current_text_path, send_action),
                    background_color: client_theme().chat().text_box_background_color(),
                    focused_background_color: Color::rgba(0.0, 0.0, 0.0, 0.8),
                    focus_id: ChatTextBox,
                },
                ChatControls::new(self.chat_window_state, self.interface_settings_path),
                scroll_view! {
                    follow: true,
                    children: ChatElement::new(self.chat_messages_path, active_tab_path, chat_tabs_path),
                },
            ),
        }
    }
}
