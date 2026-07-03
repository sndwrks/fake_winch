//! PSN packet encoding with multi-packet frame splitting.
//!
//! Chunks are built bottom-up so every header carries the exact data length.
//! A frame whose trackers don't fit in one 1500-byte UDP packet is split
//! greedily (per the reference implementation): trackers are appended until
//! the next one won't fit, then a new packet starts. Every packet of a frame
//! repeats the root chunk, the packet-header chunk (same `frame_id`, with
//! `frame_packet_count` = total packets in the frame), and the tracker-list
//! chunk.

use super::*;

fn write_chunk(buf: &mut Vec<u8>, id: u16, data: &[u8], has_subchunks: bool) {
    let header = ChunkHeader {
        id,
        data_len: data.len() as u16,
        has_subchunks,
    };
    buf.extend_from_slice(&header.pack().to_le_bytes());
    buf.extend_from_slice(data);
}

fn packet_header_data(timestamp_us: u64, frame_id: u8, frame_packet_count: u8) -> Vec<u8> {
    let mut data = Vec::with_capacity(12);
    data.extend_from_slice(&timestamp_us.to_le_bytes());
    data.push(VERSION_HIGH);
    data.push(VERSION_LOW);
    data.push(frame_id);
    data.push(frame_packet_count);
    data
}

fn vec3_data(v: [f32; 3]) -> Vec<u8> {
    let mut data = Vec::with_capacity(12);
    for c in v {
        data.extend_from_slice(&c.to_le_bytes());
    }
    data
}

/// Root chunk header + packet-header chunk + tracker-list chunk header.
const PER_PACKET_OVERHEAD: usize = 4 + (4 + 12) + 4;

/// Greedy-fill tracker chunks into as few packets as possible, then wrap each
/// group in the shared root/header/list structure.
fn assemble_packets(
    root_id: u16,
    list_id: u16,
    timestamp_us: u64,
    frame_id: u8,
    extra_root_chunks: &[u8],
    tracker_chunks: Vec<Vec<u8>>,
) -> Vec<Vec<u8>> {
    let budget = MAX_UDP_PACKET_SIZE - PER_PACKET_OVERHEAD - extra_root_chunks.len();

    let mut groups: Vec<Vec<Vec<u8>>> = Vec::new();
    let mut current: Vec<Vec<u8>> = Vec::new();
    let mut current_len = 0usize;
    for chunk in tracker_chunks {
        if !current.is_empty() && current_len + chunk.len() > budget {
            groups.push(std::mem::take(&mut current));
            current_len = 0;
        }
        current_len += chunk.len();
        current.push(chunk);
    }
    groups.push(current); // an empty frame is still one packet

    let frame_packet_count = groups.len().min(u8::MAX as usize) as u8;
    groups
        .into_iter()
        .map(|group| {
            let list: Vec<u8> = group.concat();
            let mut root = Vec::new();
            write_chunk(
                &mut root,
                PACKET_HEADER,
                &packet_header_data(timestamp_us, frame_id, frame_packet_count),
                false,
            );
            root.extend_from_slice(extra_root_chunks);
            write_chunk(&mut root, list_id, &list, true);

            let mut packet = Vec::with_capacity(root.len() + 4);
            write_chunk(&mut packet, root_id, &root, true);
            debug_assert!(packet.len() <= MAX_UDP_PACKET_SIZE);
            packet
        })
        .collect()
}

/// Encode one PSN_DATA frame (POS, SPEED, STATUS and TRACKER_TIMESTAMP per
/// tracker) as one or more UDP packets.
pub fn encode_data_packets(
    timestamp_us: u64,
    frame_id: u8,
    trackers: &[TrackerWire],
) -> Vec<Vec<u8>> {
    let tracker_chunks = trackers
        .iter()
        .map(|t| {
            let mut tracker = Vec::new();
            write_chunk(&mut tracker, DATA_TRACKER_POS, &vec3_data(t.pos), false);
            write_chunk(&mut tracker, DATA_TRACKER_SPEED, &vec3_data(t.speed), false);
            if let Some(ori) = t.ori {
                write_chunk(&mut tracker, DATA_TRACKER_ORI, &vec3_data(ori), false);
            }
            write_chunk(&mut tracker, DATA_TRACKER_STATUS, &t.status.to_le_bytes(), false);
            if let Some(accel) = t.accel {
                write_chunk(&mut tracker, DATA_TRACKER_ACCEL, &vec3_data(accel), false);
            }
            if let Some(trgtpos) = t.trgtpos {
                write_chunk(&mut tracker, DATA_TRACKER_TRGTPOS, &vec3_data(trgtpos), false);
            }
            write_chunk(
                &mut tracker,
                DATA_TRACKER_TIMESTAMP,
                &t.timestamp_us.to_le_bytes(),
                false,
            );
            let mut chunk = Vec::with_capacity(tracker.len() + 4);
            write_chunk(&mut chunk, t.id, &tracker, true);
            chunk
        })
        .collect();

    assemble_packets(
        DATA_PACKET,
        DATA_TRACKER_LIST,
        timestamp_us,
        frame_id,
        &[],
        tracker_chunks,
    )
}

/// Encode one PSN_INFO frame (system name + tracker names) as one or more UDP
/// packets. The system-name chunk is repeated in every packet.
pub fn encode_info_packets(
    timestamp_us: u64,
    frame_id: u8,
    system_name: &str,
    tracker_names: &[(u16, &str)],
) -> Vec<Vec<u8>> {
    let tracker_chunks = tracker_names
        .iter()
        .map(|(id, name)| {
            let mut tracker = Vec::new();
            write_chunk(&mut tracker, INFO_TRACKER_NAME, name.as_bytes(), false);
            let mut chunk = Vec::with_capacity(tracker.len() + 4);
            write_chunk(&mut chunk, *id, &tracker, true);
            chunk
        })
        .collect();

    let mut system_name_chunk = Vec::new();
    write_chunk(&mut system_name_chunk, INFO_SYSTEM_NAME, system_name.as_bytes(), false);

    assemble_packets(
        INFO_PACKET,
        INFO_TRACKER_LIST,
        timestamp_us,
        frame_id,
        &system_name_chunk,
        tracker_chunks,
    )
}

// Raw chunk writers for building malformed/extended packets in decode tests.
#[cfg(test)]
pub fn test_write_chunk(buf: &mut Vec<u8>, id: u16, data: &[u8]) {
    write_chunk(buf, id, data, false)
}

#[cfg(test)]
pub fn test_write_chunk_sub(buf: &mut Vec<u8>, id: u16, data: &[u8]) {
    write_chunk(buf, id, data, true)
}
