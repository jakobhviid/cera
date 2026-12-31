//! What the try sends, encoded beforehand so it needs no encoder: VP8 frames from an IVF file and Opus packets from
//! an Ogg file. Made with ffmpeg, as main.rs's doc says.

/// The frames of an IVF file (a 32-byte header, then each frame's 12-byte header and its bytes).
pub fn ivf_frames(bytes: &[u8]) -> Result<Vec<Vec<u8>>, String> {
    if bytes.len() < 32 || &bytes[..4] != b"DKIF" {
        return Err("not an IVF file".to_owned());
    }
    if &bytes[8..12] != b"VP80" {
        return Err("not VP8".to_owned());
    }
    let header = usize::from(u16::from_le_bytes([bytes[6], bytes[7]]));
    let mut frames = Vec::new();
    let mut at = header;
    while at + 12 <= bytes.len() {
        let size = u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]]) as usize;
        let start = at + 12;
        let frame = bytes.get(start..start + size).ok_or("a frame past the file's end")?;
        frames.push(frame.to_vec());
        at = start + size;
    }
    Ok(frames)
}

/// The picture's size an IVF file's header gives.
pub fn ivf_size(bytes: &[u8]) -> Option<(u16, u16)> {
    let width = u16::from_le_bytes([*bytes.get(12)?, *bytes.get(13)?]);
    let height = u16::from_le_bytes([*bytes.get(14)?, *bytes.get(15)?]);
    Some((width, height))
}

/// The Opus packets of an Ogg Opus file, its two header packets left out.
pub fn ogg_opus_packets(bytes: &[u8]) -> Result<Vec<Vec<u8>>, String> {
    let mut packets = Vec::new();
    let mut partial: Vec<u8> = Vec::new();
    let mut at = 0;
    while at + 27 <= bytes.len() {
        if &bytes[at..at + 4] != b"OggS" {
            return Err("not an Ogg page".to_owned());
        }
        let segments = usize::from(bytes[at + 26]);
        let table = bytes.get(at + 27..at + 27 + segments).ok_or("a page past the file's end")?;
        let mut data = at + 27 + segments;
        for &lacing in table {
            let lacing = usize::from(lacing);
            partial.extend_from_slice(bytes.get(data..data + lacing).ok_or("a segment past the file's end")?);
            data += lacing;
            if lacing < 255 {
                packets.push(std::mem::take(&mut partial));
            }
        }
        at = data;
    }
    let audio: Vec<Vec<u8>> = packets.into_iter().filter(|packet| !packet.starts_with(b"OpusHead") && !packet.starts_with(b"OpusTags")).collect();
    if audio.is_empty() {
        return Err("no Opus packets".to_owned());
    }
    Ok(audio)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ivf_frames_are_read_in_order() {
        let mut file = b"DKIF\0\0\x20\0VP80".to_vec();
        file.resize(32, 0);
        for frame in [&b"abc"[..], b"de"] {
            file.extend_from_slice(&(frame.len() as u32).to_le_bytes());
            file.extend_from_slice(&[0; 8]);
            file.extend_from_slice(frame);
        }
        assert_eq!(ivf_frames(&file).expect("read"), vec![b"abc".to_vec(), b"de".to_vec()]);
        assert!(ivf_frames(b"nope").is_err());
    }

    #[test]
    fn ogg_packets_join_across_segments_and_leave_the_headers_out() {
        let page = |segments: &[u8], data: &[u8]| {
            let mut page = b"OggS".to_vec();
            page.resize(26, 0);
            page.push(segments.len() as u8);
            page.extend_from_slice(segments);
            page.extend_from_slice(data);
            page
        };
        let long = vec![7u8; 300];
        let mut file = page(&[8], b"OpusHead");
        file.extend(page(&[255, 45, 2], &[long.as_slice(), b"xy"].concat()));
        assert_eq!(ogg_opus_packets(&file).expect("read"), vec![long, b"xy".to_vec()]);
    }
}
