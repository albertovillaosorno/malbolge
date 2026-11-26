// Copyright:
//   - Copyright © 2026 Alberto Villa Osorno.
// SPDX-License-Identifier:
//   - Apache-2.0
// Confidential:
//   - false
// License-File:
//   - LICENSE
//
// Boundary-Contract:
// - Owns:
//   - Rechecking source bytes against the normalized C frontend SHA-256 claim.
// - Must-Not:
//   - Trust frontend-provided digest bytes without hashing the source witness.
// - Allows:
//   - Inputs: an exact immutable source byte stream.
//   - Outputs: deterministic 32-byte SHA-256 digest.
//   - Side effects: none.
// - Split-When:
//   - A maintained audited digest library becomes available at this boundary.
// - Merge-When:
//   - The native frontend and this adapter share one cryptographic verifier.
// - Summary:
//   - Rejects substituted source witnesses before any typed-IR publication.

//! Dependency-free SHA-256 adapted from this repository's algorithm runtime.

use std::iter::once;

const SHA256_K: [u32; 64] = [
    0x428a_2f98,
    0x7137_4491,
    0xb5c0_fbcf,
    0xe9b5_dba5,
    0x3956_c25b,
    0x59f1_11f1,
    0x923f_82a4,
    0xab1c_5ed5,
    0xd807_aa98,
    0x1283_5b01,
    0x2431_85be,
    0x550c_7dc3,
    0x72be_5d74,
    0x80de_b1fe,
    0x9bdc_06a7,
    0xc19b_f174,
    0xe49b_69c1,
    0xefbe_4786,
    0x0fc1_9dc6,
    0x240c_a1cc,
    0x2de9_2c6f,
    0x4a74_84aa,
    0x5cb0_a9dc,
    0x76f9_88da,
    0x983e_5152,
    0xa831_c66d,
    0xb003_27c8,
    0xbf59_7fc7,
    0xc6e0_0bf3,
    0xd5a7_9147,
    0x06ca_6351,
    0x1429_2967,
    0x27b7_0a85,
    0x2e1b_2138,
    0x4d2c_6dfc,
    0x5338_0d13,
    0x650a_7354,
    0x766a_0abb,
    0x81c2_c92e,
    0x9272_2c85,
    0xa2bf_e8a1,
    0xa81a_664b,
    0xc24b_8b70,
    0xc76c_51a3,
    0xd192_e819,
    0xd699_0624,
    0xf40e_3585,
    0x106a_a070,
    0x19a4_c116,
    0x1e37_6c08,
    0x2748_774c,
    0x34b0_bcb5,
    0x391c_0cb3,
    0x4ed8_aa4a,
    0x5b9c_ca4f,
    0x682e_6ff3,
    0x748f_82ee,
    0x78a5_636f,
    0x84c8_7814,
    0x8cc7_0208,
    0x90be_fffa,
    0xa450_6ceb,
    0xbef9_a3f7,
    0xc671_78f2,
];

const INITIAL_STATE: [u32; 8] = [
    0x6a09_e667,
    0xbb67_ae85,
    0x3c6e_f372,
    0xa54f_f53a,
    0x510e_527f,
    0x9b05_688c,
    0x1f83_d9ab,
    0x5be0_cd19,
];

/// Hash source bytes with one fixed block buffer and a 16-word schedule.
#[expect(
    clippy::redundant_pub_crate,
    reason = "private digest helper; public violates unreachable_pub"
)]
pub(super) fn sha256(data: &[u8]) -> [u8; 32] {
    let mut state = INITIAL_STATE;
    let (blocks, remainder) = data.as_chunks::<64>();
    for block in blocks {
        compress(&mut state, block);
    }
    let mut tail = [0u8; 64];
    for (slot, byte) in tail
        .iter_mut()
        .zip(remainder.iter().copied().chain(once(0x80)))
    {
        *slot = byte;
    }
    // The 64-bit length must occupy the last eight bytes of the final
    // block. A remainder of 56 or more bytes requires a second block.
    if remainder.len() >= 56 {
        compress(&mut state, &tail);
        tail = [0u8; 64];
    }
    let length = bit_length(data.len()).to_be_bytes();
    for (slot, byte) in tail.iter_mut().rev().zip(length.into_iter().rev()) {
        *slot = byte;
    }
    compress(&mut state, &tail);
    digest_bytes(state)
}

