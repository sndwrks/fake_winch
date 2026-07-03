//! PosiStageNet protocol encode/decode.
//!
//! Implements the wire format described in the protocol description v2.03
//! (2019-09-09). Wire version is 2/0, matching the reference C++
//! implementation (vyv/psn-cpp).

pub mod decode;
pub mod encode;

pub const DEFAULT_MULTICAST_ADDR: &str = "236.10.10.10";
pub const DEFAULT_PORT: u16 = 56565;
pub const MAX_UDP_PACKET_SIZE: usize = 1500;

pub const VERSION_HIGH: u8 = 2;
pub const VERSION_LOW: u8 = 0;

// Root chunks
pub const INFO_PACKET: u16 = 0x6756;
pub const DATA_PACKET: u16 = 0x6755;

// Shared: first child of either root
pub const PACKET_HEADER: u16 = 0x0000;

// PSN_INFO children
pub const INFO_SYSTEM_NAME: u16 = 0x0001;
pub const INFO_TRACKER_LIST: u16 = 0x0002;
pub const INFO_TRACKER_NAME: u16 = 0x0000;

// PSN_DATA children
pub const DATA_TRACKER_LIST: u16 = 0x0001;
pub const DATA_TRACKER_POS: u16 = 0x0000;
pub const DATA_TRACKER_SPEED: u16 = 0x0001;
pub const DATA_TRACKER_ORI: u16 = 0x0002;
pub const DATA_TRACKER_STATUS: u16 = 0x0003;
pub const DATA_TRACKER_ACCEL: u16 = 0x0004;
pub const DATA_TRACKER_TRGTPOS: u16 = 0x0005;
pub const DATA_TRACKER_TIMESTAMP: u16 = 0x0006;

/// A 32-bit PSN chunk header: id (16 bits) | data_len (15 bits) | has_subchunks (1 bit).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChunkHeader {
    pub id: u16,
    pub data_len: u16,
    pub has_subchunks: bool,
}

impl ChunkHeader {
    pub fn pack(self) -> u32 {
        (self.id as u32)
            | (((self.data_len as u32) & 0x7FFF) << 16)
            | ((self.has_subchunks as u32) << 31)
    }

    pub fn unpack(raw: u32) -> Self {
        Self {
            id: (raw & 0xFFFF) as u16,
            data_len: ((raw >> 16) & 0x7FFF) as u16,
            has_subchunks: (raw >> 31) != 0,
        }
    }
}

/// Everything the server knows about one tracker for one DATA frame.
/// Optional fields are encoded only when present (all per-tracker chunks are
/// optional per the spec).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TrackerWire {
    pub id: u16,
    pub pos: [f32; 3],
    pub speed: [f32; 3],
    pub status: f32,
    pub timestamp_us: u64,
    pub ori: Option<[f32; 3]>,
    pub accel: Option<[f32; 3]>,
    pub trgtpos: Option<[f32; 3]>,
}

impl TrackerWire {
    pub fn basic(id: u16, pos: [f32; 3], speed: [f32; 3], status: f32, timestamp_us: u64) -> Self {
        Self {
            id,
            pos,
            speed,
            status,
            timestamp_us,
            ori: None,
            accel: None,
            trgtpos: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chunk_header_roundtrip() {
        let cases = [
            ChunkHeader { id: DATA_PACKET, data_len: 0x7FFF, has_subchunks: true },
            ChunkHeader { id: 0x0000, data_len: 0, has_subchunks: false },
            ChunkHeader { id: 0xFFFF, data_len: 12, has_subchunks: false },
            ChunkHeader { id: INFO_PACKET, data_len: 1234, has_subchunks: true },
        ];
        for h in cases {
            assert_eq!(ChunkHeader::unpack(h.pack()), h);
        }
    }

    #[test]
    fn chunk_header_wire_layout() {
        // id in the low 16 bits, data_len next 15, has_subchunks the top bit —
        // all little-endian on the wire.
        let h = ChunkHeader { id: 0x6755, data_len: 76, has_subchunks: true };
        let bytes = h.pack().to_le_bytes();
        assert_eq!(bytes[0], 0x55);
        assert_eq!(bytes[1], 0x67);
        assert_eq!(bytes[2], 76);
        assert_eq!(bytes[3], 0x80);
    }
}
