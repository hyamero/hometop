//! The smallest PNG writer that any viewer opens: 8-bit RGB, no filtering, and zlib's stored
//! (uncompressed) deflate blocks, so it needs no compression library.

const SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1a, b'\n'];
const COLOR_TYPE_RGB: u8 = 2;
const NO_FILTER: u8 = 0;
/// zlib's header for deflate with a 32 KiB window and no preset dictionary; its check bits make
/// the pair a multiple of 31 (RFC 1950).
const ZLIB_HEADER: [u8; 2] = [0x78, 0x01];
/// A stored deflate block holds at most this many bytes (RFC 1951 §3.2.4).
const STORED_MAX: usize = 0xffff;

/// A PNG of `pixels`, `0xrrggbb` row by row, `width` wide.
pub fn encode(width: usize, pixels: &[u32]) -> Vec<u8> {
    let height = pixels.len().checked_div(width).unwrap_or(0);
    let mut raw = Vec::with_capacity(height * (1 + width * 3));
    for row in pixels.chunks_exact(width.max(1)).take(height) {
        raw.push(NO_FILTER);
        for &pixel in row {
            raw.extend_from_slice(&pixel.to_be_bytes()[1..]);
        }
    }
    let mut header = Vec::with_capacity(13);
    header.extend_from_slice(&(width as u32).to_be_bytes());
    header.extend_from_slice(&(height as u32).to_be_bytes());
    header.extend_from_slice(&[8, COLOR_TYPE_RGB, 0, 0, 0]);

    let mut png = SIGNATURE.to_vec();
    chunk(&mut png, b"IHDR", &header);
    chunk(&mut png, b"IDAT", &zlib_stored(&raw));
    chunk(&mut png, b"IEND", &[]);
    png
}

fn chunk(png: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    png.extend_from_slice(&(data.len() as u32).to_be_bytes());
    let start = png.len();
    png.extend_from_slice(kind);
    png.extend_from_slice(data);
    let crc = crc32(&png[start..]);
    png.extend_from_slice(&crc.to_be_bytes());
}

fn zlib_stored(data: &[u8]) -> Vec<u8> {
    let mut out = ZLIB_HEADER.to_vec();
    let mut blocks = data.chunks(STORED_MAX).peekable();
    if blocks.peek().is_none() {
        out.extend_from_slice(&[1, 0, 0, 0xff, 0xff]);
    }
    while let Some(block) = blocks.next() {
        let last = blocks.peek().is_none();
        let len = block.len() as u16;
        out.push(u8::from(last));
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&(!len).to_le_bytes());
        out.extend_from_slice(block);
    }
    out.extend_from_slice(&adler32(data).to_be_bytes());
    out
}

const CRC_TABLE: [u32; 256] = crc_table();

const fn crc_table() -> [u32; 256] {
    let mut table = [0u32; 256];
    let mut n = 0;
    while n < 256 {
        let mut c = n as u32;
        let mut k = 0;
        while k < 8 {
            c = if c & 1 == 1 {
                0xedb8_8320 ^ (c >> 1)
            } else {
                c >> 1
            };
            k += 1;
        }
        table[n] = c;
        n += 1;
    }
    table
}

fn crc32(bytes: &[u8]) -> u32 {
    !bytes.iter().fold(!0u32, |crc, &byte| {
        CRC_TABLE[((crc ^ u32::from(byte)) & 0xff) as usize] ^ (crc >> 8)
    })
}

