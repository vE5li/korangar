#![cfg_attr(feature = "interface", feature(impl_trait_in_assoc_type))]
#![cfg_attr(feature = "interface", feature(negative_impls))]

mod entity;
mod event;
mod hotkey;
mod items;
mod message;
mod packet_versions;
mod server;

use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use event::{
    CharacterServerDisconnectedEvent, DisconnectedEvent, LoginServerDisconnectedEvent, MapServerDisconnectedEvent, NetworkEventList,
};
use ragnarok_bytes::encoding::UTF_8;
use ragnarok_bytes::{ByteReader, ByteWriter, FromBytes};
use ragnarok_packets::handler::{DuplicateHandlerError, HandlerResult, NoPacketCallback, PacketCallback, PacketHandler};
use ragnarok_packets::*;
use server::{ServerConnectCommand, ServerConnection};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::mpsc::error::TryRecvError;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};
use tokio::task::JoinHandle;

pub use self::entity::EntityData;
pub use self::event::{DisconnectReason, NetworkEvent};
pub use self::hotkey::HotkeyState;
pub use self::items::{InventoryItem, InventoryItemDetails, ItemQuantity, NoMetadata, SellItem, ShopItem};
pub use self::message::{MessageChannel, MessageColor};
pub use self::packet_versions::SupportedPacketVersion;
pub use self::server::{
    CharacterServerLoginData, LoginServerLoginData, NotConnectedError, UnifiedCharacterSelectionFailedReason, UnifiedLoginFailedReason,
};
use crate::server::NetworkTaskError;

/// Buffer for networking events. This struct exists to reduce heap allocations
/// and is purely an optimization.
pub struct NetworkEventBuffer(Vec<NetworkEvent>);

impl NetworkEventBuffer {
    pub fn drain(&mut self) -> std::vec::Drain<'_, NetworkEvent> {
        self.0.drain(..)
    }
}

/// Simple time synchronization using the Cristian's algorithm.
struct TimeSynchronization {
    request_send: Instant,
    request_received: Instant,
    client_tick: f64,
}

impl TimeSynchronization {
    pub fn new() -> Self {
        let now = Instant::now();
        Self {
            request_send: now,
            request_received: now,
            client_tick: 100.0,
        }
    }

    /// Returns the client tick that must be used when sending the time
    /// synchronization request immediately after calling this function.
    fn request_client_tick(&mut self) -> u32 {
        let request_send = Instant::now();
        let elapsed = request_send.duration_since(self.request_received).as_secs_f64();
        (self.client_tick + (elapsed * 1000.0)) as u32
    }

    /// Returns the estimated client tick using the Cristian's algorithm.
    fn estimated_client_tick(&mut self, server_tick: u32, request_received: Instant) -> u32 {
        self.request_received = request_received;
        let round_trip_time = self.request_received.duration_since(self.request_send).as_secs_f64();
        let tick_adjustment = (round_trip_time / 2.0) * 1000.0;
        self.client_tick = f64::from(server_tick) + tick_adjustment;
        self.client_tick as u32
    }
}

pub struct NetworkingSystem<Callback> {
    command_sender: UnboundedSender<ServerConnectCommand>,
    time_synchronization: Arc<Mutex<TimeSynchronization>>,
    login_server_connection: ServerConnection,
    character_server_connection: ServerConnection,
    map_server_connection: ServerConnection,
    packet_callback: Callback,
}

impl NetworkingSystem<NoPacketCallback> {
    pub fn spawn() -> (Self, NetworkEventBuffer) {
        let (command_sender, time_synchronization) = Self::spawn_networking_thread(NoPacketCallback);
        Self::inner_new(command_sender, time_synchronization, NoPacketCallback)
    }
}

