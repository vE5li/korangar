//! Packet version 2018-05-30.
//!
//! This version reuses the 2022 handlers for common server responses, supplies
//! the older character-list format, and consumes legacy inventory packets.
//! Outgoing client packets with changed IDs are selected in `NetworkingSystem`.

use ragnarok_packets::handler::{DuplicateHandlerError, PacketCallback, PacketHandler};
use ragnarok_packets::*;

use super::version_20220406;
use crate::event::NetworkEventList;
use crate::{HotkeyState, NetworkEvent};

pub fn register_login_server_packets<Callback>(
    packet_handler: &mut PacketHandler<NetworkEventList, Callback>,
) -> Result<(), DuplicateHandlerError>
where
    Callback: PacketCallback,
{
    version_20220406::register_login_server_packets(packet_handler)
}

pub fn register_character_server_packets<Callback>(
    packet_handler: &mut PacketHandler<NetworkEventList, Callback>,
) -> Result<(), DuplicateHandlerError>
where
    Callback: PacketCallback,
{
    version_20220406::register_character_server_packets_20180530(packet_handler)
}

pub fn register_map_server_packets<Callback>(
    packet_handler: &mut PacketHandler<NetworkEventList, Callback>,
) -> Result<(), DuplicateHandlerError>
where
    Callback: PacketCallback,
{
    version_20220406::register_map_server_packets_20180530(packet_handler)?;

    packet_handler.register(|packet: UpdateHotkeysPacket20180530| NetworkEvent::SetHotkeyData {
        tab: HotbarTab(0),
        hotkeys: packet
            .hotkeys
            .into_iter()
            .map(|hotkey_data| match hotkey_data == HotkeyData::UNBOUND {
                true => HotkeyState::Unbound,
                false => HotkeyState::Bound(hotkey_data),
            })
            .collect(),
    })?;

    // These packet IDs carry the legacy inventory data. The current client
    // does not expose it yet, but they must be consumed to keep parsing later
    // map packets.
    packet_handler.register_noop::<ItemPickupNotification20180530>()?;
    packet_handler.register_noop::<ItemPickupNotification20180530V6>()?;
    packet_handler.register_noop::<RegularItemListPacket20180530>()?;
    packet_handler.register_noop::<EquippableItemListPacket20180530>()?;
    packet_handler.register_noop::<EquippableInventoryListPacket20180530V6>()?;

    Ok(())
}