fn adler32(bytes: &[u8]) -> u32 {
    const MOD: u32 = 65521;
    let (mut a, mut b) = (1u32, 0u32);
    for &byte in bytes {
        a = (a + u32::from(byte)) % MOD;
        b = (b + a) % MOD;
    }
    (b << 16) | a
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checksums_match_their_published_check_values() {
        assert_eq!(crc32(b"123456789"), 0xcbf4_3926);
        assert_eq!(crc32(b"IEND"), 0xae42_6082);
        assert_eq!(adler32(b"Wikipedia"), 0x11e6_0398);
    }

    /// Reads the stored blocks back, as an inflater would.
    fn inflate_stored(zlib: &[u8]) -> Vec<u8> {
        assert_eq!(&zlib[..2], ZLIB_HEADER);
        assert_eq!(u16::from_be_bytes([zlib[0], zlib[1]]) % 31, 0);
        let mut at = 2;
        let mut out = Vec::new();
        loop {
            let last = zlib[at] == 1;
            let len = u16::from_le_bytes([zlib[at + 1], zlib[at + 2]]);
            let nlen = u16::from_le_bytes([zlib[at + 3], zlib[at + 4]]);
            assert_eq!(len, !nlen);
            at += 5;
            out.extend_from_slice(&zlib[at..at + usize::from(len)]);
            at += usize::from(len);
            if last {
                break;
            }
        }
        assert_eq!(zlib[at..], adler32(&out).to_be_bytes());
        out
    }

    fn chunks(png: &[u8]) -> Vec<(String, Vec<u8>)> {
        assert_eq!(png[..8], SIGNATURE);
        let mut at = 8;
        let mut found = Vec::new();
        while at < png.len() {
            let len = u32::from_be_bytes(png[at..at + 4].try_into().unwrap()) as usize;
            let body = &png[at + 4..at + 8 + len];
            let crc = u32::from_be_bytes(png[at + 8 + len..at + 12 + len].try_into().unwrap());
            assert_eq!(crc, crc32(body));
            found.push((
                String::from_utf8(body[..4].to_vec()).unwrap(),
                body[4..].to_vec(),
            ));
            at += 12 + len;
        }
        found
    }

    #[test]
    fn a_picture_round_trips_through_its_chunks() {
        let pixels = [0xff0000, 0x00ff00, 0x0000ff, 0x123456, 0xabcdef, 0xffffff];
        let found = chunks(&encode(3, &pixels));
        let kinds: Vec<&str> = found.iter().map(|(kind, _)| kind.as_str()).collect();
        assert_eq!(kinds, ["IHDR", "IDAT", "IEND"]);
        assert_eq!(found[0].1, [0, 0, 0, 3, 0, 0, 0, 2, 8, 2, 0, 0, 0]);
        assert_eq!(
            inflate_stored(&found[1].1),
            [
                0, 0xff, 0, 0, 0, 0xff, 0, 0, 0, 0xff, //
                0, 0x12, 0x34, 0x56, 0xab, 0xcd, 0xef, 0xff, 0xff, 0xff,
            ]
        );
    }

    #[test]
    fn a_large_picture_spans_several_stored_blocks() {
        let pixels = vec![0x808080; 200 * 200];
        let found = chunks(&encode(200, &pixels));
        let raw = inflate_stored(&found[1].1);
        assert_eq!(raw.len(), 200 * (1 + 200 * 3));
        assert!(raw.len() > STORED_MAX);
    }

    mod props {
        use super::*;
        use proptest::prelude::*;

        /// CRC-32 a bit at a time, without the table.
        fn crc32_bitwise(bytes: &[u8]) -> u32 {
            let mut crc = !0u32;
            for &byte in bytes {
                crc ^= u32::from(byte);
                for _ in 0..8 {
                    crc = if crc & 1 == 1 {
                        0xedb8_8320 ^ (crc >> 1)
                    } else {
                        crc >> 1
                    };
                }
            }
            !crc
        }

        fn picture() -> impl Strategy<Value = (usize, Vec<u32>)> {
            prop_oneof![(1usize..40, 0usize..30), (21_000usize..23_000, 1usize..3),].prop_flat_map(
                |(width, height)| {
                    (
                        Just(width),
                        prop::collection::vec(any::<u32>(), width * height),
                    )
                },
            )
        }

        proptest! {
            #![proptest_config(ProptestConfig::with_cases(64))]

            #[test]
            fn a_picture_reads_back_from_its_scanlines(
                (width, pixels) in picture(),
                extra in prop::collection::vec(any::<u32>(), 0..3),
            ) {
                let mut given = pixels.clone();
                given.extend(extra.iter().take(width.saturating_sub(1)));
                let found = chunks(&encode(width, &given));
                let kinds: Vec<&str> = found.iter().map(|(kind, _)| kind.as_str()).collect();
                prop_assert_eq!(kinds, ["IHDR", "IDAT", "IEND"]);
                let height = pixels.len() / width;
                prop_assert_eq!(&found[0].1[..8], &[(width as u32).to_be_bytes(), (height as u32).to_be_bytes()].concat()[..]);
                let raw = inflate_stored(&found[1].1);
                prop_assert_eq!(raw.len(), height * (1 + 3 * width));
                let read: Vec<u32> = raw
                    .chunks(1 + 3 * width)
                    .flat_map(|row| {
                        assert_eq!(row[0], NO_FILTER);
                        row[1..].chunks(3).map(|rgb| u32::from_be_bytes([0, rgb[0], rgb[1], rgb[2]]))
                    })
                    .collect();
                let colours: Vec<u32> = pixels.iter().map(|pixel| pixel & 0xff_ffff).collect();
                prop_assert_eq!(read, colours);
            }

            #[test]
            fn the_crc_table_gives_the_bitwise_crc(bytes in prop::collection::vec(any::<u8>(), 0..300)) {
                prop_assert_eq!(crc32(&bytes), crc32_bitwise(&bytes));
            }
        }
    }
}