impl<Callback> NetworkingSystem<Callback>
where
    Callback: PacketCallback + Send,
{
    fn inner_new(
        command_sender: UnboundedSender<ServerConnectCommand>,
        time_synchronization: Arc<Mutex<TimeSynchronization>>,
        packet_callback: Callback,
    ) -> (Self, NetworkEventBuffer) {
        let networking_system = Self {
            command_sender,
            time_synchronization,
            login_server_connection: ServerConnection::Disconnected,
            character_server_connection: ServerConnection::Disconnected,
            map_server_connection: ServerConnection::Disconnected,
            packet_callback,
        };
        let event_buffer = NetworkEventBuffer(Vec::new());

        (networking_system, event_buffer)
    }

    pub fn spawn_with_callback(packet_callback: Callback) -> (Self, NetworkEventBuffer) {
        let (command_sender, time_synchronization) = Self::spawn_networking_thread(packet_callback.clone());
        Self::inner_new(command_sender, time_synchronization, packet_callback)
    }

    fn spawn_networking_thread(packet_callback: Callback) -> (UnboundedSender<ServerConnectCommand>, Arc<Mutex<TimeSynchronization>>) {
        let (command_sender, mut command_receiver) = tokio::sync::mpsc::unbounded_channel::<ServerConnectCommand>();
        let time_synchronization = Arc::new(Mutex::new(TimeSynchronization::new()));
        let thread_time_synchronization = Arc::clone(&time_synchronization);

        std::thread::spawn(move || {
            let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();

            let _guard = runtime.enter();
            let local_set = tokio::task::LocalSet::new();

            let mut login_server_task_handle: Option<JoinHandle<Result<(), NetworkTaskError>>> = None;
            let mut character_server_task_handle: Option<JoinHandle<Result<(), NetworkTaskError>>> = None;
            let mut map_server_task_handle: Option<JoinHandle<Result<(), NetworkTaskError>>> = None;

            local_set.block_on(&runtime, async {
                while let Some(command) = command_receiver.recv().await {
                    match command {
                        ServerConnectCommand::Login {
                            address,
                            action_receiver,
                            event_sender,
                            packet_version,
                        } => {
                            if let Some(handle) = login_server_task_handle.take() {
                                // TODO: Maybe add a timeout here? Maybe handle Result?
                                let _ = handle.await.unwrap();
                            }

                            let packet_handler = Self::create_login_server_packet_handler(packet_callback.clone(), packet_version).unwrap();
                            let handle = local_set.spawn_local(Self::handle_server_connection(
                                address,
                                "login server",
                                action_receiver,
                                event_sender,
                                packet_handler,
                                |_| LoginServerKeepalivePacket::new(),
                                Duration::from_secs(58),
                                false,
                                thread_time_synchronization.clone(),
                            ));

                            login_server_task_handle = Some(handle);
                        }
                        ServerConnectCommand::Character {
                            address,
                            action_receiver,
                            event_sender,
                            packet_version,
                        } => {
                            if let Some(handle) = character_server_task_handle.take() {
                                // TODO: Maybe add a timeout here? Maybe handle Result?
                                let _ = handle.await.unwrap();
                            }

                            let packet_handler =
                                Self::create_character_server_packet_handler(packet_callback.clone(), packet_version).unwrap();
                            let handle = local_set.spawn_local(Self::handle_server_connection(
                                address,
                                "character server",
                                action_receiver,
                                event_sender,
                                packet_handler,
                                |_| CharacterServerKeepalivePacket::new(),
                                Duration::from_secs(10),
                                true,
                                thread_time_synchronization.clone(),
                            ));

                            character_server_task_handle = Some(handle);
                        }
                        ServerConnectCommand::Map {
                            address,
                            action_receiver,
                            event_sender,
                            packet_version,
                        } => {
                            if let Some(handle) = map_server_task_handle.take() {
                                // TODO: Maybe add a timeout here? Maybe handle Result?
                                let _ = handle.await.unwrap();
                            }

                            let packet_handler = Self::create_map_server_packet_handler(packet_callback.clone(), packet_version).unwrap();
                            let handle = local_set.spawn_local(Self::handle_server_connection(
                                address,
                                "map server",
                                action_receiver,
                                event_sender,
                                packet_handler,
                                |time_synchronization| match time_synchronization.lock() {
                                    Ok(mut time_synchronization) => {
                                        let client_tick = time_synchronization.request_client_tick();
                                        RequestServerTickPacket::new(ClientTick(client_tick))
                                    }
                                    Err(_) => RequestServerTickPacket::new(ClientTick(100)),
                                },
                                Duration::from_secs(10),
                                false,
                                thread_time_synchronization.clone(),
                            ));

                            map_server_task_handle = Some(handle);
                        }
                    }
                }
            });
        });

        (command_sender, time_synchronization)
    }

    fn handle_connection<Event>(connection: &mut ServerConnection, event_buffer: &mut NetworkEventBuffer)
    where
        Event: DisconnectedEvent,
    {
        match connection.take() {
            ServerConnection::Connected {
                action_sender,
                mut event_receiver,
                packet_version,
            } => loop {
                match event_receiver.try_recv() {
                    Ok(login_event) => {
                        event_buffer.0.push(login_event);
                    }
                    Err(TryRecvError::Empty) => {
                        *connection = ServerConnection::Connected {
                            action_sender,
                            event_receiver,
                            packet_version,
                        };
                        break;
                    }
                    Err(..) => {
                        event_buffer.0.push(Event::create_event(DisconnectReason::ConnectionError));
                        *connection = ServerConnection::Disconnected;
                        break;
                    }
                }
            },
            ServerConnection::ClosingManually => {
                event_buffer.0.push(Event::create_event(DisconnectReason::ClosedByClient));
                *connection = ServerConnection::Disconnected;
            }
            _ => (),
        };
    }

    pub fn get_events(&mut self, events: &mut NetworkEventBuffer) {
        Self::handle_connection::<LoginServerDisconnectedEvent>(&mut self.login_server_connection, events);
        Self::handle_connection::<CharacterServerDisconnectedEvent>(&mut self.character_server_connection, events);
        Self::handle_connection::<MapServerDisconnectedEvent>(&mut self.map_server_connection, events);
    }

    #[allow(clippy::too_many_arguments)]
    async fn handle_server_connection<PingPacket>(
        address: SocketAddr,
        connection_name: &'static str,
        mut action_receiver: UnboundedReceiver<Vec<u8>>,
        event_sender: UnboundedSender<NetworkEvent>,
        mut packet_handler: PacketHandler<NetworkEventList, Callback>,
        ping_factory: impl Fn(&Mutex<TimeSynchronization>) -> PingPacket,
        ping_frequency: Duration,
        // After logging in to the character server, it sends the account id without any packet.
        // Since our packet handler has no way of working with this, we need to add some special
        // logic.
        mut read_account_id: bool,
        time_synchronization: Arc<Mutex<TimeSynchronization>>,
    ) -> Result<(), NetworkTaskError>
    where
        PingPacket: Packet + ClientPacket,
        Callback: PacketCallback,
    {
        let mut stream = TcpStream::connect(address).await.map_err(|_| NetworkTaskError::FailedToConnect)?;
        let mut interval = tokio::time::interval(ping_frequency);
        // A tokio interval fires immediately on the first tick, which would race the
        // ping against the login packet. rAthena's map server requires the first read
        // of a session to contain exactly the login packet, so delay the first ping
        // by one full period.
        interval.reset();
        let mut buffer = [0u8; 8192];
        let mut cut_off_buffer_base = 0;
        let mut events = Vec::new();
        let mut byte_writer = ByteWriter::with_encoding(UTF_8);
        let mut last_packet_header = None;
        // Diagnostic output is opt-in so that normal play doesn't spam the log
        // when the server sends packet types the client doesn't implement.
        let log_unhandled_packets = std::env::var_os("KORANGAR_PACKET_LOG").is_some();

        loop {
            tokio::select! {
                // Send a packet to the server.
                action = action_receiver.recv() => {
                    let Some(action) = action else {
                        // Channel was closed by the main thread.
                        break Ok(());
                    };

                    stream.write_all(&action).await.map_err(|_| NetworkTaskError::ConnectionClosed)?;
                }
                // Receive some packets from the server.
                received_bytes = stream.read(&mut buffer[cut_off_buffer_base..]) => {
                    let Ok(received_bytes) = received_bytes else {
                        // Channel was closed by the main thread.
                        break Err(NetworkTaskError::ConnectionClosed);
                    };

                    if received_bytes == 0 {
                        // Receiving Ok(0) means the stream was closed by the server, most
                        // likely because the client sent an incorrect packet.
                        break Err(NetworkTaskError::ConnectionClosed);
                    }

                    let data = &buffer[..cut_off_buffer_base + received_bytes];
                    let mut byte_reader = ByteReader::without_metadata(data);
                    byte_reader.set_encoding(UTF_8);

                    if read_account_id {
                        // The account id is sent as four raw bytes before the first
                        // packet. Wait until all of them arrived instead of assuming
                        // that the server sends them in a single TCP segment.
                        if byte_reader.remaining_len() < 4 {
                            cut_off_buffer_base += received_bytes;
                            continue;
                        }

                        let account_id = AccountId::from_bytes(&mut byte_reader).unwrap();
                        events.push(NetworkEvent::AccountId { account_id });
                        read_account_id = false;
                    }

                    while !byte_reader.is_empty() {
                        let packet_offset = byte_reader.get_offset();
                        let packet_header = data
                            .get(packet_offset..packet_offset + 2)
                            .map(|bytes| u16::from_le_bytes([bytes[0], bytes[1]]));

                        match packet_handler.process_one(&mut byte_reader) {
                            HandlerResult::Ok(packet_events) => {
                                events.extend(packet_events.0.into_iter());
                                last_packet_header = packet_header;
                            }
                            HandlerResult::PacketCutOff => {
                                let packet_start = byte_reader.get_offset();
                                let packet_end = cut_off_buffer_base + received_bytes;

                                if packet_start == 0 {
                                    // If the packet_start is 0, that means the packet is allegidly bigger than the MTU of a TCP packet.
                                    // We limit the size of a packet to the MTU, to avoid getting stuck on packets that are parsed incorrectly.
                                    // TODO: Call the packet callback?
                                    cut_off_buffer_base = 0;
                                    break;
                                }

                                buffer.copy_within(packet_start..packet_end, 0);
                                cut_off_buffer_base = packet_end - packet_start;

                                break;
                            },
                            // The packet callback can take care of handling these properly.
                            HandlerResult::UnhandledPacket => {
                                if log_unhandled_packets {
                                    let previous_packet = last_packet_header
                                        .map(|header| format!("0x{header:04X}"))
                                        .unwrap_or_else(|| "none".to_owned());

                                    match packet_header {
                                        Some(header) => eprintln!(
                                            "[network:{connection_name}] unhandled packet 0x{header:04X} at offset {packet_offset} ({} bytes buffered; previous packet: {previous_packet})",
                                            data.len(),
                                        ),
                                        None => eprintln!(
                                            "[network:{connection_name}] unhandled packet <cut off> (previous packet: {previous_packet})"
                                        ),
                                    }
                                }

                                cut_off_buffer_base = 0;
                                break
                            },
                            HandlerResult::InternalError(error) => {
                                if log_unhandled_packets {
                                    let previous_packet = last_packet_header
                                        .map(|header| format!("0x{header:04X}"))
                                        .unwrap_or_else(|| "none".to_owned());

                                    match packet_header {
                                        Some(header) => eprintln!(
                                            "[network:{connection_name}] failed to parse packet 0x{header:04X} at offset {packet_offset} ({} bytes buffered; previous packet: {previous_packet}): {error:?}",
                                            data.len(),
                                        ),
                                        None => eprintln!(
                                            "[network:{connection_name}] failed to parse packet <cut off> (previous packet: {previous_packet}): {error:?}"
                                        ),
                                    }
                                }

                                cut_off_buffer_base = 0;
                                break
                            },
                        }
                    }

                    for event in events.drain(..) {
                        if let NetworkEvent::UpdateClientTick {client_tick,received_at} = &event && let Ok(mut time_synchronization) = time_synchronization.lock() {
                            time_synchronization.estimated_client_tick(client_tick.0, *received_at);
                        }

                        event_sender.send(event).map_err(|_| NetworkTaskError::ConnectionClosed)?;
                    }
                }
                // Send a keep-alive packet to the server.
                _ = interval.tick() => {
                    ping_factory(&time_synchronization).packet_to_bytes(&mut byte_writer).unwrap();
                    stream.write_all(byte_writer.as_slice()).await.map_err(|_| NetworkTaskError::ConnectionClosed)?;
                    byte_writer.clear();
                }
            }
        }
    }

    pub fn connect_to_login_server(
        &mut self,
        packet_version: SupportedPacketVersion,
        address: SocketAddr,
        username: impl Into<String>,
        password: impl Into<String>,
    ) {
        if !matches!(self.login_server_connection, ServerConnection::Disconnected) {
            return;
        }

        let (action_sender, action_receiver) = tokio::sync::mpsc::unbounded_channel();
        let (event_sender, event_receiver) = tokio::sync::mpsc::unbounded_channel();

        self.command_sender
            .send(ServerConnectCommand::Login {
                address,
                action_receiver,
                event_sender,
                packet_version,
            })
            .expect("network thread dropped");

        let login_packet = LoginServerLoginPacket::new(username.into(), password.into());

        self.packet_callback.outgoing_packet(&login_packet);

        let mut byte_writer = ByteWriter::with_encoding(UTF_8);
        login_packet.packet_to_bytes(&mut byte_writer).unwrap();
        action_sender
            .send(byte_writer.into_inner())
            .expect("action receiver instantly dropped");

        self.login_server_connection = ServerConnection::Connected {
            action_sender,
            event_receiver,
            packet_version,
        };
    }

    pub fn connect_to_character_server(
        &mut self,
        packet_version: SupportedPacketVersion,
        login_data: &LoginServerLoginData,
        server: CharacterServerInformation,
    ) {
        if !matches!(self.character_server_connection, ServerConnection::Disconnected) {
            return;
        }

        let (action_sender, action_receiver) = tokio::sync::mpsc::unbounded_channel();
        let (event_sender, event_receiver) = tokio::sync::mpsc::unbounded_channel();

        let address = SocketAddr::new(IpAddr::V4(server.server_ip.into()), server.server_port);

        self.command_sender
            .send(ServerConnectCommand::Character {
                address,
                action_receiver,
                event_sender,
                packet_version,
            })
            .expect("network thread dropped");

        let login_packet = CharacterServerLoginPacket::new(
            login_data.account_id,
            login_data.login_id1,
            login_data.login_id2,
            login_data.sex,
        );

        self.packet_callback.outgoing_packet(&login_packet);

        let mut byte_writer = ByteWriter::with_encoding(UTF_8);
        login_packet.packet_to_bytes(&mut byte_writer).unwrap();
        action_sender
            .send(byte_writer.into_inner())
            .expect("action receiver instantly dropped");

        self.character_server_connection = ServerConnection::Connected {
            action_sender,
            event_receiver,
            packet_version,
        };
    }

    pub fn connect_to_map_server(
        &mut self,
        packet_version: SupportedPacketVersion,
        login_server_login_data: &LoginServerLoginData,
        character_server_login_data: CharacterServerLoginData,
    ) {
        if !matches!(self.map_server_connection, ServerConnection::Disconnected) {
            return;
        }

        let (action_sender, action_receiver) = tokio::sync::mpsc::unbounded_channel();
        let (event_sender, event_receiver) = tokio::sync::mpsc::unbounded_channel();

        let address = SocketAddr::new(character_server_login_data.server_ip, character_server_login_data.server_port);

        self.command_sender
            .send(ServerConnectCommand::Map {
                address,
                action_receiver,
                event_sender,
                packet_version,
            })
            .expect("network thread dropped");

        match packet_version {
            SupportedPacketVersion::_20180530 => {
                let login_packet = MapServerLoginPacket20180530::new(
                    login_server_login_data.account_id,
                    character_server_login_data.character_id,
                    login_server_login_data.login_id1,
                    // This default works for the documented rAthena setup.
                    ClientTick(100),
                    login_server_login_data.sex,
                );

                self.packet_callback.outgoing_packet(&login_packet);

                let mut byte_writer = ByteWriter::with_encoding(UTF_8);
                login_packet.packet_to_bytes(&mut byte_writer).unwrap();
                action_sender
                    .send(byte_writer.into_inner())
                    .expect("action receiver instantly dropped");
            }
            SupportedPacketVersion::_20220406 => {
                let login_packet = MapServerLoginPacket::new(
                    login_server_login_data.account_id,
                    character_server_login_data.character_id,
                    login_server_login_data.login_id1,
                    // Always passing 100 seems to work fine for now, but it might cause
                    // issues when connecting to something other than rAthena.
                    ClientTick(100),
                    login_server_login_data.sex,
                );

                self.packet_callback.outgoing_packet(&login_packet);

                let mut byte_writer = ByteWriter::with_encoding(UTF_8);
                login_packet.packet_to_bytes(&mut byte_writer).unwrap();
                action_sender
                    .send(byte_writer.into_inner())
                    .expect("action receiver instantly dropped");
            }
        }

        self.map_server_connection = ServerConnection::Connected {
            action_sender,
            event_receiver,
            packet_version,
        };
    }

    pub fn disconnect_from_login_server(&mut self) {
        self.login_server_connection = ServerConnection::ClosingManually;
    }

    pub fn disconnect_from_character_server(&mut self) {
        self.character_server_connection = ServerConnection::ClosingManually;
    }

    pub fn disconnect_from_map_server(&mut self) {
        self.map_server_connection = ServerConnection::ClosingManually;
    }

    pub fn is_login_server_connected(&self) -> bool {
        matches!(self.login_server_connection, ServerConnection::Connected { .. })
    }

    pub fn is_character_server_connected(&self) -> bool {
        matches!(self.character_server_connection, ServerConnection::Connected { .. })
    }

    pub fn is_map_server_connected(&self) -> bool {
        matches!(self.map_server_connection, ServerConnection::Connected { .. })
    }

    fn character_server_packet_version(&self) -> Result<SupportedPacketVersion, NotConnectedError> {
        match &self.character_server_connection {
            ServerConnection::Connected { packet_version, .. } => Ok(*packet_version),
            _ => Err(NotConnectedError),
        }
    }

    fn map_server_packet_version(&self) -> Result<SupportedPacketVersion, NotConnectedError> {
        match &self.map_server_connection {
            ServerConnection::Connected { packet_version, .. } => Ok(*packet_version),
            _ => Err(NotConnectedError),
        }
    }

    fn send_character_server_packet(&mut self, packet: impl CharacterServerPacket) -> Result<(), NotConnectedError> {
        match &mut self.character_server_connection {
            ServerConnection::Connected { action_sender, .. } => {
                self.packet_callback.outgoing_packet(&packet);

                // FIX: Don't unwrap.
                let mut byte_writer = ByteWriter::with_encoding(UTF_8);
                packet.packet_to_bytes(&mut byte_writer).unwrap();
                action_sender.send(byte_writer.into_inner()).map_err(|_| NotConnectedError)
            }
            _ => Err(NotConnectedError),
        }
    }

    fn send_map_server_packet(&mut self, packet: impl MapServerPacket) -> Result<(), NotConnectedError> {
        match &mut self.map_server_connection {
            ServerConnection::Connected { action_sender, .. } => {
                self.packet_callback.outgoing_packet(&packet);

                // FIX: Don't unwrap.
                let mut byte_writer = ByteWriter::with_encoding(UTF_8);
                packet.packet_to_bytes(&mut byte_writer).unwrap();
                action_sender.send(byte_writer.into_inner()).map_err(|_| NotConnectedError)
            }
            _ => Err(NotConnectedError),
        }
    }

    fn create_login_server_packet_handler(
        packet_callback: Callback,
        packet_version: SupportedPacketVersion,
    ) -> Result<PacketHandler<NetworkEventList, Callback>, DuplicateHandlerError> {
        let mut packet_handler = PacketHandler::<NetworkEventList, Callback>::with_callback(packet_callback);

        match packet_version {
            SupportedPacketVersion::_20180530 => packet_versions::version_20180530::register_login_server_packets(&mut packet_handler)?,
            SupportedPacketVersion::_20220406 => packet_versions::version_20220406::register_login_server_packets(&mut packet_handler)?,
        }

        Ok(packet_handler)
    }

    fn create_character_server_packet_handler(
        packet_callback: Callback,
        packet_version: SupportedPacketVersion,
    ) -> Result<PacketHandler<NetworkEventList, Callback>, DuplicateHandlerError> {
        let mut packet_handler = PacketHandler::<NetworkEventList, Callback>::with_callback(packet_callback);

        match packet_version {
            SupportedPacketVersion::_20180530 => packet_versions::version_20180530::register_character_server_packets(&mut packet_handler)?,
            SupportedPacketVersion::_20220406 => packet_versions::version_20220406::register_character_server_packets(&mut packet_handler)?,
        }

        Ok(packet_handler)
    }

    fn create_map_server_packet_handler(
        packet_callback: Callback,
        packet_version: SupportedPacketVersion,
    ) -> Result<PacketHandler<NetworkEventList, Callback>, DuplicateHandlerError> {
        let mut packet_handler = PacketHandler::<NetworkEventList, Callback>::with_callback(packet_callback);

        match packet_version {
            SupportedPacketVersion::_20180530 => packet_versions::version_20180530::register_map_server_packets(&mut packet_handler)?,
            SupportedPacketVersion::_20220406 => packet_versions::version_20220406::register_map_server_packets(&mut packet_handler)?,
        }

        Ok(packet_handler)
    }

    pub fn request_character_list(&mut self) -> Result<(), NotConnectedError> {
        match self.character_server_packet_version()? {
            SupportedPacketVersion::_20180530 => Ok(()),
            SupportedPacketVersion::_20220406 => self.send_character_server_packet(RequestCharacterListPacket::default()),
        }
    }

    pub fn select_character(&mut self, character_slot: usize) -> Result<(), NotConnectedError> {
        match self.character_server_packet_version()? {
            SupportedPacketVersion::_20180530 | SupportedPacketVersion::_20220406 => {
                self.send_character_server_packet(SelectCharacterPacket::new(character_slot as u8))
            }
        }
    }

    pub fn create_character(&mut self, slot: usize, name: String) -> Result<(), NotConnectedError> {
        let hair_color = 0;
        let hair_style = 0;
        let start_job_id = JobId(0);
        let sex = Sex::Male;

        match self.character_server_packet_version()? {
            SupportedPacketVersion::_20180530 | SupportedPacketVersion::_20220406 => self.send_character_server_packet(
                CreateCharacterPacket::new(name, slot as u8, hair_color, hair_style, start_job_id, sex),
            ),
        }
    }

    pub fn delete_character(&mut self, character_id: CharacterId) -> Result<(), NotConnectedError> {
        let email = "a@a.com".to_string();

        match self.character_server_packet_version()? {
            SupportedPacketVersion::_20180530 | SupportedPacketVersion::_20220406 => {
                self.send_character_server_packet(DeleteCharacterPacket::new(character_id, email))
            }
        }
    }

    pub fn switch_character_slot(&mut self, origin_slot: usize, destination_slot: usize) -> Result<(), NotConnectedError> {
        match self.character_server_packet_version()? {
            SupportedPacketVersion::_20180530 | SupportedPacketVersion::_20220406 => {
                self.send_character_server_packet(SwitchCharacterSlotPacket::new(origin_slot as u16, destination_slot as u16))
            }
        }
    }

    pub fn map_loaded(&mut self) -> Result<(), NotConnectedError> {
        match self.map_server_packet_version()? {
            SupportedPacketVersion::_20180530 | SupportedPacketVersion::_20220406 => {
                self.send_map_server_packet(MapLoadedPacket::default())
            }
        }
    }

    pub fn request_client_tick(&mut self) -> Result<(), NotConnectedError> {
        let client_tick = self
            .time_synchronization
            .lock()
            .map(|time_synchronization| time_synchronization.client_tick as u32)
            .unwrap_or(100);

        match self.map_server_packet_version()? {
            SupportedPacketVersion::_20180530 => self.send_map_server_packet(RequestServerTickPacket20180530::new(ClientTick(client_tick))),
            SupportedPacketVersion::_20220406 => self.send_map_server_packet(RequestServerTickPacket::new(ClientTick(client_tick))),
        }
    }

    pub fn respawn(&mut self) -> Result<(), NotConnectedError> {
        match self.map_server_packet_version()? {
            SupportedPacketVersion::_20180530 | SupportedPacketVersion::_20220406 => {
                self.send_map_server_packet(RestartPacket::new(RestartType::Respawn))
            }
        }
    }

    pub fn log_out(&mut self) -> Result<(), NotConnectedError> {
        match self.map_server_packet_version()? {
            SupportedPacketVersion::_20180530 | SupportedPacketVersion::_20220406 => {
                self.send_map_server_packet(RestartPacket::new(RestartType::Disconnect))
            }
        }
    }

    pub fn player_move(&mut self, position: WorldPosition) -> Result<(), NotConnectedError> {
        match self.map_server_packet_version()? {
            SupportedPacketVersion::_20180530 | SupportedPacketVersion::_20220406 => {
                self.send_map_server_packet(RequestPlayerMovePacket::new(position))
            }
        }
    }

    pub fn warp_to_map(&mut self, map_name: String, position: TilePosition) -> Result<(), NotConnectedError> {
        match self.map_server_packet_version()? {
            SupportedPacketVersion::_20180530 | SupportedPacketVersion::_20220406 => {
                self.send_map_server_packet(RequestWarpToMapPacket::new(map_name, position))
            }
        }
    }

    pub fn entity_details(&mut self, entity_id: EntityId) -> Result<(), NotConnectedError> {
        match self.map_server_packet_version()? {
            SupportedPacketVersion::_20180530 => self.send_map_server_packet(RequestDetailsPacket20180530::new(entity_id)),
            SupportedPacketVersion::_20220406 => self.send_map_server_packet(RequestDetailsPacket::new(entity_id)),
        }
    }

    pub fn player_attack(&mut self, entity_id: EntityId) -> Result<(), NotConnectedError> {
        match self.map_server_packet_version()? {
            SupportedPacketVersion::_20180530 => self.send_map_server_packet(RequestActionPacket20180530::new(entity_id, Action::Attack)),
            SupportedPacketVersion::_20220406 => self.send_map_server_packet(RequestActionPacket::new(entity_id, Action::Attack)),
        }
    }

    pub fn send_emotion(&mut self, emotion: u8) -> Result<(), NotConnectedError> {
        match self.map_server_packet_version()? {
            SupportedPacketVersion::_20180530 | SupportedPacketVersion::_20220406 => {
                self.send_map_server_packet(RequestEmotionPacket::new(emotion))
            }
        }
    }

    pub fn pick_up_item(&mut self, entity_id: EntityId) -> Result<(), NotConnectedError> {
        match self.map_server_packet_version()? {
            SupportedPacketVersion::_20180530 => self.send_map_server_packet(ItemPickupRequestPacket20180530::new(entity_id)),
            SupportedPacketVersion::_20220406 => self.send_map_server_packet(ItemPickupRequestPacket::new(entity_id)),
        }
    }

    pub fn send_chat_message(&mut self, player_name: &str, text: &str) -> Result<(), NotConnectedError> {
        let message = format!("{} : {}", player_name, text);

        match self.map_server_packet_version()? {
            SupportedPacketVersion::_20180530 | SupportedPacketVersion::_20220406 => {
                self.send_map_server_packet(GlobalMessagePacket::new(message))
            }
        }
    }

    pub fn start_dialog(&mut self, npc_id: EntityId) -> Result<(), NotConnectedError> {
        match self.map_server_packet_version()? {
            SupportedPacketVersion::_20180530 | SupportedPacketVersion::_20220406 => {
                self.send_map_server_packet(StartDialogPacket::new(npc_id))
            }
        }
    }

    pub fn next_dialog(&mut self, npc_id: EntityId) -> Result<(), NotConnectedError> {
        match self.map_server_packet_version()? {
            SupportedPacketVersion::_20180530 | SupportedPacketVersion::_20220406 => {
                self.send_map_server_packet(NextDialogPacket::new(npc_id))
            }
        }
    }

    pub fn close_dialog(&mut self, npc_id: EntityId) -> Result<(), NotConnectedError> {
        match self.map_server_packet_version()? {
            SupportedPacketVersion::_20180530 | SupportedPacketVersion::_20220406 => {
                self.send_map_server_packet(CloseDialogPacket::new(npc_id))
            }
        }
    }

    pub fn choose_dialog_option(&mut self, npc_id: EntityId, option: i8) -> Result<(), NotConnectedError> {
        match self.map_server_packet_version()? {
            SupportedPacketVersion::_20180530 | SupportedPacketVersion::_20220406 => {
                self.send_map_server_packet(ChooseDialogOptionPacket::new(npc_id, option))
            }
        }
    }

    pub fn request_item_equip(&mut self, item_index: InventoryIndex, equip_position: EquipPosition) -> Result<(), NotConnectedError> {
        match self.map_server_packet_version()? {
            SupportedPacketVersion::_20180530 | SupportedPacketVersion::_20220406 => {
                self.send_map_server_packet(RequestEquipItemPacket::new(item_index, equip_position))
            }
        }
    }

    pub fn request_item_unequip(&mut self, item_index: InventoryIndex) -> Result<(), NotConnectedError> {
        match self.map_server_packet_version()? {
            SupportedPacketVersion::_20180530 | SupportedPacketVersion::_20220406 => {
                self.send_map_server_packet(RequestUnequipItemPacket::new(item_index))
            }
        }
    }

    pub fn cast_skill(&mut self, skill_id: SkillId, skill_level: SkillLevel, entity_id: EntityId) -> Result<(), NotConnectedError> {
        match self.map_server_packet_version()? {
            SupportedPacketVersion::_20180530 => {
                self.send_map_server_packet(UseSkillAtIdPacket20180530::new(skill_level, skill_id, entity_id))
            }
            SupportedPacketVersion::_20220406 => self.send_map_server_packet(UseSkillAtIdPacket::new(skill_level, skill_id, entity_id)),
        }
    }

    pub fn cast_ground_skill(
        &mut self,
        skill_id: SkillId,
        skill_level: SkillLevel,
        target_position: TilePosition,
    ) -> Result<(), NotConnectedError> {
        match self.map_server_packet_version()? {
            SupportedPacketVersion::_20180530 | SupportedPacketVersion::_20220406 => {
                self.send_map_server_packet(UseSkillOnGroundPacket::new(skill_level, skill_id, target_position))
            }
        }
    }

    pub fn cast_channeling_skill(
        &mut self,
        skill_id: SkillId,
        skill_level: SkillLevel,
        entity_id: EntityId,
    ) -> Result<(), NotConnectedError> {
        match self.map_server_packet_version()? {
            // The start/stop channeling packet family was added after the 2018 protocol.
            SupportedPacketVersion::_20180530 => Ok(()),
            SupportedPacketVersion::_20220406 => self.send_map_server_packet(StartUseSkillPacket::new(skill_id, skill_level, entity_id)),
        }
    }

    pub fn stop_channeling_skill(&mut self, skill_id: SkillId) -> Result<(), NotConnectedError> {
        match self.map_server_packet_version()? {
            SupportedPacketVersion::_20180530 => Ok(()),
            SupportedPacketVersion::_20220406 => self.send_map_server_packet(EndUseSkillPacket::new(skill_id)),
        }
    }

    pub fn add_friend(&mut self, name: String) -> Result<(), NotConnectedError> {
        match self.map_server_packet_version()? {
            SupportedPacketVersion::_20180530 | SupportedPacketVersion::_20220406 => {
                self.send_map_server_packet(AddFriendPacket::new(name))
            }
        }
    }

    pub fn remove_friend(&mut self, account_id: AccountId, character_id: CharacterId) -> Result<(), NotConnectedError> {
        match self.map_server_packet_version()? {
            SupportedPacketVersion::_20180530 | SupportedPacketVersion::_20220406 => {
                self.send_map_server_packet(RemoveFriendPacket::new(account_id, character_id))
            }
        }
    }

    pub fn reject_friend_request(&mut self, account_id: AccountId, character_id: CharacterId) -> Result<(), NotConnectedError> {
        match self.map_server_packet_version()? {
            SupportedPacketVersion::_20180530 | SupportedPacketVersion::_20220406 => self.send_map_server_packet(
                FriendRequestResponsePacket::new(account_id, character_id, FriendRequestResponse::Reject),
            ),
        }
    }

    pub fn accept_friend_request(&mut self, account_id: AccountId, character_id: CharacterId) -> Result<(), NotConnectedError> {
        match self.map_server_packet_version()? {
            SupportedPacketVersion::_20180530 | SupportedPacketVersion::_20220406 => self.send_map_server_packet(
                FriendRequestResponsePacket::new(account_id, character_id, FriendRequestResponse::Accept),
            ),
        }
    }

    pub fn set_hotkey_data(&mut self, tab: HotbarTab, index: HotbarSlot, hotkey_data: HotkeyData) -> Result<(), NotConnectedError> {
        match self.map_server_packet_version()? {
            SupportedPacketVersion::_20180530 => self.send_map_server_packet(SetHotkeyData1Packet::new(index, hotkey_data)),
            SupportedPacketVersion::_20220406 => self.send_map_server_packet(SetHotkeyData2Packet::new(tab, index, hotkey_data)),
        }
    }

    pub fn select_buy_or_sell(&mut self, shop_id: ShopId, buy_or_sell: BuyOrSellOption) -> Result<(), NotConnectedError> {
        match self.map_server_packet_version()? {
            SupportedPacketVersion::_20180530 | SupportedPacketVersion::_20220406 => {
                self.send_map_server_packet(SelectBuyOrSellPacket::new(shop_id, buy_or_sell))
            }
        }
    }

    pub fn purchase_items(&mut self, items: Vec<ShopItem<u32>>) -> Result<(), NotConnectedError> {
        let item_information = items
            .into_iter()
            .map(|item| BuyShopItemInformation {
                item_id: item.item_id,
                amount: item.metadata,
            })
            .collect();

        match self.map_server_packet_version()? {
            SupportedPacketVersion::_20180530 | SupportedPacketVersion::_20220406 => {
                self.send_map_server_packet(BuyShopItemsPacket::new(item_information))
            }
        }
    }

    pub fn close_shop(&mut self) -> Result<(), NotConnectedError> {
        match self.map_server_packet_version()? {
            SupportedPacketVersion::_20180530 | SupportedPacketVersion::_20220406 => self.send_map_server_packet(CloseShopPacket::new()),
        }
    }

    pub fn sell_items(&mut self, items: Vec<SoldItemInformation>) -> Result<(), NotConnectedError> {
        match self.map_server_packet_version()? {
            SupportedPacketVersion::_20180530 | SupportedPacketVersion::_20220406 => self.send_map_server_packet(SellItemsPacket { items }),
        }
    }

    pub fn request_stat_up(&mut self, stat_type: StatUpType) -> Result<(), NotConnectedError> {
        match self.map_server_packet_version()? {
            SupportedPacketVersion::_20180530 | SupportedPacketVersion::_20220406 => {
                self.send_map_server_packet(RequestStatUpPacket::new(stat_type))
            }
        }
    }

    pub fn level_up_skill(&mut self, skill_id: SkillId) -> Result<(), NotConnectedError> {
        match self.map_server_packet_version()? {
            SupportedPacketVersion::_20180530 | SupportedPacketVersion::_20220406 => {
                self.send_map_server_packet(LevelUpSkillPacket::new(skill_id))
            }
        }
    }
}

