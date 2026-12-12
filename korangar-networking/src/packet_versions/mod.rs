pub mod version_20180530;
pub mod version_20220406;

/// All supported packet versions.
#[derive(Debug, Clone, Copy)]
pub enum SupportedPacketVersion {
    _20180530,
    _20220406,
}
