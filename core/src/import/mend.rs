// gets a picture back out of a backup that a phone packed wrong

use flate2::Crc;

// some phones put junk in front of a bigger picture, which no zip reader gets past, but the picture is whole behind it
pub(super) fn mend(packed: &[u8], size: usize, checksum: u32) -> Option<Vec<u8>> {
    let pieces = (0..packed.len()).find_map(|start| pieces(&packed[start..]))?;
    let all = pieces.concat();
    let picture = &all[all.len().checked_sub(size)?..];
    let mut crc = Crc::new();
    crc.update(picture);
    // without a match this could be anything, and no picture is better than a broken one
    (size > 0 && crc.sum() == checksum).then(|| picture.to_vec())
}

// pictures don't get smaller, so they're only cut into pieces with their length in front, and those have to lead right to the end
fn pieces(packed: &[u8]) -> Option<Vec<&[u8]>> {
    let (mut rest, mut pieces) = (packed, Vec::new());
    loop {
        let (head, after) = rest.split_first_chunk::<5>()?;
        let [kind, a, b, c, d] = *head;
        let length = u16::from_le_bytes([a, b]);
        if kind > 1 || length != !u16::from_le_bytes([c, d]) {
            return None;
        }
        let (piece, next) = after.split_at_checked(usize::from(length))?;
        pieces.push(piece);
        rest = next;
        if kind == 1 {
            return rest.is_empty().then_some(pieces);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture() -> Vec<u8> {
        (0..90_000u32).map(|i| (i.wrapping_mul(2_654_435_761) >> 24) as u8).collect()
    }

    fn checksum(raw: &[u8]) -> u32 {
        let mut crc = Crc::new();
        crc.update(raw);
        crc.sum()
    }

    // what the phone wrote, a stray piece first and four bytes too many in front of the real thing
    fn packed_wrong(picture: &[u8]) -> Vec<u8> {
        let mut packed = vec![1, 0, 0, 0, 0];
        packed.extend_from_slice(&picture[512..60_000]);
        let whole = [&[9u8; 4], picture].concat();
        let count = whole.chunks(32_768).count();
        for (i, piece) in whole.chunks(32_768).enumerate() {
            let length = piece.len() as u16;
            packed.push(u8::from(i + 1 == count));
            packed.extend_from_slice(&length.to_le_bytes());
            packed.extend_from_slice(&(!length).to_le_bytes());
            packed.extend_from_slice(piece);
        }
        packed
    }

    #[test]
    fn finds_the_picture_behind_the_junk() {
        let picture = picture();
        assert_eq!(mend(&packed_wrong(&picture), picture.len(), checksum(&picture)), Some(picture));
    }

    #[test]
    fn never_hands_out_something_else() {
        let picture = picture();
        let packed = packed_wrong(&picture);
        assert_eq!(mend(&packed, picture.len(), checksum(&picture) ^ 1), None);
        assert_eq!(mend(&packed[..packed.len() - 9], picture.len(), checksum(&picture)), None);
        assert_eq!(mend(&packed, usize::MAX, 0), None);
        assert_eq!(mend(&[], 0, 0), None);
    }
}