#[cfg(test)]
mod packet_handlers {
    use ragnarok_bytes::{ByteReader, ByteWriter, FixedByteSize};
    use ragnarok_packets::handler::{HandlerResult, NoPacketCallback};
    use ragnarok_packets::{
        CharacterInformation20180530, CharacterListPacket20180530, DisappearanceReason, DisplayEmotionPacket, EntityAppearPacket20180530,
        EntityDisAppearPacket, EntityId, EquippableInventoryListPacket20180530V6, EquippableItemListPacket20180530,
        GroundItemAppear4Packet, HotkeyData, ItemId, ItemPickupNotification20180530, ItemPickupNotification20180530V6,
        ItemPickupRequestPacket20180530, LegacyRequestCharacterListSuccessPacket, MapServerLoginPacket20180530, PacketExt,
        RegularItemListPacket20180530, RequestActionPacket20180530, RequestDetailsPacket20180530, RequestEmotionPacket,
        RequestServerTickPacket20180530, SpriteChangePacket20180530, SpriteChangeType, TilePosition, UpdateHotkeysPacket20180530,
        UseSkillAtIdPacket20180530,
    };

    use crate::{NetworkEvent, NetworkingSystem, SupportedPacketVersion};

    #[test]
    fn login_server() {
        let result = NetworkingSystem::create_login_server_packet_handler(NoPacketCallback, SupportedPacketVersion::_20220406);
        assert!(result.is_ok());
    }

