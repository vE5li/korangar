use std::collections::HashMap;
use std::sync::Arc;

use character_slot_preview::{CharacterSlotPaths, CharacterSlotPreview, CharacterSlotPreviewHandler, OverlayHandler, SlotDisplay};
use korangar_interface::element::store::{ElementStore, ElementStoreMut};
use korangar_interface::element::{BaseLayoutInfo, Element};
use korangar_interface::layout::{Resolver, Resolvers, WindowLayout, with_single_resolver};
use korangar_interface::window::{CustomWindow, Window};
use ragnarok_packets::{CharacterInformation, JobId};
use rust_state::{Path, PathExt, Selector, State};

use crate::graphics::Color;
use crate::input::InputEvent;
use crate::interface::windows::WindowClass;
use crate::loaders::OverflowBehavior;
use crate::state::character_slots::{CharacterSlots, CharacterSlotsExt};
use crate::state::localization::LocalizationPathExt;
use crate::state::theme::InterfaceThemeType;
use crate::state::{ClientState, ClientStatePathExt, client_state};

mod character_slot_preview {
    use std::cell::{Cell, UnsafeCell};
    use std::collections::HashMap;
    use std::fmt::Display;
    use std::sync::Arc;

    use cgmath::{Point3, Transform};
    use korangar_interface::element::store::{ElementStore, ElementStoreMut};
    use korangar_interface::element::{BaseLayoutInfo, Element};
    use korangar_interface::event::{ClickHandler, EventQueue};
    use korangar_interface::layout::alignment::{HorizontalAlignment, VerticalAlignment};
    use korangar_interface::layout::area::Area;
    use korangar_interface::layout::tooltip::TooltipExt;
    use korangar_interface::layout::{MouseButton, Resolvers, WindowLayout, with_single_resolver};
    use ragnarok_packets::{CharacterInformation, CharacterInformationPathExt, JobId};
    use rust_state::{ManuallyAssertExt, Path, State};

    use crate::graphics::{Color, CornerDiameter, ScreenPosition, ScreenSize, ShadowPadding};
    use crate::input::InputEvent;
    use crate::loaders::{FontSize, OverflowBehavior};
    use crate::renderer::LayoutExt;
    use crate::state::ClientState;
    use crate::world::AnimationData;

    pub struct OverlayHandler<A, B> {
        position: ScreenPosition,
        size: ScreenSize,
        slot: usize,
        switch_request_path: A,
        character_information_path: B,
        window_id: u64,
    }

    impl<A, B> OverlayHandler<A, B> {
        pub fn new(slot: usize, switch_request_path: A, character_information_path: B) -> Self {
            Self {
                position: ScreenPosition { left: 0.0, top: 0.0 },
                size: ScreenSize { width: 0.0, height: 0.0 },
                slot,
                switch_request_path,
                character_information_path,
                window_id: 0,
            }
        }

        fn set_position_size(&mut self, position: ScreenPosition, size: ScreenSize, window_id: u64) {
            self.position = position;
            self.size = size;
            self.window_id = window_id;
        }
    }

    impl<A, B> ClickHandler<ClientState> for OverlayHandler<A, B>
    where
        A: Path<ClientState, Option<usize>>,
        B: Path<ClientState, CharacterInformation, false>,
    {
        fn handle_click(&self, _: &State<ClientState>, queue: &mut EventQueue<ClientState>) {
            use korangar_interface::prelude::*;

            let slot = self.slot;
            let switch_request_path = self.switch_request_path;
            let character_information_path = self.character_information_path;

            let element = ErasedElement::new(fragment! {
                gaps: 4.0,
                children: (
                    button! {
                        text: "Delete",
                        event: move |state: &State<ClientState>, queue: &mut EventQueue<ClientState>| {
                            // We should not be able to get here if the character is not present, so it's
                            // fine to unwrap.
                            let character_information = state.try_get(&character_information_path).unwrap();
                            let character_id = character_information.character_id;

                            queue.queue(InputEvent::DeleteCharacter { character_id });
                            queue.queue(Event::CloseOverlay);
                        },
                    },
                    button! {
                        text: "Switch",
                        event: move |state: &State<ClientState>, queue: &mut EventQueue<ClientState>| {
                            state.update_value(switch_request_path, Some(slot));
                            queue.queue(Event::CloseOverlay);
                        },
                    },
                    button! {
                        text: "Cancel",
                        event: move |_: &State<ClientState>, queue: &mut EventQueue<ClientState>| {
                            queue.queue(Event::CloseOverlay);
                        },
                    },
                ),
            });

            queue.queue(Event::OpenOverlay {
                element,
                position: self.position,
                size: self.size,
                window_id: self.window_id,
            });
        }
    }

