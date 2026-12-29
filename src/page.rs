//! A page is the unit the database reads and writes.
//!
//! ```text
//! byte 0        4                                4096
//!      | CRC-32 | payload (4092 bytes)            |
//! ```

pub const PAGE_SIZE: usize = 4096;
const CHECKSUM_SIZE: usize = 4;
pub const PAYLOAD_SIZE: usize = PAGE_SIZE - CHECKSUM_SIZE;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Page {
    payload: Box<[u8; PAYLOAD_SIZE]>,
}

impl Default for Page {
    fn default() -> Self {
        Self {
            payload: Box::new([0; PAYLOAD_SIZE]),
        }
    }
}

impl Page {
    pub fn payload(&self) -> &[u8; PAYLOAD_SIZE] {
        &self.payload
    }

    pub fn payload_mut(&mut self) -> &mut [u8; PAYLOAD_SIZE] {
        &mut self.payload
    }

    /// The exact bytes stored on disk: checksum first, then payload.
    pub fn to_bytes(&self) -> [u8; PAGE_SIZE] {
        let mut bytes = [0; PAGE_SIZE];
        bytes[..CHECKSUM_SIZE].copy_from_slice(&crc32(&self.payload[..]).to_le_bytes());
        bytes[CHECKSUM_SIZE..].copy_from_slice(&self.payload[..]);
        bytes
    }

    /// Returns `None` if the checksum does not match, meaning the page is damaged.
    pub fn from_bytes(bytes: &[u8; PAGE_SIZE]) -> Option<Self> {
        let (stored, payload) = bytes.split_at(CHECKSUM_SIZE);
        if stored != crc32(payload).to_le_bytes() {
            return None;
        }
        let mut page = Self::default();
        page.payload.copy_from_slice(payload);
        Some(page)
    }
}

/// CRC-32 (the one used by zip and PNG), one byte at a time.
fn crc32(data: &[u8]) -> u32 {
    let crc = data.iter().fold(u32::MAX, |crc, &byte| {
        CRC_TABLE[usize::from(crc as u8 ^ byte)] ^ (crc >> 8)
    });
    !crc
}

/// The effect of each possible byte on the checksum, worked out at compile time.
static CRC_TABLE: [u32; 256] = {
    let mut table = [0; 256];
    let mut byte = 0;
    while byte < 256 {
        let mut crc = byte as u32;
        let mut bit = 0;
        while bit < 8 {
            crc = if crc & 1 == 1 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
            bit += 1;
        }
        table[byte] = crc;
        byte += 1;
    }
    table
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crc32_matches_the_published_check_value() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
    }

    #[test]
    fn page_survives_a_round_trip() {
        let mut page = Page::default();
        page.payload_mut()[..5].copy_from_slice(b"hello");
        assert_eq!(Page::from_bytes(&page.to_bytes()), Some(page));
    }

    #[test]
    fn flipping_any_single_byte_is_detected() {
        let good = Page::default().to_bytes();
        for position in 0..PAGE_SIZE {
            let mut bad = good;
            bad[position] ^= 0xFF;
            assert_eq!(Page::from_bytes(&bad), None, "missed byte {position}");
        }
    }
}