    #[test]
    fn character_server() {
        let result = NetworkingSystem::create_character_server_packet_handler(NoPacketCallback, SupportedPacketVersion::_20220406);
        assert!(result.is_ok());
    }

    #[test]
    fn map_server() {
        let result = NetworkingSystem::create_map_server_packet_handler(NoPacketCallback, SupportedPacketVersion::_20220406);
        assert!(result.is_ok());
    }

    #[test]
    fn packet_20180530_handlers_register() {
        assert!(NetworkingSystem::create_login_server_packet_handler(NoPacketCallback, SupportedPacketVersion::_20180530).is_ok());
        assert!(NetworkingSystem::create_character_server_packet_handler(NoPacketCallback, SupportedPacketVersion::_20180530).is_ok());
        assert!(NetworkingSystem::create_map_server_packet_handler(NoPacketCallback, SupportedPacketVersion::_20180530).is_ok());
    }

    #[test]
    fn map_login_packet_20180530_uses_legacy_header_and_layout() {
        let packet = MapServerLoginPacket20180530::new(
            ragnarok_packets::AccountId(1),
            ragnarok_packets::CharacterId(2),
            3,
            ragnarok_packets::ClientTick(4),
            ragnarok_packets::Sex::Male,
        );
        let mut writer = ByteWriter::new();
        packet.packet_to_bytes(&mut writer).unwrap();

        assert_eq!(&writer.as_slice()[..2], &[0x88, 0x08]);
        assert_eq!(writer.as_slice().len(), 19);
    }

