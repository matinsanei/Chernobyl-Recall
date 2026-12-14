//! Zero-allocation Protocol v3 packet header & core packet codec.
//!
//! Wire-compatible with `Shared/NetworkPackets.hpp`, `Shared/GameTypes.hpp`,
//! and `Shared/NetcodeQos.hpp`. All multi-byte fields are little-endian and
//! packed with zero padding (`#pragma pack(push, 1)`).

use std::fmt;

pub const PROTOCOL_MAGIC: u16 = 0x4352; // 'CR'
pub const PROTOCOL_VERSION: u16 = 3;
pub const MAX_PACKET_BYTES: usize = 1200;
pub const INVALID_PLAYER_ID: u16 = 0xFFFF;
pub const MAX_LOBBY_PLAYERS: u16 = 100;
pub const LOOT_BATCH_CAPACITY: usize = 40;
pub const CHANNEL_COUNT: usize = 3;
pub const SNAPSHOT_BATCH_MAX_ENTRIES: usize = 24;

pub const PACKET_HEADER_SIZE: usize = 20;
pub const STATE_BATCH_PAYLOAD_HEADER_BYTES: usize = 16;
pub const MAX_STATE_BATCH_DATAGRAM_BYTES: usize = PACKET_HEADER_SIZE
    + STATE_BATCH_PAYLOAD_HEADER_BYTES
    + SNAPSHOT_BATCH_MAX_ENTRIES * S2CPlayerStatePacket::WIRE_SIZE;

/// Player stance and tactical movement bitflags (`uint16_t` in `GameTypes.hpp`).
pub mod stance_flags {
    pub const FLAG_NONE: u16 = 0;
    pub const FLAG_CROUCHING: u16 = 1 << 0;
    pub const FLAG_SPRINTING: u16 = 1 << 1;
    pub const FLAG_SLIDING: u16 = 1 << 2;
    pub const FLAG_SLIDE_CANCEL: u16 = 1 << 3;
    pub const FLAG_JUMPING: u16 = 1 << 4;
    pub const FLAG_AIMING_ADS: u16 = 1 << 5;
    pub const FLAG_RELOADING: u16 = 1 << 6;
    pub const FLAG_IN_WATER: u16 = 1 << 7;
    pub const FLAG_GROUNDED: u16 = 1 << 8;
    pub const FLAG_DEAD: u16 = 1 << 9;
}

/// Codec validation and bounds errors.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CodecError {
    BufferTooSmall,
    InvalidMagic(u16),
    UnsupportedVersion(u16),
    UnknownPacketType(u8),
    UnknownChannel(u8),
    UnknownEnumValue { kind: &'static str, value: u8 },
    TruncatedPayload,
    PayloadSizeMismatch { expected: usize, actual: usize },
    PacketExceedsMtu(usize),
    InvalidBatchEntryCount(u16),
}

impl fmt::Display for CodecError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BufferTooSmall => write!(f, "buffer too small for wire encoding/decoding"),
            Self::InvalidMagic(m) => write!(f, "invalid protocol magic: 0x{m:04X}"),
            Self::UnsupportedVersion(v) => write!(f, "unsupported protocol version: {v}"),
            Self::UnknownPacketType(t) => write!(f, "unknown packet type: 0x{t:02X}"),
            Self::UnknownChannel(c) => write!(f, "unknown network channel: {c}"),
            Self::UnknownEnumValue { kind, value } => {
                write!(f, "unknown {kind} enum value: {value}")
            }
            Self::TruncatedPayload => write!(f, "datagram shorter than header.payload_size"),
            Self::PayloadSizeMismatch { expected, actual } => {
                write!(
                    f,
                    "payload size mismatch: expected {expected}, got {actual}"
                )
            }
            Self::PacketExceedsMtu(sz) => {
                write!(f, "packet size {sz} exceeds MTU {MAX_PACKET_BYTES}")
            }
            Self::InvalidBatchEntryCount(n) => {
                write!(
                    f,
                    "batch entry_count {n} exceeds max {SNAPSHOT_BATCH_MAX_ENTRIES}"
                )
            }
        }
    }
}

impl std::error::Error for CodecError {}

// -----------------------------------------------------------------------------
// Enums
// -----------------------------------------------------------------------------

#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NetworkChannel {
    Control = 0,
    Movement = 1,
    Gameplay = 2,
}

impl TryFrom<u8> for NetworkChannel {
    type Error = CodecError;

    fn try_from(value: u8) -> Result<Self, Self::Error> {
        match value {
            0 => Ok(Self::Control),
            1 => Ok(Self::Movement),
            2 => Ok(Self::Gameplay),
            _ => Err(CodecError::UnknownChannel(value)),
        }
    }
}

#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PacketType {
    Invalid = 0x00,

    // Channel 0: Control & Security (0x01 - 0x0F)
    C2SHandshake = 0x01,
    S2CHandshakeAck = 0x02,
    S2CDisconnect = 0x03,
    C2SHeartbeat = 0x04,
    S2CHeartbeatAck = 0x05,
    S2CMatchState = 0x06,
    C2SHello = 0x07,
    S2CAuthChallenge = 0x08,
    C2SAuthResponse = 0x09,
    C2SNetworkPing = 0x0A,
    S2CNetworkPong = 0x0B,
    S2CNetStats = 0x0C,
    C2SClientAck = 0x0D,

    // Channel 1: Movement & Stance State (0x10 - 0x2F)
    C2SPlayerInput = 0x10,
    S2CPlayerState = 0x11,
    S2CPlayerStateBatch = 0x12,

    // Channel 2: Combat, Loot, Loadout, Zone & Anti-Camping (0x30 - 0x6F)
    C2SWeaponFire = 0x30,
    S2CHitConfirm = 0x31,
    S2CPlayerEliminated = 0x32,
    C2SLootInteract = 0x33,
    S2CLootSpawnBatch = 0x34,
    S2CLootStateUpdate = 0x35,
    S2CLoadoutSync = 0x36,
    S2CEmissionZone = 0x50,
    S2CAntiCampEvent = 0x51,
}

impl TryFrom<u8> for PacketType {
    type Error = CodecError;

    fn try_from(value: u8) -> Result<Self, Self::Error> {
        match value {
            0x00 => Ok(Self::Invalid),
            0x01 => Ok(Self::C2SHandshake),
            0x02 => Ok(Self::S2CHandshakeAck),
            0x03 => Ok(Self::S2CDisconnect),
            0x04 => Ok(Self::C2SHeartbeat),
            0x05 => Ok(Self::S2CHeartbeatAck),
            0x06 => Ok(Self::S2CMatchState),
            0x07 => Ok(Self::C2SHello),
            0x08 => Ok(Self::S2CAuthChallenge),
            0x09 => Ok(Self::C2SAuthResponse),
            0x0A => Ok(Self::C2SNetworkPing),
            0x0B => Ok(Self::S2CNetworkPong),
            0x0C => Ok(Self::S2CNetStats),
            0x0D => Ok(Self::C2SClientAck),
            0x10 => Ok(Self::C2SPlayerInput),
            0x11 => Ok(Self::S2CPlayerState),
            0x12 => Ok(Self::S2CPlayerStateBatch),
            0x30 => Ok(Self::C2SWeaponFire),
            0x31 => Ok(Self::S2CHitConfirm),
            0x32 => Ok(Self::S2CPlayerEliminated),
            0x33 => Ok(Self::C2SLootInteract),
            0x34 => Ok(Self::S2CLootSpawnBatch),
            0x35 => Ok(Self::S2CLootStateUpdate),
            0x36 => Ok(Self::S2CLoadoutSync),
            0x50 => Ok(Self::S2CEmissionZone),
            0x51 => Ok(Self::S2CAntiCampEvent),
            _ => Err(CodecError::UnknownPacketType(value)),
        }
    }
}

#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MatchState {
    Lobby = 0,
    Active = 1,
    Ended = 2,
}

impl TryFrom<u8> for MatchState {
    type Error = CodecError;

    fn try_from(value: u8) -> Result<Self, Self::Error> {
        match value {
            0 => Ok(Self::Lobby),
            1 => Ok(Self::Active),
            2 => Ok(Self::Ended),
            _ => Err(CodecError::UnknownEnumValue {
                kind: "MatchState",
                value,
            }),
        }
    }
}

#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HandshakeStatus {
    Accepted = 0,
    RejectedVersion = 1,
    RejectedAntiCheat = 2,
    RejectedServerFull = 3,
    RejectedTimeout = 4,
    RejectedRateLimited = 5,
}

impl TryFrom<u8> for HandshakeStatus {
    type Error = CodecError;

    fn try_from(value: u8) -> Result<Self, Self::Error> {
        match value {
            0 => Ok(Self::Accepted),
            1 => Ok(Self::RejectedVersion),
            2 => Ok(Self::RejectedAntiCheat),
            3 => Ok(Self::RejectedServerFull),
            4 => Ok(Self::RejectedTimeout),
            5 => Ok(Self::RejectedRateLimited),
            _ => Err(CodecError::UnknownEnumValue {
                kind: "HandshakeStatus",
                value,
            }),
        }
    }
}

#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DisconnectReason {
    ServerShutdown = 0,
    ProtocolError = 1,
    RateLimited = 2,
    AntiCheatKick = 3,
    MatchEnded = 4,
}

impl TryFrom<u8> for DisconnectReason {
    type Error = CodecError;

    fn try_from(value: u8) -> Result<Self, Self::Error> {
        match value {
            0 => Ok(Self::ServerShutdown),
            1 => Ok(Self::ProtocolError),
            2 => Ok(Self::RateLimited),
            3 => Ok(Self::AntiCheatKick),
            4 => Ok(Self::MatchEnded),
            _ => Err(CodecError::UnknownEnumValue {
                kind: "DisconnectReason",
                value,
            }),
        }
    }
}

#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HitZone {
    None = 0,
    Head = 1,
    Thorax = 2,
    Limb = 3,
    Armor = 4,
}

impl TryFrom<u8> for HitZone {
    type Error = CodecError;

    fn try_from(value: u8) -> Result<Self, Self::Error> {
        match value {
            0 => Ok(Self::None),
            1 => Ok(Self::Head),
            2 => Ok(Self::Thorax),
            3 => Ok(Self::Limb),
            4 => Ok(Self::Armor),
            _ => Err(CodecError::UnknownEnumValue {
                kind: "HitZone",
                value,
            }),
        }
    }
}

#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EmissionState {
    Waiting = 0,
    Shrinking = 1,
    Surge = 2,
}

impl TryFrom<u8> for EmissionState {
    type Error = CodecError;

    fn try_from(value: u8) -> Result<Self, Self::Error> {
        match value {
            0 => Ok(Self::Waiting),
            1 => Ok(Self::Shrinking),
            2 => Ok(Self::Surge),
            _ => Err(CodecError::UnknownEnumValue {
                kind: "EmissionState",
                value,
            }),
        }
    }
}

#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AntiCampType {
    PdaRadioPing = 0,
    RadiationPocketSpawn = 1,
    AnomalySurgeWarning = 2,
}

impl TryFrom<u8> for AntiCampType {
    type Error = CodecError;

    fn try_from(value: u8) -> Result<Self, Self::Error> {
        match value {
            0 => Ok(Self::PdaRadioPing),
            1 => Ok(Self::RadiationPocketSpawn),
            2 => Ok(Self::AnomalySurgeWarning),
            _ => Err(CodecError::UnknownEnumValue {
                kind: "AntiCampType",
                value,
            }),
        }
    }
}

// -----------------------------------------------------------------------------
// Wire Reading / Writing Helpers (Zero-Allocation, Little-Endian)
// -----------------------------------------------------------------------------

struct WireWriter<'a> {
    buf: &'a mut [u8],
    pos: usize,
}

impl<'a> WireWriter<'a> {
    fn new(buf: &'a mut [u8]) -> Self {
        Self { buf, pos: 0 }
    }

    fn write_u8(&mut self, v: u8) {
        self.buf[self.pos] = v;
        self.pos += 1;
    }

    fn write_u16(&mut self, v: u16) {
        self.buf[self.pos..self.pos + 2].copy_from_slice(&v.to_le_bytes());
        self.pos += 2;
    }

    fn write_i16(&mut self, v: i16) {
        self.buf[self.pos..self.pos + 2].copy_from_slice(&v.to_le_bytes());
        self.pos += 2;
    }

    fn write_u32(&mut self, v: u32) {
        self.buf[self.pos..self.pos + 4].copy_from_slice(&v.to_le_bytes());
        self.pos += 4;
    }

