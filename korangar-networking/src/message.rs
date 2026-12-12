#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "interface", derive(rust_state::RustState, korangar_interface::element::StateElement))]
pub enum MessageChannel {
    Public,
    Shout,
    Party,
    Guild,
    Whisper,
    System,
    ItemLog,
    BattleLog,
}

impl MessageChannel {
    pub const ALL: [Self; 8] = [
        Self::Public,
        Self::Shout,
        Self::Party,
        Self::Guild,
        Self::Whisper,
        Self::System,
        Self::ItemLog,
        Self::BattleLog,
    ];

    pub const fn bit(self) -> u16 {
        match self {
            Self::Public => 1 << 0,
            Self::Shout => 1 << 1,
            Self::Party => 1 << 2,
            Self::Guild => 1 << 3,
            Self::Whisper => 1 << 4,
            Self::System => 1 << 5,
            Self::ItemLog => 1 << 6,
            Self::BattleLog => 1 << 7,
        }
    }

    pub const fn all_chat() -> u16 {
        Self::Public.bit() | Self::Shout.bit() | Self::Party.bit() | Self::Guild.bit() | Self::Whisper.bit() | Self::System.bit()
    }
}

#[derive(Debug, Clone, Copy)]
#[cfg_attr(feature = "interface", derive(rust_state::RustState, korangar_interface::element::StateElement))]
pub enum MessageColor {
    Rgb { red: u8, green: u8, blue: u8 },
    Broadcast,
    Server,
    Error,
    Information,
}