    #[test]
    fn client_packets_20180530_use_expected_headers() {
        fn packet_header<Packet: PacketExt>(packet: Packet) -> u16 {
            let mut writer = ByteWriter::new();
            packet.packet_to_bytes(&mut writer).unwrap();
            u16::from_le_bytes([writer.as_slice()[0], writer.as_slice()[1]])
        }

        assert_eq!(
            packet_header(RequestServerTickPacket20180530::new(ragnarok_packets::ClientTick(1))),
            0x0363
        );
        assert_eq!(packet_header(RequestDetailsPacket20180530::new(EntityId(1))), 0x0898);
        assert_eq!(
            packet_header(RequestActionPacket20180530::new(EntityId(1), ragnarok_packets::Action::Attack)),
            0x088E
        );
        assert_eq!(packet_header(ItemPickupRequestPacket20180530::new(EntityId(1))), 0x0933);
        assert_eq!(
            packet_header(UseSkillAtIdPacket20180530::new(
                ragnarok_packets::SkillLevel(1),
                ragnarok_packets::SkillId(1),
                EntityId(1),
            )),
            0x089B
        );
    }

    #[test]
    fn character_list_20180530_is_155_bytes_and_is_handled() {
        assert_eq!(CharacterInformation20180530::size_in_bytes(), 155);

        let mut handler =
            NetworkingSystem::create_character_server_packet_handler(NoPacketCallback, SupportedPacketVersion::_20180530).unwrap();
        let packet = CharacterListPacket20180530 {
            maximum_slot_count: 9,
            available_slot_count: 9,
            vip_slot_count: 0,
            unknown: [0; 20],
            character_information: Vec::new(),
        };
        let mut writer = ByteWriter::new();
        packet.packet_to_bytes(&mut writer).unwrap();
        let mut reader = ByteReader::without_metadata(writer.as_slice());

        let HandlerResult::Ok(events) = handler.process_one(&mut reader) else {
            panic!("2018 character-list packet was not handled");
        };
        assert!(matches!(events.0.as_slice(), [NetworkEvent::CharacterList { characters }] if characters.is_empty()));
        assert!(reader.is_empty());
    }