    fn write_u64(&mut self, v: u64) {
        self.buf[self.pos..self.pos + 8].copy_from_slice(&v.to_le_bytes());
        self.pos += 8;
    }

    fn write_f32(&mut self, v: f32) {
        self.buf[self.pos..self.pos + 4].copy_from_slice(&v.to_le_bytes());
        self.pos += 4;
    }

    fn write_bytes(&mut self, src: &[u8]) {
        self.buf[self.pos..self.pos + src.len()].copy_from_slice(src);
        self.pos += src.len();
    }
}

struct WireReader<'a> {
    buf: &'a [u8],
    pos: usize,
}

impl<'a> WireReader<'a> {
    fn new(buf: &'a [u8]) -> Self {
        Self { buf, pos: 0 }
    }

    fn read_u8(&mut self) -> u8 {
        let v = self.buf[self.pos];
        self.pos += 1;
        v
    }

    fn read_u16(&mut self) -> u16 {
        let v = u16::from_le_bytes([self.buf[self.pos], self.buf[self.pos + 1]]);
        self.pos += 2;
        v
    }

    fn read_i16(&mut self) -> i16 {
        let v = i16::from_le_bytes([self.buf[self.pos], self.buf[self.pos + 1]]);
        self.pos += 2;
        v
    }

    fn read_u32(&mut self) -> u32 {
        let v = u32::from_le_bytes([
            self.buf[self.pos],
            self.buf[self.pos + 1],
            self.buf[self.pos + 2],
            self.buf[self.pos + 3],
        ]);
        self.pos += 4;
        v
    }

    fn read_u64(&mut self) -> u64 {
        let mut bytes = [0u8; 8];
        bytes.copy_from_slice(&self.buf[self.pos..self.pos + 8]);
        self.pos += 8;
        u64::from_le_bytes(bytes)
    }

    fn read_f32(&mut self) -> f32 {
        let v = f32::from_le_bytes([
            self.buf[self.pos],
            self.buf[self.pos + 1],
            self.buf[self.pos + 2],
            self.buf[self.pos + 3],
        ]);
        self.pos += 4;
        v
    }

    fn read_array<const N: usize>(&mut self) -> [u8; N] {
        let mut out = [0u8; N];
        out.copy_from_slice(&self.buf[self.pos..self.pos + N]);
        self.pos += N;
        out
    }
}

/// Trait implemented by all fixed-size Protocol v3 wire structs.
pub trait WirePacket: Sized {
    const WIRE_SIZE: usize;

    fn encode(&self, dst: &mut [u8]) -> Result<usize, CodecError>;
    fn decode(src: &[u8]) -> Result<Self, CodecError>;
}

// -----------------------------------------------------------------------------
// Shared GameTypes Wire Structs
// -----------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Vec3f {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

impl Vec3f {
    pub fn is_finite(&self) -> bool {
        self.x.is_finite() && self.y.is_finite() && self.z.is_finite()
    }
}

impl WirePacket for Vec3f {
    const WIRE_SIZE: usize = 12;

    fn encode(&self, dst: &mut [u8]) -> Result<usize, CodecError> {
        if dst.len() < Self::WIRE_SIZE {
            return Err(CodecError::BufferTooSmall);
        }
        let mut w = WireWriter::new(dst);
        w.write_f32(self.x);
        w.write_f32(self.y);
        w.write_f32(self.z);
        Ok(Self::WIRE_SIZE)
    }

