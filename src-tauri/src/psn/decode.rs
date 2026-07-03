//! PSN packet decoding: bounds-checked recursive descent over chunks.
//! Unknown chunk ids are skipped via their data_len, per the spec.

use super::*;

#[derive(Debug, Clone, PartialEq)]
pub enum PsnError {
    Truncated,
    UnknownRoot(u16),
    MissingHeader,
}

impl std::fmt::Display for PsnError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PsnError::Truncated => write!(f, "packet truncated"),
            PsnError::UnknownRoot(id) => write!(f, "unknown root chunk id 0x{id:04x}"),
            PsnError::MissingHeader => write!(f, "packet header chunk missing"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PacketHeader {
    pub timestamp_us: u64,
    pub version_high: u8,
    pub version_low: u8,
    pub frame_id: u8,
    pub frame_packet_count: u8,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct TrackerUpdate {
    pub id: u16,
    pub pos: Option<[f32; 3]>,
    pub speed: Option<[f32; 3]>,
    pub ori: Option<[f32; 3]>,
    pub accel: Option<[f32; 3]>,
    pub trgtpos: Option<[f32; 3]>,
    pub status: Option<f32>,
    pub timestamp_us: Option<u64>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum PsnPacket {
    Data {
        header: PacketHeader,
        trackers: Vec<TrackerUpdate>,
    },
    Info {
        header: PacketHeader,
        system_name: Option<String>,
        tracker_names: Vec<(u16, String)>,
    },
}

struct Reader<'a> {
    buf: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn new(buf: &'a [u8]) -> Self {
        Self { buf, pos: 0 }
    }

    fn remaining(&self) -> usize {
        self.buf.len() - self.pos
    }

    fn take(&mut self, n: usize) -> Result<&'a [u8], PsnError> {
        if self.remaining() < n {
            return Err(PsnError::Truncated);
        }
        let slice = &self.buf[self.pos..self.pos + n];
        self.pos += n;
        Ok(slice)
    }

    fn chunk(&mut self) -> Result<(ChunkHeader, &'a [u8]), PsnError> {
        let raw = u32::from_le_bytes(self.take(4)?.try_into().unwrap());
        let header = ChunkHeader::unpack(raw);
        let data = self.take(header.data_len as usize)?;
        Ok((header, data))
    }
}

fn read_u64(data: &[u8]) -> Result<u64, PsnError> {
    Ok(u64::from_le_bytes(
        data.get(..8).ok_or(PsnError::Truncated)?.try_into().unwrap(),
    ))
}

fn read_f32(data: &[u8]) -> Result<f32, PsnError> {
    Ok(f32::from_le_bytes(
        data.get(..4).ok_or(PsnError::Truncated)?.try_into().unwrap(),
    ))
}

fn read_vec3(data: &[u8]) -> Result<[f32; 3], PsnError> {
    Ok([
        read_f32(data)?,
        read_f32(&data[4..])?,
        read_f32(&data[8..])?,
    ])
}

fn read_packet_header(data: &[u8]) -> Result<PacketHeader, PsnError> {
    if data.len() < 12 {
        return Err(PsnError::Truncated);
    }
    Ok(PacketHeader {
        timestamp_us: read_u64(data)?,
        version_high: data[8],
        version_low: data[9],
        frame_id: data[10],
        frame_packet_count: data[11],
    })
}

fn read_data_tracker(id: u16, data: &[u8]) -> Result<TrackerUpdate, PsnError> {
    let mut tracker = TrackerUpdate {
        id,
        ..Default::default()
    };
    let mut reader = Reader::new(data);
    while reader.remaining() >= 4 {
        let (header, chunk_data) = reader.chunk()?;
        match header.id {
            DATA_TRACKER_POS => tracker.pos = Some(read_vec3(chunk_data)?),
            DATA_TRACKER_SPEED => tracker.speed = Some(read_vec3(chunk_data)?),
            DATA_TRACKER_ORI => tracker.ori = Some(read_vec3(chunk_data)?),
            DATA_TRACKER_STATUS => tracker.status = Some(read_f32(chunk_data)?),
            DATA_TRACKER_TIMESTAMP => tracker.timestamp_us = Some(read_u64(chunk_data)?),
            DATA_TRACKER_ACCEL => tracker.accel = Some(read_vec3(chunk_data)?),
            DATA_TRACKER_TRGTPOS => tracker.trgtpos = Some(read_vec3(chunk_data)?),
            _ => {} // unknown/future ids skipped per spec
        }
    }
    Ok(tracker)
}

fn read_data_packet(data: &[u8]) -> Result<PsnPacket, PsnError> {
    let mut header = None;
    let mut trackers = Vec::new();
    let mut reader = Reader::new(data);
    while reader.remaining() >= 4 {
        let (chunk_header, chunk_data) = reader.chunk()?;
        match chunk_header.id {
            PACKET_HEADER => header = Some(read_packet_header(chunk_data)?),
            DATA_TRACKER_LIST => {
                let mut list = Reader::new(chunk_data);
                while list.remaining() >= 4 {
                    let (tracker_header, tracker_data) = list.chunk()?;
                    trackers.push(read_data_tracker(tracker_header.id, tracker_data)?);
                }
            }
            _ => {}
        }
    }
    Ok(PsnPacket::Data {
        header: header.ok_or(PsnError::MissingHeader)?,
        trackers,
    })
}

fn read_info_packet(data: &[u8]) -> Result<PsnPacket, PsnError> {
    let mut header = None;
    let mut system_name = None;
    let mut tracker_names = Vec::new();
    let mut reader = Reader::new(data);
    while reader.remaining() >= 4 {
        let (chunk_header, chunk_data) = reader.chunk()?;
        match chunk_header.id {
            PACKET_HEADER => header = Some(read_packet_header(chunk_data)?),
            INFO_SYSTEM_NAME => {
                system_name = Some(String::from_utf8_lossy(chunk_data).into_owned())
            }
            INFO_TRACKER_LIST => {
                let mut list = Reader::new(chunk_data);
                while list.remaining() >= 4 {
                    let (tracker_header, tracker_data) = list.chunk()?;
                    let mut tracker = Reader::new(tracker_data);
                    while tracker.remaining() >= 4 {
                        let (name_header, name_data) = tracker.chunk()?;
                        if name_header.id == INFO_TRACKER_NAME {
                            tracker_names.push((
                                tracker_header.id,
                                String::from_utf8_lossy(name_data).into_owned(),
                            ));
                        }
                    }
                }
            }
            _ => {}
        }
    }
    Ok(PsnPacket::Info {
        header: header.ok_or(PsnError::MissingHeader)?,
        system_name,
        tracker_names,
    })
}

pub fn decode_packet(buf: &[u8]) -> Result<PsnPacket, PsnError> {
    let mut reader = Reader::new(buf);
    let (root, data) = reader.chunk()?;
    match root.id {
        DATA_PACKET => read_data_packet(data),
        INFO_PACKET => read_info_packet(data),
        other => Err(PsnError::UnknownRoot(other)),
    }
}

// ───────────────────────── chunk-tree view (packet inspector) ─────────────────────────

/// A decoded chunk as a display tree node — the inspector's view of a packet.
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChunkNode {
    pub id: u16,
    pub name: String,
    pub data_len: u16,
    pub has_subchunks: bool,
    /// Human-readable parse of binary chunk data (fields, vectors, strings).
    pub summary: Option<String>,
    pub children: Vec<ChunkNode>,
}

/// Chunk-naming context: ids are only meaningful relative to their parent.
#[derive(Clone, Copy, PartialEq)]
enum Ctx {
    Root,
    DataPacket,
    InfoPacket,
    DataTrackerList,
    InfoTrackerList,
    DataTracker,
    InfoTracker,
    Opaque,
}

fn fmt_vec3(data: &[u8]) -> Option<String> {
    let v = read_vec3(data).ok()?;
    Some(format!("[{:.3}, {:.3}, {:.3}]", v[0], v[1], v[2]))
}

fn node_info(ctx: Ctx, header: ChunkHeader, data: &[u8]) -> (String, Option<String>, Ctx) {
    match (ctx, header.id) {
        (Ctx::Root, DATA_PACKET) => ("PSN_DATA_PACKET".into(), None, Ctx::DataPacket),
        (Ctx::Root, INFO_PACKET) => ("PSN_INFO_PACKET".into(), None, Ctx::InfoPacket),
        (Ctx::DataPacket | Ctx::InfoPacket, PACKET_HEADER) => {
            let summary = read_packet_header(data).ok().map(|h| {
                format!(
                    "ts {} µs · v{}.{} · frame {} · {} packet(s)",
                    h.timestamp_us, h.version_high, h.version_low, h.frame_id, h.frame_packet_count
                )
            });
            ("PACKET_HEADER".into(), summary, Ctx::Opaque)
        }
        (Ctx::InfoPacket, INFO_SYSTEM_NAME) => (
            "SYSTEM_NAME".into(),
            Some(format!("\"{}\"", String::from_utf8_lossy(data))),
            Ctx::Opaque,
        ),
        (Ctx::InfoPacket, INFO_TRACKER_LIST) => {
            ("TRACKER_LIST".into(), None, Ctx::InfoTrackerList)
        }
        (Ctx::DataPacket, DATA_TRACKER_LIST) => {
            ("TRACKER_LIST".into(), None, Ctx::DataTrackerList)
        }
        (Ctx::DataTrackerList, id) => (format!("TRACKER {id}"), None, Ctx::DataTracker),
        (Ctx::InfoTrackerList, id) => (format!("TRACKER {id}"), None, Ctx::InfoTracker),
        (Ctx::InfoTracker, INFO_TRACKER_NAME) => (
            "TRACKER_NAME".into(),
            Some(format!("\"{}\"", String::from_utf8_lossy(data))),
            Ctx::Opaque,
        ),
        (Ctx::DataTracker, DATA_TRACKER_POS) => ("POS".into(), fmt_vec3(data), Ctx::Opaque),
        (Ctx::DataTracker, DATA_TRACKER_SPEED) => ("SPEED".into(), fmt_vec3(data), Ctx::Opaque),
        (Ctx::DataTracker, DATA_TRACKER_ORI) => ("ORI".into(), fmt_vec3(data), Ctx::Opaque),
        (Ctx::DataTracker, DATA_TRACKER_STATUS) => (
            "STATUS".into(),
            read_f32(data).ok().map(|v| format!("{v:.2}")),
            Ctx::Opaque,
        ),
        (Ctx::DataTracker, DATA_TRACKER_ACCEL) => ("ACCEL".into(), fmt_vec3(data), Ctx::Opaque),
        (Ctx::DataTracker, DATA_TRACKER_TRGTPOS) => {
            ("TRGTPOS".into(), fmt_vec3(data), Ctx::Opaque)
        }
        (Ctx::DataTracker, DATA_TRACKER_TIMESTAMP) => (
            "TRACKER_TIMESTAMP".into(),
            read_u64(data).ok().map(|v| format!("{v} µs")),
            Ctx::Opaque,
        ),
        (_, id) => (format!("UNKNOWN 0x{id:04x}"), None, Ctx::Opaque),
    }
}

fn decode_node(ctx: Ctx, header: ChunkHeader, data: &[u8]) -> ChunkNode {
    let (name, summary, child_ctx) = node_info(ctx, header, data);
    let mut children = Vec::new();
    if header.has_subchunks && child_ctx != Ctx::Opaque {
        let mut reader = Reader::new(data);
        while reader.remaining() >= 4 {
            match reader.chunk() {
                Ok((child_header, child_data)) => {
                    children.push(decode_node(child_ctx, child_header, child_data));
                }
                Err(_) => break,
            }
        }
    }
    ChunkNode {
        id: header.id,
        name,
        data_len: header.data_len,
        has_subchunks: header.has_subchunks,
        summary,
        children,
    }
}

/// Decode a raw packet into a display tree. Tolerant: truncated tails simply
/// end the tree rather than erroring.
pub fn decode_tree(buf: &[u8]) -> Result<ChunkNode, PsnError> {
    let mut reader = Reader::new(buf);
    let (root, data) = reader.chunk()?;
    Ok(decode_node(Ctx::Root, root, data))
}

#[cfg(test)]
mod tests {
    use super::super::encode::{encode_data_packets, encode_info_packets};
    use super::*;

    fn wire(id: u16) -> TrackerWire {
        TrackerWire::basic(id, [1.5, -2.25, 3.0], [0.1, 0.0, -0.5], 1.0, 123_456_789)
    }

    fn single(mut packets: Vec<Vec<u8>>) -> Vec<u8> {
        assert_eq!(packets.len(), 1, "expected a single-packet frame");
        packets.remove(0)
    }

    #[test]
    fn data_packet_roundtrip() {
        let trackers = [wire(0), wire(7)];
        let packet = single(encode_data_packets(42_000_000, 9, &trackers));
        let decoded = decode_packet(&packet).unwrap();
        match decoded {
            PsnPacket::Data { header, trackers: decoded_trackers } => {
                assert_eq!(header.timestamp_us, 42_000_000);
                assert_eq!(header.version_high, VERSION_HIGH);
                assert_eq!(header.version_low, VERSION_LOW);
                assert_eq!(header.frame_id, 9);
                assert_eq!(header.frame_packet_count, 1);
                assert_eq!(decoded_trackers.len(), 2);
                for (decoded, original) in decoded_trackers.iter().zip(&trackers) {
                    assert_eq!(decoded.id, original.id);
                    assert_eq!(decoded.pos, Some(original.pos));
                    assert_eq!(decoded.speed, Some(original.speed));
                    assert_eq!(decoded.status, Some(original.status));
                    assert_eq!(decoded.timestamp_us, Some(original.timestamp_us));
                    assert_eq!(decoded.ori, None);
                }
            }
            _ => panic!("expected data packet"),
        }
    }

    #[test]
    fn info_packet_roundtrip() {
        let packet = single(encode_info_packets(
            1_000_000,
            3,
            "fake_winch",
            &[(0, "winch 1"), (7, "spot £")],
        ));
        let decoded = decode_packet(&packet).unwrap();
        match decoded {
            PsnPacket::Info { header, system_name, tracker_names } => {
                assert_eq!(header.frame_id, 3);
                assert_eq!(system_name.as_deref(), Some("fake_winch"));
                assert_eq!(
                    tracker_names,
                    vec![(0, "winch 1".to_string()), (7, "spot £".to_string())]
                );
            }
            _ => panic!("expected info packet"),
        }
    }

    #[test]
    fn full_kinematics_roundtrip() {
        let full = TrackerWire {
            ori: Some([0.0, 1.5708, 0.0]),
            accel: Some([-0.1, 9.8, 0.0]),
            trgtpos: Some([4.0, 5.0, 6.0]),
            ..wire(3)
        };
        let packet = single(encode_data_packets(1, 1, &[full, wire(4)]));
        match decode_packet(&packet).unwrap() {
            PsnPacket::Data { trackers, .. } => {
                assert_eq!(trackers[0].ori, Some([0.0, 1.5708, 0.0]));
                assert_eq!(trackers[0].accel, Some([-0.1, 9.8, 0.0]));
                assert_eq!(trackers[0].trgtpos, Some([4.0, 5.0, 6.0]));
                // Absent on the second tracker
                assert_eq!(trackers[1].ori, None);
                assert_eq!(trackers[1].accel, None);
                assert_eq!(trackers[1].trgtpos, None);
            }
            _ => panic!("expected data packet"),
        }
    }

    #[test]
    fn empty_tracker_list_roundtrip() {
        let packet = single(encode_data_packets(0, 0, &[]));
        match decode_packet(&packet).unwrap() {
            PsnPacket::Data { trackers, .. } => assert!(trackers.is_empty()),
            _ => panic!("expected data packet"),
        }
    }

    #[test]
    fn large_data_frame_splits_and_reassembles() {
        // 60 trackers × 56 bytes ≈ 3.4 kB — must split into ≥ 3 packets.
        let trackers: Vec<TrackerWire> = (0..60).map(wire).collect();
        let packets = encode_data_packets(5_000_000, 42, &trackers);
        assert!(packets.len() > 1, "expected a multi-packet frame");

        let mut seen_ids = Vec::new();
        for packet in &packets {
            assert!(packet.len() <= MAX_UDP_PACKET_SIZE);
            match decode_packet(packet).unwrap() {
                PsnPacket::Data { header, trackers } => {
                    assert_eq!(header.frame_id, 42);
                    assert_eq!(header.frame_packet_count as usize, packets.len());
                    assert!(!trackers.is_empty());
                    for t in &trackers {
                        assert_eq!(t.pos, Some([1.5, -2.25, 3.0]));
                    }
                    seen_ids.extend(trackers.iter().map(|t| t.id));
                }
                _ => panic!("expected data packet"),
            }
        }
        seen_ids.sort_unstable();
        assert_eq!(seen_ids, (0..60).collect::<Vec<u16>>());
    }

    #[test]
    fn large_info_frame_splits_with_system_name_in_every_packet() {
        let names: Vec<String> = (0..200).map(|i| format!("tracker {i:03}")).collect();
        let name_refs: Vec<(u16, &str)> =
            names.iter().enumerate().map(|(i, n)| (i as u16, n.as_str())).collect();
        let packets = encode_info_packets(0, 7, "fake_winch", &name_refs);
        assert!(packets.len() > 1, "expected a multi-packet frame");

        let mut seen = Vec::new();
        for packet in &packets {
            assert!(packet.len() <= MAX_UDP_PACKET_SIZE);
            match decode_packet(packet).unwrap() {
                PsnPacket::Info { header, system_name, tracker_names } => {
                    assert_eq!(header.frame_packet_count as usize, packets.len());
                    assert_eq!(system_name.as_deref(), Some("fake_winch"));
                    seen.extend(tracker_names);
                }
                _ => panic!("expected info packet"),
            }
        }
        seen.sort_unstable();
        assert_eq!(seen.len(), 200);
        assert_eq!(seen[199], (199, "tracker 199".to_string()));
    }

    #[test]
    fn unknown_chunks_are_skipped() {
        // Append an unknown chunk inside a tracker and an unknown top-level
        // chunk; both must be ignored without disturbing known fields.
        let mut tracker = Vec::new();
        super::super::encode::test_write_chunk(&mut tracker, DATA_TRACKER_POS, &{
            let mut d = Vec::new();
            for c in [1.0f32, 2.0, 3.0] {
                d.extend_from_slice(&c.to_le_bytes());
            }
            d
        });
        // Unknown tracker field 0x00AA
        super::super::encode::test_write_chunk(&mut tracker, 0x00AA, &[1, 2, 3, 4, 5]);

        let mut list = Vec::new();
        super::super::encode::test_write_chunk_sub(&mut list, 5, &tracker);

        let mut root = Vec::new();
        let mut header = Vec::new();
        header.extend_from_slice(&7u64.to_le_bytes());
        header.extend_from_slice(&[VERSION_HIGH, VERSION_LOW, 1, 1]);
        super::super::encode::test_write_chunk(&mut root, PACKET_HEADER, &header);
        // Unknown top-level chunk 0x0BBB
        super::super::encode::test_write_chunk(&mut root, 0x0BBB, &[9; 10]);
        super::super::encode::test_write_chunk_sub(&mut root, DATA_TRACKER_LIST, &list);

        let mut packet = Vec::new();
        super::super::encode::test_write_chunk_sub(&mut packet, DATA_PACKET, &root);

        match decode_packet(&packet).unwrap() {
            PsnPacket::Data { trackers, .. } => {
                assert_eq!(trackers.len(), 1);
                assert_eq!(trackers[0].id, 5);
                assert_eq!(trackers[0].pos, Some([1.0, 2.0, 3.0]));
            }
            _ => panic!("expected data packet"),
        }
    }

    #[test]
    fn chunk_tree_names_and_summaries() {
        let full = TrackerWire {
            ori: Some([0.0, 1.0, 0.0]),
            trgtpos: Some([4.0, 5.0, 6.0]),
            ..wire(9)
        };
        let packet = single(encode_data_packets(1000, 2, &[full]));
        let tree = decode_tree(&packet).unwrap();
        assert_eq!(tree.name, "PSN_DATA_PACKET");
        assert_eq!(tree.children[0].name, "PACKET_HEADER");
        assert!(tree.children[0].summary.as_ref().unwrap().contains("frame 2"));
        let list = &tree.children[1];
        assert_eq!(list.name, "TRACKER_LIST");
        let tracker = &list.children[0];
        assert_eq!(tracker.name, "TRACKER 9");
        let names: Vec<&str> = tracker.children.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["POS", "SPEED", "ORI", "STATUS", "TRGTPOS", "TRACKER_TIMESTAMP"]);
        assert!(tracker.children[0].summary.as_ref().unwrap().starts_with("[1.500"));

        let info = single(encode_info_packets(0, 0, "sys", &[(1, "a")]));
        let info_tree = decode_tree(&info).unwrap();
        assert_eq!(info_tree.name, "PSN_INFO_PACKET");
        assert_eq!(info_tree.children[1].name, "SYSTEM_NAME");
        assert_eq!(info_tree.children[1].summary.as_deref(), Some("\"sys\""));
    }

    #[test]
    fn truncated_packets_error() {
        let packet = single(encode_data_packets(42, 1, &[wire(0)]));
        // Every strict prefix must fail cleanly, never panic.
        for len in 0..packet.len() {
            assert!(
                decode_packet(&packet[..len]).is_err(),
                "prefix of {len} bytes should fail"
            );
        }
    }

    #[test]
    fn tracker_timestamp_fallback_is_callers_job() {
        // A tracker without the 0x0006 chunk decodes with timestamp None —
        // the client engine substitutes the packet timestamp.
        let mut tracker = Vec::new();
        super::super::encode::test_write_chunk(&mut tracker, DATA_TRACKER_POS, &[0; 12]);
        let mut list = Vec::new();
        super::super::encode::test_write_chunk_sub(&mut list, 1, &tracker);
        let mut root = Vec::new();
        let mut header = Vec::new();
        header.extend_from_slice(&99u64.to_le_bytes());
        header.extend_from_slice(&[VERSION_HIGH, VERSION_LOW, 0, 1]);
        super::super::encode::test_write_chunk(&mut root, PACKET_HEADER, &header);
        super::super::encode::test_write_chunk_sub(&mut root, DATA_TRACKER_LIST, &list);
        let mut packet = Vec::new();
        super::super::encode::test_write_chunk_sub(&mut packet, DATA_PACKET, &root);

        match decode_packet(&packet).unwrap() {
            PsnPacket::Data { header, trackers } => {
                assert_eq!(trackers[0].timestamp_us, None);
                assert_eq!(header.timestamp_us, 99);
            }
            _ => panic!("expected data packet"),
        }
    }
}
