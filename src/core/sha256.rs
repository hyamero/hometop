use std::ffi::{c_int, c_void};

const DIGEST_LENGTH: usize = 32;

/// `CC_SHA256_CTX` from `<CommonCrypto/CommonDigest.h>`.
#[repr(C)]
struct Sha256Context {
    count: [u32; 2],
    hash: [u32; 8],
    wbuf: [u32; 16],
}

// CommonCrypto is part of libSystem, which every macOS binary links.
unsafe extern "C" {
    fn CC_SHA256_Init(context: *mut Sha256Context) -> c_int;
    fn CC_SHA256_Update(context: *mut Sha256Context, data: *const c_void, len: u32) -> c_int;
    fn CC_SHA256_Final(digest: *mut u8, context: *mut Sha256Context) -> c_int;
}

/// The SHA-256 digest of `bytes` as lowercase hex.
pub fn sha256_hex(bytes: &[u8]) -> String {
    digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn digest(bytes: &[u8]) -> [u8; DIGEST_LENGTH] {
    let mut context = Sha256Context {
        count: [0; 2],
        hash: [0; 8],
        wbuf: [0; 16],
    };
    let mut digest = [0; DIGEST_LENGTH];
    // SAFETY: `context` is a live `CC_SHA256_CTX`, each chunk's length fits the `CC_LONG` it is
    // passed as, and `digest` has the `CC_SHA256_DIGEST_LENGTH` bytes `Final` writes.
    unsafe {
        CC_SHA256_Init(&mut context);
        for chunk in bytes.chunks(u32::MAX as usize) {
            CC_SHA256_Update(&mut context, chunk.as_ptr().cast(), chunk.len() as u32);
        }
        CC_SHA256_Final(digest.as_mut_ptr(), &mut context);
    }
    digest
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha256_matches_the_nist_vectors() {
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            sha256_hex(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
        );
    }
}