    fn decode(src: &[u8]) -> Result<Self, CodecError> {
        if src.len() < Self::WIRE_SIZE {
            return Err(CodecError::BufferTooSmall);
        }
        let mut r = WireReader::new(src);
        Ok(Self {
            x: r.read_f32(),
            y: r.read_f32(),
            z: r.read_f32(),
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Vec2f {
    pub x: f32,
    pub y: f32,
}

impl Vec2f {
    pub fn is_finite(&self) -> bool {
        self.x.is_finite() && self.y.is_finite()
    }
}

impl WirePacket for Vec2f {
    const WIRE_SIZE: usize = 8;

    fn encode(&self, dst: &mut [u8]) -> Result<usize, CodecError> {
        if dst.len() < Self::WIRE_SIZE {
            return Err(CodecError::BufferTooSmall);
        }
        let mut w = WireWriter::new(dst);
        w.write_f32(self.x);
        w.write_f32(self.y);
        Ok(Self::WIRE_SIZE)
    }

    fn decode(src: &[u8]) -> Result<Self, CodecError> {
        if src.len() < Self::WIRE_SIZE {
            return Err(CodecError::BufferTooSmall);
        }
        let mut r = WireReader::new(src);
        Ok(Self {
            x: r.read_f32(),
            y: r.read_f32(),
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Vec3i16 {
    pub vx: i16,
    pub vy: i16,
    pub vz: i16,
}

impl WirePacket for Vec3i16 {
    const WIRE_SIZE: usize = 6;

    fn encode(&self, dst: &mut [u8]) -> Result<usize, CodecError> {
        if dst.len() < Self::WIRE_SIZE {
            return Err(CodecError::BufferTooSmall);
        }
        let mut w = WireWriter::new(dst);
        w.write_i16(self.vx);
        w.write_i16(self.vy);
        w.write_i16(self.vz);
        Ok(Self::WIRE_SIZE)
    }

    fn decode(src: &[u8]) -> Result<Self, CodecError> {
        if src.len() < Self::WIRE_SIZE {
            return Err(CodecError::BufferTooSmall);
        }
        let mut r = WireReader::new(src);
        Ok(Self {
            vx: r.read_i16(),
            vy: r.read_i16(),
            vz: r.read_i16(),
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PlayerLoadout {
    pub primary_weapon_id: u16,
    pub secondary_weapon_id: u16,
    pub armor_id: u16,
    pub helmet_id: u16,
    pub artifact_ids: [u16; 3],
    pub medkit_count: u8,
    pub bandage_count: u8,
    pub primary_ammo: u16,
    pub secondary_ammo: u16,
}

impl WirePacket for PlayerLoadout {
    const WIRE_SIZE: usize = 20;

    fn encode(&self, dst: &mut [u8]) -> Result<usize, CodecError> {
        if dst.len() < Self::WIRE_SIZE {
            return Err(CodecError::BufferTooSmall);
        }
        let mut w = WireWriter::new(dst);
        w.write_u16(self.primary_weapon_id);
        w.write_u16(self.secondary_weapon_id);
        w.write_u16(self.armor_id);
        w.write_u16(self.helmet_id);
        for id in self.artifact_ids {
            w.write_u16(id);
        }
        w.write_u8(self.medkit_count);
        w.write_u8(self.bandage_count);
        w.write_u16(self.primary_ammo);
        w.write_u16(self.secondary_ammo);
        Ok(Self::WIRE_SIZE)
    }

    fn decode(src: &[u8]) -> Result<Self, CodecError> {
        if src.len() < Self::WIRE_SIZE {
            return Err(CodecError::BufferTooSmall);
        }
        let mut r = WireReader::new(src);
        Ok(Self {
            primary_weapon_id: r.read_u16(),
            secondary_weapon_id: r.read_u16(),
            armor_id: r.read_u16(),
            helmet_id: r.read_u16(),
            artifact_ids: [r.read_u16(), r.read_u16(), r.read_u16()],
            medkit_count: r.read_u8(),
            bandage_count: r.read_u8(),
            primary_ammo: r.read_u16(),
            secondary_ammo: r.read_u16(),
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct WorldLootItem {
    pub loot_instance_id: u32,
    pub item_def_id: u16,
    pub quantity: u16,
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub is_looted: u8,
}

impl WirePacket for WorldLootItem {
    const WIRE_SIZE: usize = 21;

    fn encode(&self, dst: &mut [u8]) -> Result<usize, CodecError> {
        if dst.len() < Self::WIRE_SIZE {
            return Err(CodecError::BufferTooSmall);
        }
        let mut w = WireWriter::new(dst);
        w.write_u32(self.loot_instance_id);
        w.write_u16(self.item_def_id);
        w.write_u16(self.quantity);
        w.write_f32(self.x);
        w.write_f32(self.y);
        w.write_f32(self.z);
        w.write_u8(self.is_looted);
        Ok(Self::WIRE_SIZE)
    }

    fn decode(src: &[u8]) -> Result<Self, CodecError> {
        if src.len() < Self::WIRE_SIZE {
            return Err(CodecError::BufferTooSmall);
        }
        let mut r = WireReader::new(src);
        Ok(Self {
            loot_instance_id: r.read_u32(),
            item_def_id: r.read_u16(),
            quantity: r.read_u16(),
            x: r.read_f32(),
            y: r.read_f32(),
            z: r.read_f32(),
            is_looted: r.read_u8(),
        })
    }
}

// -----------------------------------------------------------------------------
// PacketHeader (20 bytes)
// -----------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PacketHeader {
    pub magic: u16,
    pub version: u16,
    pub packet_type: PacketType,
    pub channel: NetworkChannel,
    pub payload_size: u16,
    pub sequence_number: u32,
    pub timestamp_ms: u64,
}

impl Default for PacketHeader {
    fn default() -> Self {
        Self {
            magic: PROTOCOL_MAGIC,
            version: PROTOCOL_VERSION,
            packet_type: PacketType::Invalid,
            channel: NetworkChannel::Control,
            payload_size: 0,
            sequence_number: 0,
            timestamp_ms: 0,
        }
    }
}

impl WirePacket for PacketHeader {
    const WIRE_SIZE: usize = PACKET_HEADER_SIZE;

    fn encode(&self, dst: &mut [u8]) -> Result<usize, CodecError> {
        if dst.len() < Self::WIRE_SIZE {
            return Err(CodecError::BufferTooSmall);
        }
        let mut w = WireWriter::new(dst);
        w.write_u16(self.magic);
        w.write_u16(self.version);
        w.write_u8(self.packet_type as u8);
        w.write_u8(self.channel as u8);
        w.write_u16(self.payload_size);
        w.write_u32(self.sequence_number);
        w.write_u64(self.timestamp_ms);
        Ok(Self::WIRE_SIZE)
    }

    fn decode(src: &[u8]) -> Result<Self, CodecError> {
        if src.len() < Self::WIRE_SIZE {
            return Err(CodecError::BufferTooSmall);
        }
        let mut r = WireReader::new(src);
        let magic = r.read_u16();
        let version = r.read_u16();
        let packet_type = PacketType::try_from(r.read_u8())?;
        let channel = NetworkChannel::try_from(r.read_u8())?;
        let payload_size = r.read_u16();
        let sequence_number = r.read_u32();
        let timestamp_ms = r.read_u64();
        Ok(Self {
            magic,
            version,
            packet_type,
            channel,
            payload_size,
            sequence_number,
            timestamp_ms,
        })
    }
}

// -----------------------------------------------------------------------------
// Channel 0: Control & Security Packets
// -----------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct C2SHelloPacket {
    pub protocol_version: u32,
    pub protocol_build_hash: u32,
    pub client_build_id: u32,
    pub launch_timestamp_ms: u64,
    pub module_integrity_digest: [u8; 32],
    pub player_callsign: [u8; 24],
}

impl Default for C2SHelloPacket {
    fn default() -> Self {
        Self {
            protocol_version: PROTOCOL_VERSION as u32,
            protocol_build_hash: 0,
            client_build_id: 1,
            launch_timestamp_ms: 0,
            module_integrity_digest: [0u8; 32],
            player_callsign: [0u8; 24],
        }
    }
}

impl WirePacket for C2SHelloPacket {
    const WIRE_SIZE: usize = 76;

    fn encode(&self, dst: &mut [u8]) -> Result<usize, CodecError> {
        if dst.len() < Self::WIRE_SIZE {
            return Err(CodecError::BufferTooSmall);
        }
        let mut w = WireWriter::new(dst);
        w.write_u32(self.protocol_version);
        w.write_u32(self.protocol_build_hash);
        w.write_u32(self.client_build_id);
        w.write_u64(self.launch_timestamp_ms);
        w.write_bytes(&self.module_integrity_digest);
        w.write_bytes(&self.player_callsign);
        Ok(Self::WIRE_SIZE)
    }

    fn decode(src: &[u8]) -> Result<Self, CodecError> {
        if src.len() < Self::WIRE_SIZE {
            return Err(CodecError::BufferTooSmall);
        }
        let mut r = WireReader::new(src);
        Ok(Self {
            protocol_version: r.read_u32(),
            protocol_build_hash: r.read_u32(),
            client_build_id: r.read_u32(),
            launch_timestamp_ms: r.read_u64(),
            module_integrity_digest: r.read_array(),
            player_callsign: r.read_array(),
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct S2CAuthChallengePacket {
    pub challenge_nonce: [u8; 16],
    pub server_timestamp_ms: u64,
}

impl WirePacket for S2CAuthChallengePacket {
    const WIRE_SIZE: usize = 24;

    fn encode(&self, dst: &mut [u8]) -> Result<usize, CodecError> {
        if dst.len() < Self::WIRE_SIZE {
            return Err(CodecError::BufferTooSmall);
        }
        let mut w = WireWriter::new(dst);
        w.write_bytes(&self.challenge_nonce);
        w.write_u64(self.server_timestamp_ms);
        Ok(Self::WIRE_SIZE)
    }

    fn decode(src: &[u8]) -> Result<Self, CodecError> {
        if src.len() < Self::WIRE_SIZE {
            return Err(CodecError::BufferTooSmall);
        }
        let mut r = WireReader::new(src);
        Ok(Self {
            challenge_nonce: r.read_array(),
            server_timestamp_ms: r.read_u64(),
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct C2SAuthResponsePacket {
    pub challenge_nonce: [u8; 16],
    pub client_timestamp_ms: u64,
    pub response_signature: [u8; 32],
}

impl WirePacket for C2SAuthResponsePacket {
    const WIRE_SIZE: usize = 56;

    fn encode(&self, dst: &mut [u8]) -> Result<usize, CodecError> {
        if dst.len() < Self::WIRE_SIZE {
            return Err(CodecError::BufferTooSmall);
        }
        let mut w = WireWriter::new(dst);
        w.write_bytes(&self.challenge_nonce);
        w.write_u64(self.client_timestamp_ms);
        w.write_bytes(&self.response_signature);
        Ok(Self::WIRE_SIZE)
    }

    fn decode(src: &[u8]) -> Result<Self, CodecError> {
        if src.len() < Self::WIRE_SIZE {
            return Err(CodecError::BufferTooSmall);
        }
        let mut r = WireReader::new(src);
        Ok(Self {
            challenge_nonce: r.read_array(),
            client_timestamp_ms: r.read_u64(),
            response_signature: r.read_array(),
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct C2SHandshakePacket {
    pub client_build_id: u32,
    pub client_tick_rate: u32,
    pub timestamp_utc_ms: u64,
    pub session_nonce: u64,
    pub dynamic_session_hash: [u8; 32],
    pub player_callsign: [u8; 24],
}

impl Default for C2SHandshakePacket {
    fn default() -> Self {
        Self {
            client_build_id: 0,
            client_tick_rate: 60,
            timestamp_utc_ms: 0,
            session_nonce: 0,
            dynamic_session_hash: [0u8; 32],
            player_callsign: [0u8; 24],
        }
    }
}

impl WirePacket for C2SHandshakePacket {
    const WIRE_SIZE: usize = 80;

    fn encode(&self, dst: &mut [u8]) -> Result<usize, CodecError> {
        if dst.len() < Self::WIRE_SIZE {
            return Err(CodecError::BufferTooSmall);
        }
        let mut w = WireWriter::new(dst);
        w.write_u32(self.client_build_id);
        w.write_u32(self.client_tick_rate);
        w.write_u64(self.timestamp_utc_ms);
        w.write_u64(self.session_nonce);
        w.write_bytes(&self.dynamic_session_hash);
        w.write_bytes(&self.player_callsign);
        Ok(Self::WIRE_SIZE)
    }

    fn decode(src: &[u8]) -> Result<Self, CodecError> {
        if src.len() < Self::WIRE_SIZE {
            return Err(CodecError::BufferTooSmall);
        }
        let mut r = WireReader::new(src);
        Ok(Self {
            client_build_id: r.read_u32(),
            client_tick_rate: r.read_u32(),
            timestamp_utc_ms: r.read_u64(),
            session_nonce: r.read_u64(),
            dynamic_session_hash: r.read_array(),
            player_callsign: r.read_array(),
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct S2CHandshakeAckPacket {
    pub status: HandshakeStatus,
    pub match_state: MatchState,
    pub assigned_player_id: u16,
    pub server_tick_rate: u32,
    pub server_time_ms: u64,
    pub session_salt: u64,
}

impl Default for S2CHandshakeAckPacket {
    fn default() -> Self {
        Self {
            status: HandshakeStatus::RejectedVersion,
            match_state: MatchState::Lobby,
            assigned_player_id: INVALID_PLAYER_ID,
            server_tick_rate: 60,
            server_time_ms: 0,
            session_salt: 0,
        }
    }
}

impl WirePacket for S2CHandshakeAckPacket {
    const WIRE_SIZE: usize = 24;

    fn encode(&self, dst: &mut [u8]) -> Result<usize, CodecError> {
        if dst.len() < Self::WIRE_SIZE {
            return Err(CodecError::BufferTooSmall);
        }
        let mut w = WireWriter::new(dst);
        w.write_u8(self.status as u8);
        w.write_u8(self.match_state as u8);
        w.write_u16(self.assigned_player_id);
        w.write_u32(self.server_tick_rate);
        w.write_u64(self.server_time_ms);
        w.write_u64(self.session_salt);
        Ok(Self::WIRE_SIZE)
    }

    fn decode(src: &[u8]) -> Result<Self, CodecError> {
        if src.len() < Self::WIRE_SIZE {
            return Err(CodecError::BufferTooSmall);
        }
        let mut r = WireReader::new(src);
        Ok(Self {
            status: HandshakeStatus::try_from(r.read_u8())?,
            match_state: MatchState::try_from(r.read_u8())?,
            assigned_player_id: r.read_u16(),
            server_tick_rate: r.read_u32(),
            server_time_ms: r.read_u64(),
            session_salt: r.read_u64(),
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct S2CMatchStatePacket {
    pub state: MatchState,
    pub reserved: u8,
    pub alive_players: u16,
    pub server_time_ms: u64,
}

impl Default for S2CMatchStatePacket {
    fn default() -> Self {
        Self {
            state: MatchState::Lobby,
            reserved: 0,
            alive_players: 0,
            server_time_ms: 0,
        }
    }
}

impl WirePacket for S2CMatchStatePacket {
    const WIRE_SIZE: usize = 12;

    fn encode(&self, dst: &mut [u8]) -> Result<usize, CodecError> {
        if dst.len() < Self::WIRE_SIZE {
            return Err(CodecError::BufferTooSmall);
        }
        let mut w = WireWriter::new(dst);
        w.write_u8(self.state as u8);
        w.write_u8(self.reserved);
        w.write_u16(self.alive_players);
        w.write_u64(self.server_time_ms);
        Ok(Self::WIRE_SIZE)
    }

    fn decode(src: &[u8]) -> Result<Self, CodecError> {
        if src.len() < Self::WIRE_SIZE {
            return Err(CodecError::BufferTooSmall);
        }
        let mut r = WireReader::new(src);
        Ok(Self {
            state: MatchState::try_from(r.read_u8())?,
            reserved: r.read_u8(),
            alive_players: r.read_u16(),
            server_time_ms: r.read_u64(),
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct HeartbeatPacket {
    pub client_time_ms: u64,
    pub challenge_nonce: u64,
    pub response_digest: [u8; 32],
}

impl WirePacket for HeartbeatPacket {
    const WIRE_SIZE: usize = 48;

    fn encode(&self, dst: &mut [u8]) -> Result<usize, CodecError> {
        if dst.len() < Self::WIRE_SIZE {
            return Err(CodecError::BufferTooSmall);
        }
        let mut w = WireWriter::new(dst);
        w.write_u64(self.client_time_ms);
        w.write_u64(self.challenge_nonce);
        w.write_bytes(&self.response_digest);
        Ok(Self::WIRE_SIZE)
    }

    fn decode(src: &[u8]) -> Result<Self, CodecError> {
        if src.len() < Self::WIRE_SIZE {
            return Err(CodecError::BufferTooSmall);
        }
        let mut r = WireReader::new(src);
        Ok(Self {
            client_time_ms: r.read_u64(),
            challenge_nonce: r.read_u64(),
            response_digest: r.read_array(),
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct S2CDisconnectPacket {
    pub reason: DisconnectReason,
    pub reserved0: u8,
    pub reserved1: u16,
}

impl Default for S2CDisconnectPacket {
    fn default() -> Self {
        Self {
            reason: DisconnectReason::ServerShutdown,
            reserved0: 0,
            reserved1: 0,
        }
    }
}

impl WirePacket for S2CDisconnectPacket {
    const WIRE_SIZE: usize = 4;

    fn encode(&self, dst: &mut [u8]) -> Result<usize, CodecError> {
        if dst.len() < Self::WIRE_SIZE {
            return Err(CodecError::BufferTooSmall);
        }
        let mut w = WireWriter::new(dst);
        w.write_u8(self.reason as u8);
        w.write_u8(self.reserved0);
        w.write_u16(self.reserved1);
        Ok(Self::WIRE_SIZE)
    }

    fn decode(src: &[u8]) -> Result<Self, CodecError> {
        if src.len() < Self::WIRE_SIZE {
            return Err(CodecError::BufferTooSmall);
        }
        let mut r = WireReader::new(src);
        Ok(Self {
            reason: DisconnectReason::try_from(r.read_u8())?,
            reserved0: r.read_u8(),
            reserved1: r.read_u16(),
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct C2SNetworkPingPacket {
    pub client_send_ms: u64,
    pub client_tick: u32,
}

impl WirePacket for C2SNetworkPingPacket {
    const WIRE_SIZE: usize = 12;

    fn encode(&self, dst: &mut [u8]) -> Result<usize, CodecError> {
        if dst.len() < Self::WIRE_SIZE {
            return Err(CodecError::BufferTooSmall);
        }
        let mut w = WireWriter::new(dst);
        w.write_u64(self.client_send_ms);
        w.write_u32(self.client_tick);
        Ok(Self::WIRE_SIZE)
    }

    fn decode(src: &[u8]) -> Result<Self, CodecError> {
        if src.len() < Self::WIRE_SIZE {
            return Err(CodecError::BufferTooSmall);
        }
        let mut r = WireReader::new(src);
        Ok(Self {
            client_send_ms: r.read_u64(),
            client_tick: r.read_u32(),
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct S2CNetworkPongPacket {
    pub client_send_ms: u64,
    pub server_recv_ms: u64,
    pub server_tick: u32,
    pub last_acked_snapshot: u32,
}

impl WirePacket for S2CNetworkPongPacket {
    const WIRE_SIZE: usize = 24;

    fn encode(&self, dst: &mut [u8]) -> Result<usize, CodecError> {
        if dst.len() < Self::WIRE_SIZE {
            return Err(CodecError::BufferTooSmall);
        }
        let mut w = WireWriter::new(dst);
        w.write_u64(self.client_send_ms);
        w.write_u64(self.server_recv_ms);
        w.write_u32(self.server_tick);
        w.write_u32(self.last_acked_snapshot);
        Ok(Self::WIRE_SIZE)
    }

    fn decode(src: &[u8]) -> Result<Self, CodecError> {
        if src.len() < Self::WIRE_SIZE {
            return Err(CodecError::BufferTooSmall);
        }
        let mut r = WireReader::new(src);
        Ok(Self {
            client_send_ms: r.read_u64(),
            server_recv_ms: r.read_u64(),
            server_tick: r.read_u32(),
            last_acked_snapshot: r.read_u32(),
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct C2SClientAckPacket {
    pub acked_snapshot_seq: u32,
    pub rtt_ms: u16,
    pub jitter_ms: u16,
    pub loss_permille: u16,
    pub reserved: u16,
}

impl WirePacket for C2SClientAckPacket {
    const WIRE_SIZE: usize = 12;

    fn encode(&self, dst: &mut [u8]) -> Result<usize, CodecError> {
        if dst.len() < Self::WIRE_SIZE {
            return Err(CodecError::BufferTooSmall);
        }
        let mut w = WireWriter::new(dst);
        w.write_u32(self.acked_snapshot_seq);
        w.write_u16(self.rtt_ms);
        w.write_u16(self.jitter_ms);
        w.write_u16(self.loss_permille);
        w.write_u16(self.reserved);
        Ok(Self::WIRE_SIZE)
    }

    fn decode(src: &[u8]) -> Result<Self, CodecError> {
        if src.len() < Self::WIRE_SIZE {
            return Err(CodecError::BufferTooSmall);
        }
        let mut r = WireReader::new(src);
        Ok(Self {
            acked_snapshot_seq: r.read_u32(),
            rtt_ms: r.read_u16(),
            jitter_ms: r.read_u16(),
            loss_permille: r.read_u16(),
            reserved: r.read_u16(),
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct S2CNetStatsPacket {
    pub tick_rate: u16,
    pub active_players: u16,
    pub alive_players: u16,
    pub your_rtt_ms: u16,
    pub your_jitter_ms: u16,
    pub your_loss_permille: u16,
    pub server_tick: u32,
    pub avg_tick_time_ms: f32,
    pub server_tx_bytes_per_sec: u32,
}

impl Default for S2CNetStatsPacket {
    fn default() -> Self {
        Self {
            tick_rate: 60,
            active_players: 0,
            alive_players: 0,
            your_rtt_ms: 0,
            your_jitter_ms: 0,
            your_loss_permille: 0,
            server_tick: 0,
            avg_tick_time_ms: 16.66,
            server_tx_bytes_per_sec: 0,
        }
    }
}

impl WirePacket for S2CNetStatsPacket {
    const WIRE_SIZE: usize = 24;

    fn encode(&self, dst: &mut [u8]) -> Result<usize, CodecError> {
        if dst.len() < Self::WIRE_SIZE {
            return Err(CodecError::BufferTooSmall);
        }
        let mut w = WireWriter::new(dst);
        w.write_u16(self.tick_rate);
        w.write_u16(self.active_players);
        w.write_u16(self.alive_players);
        w.write_u16(self.your_rtt_ms);
        w.write_u16(self.your_jitter_ms);
        w.write_u16(self.your_loss_permille);
        w.write_u32(self.server_tick);
        w.write_f32(self.avg_tick_time_ms);
        w.write_u32(self.server_tx_bytes_per_sec);
        Ok(Self::WIRE_SIZE)
    }

    fn decode(src: &[u8]) -> Result<Self, CodecError> {
        if src.len() < Self::WIRE_SIZE {
            return Err(CodecError::BufferTooSmall);
        }
        let mut r = WireReader::new(src);
        Ok(Self {
            tick_rate: r.read_u16(),
            active_players: r.read_u16(),
            alive_players: r.read_u16(),
            your_rtt_ms: r.read_u16(),
            your_jitter_ms: r.read_u16(),
            your_loss_permille: r.read_u16(),
            server_tick: r.read_u32(),
            avg_tick_time_ms: r.read_f32(),
            server_tx_bytes_per_sec: r.read_u32(),
        })
    }
}

// -----------------------------------------------------------------------------
// Channel 1: Movement & Stance State Packets
// -----------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct C2SPlayerInputPacket {
    pub input_sequence: u32,
    pub client_tick: u32,
    pub position: Vec3f,
    pub velocity: Vec3i16,
    pub yaw_quantized: u16,
    pub pitch_quantized: u16,
    pub stance_flags: u16,
    pub current_stamina: u8,
    pub slide_phase: u8,
    pub equipped_weapon_id: u16,
}

impl Default for C2SPlayerInputPacket {
    fn default() -> Self {
        Self {
            input_sequence: 0,
            client_tick: 0,
            position: Vec3f::default(),
            velocity: Vec3i16::default(),
            yaw_quantized: 0,
            pitch_quantized: 0,
            stance_flags: stance_flags::FLAG_NONE,
            current_stamina: 100,
            slide_phase: 0,
            equipped_weapon_id: 0,
        }
    }
}

impl WirePacket for C2SPlayerInputPacket {
    const WIRE_SIZE: usize = 36;

    fn encode(&self, dst: &mut [u8]) -> Result<usize, CodecError> {
        if dst.len() < Self::WIRE_SIZE {
            return Err(CodecError::BufferTooSmall);
        }
        let mut w = WireWriter::new(dst);
        w.write_u32(self.input_sequence);
        w.write_u32(self.client_tick);
        self.position.encode(&mut w.buf[w.pos..])?;
        w.pos += Vec3f::WIRE_SIZE;
        self.velocity.encode(&mut w.buf[w.pos..])?;
        w.pos += Vec3i16::WIRE_SIZE;
        w.write_u16(self.yaw_quantized);
        w.write_u16(self.pitch_quantized);
        w.write_u16(self.stance_flags);
        w.write_u8(self.current_stamina);
        w.write_u8(self.slide_phase);
        w.write_u16(self.equipped_weapon_id);
        Ok(Self::WIRE_SIZE)
    }

    fn decode(src: &[u8]) -> Result<Self, CodecError> {
        if src.len() < Self::WIRE_SIZE {
            return Err(CodecError::BufferTooSmall);
        }
        let mut r = WireReader::new(src);
        let input_sequence = r.read_u32();
        let client_tick = r.read_u32();
        let position = Vec3f::decode(&r.buf[r.pos..])?;
        r.pos += Vec3f::WIRE_SIZE;
        let velocity = Vec3i16::decode(&r.buf[r.pos..])?;
        r.pos += Vec3i16::WIRE_SIZE;
        Ok(Self {
            input_sequence,
            client_tick,
            position,
            velocity,
            yaw_quantized: r.read_u16(),
            pitch_quantized: r.read_u16(),
            stance_flags: r.read_u16(),
            current_stamina: r.read_u8(),
            slide_phase: r.read_u8(),
            equipped_weapon_id: r.read_u16(),
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct S2CPlayerStatePacket {
    pub player_id: u16,
    pub stance_flags: u16,
    pub last_acked_input: u32,
    pub position: Vec3f,
    pub velocity: Vec3i16,
    pub yaw_quantized: u16,
    pub pitch_quantized: u16,
    pub current_stamina: u8,
    pub health: u8,
    pub radiation: u8,
    pub slide_phase: u8,
    pub equipped_weapon_id: u16,
}

impl Default for S2CPlayerStatePacket {
    fn default() -> Self {
        Self {
            player_id: INVALID_PLAYER_ID,
            stance_flags: stance_flags::FLAG_NONE,
            last_acked_input: 0,
            position: Vec3f::default(),
            velocity: Vec3i16::default(),
            yaw_quantized: 0,
            pitch_quantized: 0,
            current_stamina: 100,
            health: 100,
            radiation: 0,
            slide_phase: 0,
            equipped_weapon_id: 0,
        }
    }
}

impl WirePacket for S2CPlayerStatePacket {
    const WIRE_SIZE: usize = 36;

    fn encode(&self, dst: &mut [u8]) -> Result<usize, CodecError> {
        if dst.len() < Self::WIRE_SIZE {
            return Err(CodecError::BufferTooSmall);
        }
        let mut w = WireWriter::new(dst);
        w.write_u16(self.player_id);
        w.write_u16(self.stance_flags);
        w.write_u32(self.last_acked_input);
        self.position.encode(&mut w.buf[w.pos..])?;
        w.pos += Vec3f::WIRE_SIZE;
        self.velocity.encode(&mut w.buf[w.pos..])?;
        w.pos += Vec3i16::WIRE_SIZE;
        w.write_u16(self.yaw_quantized);
        w.write_u16(self.pitch_quantized);
        w.write_u8(self.current_stamina);
        w.write_u8(self.health);
        w.write_u8(self.radiation);
        w.write_u8(self.slide_phase);
        w.write_u16(self.equipped_weapon_id);
        Ok(Self::WIRE_SIZE)
    }

    fn decode(src: &[u8]) -> Result<Self, CodecError> {
        if src.len() < Self::WIRE_SIZE {
            return Err(CodecError::BufferTooSmall);
        }
        let mut r = WireReader::new(src);
        let player_id = r.read_u16();
        let stance_flags = r.read_u16();
        let last_acked_input = r.read_u32();
        let position = Vec3f::decode(&r.buf[r.pos..])?;
        r.pos += Vec3f::WIRE_SIZE;
        let velocity = Vec3i16::decode(&r.buf[r.pos..])?;
        r.pos += Vec3i16::WIRE_SIZE;
        Ok(Self {
            player_id,
            stance_flags,
            last_acked_input,
            position,
            velocity,
            yaw_quantized: r.read_u16(),
            pitch_quantized: r.read_u16(),
            current_stamina: r.read_u8(),
            health: r.read_u8(),
            radiation: r.read_u8(),
            slide_phase: r.read_u8(),
            equipped_weapon_id: r.read_u16(),
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct S2CPlayerStateBatchHeader {
    pub snapshot_seq: u32,
    pub server_time_ms: u64,
    pub observer_id: u16,
    pub entry_count: u16,
}

impl Default for S2CPlayerStateBatchHeader {
    fn default() -> Self {
        Self {
            snapshot_seq: 0,
            server_time_ms: 0,
            observer_id: INVALID_PLAYER_ID,
            entry_count: 0,
        }
    }
}

impl WirePacket for S2CPlayerStateBatchHeader {
    const WIRE_SIZE: usize = STATE_BATCH_PAYLOAD_HEADER_BYTES;

    fn encode(&self, dst: &mut [u8]) -> Result<usize, CodecError> {
        if dst.len() < Self::WIRE_SIZE {
            return Err(CodecError::BufferTooSmall);
        }
        let mut w = WireWriter::new(dst);
        w.write_u32(self.snapshot_seq);
        w.write_u64(self.server_time_ms);
        w.write_u16(self.observer_id);
        w.write_u16(self.entry_count);
        Ok(Self::WIRE_SIZE)
    }

    fn decode(src: &[u8]) -> Result<Self, CodecError> {
        if src.len() < Self::WIRE_SIZE {
            return Err(CodecError::BufferTooSmall);
        }
        let mut r = WireReader::new(src);
        Ok(Self {
            snapshot_seq: r.read_u32(),
            server_time_ms: r.read_u64(),
            observer_id: r.read_u16(),
            entry_count: r.read_u16(),
        })
    }
}

// -----------------------------------------------------------------------------
// Channel 2: Combat, World Loot, Loadout, Emission & Anti-Camping
// -----------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct C2SWeaponFirePacket {
    pub shot_sequence: u32,
    pub client_tick: u32,
    pub weapon_id: u16,
    pub fire_mode: u8,
    pub ammo_remaining: u8,
    pub muzzle_origin: Vec3f,
    pub aim_direction: Vec3f,
    pub client_render_timestamp_ms: u64,
}

impl WirePacket for C2SWeaponFirePacket {
    const WIRE_SIZE: usize = 44;

    fn encode(&self, dst: &mut [u8]) -> Result<usize, CodecError> {
        if dst.len() < Self::WIRE_SIZE {
            return Err(CodecError::BufferTooSmall);
        }
        let mut w = WireWriter::new(dst);
        w.write_u32(self.shot_sequence);
        w.write_u32(self.client_tick);
        w.write_u16(self.weapon_id);
        w.write_u8(self.fire_mode);
        w.write_u8(self.ammo_remaining);
        self.muzzle_origin.encode(&mut w.buf[w.pos..])?;
        w.pos += Vec3f::WIRE_SIZE;
        self.aim_direction.encode(&mut w.buf[w.pos..])?;
        w.pos += Vec3f::WIRE_SIZE;
        w.write_u64(self.client_render_timestamp_ms);
        Ok(Self::WIRE_SIZE)
    }

    fn decode(src: &[u8]) -> Result<Self, CodecError> {
        if src.len() < Self::WIRE_SIZE {
            return Err(CodecError::BufferTooSmall);
        }
        let mut r = WireReader::new(src);
        let shot_sequence = r.read_u32();
        let client_tick = r.read_u32();
        let weapon_id = r.read_u16();
        let fire_mode = r.read_u8();
        let ammo_remaining = r.read_u8();
        let muzzle_origin = Vec3f::decode(&r.buf[r.pos..])?;
        r.pos += Vec3f::WIRE_SIZE;
        let aim_direction = Vec3f::decode(&r.buf[r.pos..])?;
        r.pos += Vec3f::WIRE_SIZE;
        let client_render_timestamp_ms = r.read_u64();
        Ok(Self {
            shot_sequence,
            client_tick,
            weapon_id,
            fire_mode,
            ammo_remaining,
            muzzle_origin,
            aim_direction,
            client_render_timestamp_ms,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct S2CHitConfirmPacket {
    pub attacker_id: u16,
    pub victim_id: u16,
    pub damage_dealt: u16,
    pub victim_health_after: u16,
    pub hit_zone: HitZone,
    pub is_kill: u8,
    pub reserved: u16,
}

impl Default for S2CHitConfirmPacket {
    fn default() -> Self {
        Self {
            attacker_id: INVALID_PLAYER_ID,
            victim_id: INVALID_PLAYER_ID,
            damage_dealt: 0,
            victim_health_after: 0,
            hit_zone: HitZone::None,
            is_kill: 0,
            reserved: 0,
        }
    }
}

impl WirePacket for S2CHitConfirmPacket {
    const WIRE_SIZE: usize = 12;

    fn encode(&self, dst: &mut [u8]) -> Result<usize, CodecError> {
        if dst.len() < Self::WIRE_SIZE {
            return Err(CodecError::BufferTooSmall);
        }
        let mut w = WireWriter::new(dst);
        w.write_u16(self.attacker_id);
        w.write_u16(self.victim_id);
        w.write_u16(self.damage_dealt);
        w.write_u16(self.victim_health_after);
        w.write_u8(self.hit_zone as u8);
        w.write_u8(self.is_kill);
        w.write_u16(self.reserved);
        Ok(Self::WIRE_SIZE)
    }

    fn decode(src: &[u8]) -> Result<Self, CodecError> {
        if src.len() < Self::WIRE_SIZE {
            return Err(CodecError::BufferTooSmall);
        }
        let mut r = WireReader::new(src);
        Ok(Self {
            attacker_id: r.read_u16(),
            victim_id: r.read_u16(),
            damage_dealt: r.read_u16(),
            victim_health_after: r.read_u16(),
            hit_zone: HitZone::try_from(r.read_u8())?,
            is_kill: r.read_u8(),
            reserved: r.read_u16(),
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct C2SLootInteractPacket {
    pub loot_instance_id: u32,
    pub client_tick: u32,
}

impl WirePacket for C2SLootInteractPacket {
    const WIRE_SIZE: usize = 8;

    fn encode(&self, dst: &mut [u8]) -> Result<usize, CodecError> {
        if dst.len() < Self::WIRE_SIZE {
            return Err(CodecError::BufferTooSmall);
        }
        let mut w = WireWriter::new(dst);
        w.write_u32(self.loot_instance_id);
        w.write_u32(self.client_tick);
        Ok(Self::WIRE_SIZE)
    }

    fn decode(src: &[u8]) -> Result<Self, CodecError> {
        if src.len() < Self::WIRE_SIZE {
            return Err(CodecError::BufferTooSmall);
        }
        let mut r = WireReader::new(src);
        Ok(Self {
            loot_instance_id: r.read_u32(),
            client_tick: r.read_u32(),
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct S2CLootSpawnBatchPacket {
    pub batch_index: u16,
    pub item_count: u16,
    pub items: [WorldLootItem; LOOT_BATCH_CAPACITY],
}

impl Default for S2CLootSpawnBatchPacket {
    fn default() -> Self {
        Self {
            batch_index: 0,
            item_count: 0,
            items: [WorldLootItem::default(); LOOT_BATCH_CAPACITY],
        }
    }
}

impl WirePacket for S2CLootSpawnBatchPacket {
    const WIRE_SIZE: usize = 844;

    fn encode(&self, dst: &mut [u8]) -> Result<usize, CodecError> {
        if dst.len() < Self::WIRE_SIZE {
            return Err(CodecError::BufferTooSmall);
        }
        let mut w = WireWriter::new(dst);
        w.write_u16(self.batch_index);
        w.write_u16(self.item_count);
        for item in &self.items {
            item.encode(&mut w.buf[w.pos..])?;
            w.pos += WorldLootItem::WIRE_SIZE;
        }
        Ok(Self::WIRE_SIZE)
    }

    fn decode(src: &[u8]) -> Result<Self, CodecError> {
        if src.len() < Self::WIRE_SIZE {
            return Err(CodecError::BufferTooSmall);
        }
        let mut r = WireReader::new(src);
        let batch_index = r.read_u16();
        let item_count = r.read_u16();
        let mut items = [WorldLootItem::default(); LOOT_BATCH_CAPACITY];
        for item in &mut items {
            *item = WorldLootItem::decode(&r.buf[r.pos..])?;
            r.pos += WorldLootItem::WIRE_SIZE;
        }
        Ok(Self {
            batch_index,
            item_count,
            items,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct S2CLootStateUpdatePacket {
    pub loot_instance_id: u32,
    pub looter_player_id: u16,
    pub is_looted: u8,
    pub reserved: u8,
}

impl Default for S2CLootStateUpdatePacket {
    fn default() -> Self {
        Self {
            loot_instance_id: 0,
            looter_player_id: INVALID_PLAYER_ID,
            is_looted: 0,
            reserved: 0,
        }
    }
}

impl WirePacket for S2CLootStateUpdatePacket {
    const WIRE_SIZE: usize = 8;

    fn encode(&self, dst: &mut [u8]) -> Result<usize, CodecError> {
        if dst.len() < Self::WIRE_SIZE {
            return Err(CodecError::BufferTooSmall);
        }
        let mut w = WireWriter::new(dst);
        w.write_u32(self.loot_instance_id);
        w.write_u16(self.looter_player_id);
        w.write_u8(self.is_looted);
        w.write_u8(self.reserved);
        Ok(Self::WIRE_SIZE)
    }

    fn decode(src: &[u8]) -> Result<Self, CodecError> {
        if src.len() < Self::WIRE_SIZE {
            return Err(CodecError::BufferTooSmall);
        }
        let mut r = WireReader::new(src);
        Ok(Self {
            loot_instance_id: r.read_u32(),
            looter_player_id: r.read_u16(),
            is_looted: r.read_u8(),
            reserved: r.read_u8(),
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct S2CLoadoutSyncPacket {
    pub target_player_id: u16,
    pub health: u8,
    pub radiation: u8,
    pub loadout: PlayerLoadout,
}

impl Default for S2CLoadoutSyncPacket {
    fn default() -> Self {
        Self {
            target_player_id: INVALID_PLAYER_ID,
            health: 100,
            radiation: 0,
            loadout: PlayerLoadout::default(),
        }
    }
}

impl WirePacket for S2CLoadoutSyncPacket {
    const WIRE_SIZE: usize = 24;

    fn encode(&self, dst: &mut [u8]) -> Result<usize, CodecError> {
        if dst.len() < Self::WIRE_SIZE {
            return Err(CodecError::BufferTooSmall);
        }
        let mut w = WireWriter::new(dst);
        w.write_u16(self.target_player_id);
        w.write_u8(self.health);
        w.write_u8(self.radiation);
        self.loadout.encode(&mut w.buf[w.pos..])?;
        Ok(Self::WIRE_SIZE)
    }

    fn decode(src: &[u8]) -> Result<Self, CodecError> {
        if src.len() < Self::WIRE_SIZE {
            return Err(CodecError::BufferTooSmall);
        }
        let mut r = WireReader::new(src);
        let target_player_id = r.read_u16();
        let health = r.read_u8();
        let radiation = r.read_u8();
        let loadout = PlayerLoadout::decode(&r.buf[r.pos..])?;
        Ok(Self {
            target_player_id,
            health,
            radiation,
            loadout,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct S2CEmissionZonePacket {
    pub phase: u8,
    pub state: EmissionState,
    pub alive_players: u16,
    pub current_center: Vec2f,
    pub current_radius: f32,
    pub target_center: Vec2f,
    pub target_radius: f32,
    pub time_remaining_sec: f32,
}

impl Default for S2CEmissionZonePacket {
    fn default() -> Self {
        Self {
            phase: 0,
            state: EmissionState::Waiting,
            alive_players: 0,
            current_center: Vec2f::default(),
            current_radius: 0.0,
            target_center: Vec2f::default(),
            target_radius: 0.0,
            time_remaining_sec: 0.0,
        }
    }
}

impl WirePacket for S2CEmissionZonePacket {
    const WIRE_SIZE: usize = 32;

    fn encode(&self, dst: &mut [u8]) -> Result<usize, CodecError> {
        if dst.len() < Self::WIRE_SIZE {
            return Err(CodecError::BufferTooSmall);
        }
        let mut w = WireWriter::new(dst);
        w.write_u8(self.phase);
        w.write_u8(self.state as u8);
        w.write_u16(self.alive_players);
        self.current_center.encode(&mut w.buf[w.pos..])?;
        w.pos += Vec2f::WIRE_SIZE;
        w.write_f32(self.current_radius);
        self.target_center.encode(&mut w.buf[w.pos..])?;
        w.pos += Vec2f::WIRE_SIZE;
        w.write_f32(self.target_radius);
        w.write_f32(self.time_remaining_sec);
        Ok(Self::WIRE_SIZE)
    }

    fn decode(src: &[u8]) -> Result<Self, CodecError> {
        if src.len() < Self::WIRE_SIZE {
            return Err(CodecError::BufferTooSmall);
        }
        let mut r = WireReader::new(src);
        let phase = r.read_u8();
        let state = EmissionState::try_from(r.read_u8())?;
        let alive_players = r.read_u16();
        let current_center = Vec2f::decode(&r.buf[r.pos..])?;
        r.pos += Vec2f::WIRE_SIZE;
        let current_radius = r.read_f32();
        let target_center = Vec2f::decode(&r.buf[r.pos..])?;
        r.pos += Vec2f::WIRE_SIZE;
        let target_radius = r.read_f32();
        let time_remaining_sec = r.read_f32();
        Ok(Self {
            phase,
            state,
            alive_players,
            current_center,
            current_radius,
            target_center,
            target_radius,
            time_remaining_sec,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct S2CAntiCampEventPacket {
    pub event_type: AntiCampType,
    pub severity: u8,
    pub target_player_id: u16,
    pub world_location: Vec3f,
    pub radius_meters: f32,
    pub duration_sec: f32,
}

impl Default for S2CAntiCampEventPacket {
    fn default() -> Self {
        Self {
            event_type: AntiCampType::PdaRadioPing,
            severity: 1,
            target_player_id: INVALID_PLAYER_ID,
            world_location: Vec3f::default(),
            radius_meters: 5.0,
            duration_sec: 15.0,
        }
    }
}

impl WirePacket for S2CAntiCampEventPacket {
    const WIRE_SIZE: usize = 24;

    fn encode(&self, dst: &mut [u8]) -> Result<usize, CodecError> {
        if dst.len() < Self::WIRE_SIZE {
            return Err(CodecError::BufferTooSmall);
        }
        let mut w = WireWriter::new(dst);
        w.write_u8(self.event_type as u8);
        w.write_u8(self.severity);
        w.write_u16(self.target_player_id);
        self.world_location.encode(&mut w.buf[w.pos..])?;
        w.pos += Vec3f::WIRE_SIZE;
        w.write_f32(self.radius_meters);
        w.write_f32(self.duration_sec);
        Ok(Self::WIRE_SIZE)
    }

    fn decode(src: &[u8]) -> Result<Self, CodecError> {
        if src.len() < Self::WIRE_SIZE {
            return Err(CodecError::BufferTooSmall);
        }
        let mut r = WireReader::new(src);
        let event_type = AntiCampType::try_from(r.read_u8())?;
        let severity = r.read_u8();
        let target_player_id = r.read_u16();
        let world_location = Vec3f::decode(&r.buf[r.pos..])?;
        r.pos += Vec3f::WIRE_SIZE;
        let radius_meters = r.read_f32();
        let duration_sec = r.read_f32();
        Ok(Self {
            event_type,
            severity,
            target_player_id,
            world_location,
            radius_meters,
            duration_sec,
        })
    }
}

// -----------------------------------------------------------------------------
// Compile-time FNV-1a Protocol Build Hash (matches computeProtocolBuildHash)
// -----------------------------------------------------------------------------

pub const fn compute_protocol_build_hash() -> u32 {
    const FNV_OFFSET: u32 = 2_166_136_261;
    const FNV_PRIME: u32 = 16_777_619;

    const fn mix(mut h: u32, v: u32) -> u32 {
        let bytes = v.to_le_bytes();
        let mut i = 0;
        while i < 4 {
            h ^= bytes[i] as u32;
            h = h.wrapping_mul(FNV_PRIME);
            i += 1;
        }
        h
    }

    let mut h = FNV_OFFSET;
    h = mix(h, PROTOCOL_MAGIC as u32);
    h = mix(h, PROTOCOL_VERSION as u32);
    h = mix(h, PacketHeader::WIRE_SIZE as u32);
    h = mix(h, C2SHelloPacket::WIRE_SIZE as u32);
    h = mix(h, S2CAuthChallengePacket::WIRE_SIZE as u32);
    h = mix(h, C2SAuthResponsePacket::WIRE_SIZE as u32);
    h = mix(h, C2SPlayerInputPacket::WIRE_SIZE as u32);
    h = mix(h, S2CPlayerStatePacket::WIRE_SIZE as u32);
    h = mix(h, C2SWeaponFirePacket::WIRE_SIZE as u32);
    h = mix(h, S2CHitConfirmPacket::WIRE_SIZE as u32);
    h = mix(h, S2CLootSpawnBatchPacket::WIRE_SIZE as u32);
    h = mix(h, S2CPlayerStateBatchHeader::WIRE_SIZE as u32);
    h = mix(h, C2SNetworkPingPacket::WIRE_SIZE as u32);
    h = mix(h, S2CNetworkPongPacket::WIRE_SIZE as u32);
    h = mix(h, C2SClientAckPacket::WIRE_SIZE as u32);
    h = mix(h, S2CNetStatsPacket::WIRE_SIZE as u32);
    h
}

pub const PROTOCOL_BUILD_HASH: u32 = compute_protocol_build_hash();

// -----------------------------------------------------------------------------
// Zero-Allocation Packet & Batch Serialization / Parsing
// -----------------------------------------------------------------------------

/// Serializes `PacketHeader` + `payload` into `out_buf` with zero heap allocation.
pub fn serialize_packet<P: WirePacket>(
    out_buf: &mut [u8],
    packet_type: PacketType,
    channel: NetworkChannel,
    sequence_number: u32,
    timestamp_ms: u64,
    payload: &P,
) -> Result<usize, CodecError> {
    let total_size = PACKET_HEADER_SIZE
        .checked_add(P::WIRE_SIZE)
        .ok_or(CodecError::PacketExceedsMtu(usize::MAX))?;
    if total_size > MAX_PACKET_BYTES {
        return Err(CodecError::PacketExceedsMtu(total_size));
    }
    if out_buf.len() < total_size {
        return Err(CodecError::BufferTooSmall);
    }

    let header = PacketHeader {
        magic: PROTOCOL_MAGIC,
        version: PROTOCOL_VERSION,
        packet_type,
        channel,
        payload_size: P::WIRE_SIZE as u16,
        sequence_number,
        timestamp_ms,
    };

    header.encode(&mut out_buf[..PACKET_HEADER_SIZE])?;
    payload.encode(&mut out_buf[PACKET_HEADER_SIZE..total_size])?;
    Ok(total_size)
}

/// Parses and validates a Protocol v3 `PacketHeader` from a UDP datagram.
pub fn parse_header(datagram: &[u8]) -> Result<PacketHeader, CodecError> {
    if datagram.len() > MAX_PACKET_BYTES {
        return Err(CodecError::PacketExceedsMtu(datagram.len()));
    }
    if datagram.len() < PACKET_HEADER_SIZE {
        return Err(CodecError::BufferTooSmall);
    }
    let magic = u16::from_le_bytes([datagram[0], datagram[1]]);
    if magic != PROTOCOL_MAGIC {
        return Err(CodecError::InvalidMagic(magic));
    }
    let version = u16::from_le_bytes([datagram[2], datagram[3]]);
    if version != PROTOCOL_VERSION {
        return Err(CodecError::UnsupportedVersion(version));
    }

    let header = PacketHeader::decode(&datagram[..PACKET_HEADER_SIZE])?;
    let total_required = PACKET_HEADER_SIZE + usize::from(header.payload_size);
    if total_required > MAX_PACKET_BYTES {
        return Err(CodecError::PacketExceedsMtu(total_required));
    }
    if datagram.len() < total_required {
        return Err(CodecError::TruncatedPayload);
    }
    Ok(header)
}

/// Parses a fixed-size `WirePacket` payload from `datagram` after `parse_header`.
pub fn parse_payload<P: WirePacket>(
    datagram: &[u8],
    header: &PacketHeader,
) -> Result<P, CodecError> {
    let actual = usize::from(header.payload_size);
    if actual != P::WIRE_SIZE {
        return Err(CodecError::PayloadSizeMismatch {
            expected: P::WIRE_SIZE,
            actual,
        });
    }
    let total_required = PACKET_HEADER_SIZE + P::WIRE_SIZE;
    if datagram.len() < total_required {
        return Err(CodecError::TruncatedPayload);
    }
    P::decode(&datagram[PACKET_HEADER_SIZE..total_required])
}

/// Serializes `PacketHeader` + `S2CPlayerStateBatchHeader` + up to
/// `SNAPSHOT_BATCH_MAX_ENTRIES` packed `S2CPlayerStatePacket` entries into `out_buf`.
pub fn serialize_player_state_batch(
    out_buf: &mut [u8],
    sequence_number: u32,
    timestamp_ms: u64,
    snapshot_seq: u32,
    observer_id: u16,
    entries: &[S2CPlayerStatePacket],
) -> Result<usize, CodecError> {
    let count = entries.len().min(SNAPSHOT_BATCH_MAX_ENTRIES);
    let payload_size = STATE_BATCH_PAYLOAD_HEADER_BYTES + count * S2CPlayerStatePacket::WIRE_SIZE;
    let total_size = PACKET_HEADER_SIZE + payload_size;
    if out_buf.len() < total_size {
        return Err(CodecError::BufferTooSmall);
    }

    let header = PacketHeader {
        magic: PROTOCOL_MAGIC,
        version: PROTOCOL_VERSION,
        packet_type: PacketType::S2CPlayerStateBatch,
        channel: NetworkChannel::Movement,
        payload_size: payload_size as u16,
        sequence_number,
        timestamp_ms,
    };
    let batch_header = S2CPlayerStateBatchHeader {
        snapshot_seq,
        server_time_ms: timestamp_ms,
        observer_id,
        entry_count: count as u16,
    };

    header.encode(&mut out_buf[..PACKET_HEADER_SIZE])?;
    batch_header.encode(
        &mut out_buf[PACKET_HEADER_SIZE..PACKET_HEADER_SIZE + STATE_BATCH_PAYLOAD_HEADER_BYTES],
    )?;

    let mut offset = PACKET_HEADER_SIZE + STATE_BATCH_PAYLOAD_HEADER_BYTES;
    for entry in entries.iter().take(count) {
        entry.encode(&mut out_buf[offset..offset + S2CPlayerStatePacket::WIRE_SIZE])?;
        offset += S2CPlayerStatePacket::WIRE_SIZE;
    }

    Ok(total_size)
}

/// Validates and views a variable-length `S2CPlayerStateBatch` datagram without allocation.
pub fn parse_player_state_batch<'a>(
    datagram: &'a [u8],
    header: &PacketHeader,
) -> Result<(S2CPlayerStateBatchHeader, &'a [u8]), CodecError> {
    let payload_size = usize::from(header.payload_size);
    if payload_size < STATE_BATCH_PAYLOAD_HEADER_BYTES {
        return Err(CodecError::PayloadSizeMismatch {
            expected: STATE_BATCH_PAYLOAD_HEADER_BYTES,
            actual: payload_size,
        });
    }
    if datagram.len() < PACKET_HEADER_SIZE + payload_size {
        return Err(CodecError::TruncatedPayload);
    }

    let batch_header = S2CPlayerStateBatchHeader::decode(
        &datagram[PACKET_HEADER_SIZE..PACKET_HEADER_SIZE + STATE_BATCH_PAYLOAD_HEADER_BYTES],
    )?;

    if usize::from(batch_header.entry_count) > SNAPSHOT_BATCH_MAX_ENTRIES {
        return Err(CodecError::InvalidBatchEntryCount(batch_header.entry_count));
    }

    let entries_bytes_len = usize::from(batch_header.entry_count) * S2CPlayerStatePacket::WIRE_SIZE;
    let expected = STATE_BATCH_PAYLOAD_HEADER_BYTES + entries_bytes_len;
    if payload_size != expected {
        return Err(CodecError::PayloadSizeMismatch {
            expected,
            actual: payload_size,
        });
    }

    let start = PACKET_HEADER_SIZE + STATE_BATCH_PAYLOAD_HEADER_BYTES;
    Ok((batch_header, &datagram[start..start + entries_bytes_len]))
}

/// Decodes packed `S2CPlayerStatePacket` entries into a caller-provided slice.
pub fn extract_player_state_batch_entries(
    entries_bytes: &[u8],
    entry_count: u16,
    out_entries: &mut [S2CPlayerStatePacket],
) -> Result<usize, CodecError> {
    let declared_count = usize::from(entry_count);
    let declared_needed = declared_count
        .checked_mul(S2CPlayerStatePacket::WIRE_SIZE)
        .ok_or(CodecError::TruncatedPayload)?;
    if entries_bytes.len() < declared_needed {
        return Err(CodecError::TruncatedPayload);
    }
    let count = declared_count.min(out_entries.len());
    for (i, slot) in out_entries.iter_mut().take(count).enumerate() {
        let start = i * S2CPlayerStatePacket::WIRE_SIZE;
        *slot = S2CPlayerStatePacket::decode(
            &entries_bytes[start..start + S2CPlayerStatePacket::WIRE_SIZE],
        )?;
    }
    Ok(count)
}

// -----------------------------------------------------------------------------
// Quantization Helpers (matching Shared/NetworkPackets.hpp)
// -----------------------------------------------------------------------------

pub fn quantize_yaw(yaw_degrees: f32) -> u16 {
    let mut wrapped = yaw_degrees - 360.0 * ((yaw_degrees / 360.0) as i32 as f32);
    if wrapped < 0.0 {
        wrapped += 360.0;
    }
    ((wrapped / 360.0) * 65_535.0 + 0.5) as u16
}

pub fn dequantize_yaw(q: u16) -> f32 {
    (f32::from(q) / 65_535.0) * 360.0
}

pub fn quantize_pitch(pitch_degrees: f32) -> u16 {
    let clamped = pitch_degrees.clamp(-90.0, 90.0);
    (((clamped + 90.0) / 180.0) * 65_535.0 + 0.5) as u16
}

pub fn dequantize_pitch(q: u16) -> f32 {
    (f32::from(q) / 65_535.0) * 180.0 - 90.0
}

pub fn quantize_velocity(vx: f32, vy: f32, vz: f32) -> Vec3i16 {
    let clamp_i16 = |v: f32| -> i16 {
        if v > 32_767.0 {
            32_767
        } else if v < -32_767.0 {
            -32_767
        } else {
            v as i16
        }
    };
    Vec3i16 {
        vx: clamp_i16(vx),
        vy: clamp_i16(vy),
        vz: clamp_i16(vz),
    }
}

// -----------------------------------------------------------------------------
// Unit Tests
// -----------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wire_constants_match_cpp() {
        assert_eq!(PROTOCOL_MAGIC, 0x4352);
        assert_eq!(PROTOCOL_VERSION, 3);
        assert_eq!(MAX_PACKET_BYTES, 1200);
        assert_eq!(INVALID_PLAYER_ID, 0xFFFF);
        assert_eq!(MAX_LOBBY_PLAYERS, 100);
        assert_eq!(LOOT_BATCH_CAPACITY, 40);
        assert_eq!(SNAPSHOT_BATCH_MAX_ENTRIES, 24);
        assert_eq!(PACKET_HEADER_SIZE, 20);
        assert_eq!(STATE_BATCH_PAYLOAD_HEADER_BYTES, 16);
        assert_eq!(MAX_STATE_BATCH_DATAGRAM_BYTES, 900);
    }

    #[test]
    fn wire_sizes_match_cpp_static_asserts() {
        assert_eq!(Vec3f::WIRE_SIZE, 12);
        assert_eq!(Vec2f::WIRE_SIZE, 8);
        assert_eq!(Vec3i16::WIRE_SIZE, 6);
        assert_eq!(PlayerLoadout::WIRE_SIZE, 20);
        assert_eq!(WorldLootItem::WIRE_SIZE, 21);
        assert_eq!(PacketHeader::WIRE_SIZE, 20);
        assert_eq!(C2SHelloPacket::WIRE_SIZE, 76);
        assert_eq!(S2CAuthChallengePacket::WIRE_SIZE, 24);
        assert_eq!(C2SAuthResponsePacket::WIRE_SIZE, 56);
        assert_eq!(C2SHandshakePacket::WIRE_SIZE, 80);
        assert_eq!(S2CHandshakeAckPacket::WIRE_SIZE, 24);
        assert_eq!(S2CMatchStatePacket::WIRE_SIZE, 12);
        assert_eq!(HeartbeatPacket::WIRE_SIZE, 48);
        assert_eq!(S2CDisconnectPacket::WIRE_SIZE, 4);
        assert_eq!(C2SNetworkPingPacket::WIRE_SIZE, 12);
        assert_eq!(S2CNetworkPongPacket::WIRE_SIZE, 24);
        assert_eq!(C2SClientAckPacket::WIRE_SIZE, 12);
        assert_eq!(S2CNetStatsPacket::WIRE_SIZE, 24);
        assert_eq!(C2SPlayerInputPacket::WIRE_SIZE, 36);
        assert_eq!(S2CPlayerStatePacket::WIRE_SIZE, 36);
        assert_eq!(S2CPlayerStateBatchHeader::WIRE_SIZE, 16);
        assert_eq!(C2SWeaponFirePacket::WIRE_SIZE, 44);
        assert_eq!(S2CHitConfirmPacket::WIRE_SIZE, 12);
        assert_eq!(C2SLootInteractPacket::WIRE_SIZE, 8);
        assert_eq!(S2CLootSpawnBatchPacket::WIRE_SIZE, 844);
        assert_eq!(S2CLootStateUpdatePacket::WIRE_SIZE, 8);
        assert_eq!(S2CLoadoutSyncPacket::WIRE_SIZE, 24);
        assert_eq!(S2CEmissionZonePacket::WIRE_SIZE, 32);
        assert_eq!(S2CAntiCampEventPacket::WIRE_SIZE, 24);
    }

    #[test]
    fn header_round_trip_and_wire_endianness() {
        let mut buf = [0u8; 64];
        let payload = C2SNetworkPingPacket {
            client_send_ms: 0x0102_0304_0506_0708,
            client_tick: 42,
        };
        let len = serialize_packet(
            &mut buf,
            PacketType::C2SNetworkPing,
            NetworkChannel::Control,
            7,
            999_000,
            &payload,
        )
        .expect("serialize ping");

        assert_eq!(len, PACKET_HEADER_SIZE + C2SNetworkPingPacket::WIRE_SIZE);
        assert_eq!(&buf[0..2], &[0x52, 0x43]);
        assert_eq!(&buf[2..4], &[0x03, 0x00]);
        assert_eq!(buf[4], PacketType::C2SNetworkPing as u8);
        assert_eq!(buf[5], NetworkChannel::Control as u8);

        let header = parse_header(&buf[..len]).expect("parse header");
        assert_eq!(header.magic, PROTOCOL_MAGIC);
        assert_eq!(header.version, PROTOCOL_VERSION);
        assert_eq!(header.packet_type, PacketType::C2SNetworkPing);
        assert_eq!(header.channel, NetworkChannel::Control);
        assert_eq!(header.payload_size, 12);
        assert_eq!(header.sequence_number, 7);
        assert_eq!(header.timestamp_ms, 999_000);

        let decoded: C2SNetworkPingPacket =
            parse_payload(&buf[..len], &header).expect("parse payload");
        assert_eq!(decoded, payload);
    }

    #[test]
    fn all_control_packets_round_trip() {
        let mut buf = [0u8; MAX_PACKET_BYTES];

        let hello = C2SHelloPacket {
            protocol_version: 3,
            protocol_build_hash: PROTOCOL_BUILD_HASH,
            client_build_id: 99,
            launch_timestamp_ms: 1_700_000_000_000,
            module_integrity_digest: [0xAB; 32],
            player_callsign: *b"Strelok\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0",
        };
        let n = serialize_packet(
            &mut buf,
            PacketType::C2SHello,
            NetworkChannel::Control,
            1,
            10,
            &hello,
        )
        .unwrap();
        let h = parse_header(&buf[..n]).unwrap();
        assert_eq!(
            parse_payload::<C2SHelloPacket>(&buf[..n], &h).unwrap(),
            hello
        );

        let challenge = S2CAuthChallengePacket {
            challenge_nonce: [0x11; 16],
            server_timestamp_ms: 123_456,
        };
        let n = serialize_packet(
            &mut buf,
            PacketType::S2CAuthChallenge,
            NetworkChannel::Control,
            2,
            20,
            &challenge,
        )
        .unwrap();
        let h = parse_header(&buf[..n]).unwrap();
        assert_eq!(
            parse_payload::<S2CAuthChallengePacket>(&buf[..n], &h).unwrap(),
            challenge
        );

        let auth_resp = C2SAuthResponsePacket {
            challenge_nonce: [0x22; 16],
            client_timestamp_ms: 654_321,
            response_signature: [0x33; 32],
        };
        let n = serialize_packet(
            &mut buf,
            PacketType::C2SAuthResponse,
            NetworkChannel::Control,
            3,
            30,
            &auth_resp,
        )
        .unwrap();
        let h = parse_header(&buf[..n]).unwrap();
        assert_eq!(
            parse_payload::<C2SAuthResponsePacket>(&buf[..n], &h).unwrap(),
            auth_resp
        );

        let handshake = C2SHandshakePacket {
            client_build_id: 4,
            client_tick_rate: 60,
            timestamp_utc_ms: 777,
            session_nonce: 888,
            dynamic_session_hash: [0x44; 32],
            player_callsign: [b'A'; 24],
        };
        let n = serialize_packet(
            &mut buf,
            PacketType::C2SHandshake,
            NetworkChannel::Control,
            4,
            40,
            &handshake,
        )
        .unwrap();
        let h = parse_header(&buf[..n]).unwrap();
        assert_eq!(
            parse_payload::<C2SHandshakePacket>(&buf[..n], &h).unwrap(),
            handshake
        );

        let ack = S2CHandshakeAckPacket {
            status: HandshakeStatus::Accepted,
            match_state: MatchState::Active,
            assigned_player_id: 17,
            server_tick_rate: 60,
            server_time_ms: 999,
            session_salt: 0xCAFE_BABE_1234_5678,
        };
        let n = serialize_packet(
            &mut buf,
            PacketType::S2CHandshakeAck,
            NetworkChannel::Control,
            5,
            50,
            &ack,
        )
        .unwrap();
        let h = parse_header(&buf[..n]).unwrap();
        assert_eq!(
            parse_payload::<S2CHandshakeAckPacket>(&buf[..n], &h).unwrap(),
            ack
        );

        let match_state = S2CMatchStatePacket {
            state: MatchState::Ended,
            reserved: 0,
            alive_players: 1,
            server_time_ms: 55_555,
        };
        let n = serialize_packet(
            &mut buf,
            PacketType::S2CMatchState,
            NetworkChannel::Control,
            6,
            60,
            &match_state,
        )
        .unwrap();
        let h = parse_header(&buf[..n]).unwrap();
        assert_eq!(
            parse_payload::<S2CMatchStatePacket>(&buf[..n], &h).unwrap(),
            match_state
        );

        let hb = HeartbeatPacket {
            client_time_ms: 111,
            challenge_nonce: 222,
            response_digest: [0x55; 32],
        };
        let n = serialize_packet(
            &mut buf,
            PacketType::C2SHeartbeat,
            NetworkChannel::Control,
            7,
            70,
            &hb,
        )
        .unwrap();
        let h = parse_header(&buf[..n]).unwrap();
        assert_eq!(parse_payload::<HeartbeatPacket>(&buf[..n], &h).unwrap(), hb);

        let disc = S2CDisconnectPacket {
            reason: DisconnectReason::AntiCheatKick,
            reserved0: 0,
            reserved1: 0,
        };
        let n = serialize_packet(
            &mut buf,
            PacketType::S2CDisconnect,
            NetworkChannel::Control,
            8,
            80,
            &disc,
        )
        .unwrap();
        let h = parse_header(&buf[..n]).unwrap();
        assert_eq!(
            parse_payload::<S2CDisconnectPacket>(&buf[..n], &h).unwrap(),
            disc
        );

        let pong = S2CNetworkPongPacket {
            client_send_ms: 10,
            server_recv_ms: 20,
            server_tick: 30,
            last_acked_snapshot: 40,
        };
        let n = serialize_packet(
            &mut buf,
            PacketType::S2CNetworkPong,
            NetworkChannel::Control,
            9,
            90,
            &pong,
        )
        .unwrap();
        let h = parse_header(&buf[..n]).unwrap();
        assert_eq!(
            parse_payload::<S2CNetworkPongPacket>(&buf[..n], &h).unwrap(),
            pong
        );

        let client_ack = C2SClientAckPacket {
            acked_snapshot_seq: 120,
            rtt_ms: 25,
            jitter_ms: 3,
            loss_permille: 5,
            reserved: 0,
        };
        let n = serialize_packet(
            &mut buf,
            PacketType::C2SClientAck,
            NetworkChannel::Control,
            10,
            100,
            &client_ack,
        )
        .unwrap();
        let h = parse_header(&buf[..n]).unwrap();
        assert_eq!(
            parse_payload::<C2SClientAckPacket>(&buf[..n], &h).unwrap(),
            client_ack
        );

        let stats = S2CNetStatsPacket {
            tick_rate: 60,
            active_players: 250,
            alive_players: 180,
            your_rtt_ms: 22,
            your_jitter_ms: 2,
            your_loss_permille: 0,
            server_tick: 9001,
            avg_tick_time_ms: 4.5,
            server_tx_bytes_per_sec: 1_200_000,
        };
        let n = serialize_packet(
            &mut buf,
            PacketType::S2CNetStats,
            NetworkChannel::Control,
            11,
            110,
            &stats,
        )
        .unwrap();
        let h = parse_header(&buf[..n]).unwrap();
        assert_eq!(
            parse_payload::<S2CNetStatsPacket>(&buf[..n], &h).unwrap(),
            stats
        );
    }

    #[test]
    fn movement_combat_loot_and_zone_packets_round_trip() {
        let mut buf = [0u8; MAX_PACKET_BYTES];

        let input = C2SPlayerInputPacket {
            input_sequence: 101,
            client_tick: 202,
            position: Vec3f {
                x: 100.5,
                y: -250.25,
                z: 42.0,
            },
            velocity: Vec3i16 {
                vx: 500,
                vy: -120,
                vz: 0,
            },
            yaw_quantized: quantize_yaw(180.0),
            pitch_quantized: quantize_pitch(-15.0),
            stance_flags: stance_flags::FLAG_SPRINTING | stance_flags::FLAG_GROUNDED,
            current_stamina: 82,
            slide_phase: 1,
            equipped_weapon_id: 105,
        };
        let n = serialize_packet(
            &mut buf,
            PacketType::C2SPlayerInput,
            NetworkChannel::Movement,
            1,
            1,
            &input,
        )
        .unwrap();
        let h = parse_header(&buf[..n]).unwrap();
        assert_eq!(
            parse_payload::<C2SPlayerInputPacket>(&buf[..n], &h).unwrap(),
            input
        );

        let fire = C2SWeaponFirePacket {
            shot_sequence: 7,
            client_tick: 8,
            weapon_id: 105,
            fire_mode: 1,
            ammo_remaining: 29,
            muzzle_origin: Vec3f {
                x: 1.0,
                y: 2.0,
                z: 3.0,
            },
            aim_direction: Vec3f {
                x: 0.0,
                y: 1.0,
                z: 0.0,
            },
            client_render_timestamp_ms: 55_000,
        };
        let n = serialize_packet(
            &mut buf,
            PacketType::C2SWeaponFire,
            NetworkChannel::Gameplay,
            2,
            2,
            &fire,
        )
        .unwrap();
        let h = parse_header(&buf[..n]).unwrap();
        assert_eq!(
            parse_payload::<C2SWeaponFirePacket>(&buf[..n], &h).unwrap(),
            fire
        );

        let hit = S2CHitConfirmPacket {
            attacker_id: 1,
            victim_id: 2,
            damage_dealt: 45,
            victim_health_after: 55,
            hit_zone: HitZone::Head,
            is_kill: 0,
            reserved: 0,
        };
        let n = serialize_packet(
            &mut buf,
            PacketType::S2CHitConfirm,
            NetworkChannel::Gameplay,
            3,
            3,
            &hit,
        )
        .unwrap();
        let h = parse_header(&buf[..n]).unwrap();
        assert_eq!(
            parse_payload::<S2CHitConfirmPacket>(&buf[..n], &h).unwrap(),
            hit
        );

        let loot_req = C2SLootInteractPacket {
            loot_instance_id: 42_000,
            client_tick: 300,
        };
        let n = serialize_packet(
            &mut buf,
            PacketType::C2SLootInteract,
            NetworkChannel::Gameplay,
            4,
            4,
            &loot_req,
        )
        .unwrap();
        let h = parse_header(&buf[..n]).unwrap();
        assert_eq!(
            parse_payload::<C2SLootInteractPacket>(&buf[..n], &h).unwrap(),
            loot_req
        );

        let mut loot_batch = S2CLootSpawnBatchPacket {
            batch_index: 0,
            item_count: 1,
            ..Default::default()
        };
        loot_batch.items[0] = WorldLootItem {
            loot_instance_id: 99,
            item_def_id: 101,
            quantity: 1,
            x: 10.0,
            y: 20.0,
            z: 30.0,
            is_looted: 0,
        };
        let n = serialize_packet(
            &mut buf,
            PacketType::S2CLootSpawnBatch,
            NetworkChannel::Gameplay,
            5,
            5,
            &loot_batch,
        )
        .unwrap();
        let h = parse_header(&buf[..n]).unwrap();
        assert_eq!(
            parse_payload::<S2CLootSpawnBatchPacket>(&buf[..n], &h).unwrap(),
            loot_batch
        );

        let loot_upd = S2CLootStateUpdatePacket {
            loot_instance_id: 99,
            looter_player_id: 4,
            is_looted: 1,
            reserved: 0,
        };
        let n = serialize_packet(
            &mut buf,
            PacketType::S2CLootStateUpdate,
            NetworkChannel::Gameplay,
            6,
            6,
            &loot_upd,
        )
        .unwrap();
        let h = parse_header(&buf[..n]).unwrap();
        assert_eq!(
            parse_payload::<S2CLootStateUpdatePacket>(&buf[..n], &h).unwrap(),
            loot_upd
        );

        let loadout = S2CLoadoutSyncPacket {
            target_player_id: 4,
            health: 88,
            radiation: 12,
            loadout: PlayerLoadout {
                primary_weapon_id: 105,
                secondary_weapon_id: 201,
                armor_id: 302,
                helmet_id: 401,
                artifact_ids: [501, 502, 0],
                medkit_count: 2,
                bandage_count: 4,
                primary_ammo: 120,
                secondary_ammo: 30,
            },
        };
        let n = serialize_packet(
            &mut buf,
            PacketType::S2CLoadoutSync,
            NetworkChannel::Gameplay,
            7,
            7,
            &loadout,
        )
        .unwrap();
        let h = parse_header(&buf[..n]).unwrap();
        assert_eq!(
            parse_payload::<S2CLoadoutSyncPacket>(&buf[..n], &h).unwrap(),
            loadout
        );

        let emission = S2CEmissionZonePacket {
            phase: 2,
            state: EmissionState::Shrinking,
            alive_players: 45,
            current_center: Vec2f {
                x: 1000.0,
                y: -500.0,
            },
            current_radius: 45000.0,
            target_center: Vec2f {
                x: 1200.0,
                y: -400.0,
            },
            target_radius: 25000.0,
            time_remaining_sec: 45.5,
        };
        let n = serialize_packet(
            &mut buf,
            PacketType::S2CEmissionZone,
            NetworkChannel::Gameplay,
            8,
            8,
            &emission,
        )
        .unwrap();
        let h = parse_header(&buf[..n]).unwrap();
        assert_eq!(
            parse_payload::<S2CEmissionZonePacket>(&buf[..n], &h).unwrap(),
            emission
        );

        let anticamp = S2CAntiCampEventPacket {
            event_type: AntiCampType::RadiationPocketSpawn,
            severity: 2,
            target_player_id: 9,
            world_location: Vec3f {
                x: 1.0,
                y: 2.0,
                z: 3.0,
            },
            radius_meters: 8.5,
            duration_sec: 20.0,
        };
        let n = serialize_packet(
            &mut buf,
            PacketType::S2CAntiCampEvent,
            NetworkChannel::Gameplay,
            9,
            9,
            &anticamp,
        )
        .unwrap();
        let h = parse_header(&buf[..n]).unwrap();
        assert_eq!(
            parse_payload::<S2CAntiCampEventPacket>(&buf[..n], &h).unwrap(),
            anticamp
        );
    }

    #[test]
    fn player_state_batch_round_trip_and_bounds() {
        let mut buf = [0u8; MAX_PACKET_BYTES];
        let entries = [
            S2CPlayerStatePacket {
                player_id: 1,
                stance_flags: stance_flags::FLAG_GROUNDED,
                last_acked_input: 10,
                position: Vec3f {
                    x: 10.0,
                    y: 20.0,
                    z: 30.0,
                },
                velocity: Vec3i16 {
                    vx: 1,
                    vy: 2,
                    vz: 3,
                },
                yaw_quantized: 100,
                pitch_quantized: 200,
                current_stamina: 95,
                health: 100,
                radiation: 0,
                slide_phase: 0,
                equipped_weapon_id: 101,
            },
            S2CPlayerStatePacket {
                player_id: 2,
                stance_flags: stance_flags::FLAG_CROUCHING,
                last_acked_input: 20,
                position: Vec3f {
                    x: -10.0,
                    y: -20.0,
                    z: 0.0,
                },
                velocity: Vec3i16 {
                    vx: -5,
                    vy: 0,
                    vz: 0,
                },
                yaw_quantized: 300,
                pitch_quantized: 400,
                current_stamina: 50,
                health: 75,
                radiation: 10,
                slide_phase: 2,
                equipped_weapon_id: 202,
            },
        ];

        let total = serialize_player_state_batch(&mut buf, 55, 888_888, 12, 1, &entries).unwrap();
        assert_eq!(
            total,
            PACKET_HEADER_SIZE + STATE_BATCH_PAYLOAD_HEADER_BYTES + 2 * 36
        );

        let header = parse_header(&buf[..total]).unwrap();
        assert_eq!(header.packet_type, PacketType::S2CPlayerStateBatch);
        assert_eq!(header.channel, NetworkChannel::Movement);

        let (batch_hdr, raw_entries) = parse_player_state_batch(&buf[..total], &header).unwrap();
        assert_eq!(batch_hdr.snapshot_seq, 12);
        assert_eq!(batch_hdr.observer_id, 1);
        assert_eq!(batch_hdr.entry_count, 2);

        let mut out = [S2CPlayerStatePacket::default(); SNAPSHOT_BATCH_MAX_ENTRIES];
        let decoded_count =
            extract_player_state_batch_entries(raw_entries, batch_hdr.entry_count, &mut out)
                .unwrap();
        assert_eq!(decoded_count, 2);
        assert_eq!(&out[..2], &entries);

        // Oversize entry_count (> 24) must be rejected.
        let bad_count = (SNAPSHOT_BATCH_MAX_ENTRIES as u16) + 1;
        buf[PACKET_HEADER_SIZE + 14..PACKET_HEADER_SIZE + 16]
            .copy_from_slice(&bad_count.to_le_bytes());
        assert_eq!(
            parse_player_state_batch(&buf[..total], &header),
            Err(CodecError::InvalidBatchEntryCount(bad_count))
        );
    }

    #[test]
    fn malformed_and_truncated_headers_fail() {
        assert_eq!(parse_header(&[0u8; 19]), Err(CodecError::BufferTooSmall));

        let mut buf = [0u8; 20];
        buf[0..2].copy_from_slice(&0xDEADu16.to_le_bytes());
        buf[2..4].copy_from_slice(&PROTOCOL_VERSION.to_le_bytes());
        assert_eq!(parse_header(&buf), Err(CodecError::InvalidMagic(0xDEAD)));

        buf[0..2].copy_from_slice(&PROTOCOL_MAGIC.to_le_bytes());
        buf[2..4].copy_from_slice(&1u16.to_le_bytes());
        assert_eq!(parse_header(&buf), Err(CodecError::UnsupportedVersion(1)));

        buf[2..4].copy_from_slice(&PROTOCOL_VERSION.to_le_bytes());
        buf[4] = PacketType::C2SNetworkPing as u8;
        buf[5] = NetworkChannel::Control as u8;
        buf[6..8].copy_from_slice(&12u16.to_le_bytes());
        assert_eq!(parse_header(&buf), Err(CodecError::TruncatedPayload));

        // Unknown packet type
        buf[4] = 0xFE;
        buf[6..8].copy_from_slice(&0u16.to_le_bytes());
        assert_eq!(parse_header(&buf), Err(CodecError::UnknownPacketType(0xFE)));

        // Unknown channel
        buf[4] = PacketType::C2SNetworkPing as u8;
        buf[5] = 9;
        assert_eq!(parse_header(&buf), Err(CodecError::UnknownChannel(9)));

        // Payload size mismatch
        buf[5] = NetworkChannel::Control as u8;
        buf[6..8].copy_from_slice(&4u16.to_le_bytes());
        let mut full = [0u8; 24];
        full[..20].copy_from_slice(&buf);
        let h = parse_header(&full).unwrap();
        assert_eq!(
            parse_payload::<C2SNetworkPingPacket>(&full, &h),
            Err(CodecError::PayloadSizeMismatch {
                expected: 12,
                actual: 4,
            })
        );

        // Output buffer too small
        let mut tiny = [0u8; 10];
        let ping = C2SNetworkPingPacket::default();
        assert_eq!(
            serialize_packet(
                &mut tiny,
                PacketType::C2SNetworkPing,
                NetworkChannel::Control,
                0,
                0,
                &ping,
            ),
            Err(CodecError::BufferTooSmall)
        );
    }

    #[test]
    fn quantization_and_finite_helpers() {
        let q_yaw = quantize_yaw(180.0);
        assert!((dequantize_yaw(q_yaw) - 180.0).abs() < 0.01);

        let q_pitch = quantize_pitch(-45.0);
        assert!((dequantize_pitch(q_pitch) - (-45.0)).abs() < 0.01);

        let vel = quantize_velocity(50_000.0, -50_000.0, 123.0);
        assert_eq!(
            vel,
            Vec3i16 {
                vx: 32_767,
                vy: -32_767,
                vz: 123
            }
        );

        assert!(!Vec3f {
            x: f32::NAN,
            y: 0.0,
            z: 0.0
        }
        .is_finite());
        assert!(!Vec2f {
            x: 0.0,
            y: f32::INFINITY
        }
        .is_finite());
        assert!(Vec3f {
            x: 1.0,
            y: 2.0,
            z: 3.0
        }
        .is_finite());
    }

    #[test]
    fn serialize_packet_rejects_wire_size_overflow() {
        struct OversizedWirePacket;
        impl WirePacket for OversizedWirePacket {
            const WIRE_SIZE: usize = usize::MAX - (PACKET_HEADER_SIZE - 1);
            fn encode(&self, _dst: &mut [u8]) -> Result<usize, CodecError> {
                Ok(0)
            }
            fn decode(_src: &[u8]) -> Result<Self, CodecError> {
                Ok(Self)
            }
        }

        let mut empty = [];
        assert_eq!(
            serialize_packet(
                &mut empty,
                PacketType::C2SNetworkPing,
                NetworkChannel::Control,
                1,
                2,
                &OversizedWirePacket,
            ),
            Err(CodecError::PacketExceedsMtu(usize::MAX))
        );
    }

    #[test]
    fn parse_header_rejects_oversized_datagram_above_mtu() {
        let mut datagram = [0u8; MAX_PACKET_BYTES + 1];
        let ping = C2SNetworkPingPacket {
            client_send_ms: 42,
            client_tick: 7,
        };
        let used = serialize_packet(
            &mut datagram[..MAX_PACKET_BYTES],
            PacketType::C2SNetworkPing,
            NetworkChannel::Control,
            1,
            100,
            &ping,
        )
        .unwrap();
        assert_eq!(used, PACKET_HEADER_SIZE + C2SNetworkPingPacket::WIRE_SIZE);

        // Even though header.payload_size is 12, the physical datagram exceeds MAX_PACKET_BYTES.
        assert_eq!(
            parse_header(&datagram),
            Err(CodecError::PacketExceedsMtu(MAX_PACKET_BYTES + 1))
        );
    }

    #[test]
    fn extract_player_state_batch_validates_full_batch_before_truncating_to_dest() {
        let e1 = S2CPlayerStatePacket {
            player_id: 1,
            ..Default::default()
        };
        let e2 = S2CPlayerStatePacket {
            player_id: 2,
            ..Default::default()
        };

        let mut full_bytes = [0u8; 2 * S2CPlayerStatePacket::WIRE_SIZE];
        e1.encode(&mut full_bytes[..S2CPlayerStatePacket::WIRE_SIZE])
            .unwrap();
        e2.encode(&mut full_bytes[S2CPlayerStatePacket::WIRE_SIZE..])
            .unwrap();

        // Incomplete batch: entry_count = 2, source only has 1 entry, dest has 1 slot -> TruncatedPayload.
        let mut one_slot = [S2CPlayerStatePacket::default(); 1];
        assert_eq!(
            extract_player_state_batch_entries(
                &full_bytes[..S2CPlayerStatePacket::WIRE_SIZE],
                2,
                &mut one_slot,
            ),
            Err(CodecError::TruncatedPayload)
        );

        // Complete batch: entry_count = 2, source has 2 entries, dest has 1 slot -> copies 1 entry.
        let copied = extract_player_state_batch_entries(&full_bytes, 2, &mut one_slot).unwrap();
        assert_eq!(copied, 1);
        assert_eq!(one_slot[0].player_id, 1);
    }
}