// SHA-256 encodes the message length modulo 2^64 bits. Preserve those
// low bits explicitly on any supported usize width.
fn bit_length(length: usize) -> u64 {
    let mut low = [0u8; 8];
    for (slot, byte) in low.iter_mut().zip(length.to_le_bytes()) {
        *slot = byte;
    }
    u64::from_le_bytes(low).wrapping_mul(8)
}

fn compress(state: &mut [u32; 8], block: &[u8; 64]) {
    let mut schedule = [0u32; 16];
    let (words, _) = block.as_chunks::<4>();
    for (slot, word) in schedule.iter_mut().zip(words) {
        *slot = u32::from_be_bytes(*word);
    }
    let mut working = *state;
    for (word, constant) in schedule.into_iter().zip(SHA256_K) {
        round(&mut working, constant, word);
    }
    for constant in SHA256_K.into_iter().skip(16) {
        let word = next_word(&mut schedule);
        round(&mut working, constant, word);
    }
    for (digest, word) in state.iter_mut().zip(working) {
        *digest = digest.wrapping_add(word);
    }
}

fn digest_bytes(state: [u32; 8]) -> [u8; 32] {
    let mut digest = [0u8; 32];
    let (words, _) = digest.as_chunks_mut::<4>();
    for (slot, word) in words.iter_mut().zip(state) {
        *slot = word.to_be_bytes();
    }
    digest
}

// The schedule window spans W[t-16] through W[t-1]. Destructure the
// four FIPS 180-4 recurrence taps, then slide the complete window.
const fn next_word(schedule: &mut [u32; 16]) -> u32 {
    let [
        oldest,
        lower,
        _,
        _,
        _,
        _,
        _,
        _,
        _,
        seventh,
        _,
        _,
        _,
        _,
        upper,
        _,
    ] = *schedule;
    let sigma0 =
        lower.rotate_right(7) ^ lower.rotate_right(18) ^ (lower >> 3u32);
    let sigma1 =
        upper.rotate_right(17) ^ upper.rotate_right(19) ^ (upper >> 10u32);
    let word = oldest
        .wrapping_add(sigma0)
        .wrapping_add(seventh)
        .wrapping_add(sigma1);
    schedule.rotate_left(1);
    let [.., last] = schedule;
    *last = word;
    word
}

const fn round(state: &mut [u32; 8], constant: u32, word: u32) {
    let [
        a_word,
        b_word,
        c_word,
        d_word,
        e_word,
        f_word,
        g_word,
        h_word,
    ] = *state;
    let sigma1 = e_word.rotate_right(6)
        ^ e_word.rotate_right(11)
        ^ e_word.rotate_right(25);
    let choice = (e_word & f_word) ^ (!e_word & g_word);
    let temp1 = h_word
        .wrapping_add(sigma1)
        .wrapping_add(choice)
        .wrapping_add(constant)
        .wrapping_add(word);
    let sigma0 = a_word.rotate_right(2)
        ^ a_word.rotate_right(13)
        ^ a_word.rotate_right(22);
    let majority = (a_word & b_word) ^ (a_word & c_word) ^ (b_word & c_word);
    let temp2 = sigma0.wrapping_add(majority);
    *state = [
        temp1.wrapping_add(temp2),
        a_word,
        b_word,
        c_word,
        d_word.wrapping_add(temp1),
        e_word,
        f_word,
        g_word,
    ];
}

#[cfg(test)]
mod tests {
    use std::fmt::Write as _;

    use super::sha256;