    #[test]
    fn legacy_character_list_20180530_is_handled() {
        let mut handler =
            NetworkingSystem::create_character_server_packet_handler(NoPacketCallback, SupportedPacketVersion::_20180530).unwrap();
        let packet = LegacyRequestCharacterListSuccessPacket {
            character_information: Vec::new(),
        };
        let mut writer = ByteWriter::new();
        packet.packet_to_bytes(&mut writer).unwrap();
        let mut reader = ByteReader::without_metadata(writer.as_slice());

        let HandlerResult::Ok(events) = handler.process_one(&mut reader) else {
            panic!("legacy 2018 character-list packet was not handled");
        };
        assert!(matches!(events.0.as_slice(), [NetworkEvent::CharacterList { characters }] if characters.is_empty()));
        assert!(reader.is_empty());
    }

    #[test]
    fn hotkeys_20180530_are_parsed_from_legacy_packet() {
        let mut handler = NetworkingSystem::create_map_server_packet_handler(NoPacketCallback, SupportedPacketVersion::_20180530).unwrap();
        let packet = UpdateHotkeysPacket20180530 {
            rotate: 0,
            hotkeys: std::array::from_fn(|_| HotkeyData::UNBOUND),
        };
        let mut writer = ByteWriter::new();
        packet.packet_to_bytes(&mut writer).unwrap();
        let mut reader = ByteReader::without_metadata(writer.as_slice());

        let HandlerResult::Ok(events) = handler.process_one(&mut reader) else {
            panic!("2018 hotkey packet was not handled");
        };
        assert!(matches!(
            events.0.as_slice(),
            [NetworkEvent::SetHotkeyData { tab: ragnarok_packets::HotbarTab(0), hotkeys }]
                if hotkeys.len() == 38 && hotkeys.iter().all(|hotkey| matches!(hotkey, crate::HotkeyState::Unbound))
        ));
        assert!(reader.is_empty());
    }

