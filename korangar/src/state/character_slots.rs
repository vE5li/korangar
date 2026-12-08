use std::sync::Arc;

use korangar_interface::element::StateElement;
use ragnarok_packets::{CharacterId, CharacterInformation};
use rust_state::{Path, PathExt, RustState, Selector};

use crate::state::ClientState;
use crate::world::AnimationData;

#[derive(Default, RustState, StateElement)]
pub struct CharacterSlots {
    slots: Vec<Option<CharacterInformation>>,
    #[hidden_element]
    preview_animations: Vec<Option<Arc<AnimationData>>>,
}

impl CharacterSlots {
    pub fn set_slot_count(&mut self, slot_count: usize) {
        self.slots.resize(slot_count, None);
        self.preview_animations.resize(slot_count, None);
    }

    pub fn get_slot_count(&self) -> usize {
        self.slots.len()
    }

    pub fn get_character(&self, slot: usize) -> Option<&CharacterInformation> {
        self.slots.get(slot).and_then(Option::as_ref)
    }

    pub fn first_occupied_slot(&self) -> Option<usize> {
        self.slots.iter().position(Option::is_some)
    }

    pub fn get_preview_animation(&self, slot: usize) -> Option<&AnimationData> {
        self.preview_animations.get(slot).and_then(Option::as_deref)
    }

    pub fn set_preview_animation(&mut self, character_id: CharacterId, animation_data: Arc<AnimationData>) {
        let Some(slot) = self.slots.iter().position(|slot| {
            slot.as_ref()
                .is_some_and(|character_information| character_information.character_id == character_id)
        }) else {
            return;
        };

        if let Some(preview_animation) = self.preview_animations.get_mut(slot) {
            *preview_animation = Some(animation_data);
        }
    }

    pub fn clear_preview_animations(&mut self) {
        self.preview_animations.iter_mut().for_each(|preview| *preview = None);
    }

    pub fn add_character(&mut self, character_information: CharacterInformation) {
        let Some(slot) = self.slots.get_mut(character_information.character_number as usize) else {
            panic!("attempted to add character to a slot that doesn't exist");
        };

        assert!(slot.is_none(), "attempted to add a character to an occupied slot");

        *slot = Some(character_information);
    }

    pub fn remove_with_id(&mut self, character_id: CharacterId) {
        self.slots
            .iter_mut()
            .zip(self.preview_animations.iter_mut())
            .for_each(|(slot, preview)| {
                if slot
                    .as_ref()
                    .is_some_and(|character_information| character_information.character_id == character_id)
                {
                    *slot = None;
                    *preview = None;
                }
            })
    }

    pub fn with_id(&self, character_id: CharacterId) -> Option<&CharacterInformation> {
        self.slots
            .iter()
            .find(|slot| {
                slot.as_ref()
                    .is_some_and(|character_information| character_information.character_id == character_id)
            })
            .and_then(|slot| slot.as_ref())
    }

    pub fn set_characters(&mut self, characters: Vec<CharacterInformation>) {
        // Clear the character list.
        self.slots.iter_mut().for_each(|slot| *slot = None);
        self.preview_animations.iter_mut().for_each(|preview| *preview = None);

        characters
            .into_iter()
            .for_each(|character_information| self.add_character(character_information));
    }
}

#[derive(Clone, Copy)]
struct SlotPath<P>
where
    P: Copy,
{
    path: P,
    slot: usize,
}

impl<P> Path<ClientState, CharacterInformation, false> for SlotPath<P>
where
    P: Path<ClientState, CharacterSlots>,
{
    fn follow<'a>(&self, state: &'a ClientState) -> Option<&'a CharacterInformation> {
        self.path.follow_safe(state).slots.get(self.slot).and_then(|slot| slot.as_ref())
    }

    fn follow_mut<'a>(&self, state: &'a mut ClientState) -> Option<&'a mut CharacterInformation> {
        self.path
            .follow_mut_safe(state)
            .slots
            .get_mut(self.slot)
            .and_then(|slot| slot.as_mut())
    }
}

impl<P> Selector<ClientState, CharacterInformation, false> for SlotPath<P>
where
    P: Path<ClientState, CharacterSlots>,
{
    fn select<'a>(&'a self, state: &'a ClientState) -> Option<&'a CharacterInformation> {
        self.follow(state)
    }
}

#[derive(Clone, Copy)]
struct PreviewPath<P>
where
    P: Copy,
{
    path: P,
    slot: usize,
}

impl<P> Path<ClientState, AnimationData, false> for PreviewPath<P>
where
    P: Path<ClientState, CharacterSlots>,
{
    fn follow<'a>(&self, state: &'a ClientState) -> Option<&'a AnimationData> {
        self.path.follow_safe(state).get_preview_animation(self.slot)
    }

    fn follow_mut<'a>(&self, state: &'a mut ClientState) -> Option<&'a mut AnimationData> {
        self.path
            .follow_mut_safe(state)
            .preview_animations
            .get_mut(self.slot)
            .and_then(Option::as_mut)
            .map(Arc::make_mut)
    }
}

impl<P> Selector<ClientState, AnimationData, false> for PreviewPath<P>
where
    P: Path<ClientState, CharacterSlots>,
{
    fn select<'a>(&'a self, state: &'a ClientState) -> Option<&'a AnimationData> {
        self.follow(state)
    }
}

pub trait CharacterSlotsExt {
    fn in_slot(self, slot: usize) -> impl Path<ClientState, CharacterInformation, false>;
    fn preview_in_slot(self, slot: usize) -> impl Path<ClientState, AnimationData, false>;
}

impl<P> CharacterSlotsExt for P
where
    P: Path<ClientState, CharacterSlots>,
{
    fn in_slot(self, slot: usize) -> impl Path<ClientState, CharacterInformation, false> {
        SlotPath { path: self, slot }
    }

    fn preview_in_slot(self, slot: usize) -> impl Path<ClientState, AnimationData, false> {
        PreviewPath { path: self, slot }
    }
}