    // Frozen independent digest values for the repeating full byte cycle.
    const PADDING_VECTORS: [(usize, &str); 17] = [
        (
            1,
            concat!(
                "6e340b9cffb37a989ca544e6bb780a2c",
                "78901d3fb33738768511a30617afa01d"
            ),
        ),
        (
            55,
            concat!(
                "463eb28e72f82e0a96c0a4cc53690c57",
                "1281131f672aa229e0d45ae59b598b59"
            ),
        ),
        (
            56,
            concat!(
                "da2ae4d6b36748f2a318f23e7ab1dfdf",
                "45acdc9d049bd80e59de82a60895f562"
            ),
        ),
        (
            57,
            concat!(
                "2fe741af801cc238602ac0ec6a7b0c3a",
                "8a87c7fc7d7f02a3fe03d1c12eac4d8f"
            ),
        ),
        (
            63,
            concat!(
                "29af2686fd53374a36b0846694cc3421",
                "77e428d1647515f078784d69cdb9e488"
            ),
        ),
        (
            64,
            concat!(
                "fdeab9acf3710362bd2658cdc9a29e8f",
                "9c757fcf9811603a8c447cd1d9151108"
            ),
        ),
        (
            65,
            concat!(
                "4bfd2c8b6f1eec7a2afeb48b934ee4b2",
                "694182027e6d0fc075074f2fabb31781"
            ),
        ),
        (
            119,
            concat!(
                "da18797ed7c3a777f0847f429724a2d8",
                "cd5138e6ed2895c3fa1a6d39d18f7ec6"
            ),
        ),
        (
            120,
            concat!(
                "f52b23db1fbb6ded89ef42a23ce0c892",
                "2c45f25c50b568a93bf1c075420bbb7c"
            ),
        ),
        (
            121,
            concat!(
                "335a461692b30bba1d647cc71604e88e",
                "676c90e4c22455d0b8c83f4bd7c8ac9b"
            ),
        ),
        (
            127,
            concat!(
                "92ca0fa6651ee2f97b884b7246a562fa",
                "71250fedefe5ebf270d31c546bfea976"
            ),
        ),
        (
            128,
            concat!(
                "471fb943aa23c511f6f72f8d1652d9c8",
                "80cfa392ad80503120547703e56a2be5"
            ),
        ),
        (
            129,
            concat!(
                "5099c6a56203f9687f7d33f4bfdf576d",
                "31dc91f6b695ecea38b2770c87631135"
            ),
        ),
        (
            255,
            concat!(
                "3f8591112c6bbe5c963965954e293108",
                "b7208ed2af893e500d859368c654eabe"
            ),
        ),
        (
            256,
            concat!(
                "40aff2e9d2d8922e47afd4648e696749",
                "7158785fbd1da870e7110266bf944880"
            ),
        ),
        (
            257,
            concat!(
                "54acfbfedc4d8da40f76f275e1a98f10",
                "af8ef1fb9fb39e5a67a00aabcbe6597c"
            ),
        ),
        (
            1024,
            concat!(
                "785b0751fc2c53dc14a4ce3d800e69ef",
                "9ce1009eb327ccf458afe09c242c26c9"
            ),
        ),
    ];

    fn require_digest(input: &[u8], expected: &str) -> Result<(), String> {
        let mut actual = String::with_capacity(64);
        for byte in sha256(input) {
            write!(&mut actual, "{byte:02x}")
                .map_err(|error| error.to_string())?;
        }
        if actual != expected {
            return Err(format!(
                "SHA-256 of {} bytes: expected {expected}, got {actual}",
                input.len()
            ));
        }
        Ok(())
    }

    #[test]
    fn known_nist_vectors() -> Result<(), String> {
        for (input, expected) in [
            (
                b"".as_slice(),
                concat!(
                    "e3b0c44298fc1c149afbf4c8996fb924",
                    "27ae41e4649b934ca495991b7852b855"
                ),
            ),
            (
                b"abc".as_slice(),
                concat!(
                    "ba7816bf8f01cfea414140de5dae2223",
                    "b00361a396177a9cb410ff61f20015ad"
                ),
            ),
            (
                b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"
                    .as_slice(),
                concat!(
                    "248d6a61d20638b8e5c026930c3e6039",
                    "a33ce45964ff2167f6ecedd419db06c1"
                ),
            ),
        ] {
            require_digest(input, expected)?;
        }
        require_digest(
            &vec![b'a'; 1_000_000],
            concat!(
                "cdc76e5c9914fb9281a1c7e284d73e67",
                "f1809a48a497200e046d39ccc7112cd0"
            ),
        )
    }

    #[test]
    fn source_digest_matches_independent_padding_vectors() -> Result<(), String>
    {
        for (length, expected) in PADDING_VECTORS {
            let input = (0..=u8::MAX).cycle().take(length).collect::<Vec<_>>();
            require_digest(&input, expected)?;
        }
        Ok(())
    }
}