    #[test]
    fn map_server_20180530_consumes_legacy_inventory_packets() {
        let mut handler = NetworkingSystem::create_map_server_packet_handler(NoPacketCallback, SupportedPacketVersion::_20180530).unwrap();
        let mut writer = ByteWriter::new();
        ItemPickupNotification20180530 { data: [0; 29] }
            .packet_to_bytes(&mut writer)
            .unwrap();
        ItemPickupNotification20180530V6 { data: [0; 54] }
            .packet_to_bytes(&mut writer)
            .unwrap();
        RegularItemListPacket20180530 { data: vec![1, 2, 3] }
            .packet_to_bytes(&mut writer)
            .unwrap();
        EquippableItemListPacket20180530 { data: vec![4, 5] }
            .packet_to_bytes(&mut writer)
            .unwrap();
        EquippableInventoryListPacket20180530V6 { data: vec![6, 7, 8] }
            .packet_to_bytes(&mut writer)
            .unwrap();
        DisplayEmotionPacket {
            entity_id: EntityId(9),
            emotion: 3,
        }
        .packet_to_bytes(&mut writer)
        .unwrap();

        let mut reader = ByteReader::without_metadata(writer.as_slice());
        for _ in 0..5 {
            assert!(matches!(handler.process_one(&mut reader), HandlerResult::Ok(events) if events.0.is_empty()));
        }
        assert!(matches!(
            handler.process_one(&mut reader),
            HandlerResult::Ok(events)
                if matches!(events.0.as_slice(), [NetworkEvent::DisplayEmotion { entity_id: EntityId(9), emotion: 3 }])
        ));
        assert!(reader.is_empty());
    }

