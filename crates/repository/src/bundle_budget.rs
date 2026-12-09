//! Cheap admission bounds on reviewed bundle headers before Git imports bytes.
//! This is not a decompression, disk, memory or subprocess deadline guarantee.
const MAX_HEADER_BYTES: usize = 1024 * 1024;
const MAX_PACK_OBJECTS: u32 = 100_000;

pub(crate) fn check_pack_header(bytes: &[u8]) -> Result<u32, &'static str> {
    if !bytes.starts_with(b"# v2 git bundle\n") && !bytes.starts_with(b"# v3 git bundle\n") {
        return Err("unsupported offline bundle header");
    }
    // A bundle header is terminated by an empty LF-delimited line.
    let offset = bytes[..bytes.len().min(MAX_HEADER_BYTES)]
        .windows(2)
        .position(|pair| pair == b"\n\n")
        .ok_or("offline bundle header exceeds budget or lacks terminator")?
        + 2;
    let pack = &bytes[offset..];
    // The repository importer accepts SHA-1 Git objects only. A pack has a
    // 12-byte header and a checksum trailer of at least 20 bytes.
    if pack.len() < 32 || !pack.starts_with(b"PACK") {
        return Err("invalid offline bundle pack header");
    }
    let version = u32::from_be_bytes(pack[4..8].try_into().unwrap());
    let objects = u32::from_be_bytes(pack[8..12].try_into().unwrap());
    if !matches!(version, 2 | 3) {
        return Err("unsupported offline bundle pack version");
    }
    if !(1..=MAX_PACK_OBJECTS).contains(&objects) {
        return Err("offline bundle pack object count exceeds budget");
    }
    Ok(objects)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn header(version: u32, count: u32) -> Vec<u8> {
        let mut bytes =
            b"# v2 git bundle\n0123456789012345678901234567890123456789 HEAD\n\nPACK".to_vec();
        bytes.extend(version.to_be_bytes());
        bytes.extend(count.to_be_bytes());
        bytes.extend([0; 20]);
        bytes
    }

    #[test]
    fn rejects_excessive_counts_before_import() {
        for count in [1, 252, 429, MAX_PACK_OBJECTS] {
            assert_eq!(check_pack_header(&header(2, count)), Ok(count));
        }
        for count in [0, MAX_PACK_OBJECTS + 1, u32::MAX] {
            assert!(check_pack_header(&header(2, count)).is_err());
        }
    }

    #[test]
    fn rejects_invalid_or_truncated_headers() {
        let good = header(3, 10);
        assert_eq!(check_pack_header(&good), Ok(10));
        for len in 0..good.len() {
            assert!(check_pack_header(&good[..len]).is_err());
        }
        assert!(check_pack_header(&header(1, 10)).is_err());
        let mut bad = good;
        let offset = bad.windows(2).position(|p| p == b"\n\n").unwrap() + 2;
        bad[offset] = b'X';
        assert!(check_pack_header(&bad).is_err());
    }

    #[test]
    fn rejects_unbounded_bundle_metadata() {
        let mut large = b"# v3 git bundle\n".to_vec();
        large.resize(MAX_HEADER_BYTES, b'x');
        large.extend(b"\n\nPACK");
        large.extend(2_u32.to_be_bytes());
        large.extend(1_u32.to_be_bytes());
        large.extend([0; 20]);
        assert!(check_pack_header(&large).is_err());
    }
}