    // #[derive(RustState)]
    // pub struct CharacterSlotPreviewTheme {
    //     pub background_color: ClientState,
    // }

    #[derive(Clone, Copy)]
    pub struct SlotDisplay {
        pub index: usize,
        pub is_visible: bool,
    }

    pub struct CharacterSlotPaths<P, A> {
        pub information: P,
        pub animation: A,
    }

    fn render_character_preview(animation_data: &AnimationData, area: Area, layout: &mut WindowLayout<'_, ClientState>) {
        // Direction 0 faces the preview camera; direction 4 shows the back of the
        // sprite.
        const FRONT_FACING_DIRECTION: usize = 0;

        let Some(frame) = animation_data
            .animations
            .get(FRONT_FACING_DIRECTION)
            .and_then(|animation| animation.frames.first())
        else {
            return;
        };

        let frame_width = frame.size.x as f32;
        let frame_height = frame.size.y as f32;

        if frame_width <= 0.0 || frame_height <= 0.0 {
            return;
        }

        let scale = (area.width / frame_width).min(area.height / frame_height);
        let rendered_width = frame_width * scale;
        let rendered_height = frame_height * scale;
        let rendered_left = area.left + (area.width - rendered_width) / 2.0;
        let rendered_top = area.top + (area.height - rendered_height) / 2.0;
        let corners = [
            Point3::new(-1.0, 0.0, 0.0),
            Point3::new(-1.0, 2.0, 0.0),
            Point3::new(1.0, 0.0, 0.0),
            Point3::new(1.0, 2.0, 0.0),
        ];

        for frame_part in &frame.frame_parts {
            let Some(sprite) = animation_data.animation_pair.get(frame_part.animation_index) else {
                continue;
            };
            let Some(texture) = sprite.sprites.textures.get(frame_part.sprite_number) else {
                continue;
            };

            let mut minimum_x = f32::INFINITY;
            let mut maximum_x = f32::NEG_INFINITY;
            let mut minimum_y = f32::INFINITY;
            let mut maximum_y = f32::NEG_INFINITY;

            for corner in corners {
                let point = frame_part.affine_matrix.transform_point(corner);
                minimum_x = minimum_x.min(point.x);
                maximum_x = maximum_x.max(point.x);
                minimum_y = minimum_y.min(point.y);
                maximum_y = maximum_y.max(point.y);
            }

            let part_area = Area {
                left: rendered_left + (minimum_x + 1.0) * rendered_width / 2.0,
                top: rendered_top + (2.0 - maximum_y) * rendered_height / 2.0,
                width: (maximum_x - minimum_x) * rendered_width / 2.0,
                height: (maximum_y - minimum_y) * rendered_height / 2.0,
            };

            layout.add_texture(part_area, texture.clone(), Color::WHITE, false);
        }
    }

    pub struct CharacterSlotPreview<P, M, B, S, A> {
        character_information: P,
        preview_animation: A,
        switch_request: M,
        selected_slot: S,
        job_names: Arc<HashMap<JobId, String>>,
        slot: SlotDisplay,
        click_handler: CharacterSlotPreviewHandler<B>,
        overlay_handler: OverlayHandler<M, P>,
    }

    impl<P, M, B, S, A> CharacterSlotPreview<P, M, B, S, A> {
        pub fn new(
            character_paths: CharacterSlotPaths<P, A>,
            switch_request: M,
            selected_slot: S,
            job_names: Arc<HashMap<JobId, String>>,
            slot: SlotDisplay,
            click_handler: CharacterSlotPreviewHandler<B>,
            overlay_handler: OverlayHandler<M, P>,
        ) -> Self {
            Self {
                character_information: character_paths.information,
                preview_animation: character_paths.animation,
                switch_request,
                selected_slot,
                job_names,
                slot,
                click_handler,
                overlay_handler,
            }
        }
    }

