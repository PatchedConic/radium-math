//! The zip container of a `.rmath` file, on bytes in memory.
//!
//! Only what the format needs: entries one after the other, without compression.
//! Other programs can open such a zip, but this reader accepts only one that is
//! byte for byte what [`write`] gives. That leaves no room for hidden, duplicate
//! or overlapping entries, or for sizes that are not true (SEC-11).
//!
//! The layout is in APPNOTE.TXT, the zip specification: a header and the content
//! of each entry, then a list of all entries (the central directory), then an
//! end record. Numbers are little-endian.

const LOCAL_SIGNATURE: &[u8] = b"PK\x03\x04";
const CENTRAL_SIGNATURE: &[u8] = b"PK\x01\x02";
const END_SIGNATURE: &[u8] = b"PK\x05\x06";

/// Version 2.0 of the specification.
const VERSION: u16 = 20;
/// The same, and "Unix", which gives the file permissions below a meaning.
const MADE_BY: u16 = (3 << 8) | VERSION;
/// 1 January 1980, the earliest date: a real one would make every save different.
const DATE: u16 = (1 << 5) | 1;
/// An ordinary file that its owner can write.
const PERMISSIONS: u32 = 0o100_644 << 16;

/// One file in the archive.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Entry<'a> {
    pub name: &'a str,
    pub content: &'a [u8],
}

/// Writes an archive. `None` if it would be 4 GB or more, or has too many
/// entries for a zip.
pub fn write(entries: &[Entry]) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let mut directory = Vec::new();
    for Entry { name, content } in entries {
        let offset = u32::try_from(out.len()).ok()?;
        let size = u32::try_from(content.len()).ok()?.to_le_bytes();
        let name_length = u16::try_from(name.len()).ok()?.to_le_bytes();
        // The part that both headers share: the version, no flags, no compression,
        // time and date, checksum, size twice, length of the name, and no extra
        // fields.
        let mut shared = Vec::new();
        for number in [VERSION, 0, 0, 0, DATE] {
            shared.extend(number.to_le_bytes());
        }
        shared.extend(crc32(content).to_le_bytes());
        shared.extend([size, size].concat());
        shared.extend([name_length, [0, 0]].concat());

        out.extend(LOCAL_SIGNATURE);
        out.extend(&shared);
        out.extend(name.as_bytes());
        out.extend(*content);

        directory.extend(CENTRAL_SIGNATURE);
        directory.extend(MADE_BY.to_le_bytes());
        directory.extend(&shared);
        // No comment, disk 0, and no internal attributes.
        directory.extend([0; 6]);
        directory.extend(PERMISSIONS.to_le_bytes());
        directory.extend(offset.to_le_bytes());
        directory.extend(name.as_bytes());
    }
    let count = u16::try_from(entries.len()).ok()?.to_le_bytes();
    let directory_offset = u32::try_from(out.len()).ok()?;
    let directory_size = u32::try_from(directory.len()).ok()?;
    out.extend(directory);
    out.extend(END_SIGNATURE);
    // Disk numbers.
    out.extend([0; 4]);
    out.extend([count, count].concat());
    out.extend(directory_size.to_le_bytes());
    out.extend(directory_offset.to_le_bytes());
    // No comment.
    out.extend([0; 2]);
    Some(out)
}

/// The first entry, without a check of the rest. It says which version of the
/// format the rest has.
pub fn first(bytes: &[u8]) -> Option<Entry<'_>> {
    next_entry(&mut { bytes })
}

/// All entries. `None` if there are more than `limit`, or if the archive is not
/// exactly as [`write`] makes it.
pub fn read(bytes: &[u8], limit: usize) -> Option<Vec<Entry<'_>>> {
    let mut entries = Vec::new();
    let mut rest = bytes;
    while !rest.starts_with(CENTRAL_SIGNATURE) && !rest.starts_with(END_SIGNATURE) {
        if entries.len() == limit {
            return None;
        }
        entries.push(next_entry(&mut rest)?);
    }
    // This covers the checksums and the directory too.
    (write(&entries)? == bytes).then_some(entries)
}

/// Splits one entry off the front. It looks only at what it needs to find the
/// end of the entry, and never past the end of `rest`.
fn next_entry<'a>(rest: &mut &'a [u8]) -> Option<Entry<'a>> {
    let mut take = |count: usize| {
        let (taken, left) = rest.split_at_checked(count)?;
        *rest = left;
        Some(taken)
    };
    if take(4)? != LOCAL_SIGNATURE {
        return None;
    }
    // Version, flags, compression, time, date and checksum, and one of the sizes.
    take(18)?;
    let size = u32::from_le_bytes(take(4)?.try_into().ok()?);
    let name_length = u16::from_le_bytes(take(2)?.try_into().ok()?);
    // The length of the extra fields.
    take(2)?;
    let name = std::str::from_utf8(take(usize::from(name_length))?).ok()?;
    let content = take(usize::try_from(size).ok()?)?;
    Some(Entry { name, content })
}

/// For each byte, its share of the checksum.
const CRC_TABLE: [u32; 256] = {
    let mut table = [0; 256];
    let mut byte = 0;
    while byte < 256 {
        let mut value = byte as u32;
        let mut bit = 0;
        while bit < 8 {
            value = if value & 1 == 1 {
                (value >> 1) ^ 0xEDB8_8320
            } else {
                value >> 1
            };
            bit += 1;
        }
        table[byte] = value;
        byte += 1;
    }
    table
};

/// The checksum that zip uses, CRC-32.
fn crc32(content: &[u8]) -> u32 {
    let step = |crc: u32, byte: &u8| {
        let index = (crc ^ u32::from(*byte)) & 0xFF;
        (crc >> 8) ^ CRC_TABLE[index as usize]
    };
    !content.iter().fold(u32::MAX, step)
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn fil_01_the_checksum_is_crc_32() {
        // The published check value.
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        assert_eq!(crc32(b""), 0);
    }

    #[test]
    fn sec_11_the_number_of_entries_is_limited() {
        let entry = Entry {
            name: "a",
            content: b"b",
        };
        let bytes = write(&[entry; 3]).unwrap();
        assert_eq!(read(&bytes, 3), Some(vec![entry; 3]));
        assert_eq!(read(&bytes, 2), None);
    }

    #[test]
    fn sec_11_nothing_can_be_added_to_an_archive() {
        let entry = Entry {
            name: "a",
            content: b"b",
        };
        let bytes = write(&[entry]).unwrap();
        for changed in [[b"x", &bytes[..]].concat(), [&bytes[..], b"x"].concat()] {
            assert_eq!(read(&changed, 9), None);
        }
    }

    proptest! {
        #[test]
        fn fil_01_written_entries_are_read_back(
            files in prop::collection::vec(("[a-z./]{0,9}", prop::collection::vec(any::<u8>(), 0..50)), 0..4)
        ) {
            let entries: Vec<_> = files
                .iter()
                .map(|(name, content)| Entry { name, content })
                .collect();
            let bytes = write(&entries).unwrap();
            prop_assert_eq!(first(&bytes), entries.first().copied());
            prop_assert_eq!(read(&bytes, 9), Some(entries));
        }

        /// Random bytes behind a true signature, to get past the first check.
        #[test]
        fn sec_11_any_bytes_are_read_or_refused(bytes in prop::collection::vec(any::<u8>(), 0..200)) {
            let bytes = [LOCAL_SIGNATURE, &bytes].concat();
            first(&bytes);
            prop_assert_eq!(read(&bytes, 9), None);
        }
    }
}