    #[test]
    fn entity_appearance_20180530_uses_legacy_layout_and_name_length() {
        let mut handler = NetworkingSystem::create_map_server_packet_handler(NoPacketCallback, SupportedPacketVersion::_20180530).unwrap();
        let packet = EntityAppearPacket20180530 {
            object_type: 6,
            entity_id: EntityId(0x1234_5678),
            group_id: 0,
            movement_speed: 150,
            body_state: 0,
            health_state: 0,
            effect_state: 0,
            job_id: ragnarok_packets::JobId(100),
            head: 0,
            weapon: 0,
            shield: 0,
            accessory: 0,
            accessory2: 0,
            accessory3: 0,
            head_palette: 0,
            body_palette: 0,
            head_direction: 0,
            robe: 0,
            guild_id: 0,
            emblem_version: 0,
            honor: 0,
            virtue: 0,
            is_pk_mode_on: 0,
            sex: ragnarok_packets::Sex::Female,
            position: ragnarok_packets::WorldPosition::new(120, 80, ragnarok_packets::Direction::South),
            x_size: 0,
            y_size: 0,
            c_level: 0,
            font: 0,
            maximum_health_points: 100,
            health_points: 100,
            is_boss: 0,
            body: 0,
            name: "Kafra".to_owned(),
        };
        let mut writer = ByteWriter::new();
        packet.packet_to_bytes(&mut writer).unwrap();
        DisplayEmotionPacket {
            entity_id: EntityId(0x1234_5678),
            emotion: 3,
        }
        .packet_to_bytes(&mut writer)
        .unwrap();

        let mut reader = ByteReader::without_metadata(writer.as_slice());
        assert!(matches!(
            handler.process_one(&mut reader),
            HandlerResult::Ok(events)
                if matches!(events.0.as_slice(), [NetworkEvent::AddEntity { entity_data }]
                    if entity_data.entity_id == EntityId(0x1234_5678)
                        && entity_data.position.x == 120
                        && entity_data.position.y == 80)
        ));
        assert!(matches!(
            handler.process_one(&mut reader),
            HandlerResult::Ok(events)
                if matches!(events.0.as_slice(), [NetworkEvent::DisplayEmotion { emotion: 3, .. }])
        ));
        assert!(reader.is_empty());
    }

    #[test]
    fn sprite_change_20180530_uses_11_byte_layout() {
        let mut handler = NetworkingSystem::create_map_server_packet_handler(NoPacketCallback, SupportedPacketVersion::_20180530).unwrap();
        let packet = SpriteChangePacket20180530 {
            account_id: ragnarok_packets::AccountId(17),
            sprite_type: SpriteChangeType::Base,
            value: 100,
        };
        let mut writer = ByteWriter::new();
        packet.packet_to_bytes(&mut writer).unwrap();
        assert_eq!(writer.as_slice().len(), 11);
        DisplayEmotionPacket {
            entity_id: EntityId(0x1234_5678),
            emotion: 3,
        }
        .packet_to_bytes(&mut writer)
        .unwrap();

        let mut reader = ByteReader::without_metadata(writer.as_slice());
        assert!(matches!(
            handler.process_one(&mut reader),
            HandlerResult::Ok(events)
                if matches!(events.0.as_slice(), [NetworkEvent::ChangeJob {
                    account_id: ragnarok_packets::AccountId(17),
                    job_id: ragnarok_packets::JobId(100),
                }])
        ));
        assert!(matches!(
            handler.process_one(&mut reader),
            HandlerResult::Ok(events)
                if matches!(events.0.as_slice(), [NetworkEvent::DisplayEmotion { emotion: 3, .. }])
        ));
        assert!(reader.is_empty());
    }

    #[test]
    fn entity_disappear_20180530_reports_death_reason() {
        let mut handler = NetworkingSystem::create_map_server_packet_handler(NoPacketCallback, SupportedPacketVersion::_20180530).unwrap();
        let packet = EntityDisAppearPacket {
            entity_id: EntityId(0x1234_5678),
            reason: DisappearanceReason::Died,
        };
        let mut writer = ByteWriter::new();
        packet.packet_to_bytes(&mut writer).unwrap();
        assert_eq!(writer.as_slice().len(), 7);
        let mut reader = ByteReader::without_metadata(writer.as_slice());

        assert!(matches!(
            handler.process_one(&mut reader),
            HandlerResult::Ok(events)
                if matches!(events.0.as_slice(), [NetworkEvent::RemoveEntity {
                    entity_id: EntityId(0x1234_5678),
                    reason: DisappearanceReason::Died,
                }])
        ));
        assert!(reader.is_empty());
    }

    #[test]
    fn ground_item_packet_0add_is_registered_for_20180530() {
        let mut handler = NetworkingSystem::create_map_server_packet_handler(NoPacketCallback, SupportedPacketVersion::_20180530).unwrap();
        let packet = GroundItemAppear4Packet {
            entity_id: EntityId(10),
            item_id: ItemId(501),
            item_type: 3,
            is_identified: 1,
            position: TilePosition { x: 120, y: 80 },
            x_offset: 1,
            y_offset: 2,
            quantity: 1,
            show_drop_effect: 0,
            drop_effect_mode: 0,
        };
        let mut writer = ByteWriter::new();
        packet.packet_to_bytes(&mut writer).unwrap();
        DisplayEmotionPacket {
            entity_id: EntityId(0x1234_5678),
            emotion: 3,
        }
        .packet_to_bytes(&mut writer)
        .unwrap();
        let mut reader = ByteReader::without_metadata(writer.as_slice());

        assert!(matches!(
            handler.process_one(&mut reader),
            HandlerResult::Ok(events)
                if matches!(events.0.as_slice(), [NetworkEvent::AddGroundItem {
                    entity_id: EntityId(10),
                    item_id: ItemId(501),
                    ..
                }])
        ));
        assert!(matches!(
            handler.process_one(&mut reader),
            HandlerResult::Ok(events)
                if matches!(events.0.as_slice(), [NetworkEvent::DisplayEmotion { emotion: 3, .. }])
        ));
        assert!(reader.is_empty());
    }

    #[test]
    fn emotion_request_uses_expected_header() {
        let mut writer = ByteWriter::new();
        RequestEmotionPacket { emotion: 3 }.packet_to_bytes(&mut writer).unwrap();

        assert_eq!(writer.as_slice(), &[0xBF, 0x00, 0x03]);
    }

    #[test]
    fn display_emotion_packet_preserves_entity_and_emotion() {
        let mut handler = NetworkingSystem::create_map_server_packet_handler(NoPacketCallback, SupportedPacketVersion::_20220406).unwrap();
        let packet = DisplayEmotionPacket {
            entity_id: EntityId(0x1234_5678),
            emotion: 3,
        };
        let mut writer = ByteWriter::new();
        packet.packet_to_bytes(&mut writer).unwrap();
        let mut reader = ByteReader::without_metadata(writer.as_slice());

        let HandlerResult::Ok(events) = handler.process_one(&mut reader) else {
            panic!("display-emotion packet was not handled");
        };

        assert!(matches!(events.0.as_slice(), [NetworkEvent::DisplayEmotion {
            entity_id: EntityId(0x1234_5678),
            emotion: 3,
        }]));
    }
}