    impl<P, M, B, S, A> Element<ClientState> for CharacterSlotPreview<P, M, B, S, A>
    where
        P: Path<ClientState, CharacterInformation, false>,
        M: Path<ClientState, Option<usize>>,
        B: Path<ClientState, Option<usize>>,
        S: Path<ClientState, Option<usize>>,
        A: Path<ClientState, AnimationData, false>,
    {
        type LayoutInfo = BaseLayoutInfo;

        fn create_layout_info(
            &mut self,
            _: &State<ClientState>,
            store: ElementStoreMut,
            resolvers: &mut dyn Resolvers<ClientState>,
        ) -> Self::LayoutInfo {
            with_single_resolver(resolvers, |resolver| {
                let area = resolver.with_height(142.0);

                self.overlay_handler.set_position_size(
                    ScreenPosition {
                        left: area.left,
                        top: area.top,
                    },
                    ScreenSize {
                        width: area.width,
                        height: area.height,
                    },
                    store.get_window_id(),
                );

                Self::LayoutInfo { area }
            })
        }

        fn lay_out<'a>(
            &'a self,
            state: &'a State<ClientState>,
            _: ElementStore<'a>,
            layout_info: &'a Self::LayoutInfo,
            layout: &mut WindowLayout<'a, ClientState>,
        ) {
            if !self.slot.is_visible {
                return;
            }

            if let Some(switch_request) = state.get(&self.switch_request) {
                let is_hoverered = layout_info.area.check().run(layout);

                let background_color = match is_hoverered {
                    true => Color::monochrome_u8(80),
                    false => Color::monochrome_u8(60),
                };
                layout.add_rectangle(
                    layout_info.area,
                    CornerDiameter::uniform(25.0),
                    background_color,
                    Color::rgba_u8(0, 0, 0, 100),
                    ShadowPadding::diagonal(2.0, 5.0),
                );

                if *switch_request == self.slot.index {
                    layout.add_text(
                        layout_info.area,
                        "Cancel",
                        FontSize(14.0),
                        Color::WHITE,
                        Color::rgb_u8(255, 160, 60),
                        HorizontalAlignment::Center { offset: 0.0, border: 5.0 },
                        VerticalAlignment::Center { offset: 0.0 },
                        OverflowBehavior::Shrink,
                    );

                    if is_hoverered {
                        layout.register_click_handler(MouseButton::Left, &self.click_handler.cancel_switch);
                    }
                } else {
                    layout.add_text(
                        layout_info.area,
                        "Switch slots",
                        FontSize(14.0),
                        Color::WHITE,
                        Color::rgb_u8(255, 160, 60),
                        HorizontalAlignment::Center { offset: 0.0, border: 5.0 },
                        VerticalAlignment::Center { offset: 0.0 },
                        OverflowBehavior::Shrink,
                    );

                    if is_hoverered {
                        layout.register_click_handler(MouseButton::Left, &self.click_handler.request_switch);
                    }
                }

                return;
            }

            if let Some(character_information) = state.try_get(&self.character_information) {
                let is_hoverered = layout_info.area.check().run(layout);
                let is_selected = *state.get(&self.selected_slot) == Some(self.slot.index);

                let background_color = match is_hoverered {
                    true => Color::monochrome_u8(110),
                    false => Color::monochrome_u8(90),
                };
                layout.add_rectangle(
                    layout_info.area,
                    CornerDiameter::uniform(25.0),
                    background_color,
                    if is_selected {
                        Color::rgb_u8(255, 195, 80)
                    } else {
                        Color::rgba_u8(0, 0, 0, 100)
                    },
                    if is_selected {
                        ShadowPadding::diagonal(3.0, 7.0)
                    } else {
                        ShadowPadding::diagonal(2.0, 5.0)
                    },
                );

                let preview_area = layout_info.area.interior(
                    76.0,
                    128.0,
                    HorizontalAlignment::Left { offset: 4.0, border: 0.0 },
                    VerticalAlignment::Center { offset: 0.0 },
                );

                if let Some(animation_data) = state.try_get(&self.preview_animation) {
                    render_character_preview(animation_data, preview_area, layout);
                }

                layout.add_text(
                    layout_info.area,
                    &character_information.name,
                    FontSize(18.0),
                    Color::rgb_u8(255, 200, 150),
                    Color::rgb_u8(255, 160, 60),
                    HorizontalAlignment::Left { offset: 82.0, border: 5.0 },
                    VerticalAlignment::Top { offset: 0.0 },
                    OverflowBehavior::Shrink,
                );

                layout.add_text(
                    layout_info.area,
                    "Base level",
                    FontSize(14.0),
                    Color::rgb_u8(200, 200, 150),
                    Color::rgb_u8(255, 160, 60),
                    HorizontalAlignment::Left { offset: 82.0, border: 3.0 },
                    VerticalAlignment::Top { offset: 30.0 },
                    OverflowBehavior::Shrink,
                );

                layout.add_text(
                    layout_info.area,
                    self.click_handler
                        .base_level_str
                        .get_str(self.character_information.manually_asserted().base_level(), state),
                    FontSize(14.0),
                    Color::rgb_u8(200, 200, 150),
                    Color::rgb_u8(255, 160, 60),
                    HorizontalAlignment::Left { offset: 82.0, border: 3.0 },
                    VerticalAlignment::Top { offset: 44.0 },
                    OverflowBehavior::Shrink,
                );

                layout.add_text(
                    layout_info.area,
                    "Job level",
                    FontSize(14.0),
                    Color::rgb_u8(200, 200, 150),
                    Color::rgb_u8(255, 160, 60),
                    HorizontalAlignment::Left { offset: 82.0, border: 3.0 },
                    VerticalAlignment::Top { offset: 66.0 },
                    OverflowBehavior::Shrink,
                );

                layout.add_text(
                    layout_info.area,
                    self.click_handler
                        .job_level_str
                        .get_str(self.character_information.manually_asserted().job_level(), state),
                    FontSize(14.0),
                    Color::rgb_u8(200, 200, 150),
                    Color::rgb_u8(255, 160, 60),
                    HorizontalAlignment::Left { offset: 82.0, border: 3.0 },
                    VerticalAlignment::Top { offset: 80.0 },
                    OverflowBehavior::Shrink,
                );

                layout.add_text(
                    layout_info.area,
                    "Job",
                    FontSize(14.0),
                    Color::rgb_u8(200, 200, 150),
                    Color::rgb_u8(255, 160, 60),
                    HorizontalAlignment::Left { offset: 82.0, border: 3.0 },
                    VerticalAlignment::Top { offset: 102.0 },
                    OverflowBehavior::Shrink,
                );

                layout.add_text(
                    layout_info.area,
                    self.job_names
                        .get(&character_information.job_id)
                        .map(String::as_str)
                        .unwrap_or("Unknown job"),
                    FontSize(14.0),
                    Color::rgb_u8(200, 200, 150),
                    Color::rgb_u8(255, 160, 60),
                    HorizontalAlignment::Left { offset: 82.0, border: 3.0 },
                    VerticalAlignment::Top { offset: 116.0 },
                    OverflowBehavior::Shrink,
                );

                if is_hoverered {
                    layout.register_click_handler(MouseButton::Left, &self.click_handler.select_character);
                    layout.register_click_handler(MouseButton::DoubleLeft, &self.click_handler.enter_character);
                    layout.register_click_handler(MouseButton::Right, &self.overlay_handler);

                    {
                        struct PrivateTooltipId;
                        layout.add_tooltip(&character_information.name, PrivateTooltipId.tooltip_id());
                    }
                }
            } else {
                let is_hoverered = layout_info.area.check().run(layout);
                let is_selected = *state.get(&self.selected_slot) == Some(self.slot.index);

                let background_color = match is_hoverered {
                    true => Color::monochrome_u8(55),
                    false => Color::monochrome_u8(40),
                };
                layout.add_rectangle(
                    layout_info.area,
                    CornerDiameter::uniform(25.0),
                    background_color,
                    if is_selected {
                        Color::rgb_u8(255, 195, 80)
                    } else {
                        Color::rgba_u8(0, 0, 0, 100)
                    },
                    if is_selected {
                        ShadowPadding::diagonal(3.0, 7.0)
                    } else {
                        ShadowPadding::diagonal(2.0, 5.0)
                    },
                );

                layout.add_text(
                    layout_info.area,
                    "＋",
                    FontSize(28.0),
                    if is_selected { Color::WHITE } else { Color::monochrome_u8(85) },
                    Color::rgb_u8(255, 160, 60),
                    HorizontalAlignment::Center { offset: 0.0, border: 5.0 },
                    VerticalAlignment::Center { offset: -18.0 },
                    OverflowBehavior::Shrink,
                );

                layout.add_text(
                    layout_info.area,
                    "Available slot",
                    FontSize(14.0),
                    Color::monochrome_u8(85),
                    Color::rgb_u8(255, 160, 60),
                    HorizontalAlignment::Center { offset: 0.0, border: 5.0 },
                    VerticalAlignment::Center { offset: 20.0 },
                    OverflowBehavior::Shrink,
                );

                if is_hoverered {
                    layout.register_click_handler(MouseButton::Left, &self.click_handler.select_character);
                    layout.register_click_handler(MouseButton::DoubleLeft, &self.click_handler.create_character);
                }
            }
        }
    }

    struct PartialEqDisplayStr<T> {
        last_value: Cell<Option<T>>,
        text: UnsafeCell<String>,
    }

    impl<T> PartialEqDisplayStr<T> {
        pub fn new() -> Self {
            Self {
                last_value: Cell::default(),
                text: UnsafeCell::default(),
            }
        }
    }

    impl<T> PartialEqDisplayStr<T>
    where
        T: Copy + PartialEq + Display + 'static,
    {
        fn get_str<'a, P>(&'a self, path: P, state: &'a State<ClientState>) -> &'a str
        where
            P: Path<ClientState, T>,
        {
            let value = state.get(&path);

            let last_value = self.last_value.get();

            if last_value.is_none() || last_value.as_ref().is_some_and(|last| last != value) {
                unsafe { *self.text.get() = value.to_string() };
                self.last_value.set(Some(*value));
            }

            unsafe { self.text.as_ref_unchecked() }
        }
    }

    struct SelectCharacter {
        slot: usize,
    }

    impl ClickHandler<ClientState> for SelectCharacter {
        fn handle_click(&self, _: &State<ClientState>, queue: &mut EventQueue<ClientState>) {
            queue.queue(InputEvent::SelectCharacter { slot: self.slot });
        }
    }

    struct EnterCharacterHandler {
        slot: usize,
    }

    impl ClickHandler<ClientState> for EnterCharacterHandler {
        fn handle_click(&self, _: &State<ClientState>, queue: &mut EventQueue<ClientState>) {
            queue.queue(InputEvent::SelectCharacter { slot: self.slot });
            queue.queue(InputEvent::EnterCharacter { slot: self.slot });
        }
    }

    struct CreateCharacterHandler {
        slot: usize,
    }

    impl ClickHandler<ClientState> for CreateCharacterHandler {
        fn handle_click(&self, _: &State<ClientState>, queue: &mut EventQueue<ClientState>) {
            queue.queue(InputEvent::SelectCharacter { slot: self.slot });
            queue.queue(InputEvent::OpenCharacterCreationWindow { slot: self.slot });
        }
    }

    struct CancelSwitch<P> {
        switch_request: P,
    }

    impl<P> ClickHandler<ClientState> for CancelSwitch<P>
    where
        P: Path<ClientState, Option<usize>>,
    {
        fn handle_click(&self, state: &State<ClientState>, _: &mut EventQueue<ClientState>) {
            state.update_value(self.switch_request, None);
        }
    }

    struct RequestSwitch<P> {
        switch_request: P,
        slot: usize,
    }

    impl<P> ClickHandler<ClientState> for RequestSwitch<P>
    where
        P: Path<ClientState, Option<usize>>,
    {
        fn handle_click(&self, state: &State<ClientState>, queue: &mut EventQueue<ClientState>) {
            // We should not be able to get here if there is no switch request, so it's
            // fine to unwrap.
            let origin_slot = state.get(&self.switch_request).unwrap();

            queue.queue(InputEvent::SwitchCharacterSlot {
                origin_slot,
                destination_slot: self.slot,
            });
        }
    }

    pub struct CharacterSlotPreviewHandler<P> {
        select_character: SelectCharacter,
        enter_character: EnterCharacterHandler,
        create_character: CreateCharacterHandler,
        cancel_switch: CancelSwitch<P>,
        request_switch: RequestSwitch<P>,
        base_level_str: PartialEqDisplayStr<i16>,
        job_level_str: PartialEqDisplayStr<i32>,
    }

    impl<P> CharacterSlotPreviewHandler<P>
    where
        P: Path<ClientState, Option<usize>>,
    {
        pub fn new(switch_request: P, slot: usize) -> Self {
            Self {
                select_character: SelectCharacter { slot },
                enter_character: EnterCharacterHandler { slot },
                create_character: CreateCharacterHandler { slot },
                cancel_switch: CancelSwitch { switch_request },
                request_switch: RequestSwitch { switch_request, slot },
                base_level_str: PartialEqDisplayStr::new(),
                job_level_str: PartialEqDisplayStr::new(),
            }
        }
    }
}

