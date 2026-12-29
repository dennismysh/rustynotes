//! Word files are ZIP files. This writes one, and needs no more of the format.

use std::io::Write;

use flate2::write::DeflateEncoder;
use flate2::Compression;

pub fn zip(files: &[(String, Vec<u8>)]) -> std::io::Result<Vec<u8>> {
    // 1 January 1980, the first day there is.
    const DATE: u32 = 0x0021_0000;
    let mut out = Vec::new();
    let mut index = Vec::new();
    for (name, data) in files {
        let mut encoder = DeflateEncoder::new(Vec::new(), Compression::default());
        encoder.write_all(data)?;
        let packed = encoder.finish()?;
        let start = size(out.len())?;
        // Version, names in UTF-8, deflate.
        let mut header: Vec<u8> = Vec::new();
        for number in [20u16, 0x0800, 8] {
            header.extend(number.to_le_bytes());
        }
        for number in [DATE, crc32fast::hash(data), size(packed.len())?, size(data.len())?] {
            header.extend(number.to_le_bytes());
        }
        header.extend((name.len() as u16).to_le_bytes());
        header.extend(0u16.to_le_bytes());

        out.extend(0x0403_4b50u32.to_le_bytes());
        out.extend(&header);
        out.extend(name.as_bytes());
        out.extend(packed);

        index.extend(0x0201_4b50u32.to_le_bytes());
        index.extend(20u16.to_le_bytes());
        index.extend(&header);
        // No comment, first disk, no attributes.
        index.extend([0u8; 10]);
        index.extend(start.to_le_bytes());
        index.extend(name.as_bytes());
    }
    let start = size(out.len())?;
    let count = (files.len() as u16).to_le_bytes();
    out.extend(&index);
    out.extend(0x0605_4b50u32.to_le_bytes());
    out.extend([0u8; 4]);
    out.extend(count);
    out.extend(count);
    out.extend(size(index.len())?.to_le_bytes());
    out.extend(start.to_le_bytes());
    out.extend([0u8; 2]);
    Ok(out)
}

fn size(len: usize) -> std::io::Result<u32> {
    len.try_into().map_err(|_| std::io::Error::other("The document is too large"))
}