struct FixedHeightViewport<E> {
    height: f32,
    element: E,
}

impl<E> FixedHeightViewport<E> {
    fn new(height: f32, element: E) -> Self {
        Self { height, element }
    }
}

impl<E> Element<ClientState> for FixedHeightViewport<E>
where
    E: Element<ClientState>,
{
    type LayoutInfo = E::LayoutInfo;

    fn create_layout_info(
        &mut self,
        state: &State<ClientState>,
        mut store: ElementStoreMut,
        resolvers: &mut dyn Resolvers<ClientState>,
    ) -> Self::LayoutInfo {
        with_single_resolver(resolvers, |resolver| {
            let area = resolver.with_height(self.height);
            let mut child_resolver = Resolver::new(area, 0.0, resolver.get_text_layouter());

            self.element.create_layout_info(state, store.child_store(0), &mut child_resolver)
        })
    }

    fn lay_out<'a>(
        &'a self,
        state: &'a State<ClientState>,
        store: ElementStore<'a>,
        layout_info: &'a Self::LayoutInfo,
        layout: &mut WindowLayout<'a, ClientState>,
    ) {
        self.element.lay_out(state, store.child_store(0), layout_info, layout);
    }
}

fn selected_character_text<C, S, F>(character_slots: C, selected_slot: S, display: F) -> impl Selector<ClientState, String>
where
    C: Path<ClientState, CharacterSlots> + Copy + 'static,
    S: Path<ClientState, Option<usize>> + Copy + 'static,
    F: Fn(&CharacterInformation) -> String + 'static,
{
    use korangar_interface::prelude::ComputedSelector;

    ComputedSelector::new_default(move |state: &ClientState| {
        let selected_slot = *selected_slot.follow_safe(state);

        selected_slot
            .and_then(|slot| character_slots.follow_safe(state).get_character(slot))
            .map(&display)
            .unwrap_or_else(|| "—".to_owned())
    })
}

pub struct CharacterSelectionWindow<C, M, S> {
    character_slots: C,
    switch_request: M,
    selected_slot: S,
    job_names: Arc<HashMap<JobId, String>>,
}

impl<C, M, S> CharacterSelectionWindow<C, M, S> {
    pub fn new(characters: C, switch_request: M, selected_slot: S, job_names: HashMap<JobId, String>) -> Self {
        Self {
            character_slots: characters,
            switch_request,
            selected_slot,
            job_names: Arc::new(job_names),
        }
    }
}

impl<C, M, S> CustomWindow<ClientState> for CharacterSelectionWindow<C, M, S>
where
    C: Path<ClientState, CharacterSlots> + Copy + 'static,
    M: Path<ClientState, Option<usize>> + Copy + 'static,
    S: Path<ClientState, Option<usize>> + Copy + 'static,
{
    fn window_class() -> Option<WindowClass> {
        Some(WindowClass::CharacterSelection)
    }

    fn to_window<'a>(self) -> impl Window<ClientState> + 'a {
        use korangar_interface::prelude::*;

        type RowLayoutInfo = (BaseLayoutInfo, BaseLayoutInfo, BaseLayoutInfo);

        struct CharacterWrapper<C, M, S> {
            character_slots: C,
            switch_request: M,
            selected_slot: S,
            job_names: Arc<HashMap<JobId, String>>,
            item_boxes: Vec<Box<dyn Element<ClientState, LayoutInfo = RowLayoutInfo>>>,
        }

        impl<C, M, S> CharacterWrapper<C, M, S>
        where
            C: Path<ClientState, CharacterSlots> + Copy,
            M: Path<ClientState, Option<usize>> + Copy,
            S: Path<ClientState, Option<usize>> + Copy,
        {
            fn new(character_slots: C, switch_request: M, selected_slot: S, job_names: Arc<HashMap<JobId, String>>) -> Self {
                Self {
                    character_slots,
                    switch_request,
                    selected_slot,
                    job_names,
                    item_boxes: Vec::new(),
                }
            }

            fn correct_element_size(&mut self, state: &State<ClientState>) {
                let character_slots = state.get(&self.character_slots);
                let slot_count = character_slots.get_slot_count();

                let row_count = slot_count.div_ceil(3);

                if self.item_boxes.len() != row_count {
                    self.item_boxes.clear();

                    for row in 0..row_count {
                        let slot = row * 3;
                        let path = self.character_slots;
                        let selected_slot = self.selected_slot;
                        let job_names = self.job_names.clone();

                        self.item_boxes.push(Box::new(split! {
                            gaps: 8.0,
                            children: (
                            CharacterSlotPreview::new(
                                CharacterSlotPaths {
                                    information: path.in_slot(slot),
                                    animation: path.preview_in_slot(slot),
                                },
                                self.switch_request,
                                selected_slot,
                                job_names.clone(),
                                SlotDisplay {
                                    index: slot,
                                    is_visible: slot < slot_count,
                                },
                                CharacterSlotPreviewHandler::new(self.switch_request, slot),
                                OverlayHandler::new(slot, self.switch_request, path.in_slot(slot)),
                            ),
                            CharacterSlotPreview::new(
                                CharacterSlotPaths {
                                    information: path.in_slot(slot + 1),
                                    animation: path.preview_in_slot(slot + 1),
                                },
                                self.switch_request,
                                selected_slot,
                                job_names.clone(),
                                SlotDisplay {
                                    index: slot + 1,
                                    is_visible: slot + 1 < slot_count,
                                },
                                CharacterSlotPreviewHandler::new(self.switch_request, slot + 1),
                                OverlayHandler::new(slot + 1, self.switch_request, path.in_slot(slot + 1)),
                            ),
                            CharacterSlotPreview::new(
                                CharacterSlotPaths {
                                    information: path.in_slot(slot + 2),
                                    animation: path.preview_in_slot(slot + 2),
                                },
                                self.switch_request,
                                selected_slot,
                                job_names,
                                SlotDisplay {
                                    index: slot + 2,
                                    is_visible: slot + 2 < slot_count,
                                },
                                CharacterSlotPreviewHandler::new(self.switch_request, slot + 2),
                                OverlayHandler::new(slot + 2, self.switch_request, path.in_slot(slot + 2)),
                            ),
                            )
                        }));
                    }
                }
            }
        }

        impl<C, M, S> Element<ClientState> for CharacterWrapper<C, M, S>
        where
            C: Path<ClientState, CharacterSlots> + Copy,
            M: Path<ClientState, Option<usize>> + Copy,
            S: Path<ClientState, Option<usize>> + Copy,
        {
            type LayoutInfo = Vec<RowLayoutInfo>;

            fn create_layout_info(
                &mut self,
                state: &State<ClientState>,
                mut store: ElementStoreMut,
                resolvers: &mut dyn Resolvers<ClientState>,
            ) -> Self::LayoutInfo {
                with_single_resolver(resolvers, |resolver| {
                    self.correct_element_size(state);
                    let (_area, layout_info) = resolver.with_derived(10.0, 0.0, |resolver| {
                        self.item_boxes
                            .iter_mut()
                            .enumerate()
                            .map(|(index, item_box)| item_box.create_layout_info(state, store.child_store(index as u64), resolver))
                            .collect()
                    });

                    layout_info
                })
            }

            fn lay_out<'a>(
                &'a self,
                state: &'a State<ClientState>,
                store: ElementStore<'a>,
                layout_info: &'a Self::LayoutInfo,
                layout: &mut WindowLayout<'a, ClientState>,
            ) {
                layout.with_layer(|layout| {
                    for (index, item_box) in self.item_boxes.iter().enumerate() {
                        item_box.lay_out(state, store.child_store(index as u64), &layout_info[index], layout);
                    }
                });
            }
        }

        let character_name = selected_character_text(self.character_slots, self.selected_slot, |character| character.name.clone());
        let job_names = self.job_names.clone();
        let job_name = selected_character_text(self.character_slots, self.selected_slot, move |character| {
            job_names
                .get(&character.job_id)
                .cloned()
                .unwrap_or_else(|| format!("Job {}", character.job_id.0))
        });
        let base_level = selected_character_text(self.character_slots, self.selected_slot, |character| {
            character.base_level.to_string()
        });
        let job_level = selected_character_text(self.character_slots, self.selected_slot, |character| {
            character.job_level.to_string()
        });
        let map_name = selected_character_text(self.character_slots, self.selected_slot, |character| {
            character.map_name.strip_suffix(".gat").unwrap_or(&character.map_name).to_owned()
        });
        let strength = selected_character_text(self.character_slots, self.selected_slot, |character| {
            character.strength.to_string()
        });
        let agility = selected_character_text(self.character_slots, self.selected_slot, |character| {
            character.agility.to_string()
        });
        let vitality = selected_character_text(self.character_slots, self.selected_slot, |character| {
            character.vitality.to_string()
        });
        let intelligence = selected_character_text(self.character_slots, self.selected_slot, |character| {
            character.intelligence.to_string()
        });
        let dexterity = selected_character_text(self.character_slots, self.selected_slot, |character| {
            character.dexterity.to_string()
        });
        let luck = selected_character_text(self.character_slots, self.selected_slot, |character| character.luck.to_string());
        let maximum_health_points = selected_character_text(self.character_slots, self.selected_slot, |character| {
            character.maximum_health_points.to_string()
        });
        let maximum_spell_points = selected_character_text(self.character_slots, self.selected_slot, |character| {
            character.maximum_spell_points.to_string()
        });
        let zeny = selected_character_text(self.character_slots, self.selected_slot, |character| {
            character.money.to_string()
        });
        let empty_slot_hint = ComputedSelector::new_default({
            let character_slots = self.character_slots;
            let selected_slot = self.selected_slot;
            let hint_text = client_state().localization().character_selection_hint_text();
            move |state: &ClientState| {
                let selected = *selected_slot.follow_safe(state);
                let is_empty = selected
                    .and_then(|slot| character_slots.follow_safe(state).get_character(slot))
                    .is_none();

                if is_empty {
                    hint_text.follow_safe(state).clone()
                } else {
                    String::new()
                }
            }
        });

        let primary_action_disabled = ComputedSelector::new_default({
            let character_slots = self.character_slots;
            let selected_slot = self.selected_slot;
            move |state: &ClientState| {
                selected_slot
                    .follow_safe(state)
                    .is_none_or(|slot| slot >= character_slots.follow_safe(state).get_slot_count())
            }
        });
        let primary_action_text = ComputedSelector::new_default({
            let character_slots = self.character_slots;
            let selected_slot = self.selected_slot;
            let join_text = client_state().localization().join_game_button_text();
            let create_text = client_state().localization().create_character_button_text();
            move |state: &ClientState| {
                let selected = *selected_slot.follow_safe(state);
                let is_occupied = selected
                    .and_then(|slot| character_slots.follow_safe(state).get_character(slot))
                    .is_some();

                match is_occupied {
                    true => join_text.follow_safe(state).clone(),
                    false => create_text.follow_safe(state).clone(),
                }
            }
        });

        let primary_action = {
            let character_slots = self.character_slots;
            let selected_slot = self.selected_slot;
            move |state: &State<ClientState>, queue: &mut EventQueue<ClientState>| {
                if let Some(slot) = *state.get(&selected_slot) {
                    let slots = state.get(&character_slots);

                    if slot < slots.get_slot_count() {
                        match slots.get_character(slot).is_some() {
                            true => queue.queue(InputEvent::EnterCharacter { slot }),
                            false => queue.queue(InputEvent::OpenCharacterCreationWindow { slot }),
                        }
                    }
                }
            }
        };

        macro_rules! detail_row {
            ($label:expr, $value:expr) => {
                split! {
                    children: (
                        text! {
                            text: $label,
                            overflow_behavior: OverflowBehavior::Shrink,
                        },
                        text! {
                            text: $value,
                            color: Color::rgb_u8(255, 195, 80),
                            horizontal_alignment: HorizontalAlignment::Right { offset: 0.0, border: 3.0 },
                            overflow_behavior: OverflowBehavior::Shrink,
                        },
                    ),
                }
            };
        }

        window! {
            title: client_state().localization().character_selection_window_title(),
            class: Self::window_class(),
            theme: InterfaceThemeType::Menu,
            minimum_width: 1100.0,
            maximum_width: 1400.0,
            minimum_height: 600.0,
            maximum_height: 720.0,
            elements: (
                split! {
                    gaps: 16.0,
                    children: (
                        FixedHeightViewport::new(
                            480.0,
                            scroll_view! {
                                children: CharacterWrapper::new(
                                    self.character_slots,
                                    self.switch_request,
                                    self.selected_slot,
                                    self.job_names,
                                ),
                            },
                        ),
                        fragment! {
                            gaps: 4.0,
                            children: (
                                text! {
                                    text: character_name,
                                    color: Color::rgb_u8(255, 195, 80),
                                    overflow_behavior: OverflowBehavior::Shrink,
                                },
                                detail_row!(client_state().localization().job_text(), job_name),
                                detail_row!(client_state().localization().base_level_text(), base_level),
                                detail_row!(client_state().localization().job_level_text(), job_level),
                                detail_row!(client_state().localization().map_text(), map_name),
                                detail_row!(client_state().localization().strength_text(), strength),
                                detail_row!(client_state().localization().agility_text(), agility),
                                detail_row!(client_state().localization().vitality_text(), vitality),
                                detail_row!(client_state().localization().intelligence_text(), intelligence),
                                detail_row!(client_state().localization().dexterity_text(), dexterity),
                                detail_row!(client_state().localization().luck_text(), luck),
                                detail_row!(client_state().localization().hp_text(), maximum_health_points),
                                detail_row!(client_state().localization().sp_text(), maximum_spell_points),
                                detail_row!(client_state().localization().zeny_text(), zeny),
                                text! {
                                    text: empty_slot_hint,
                                    overflow_behavior: OverflowBehavior::LineBreak,
                                },
                            ),
                        },
                    ),
                },
                split! {
                    gaps: 8.0,
                    children: (
                        button! {
                            text: client_state().localization().cancel_button_text(),
                            event: InputEvent::LogOutCharacter,
                        },
                        button! {
                            text: primary_action_text,
                            disabled: primary_action_disabled,
                            event: primary_action,
                        },
                    ),
                },
            ),
        }
    }
}
