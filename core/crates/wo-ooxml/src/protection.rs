//! Document-protection password hashing + the typed settings that carry it.
//!
//! The DOCX file protects itself: `word/settings.xml`
//! `<w:documentProtection w:edit="readOnly" w:hash="…" w:salt="…" …/>` makes
//! Word prompt on re-open (ECMA-376 §17.15.1.30, password form). The hash is
//! PBKDF2-HMAC-SHA512 (100 000 iterations, 32-byte key, 16-byte salt) — the
//! exact parameters the docserver uses (`wo_docserver::docx_util`), so a hash
//! written here verifies there and vice versa.
//!
//! The crate has no crypto dependencies (Cargo.toml is shared workspace-wide),
//! so SHA-512 and HMAC-SHA512 are implemented here; the K64 constants and the
//! initial state are copied from the `sha2` crate's `consts.rs` (the FIPS
//! vectors in the tests pin the implementation against `sha2`/`hmac` output
//! byte for byte, including the docserver's own test vector).
//!
//! [`protect_settings`] is the whole encrypt operation at file level: derive
//! salt+hash from the password, stamp the typed protection, and CLEAR the
//! verbatim `raw_xml` capture — the serializer emits raw XML unchanged when
//! present, so a protection written into the typed model would otherwise
//! never reach the file.

use std::sync::atomic::{AtomicU64, Ordering};

use crate::model::{DocxProtection, DocxSettings};

/// PBKDF2 iterations — matches the docserver / the Python reference
/// (`wopi/auth.py`): 100k (OWASP floor).
pub const PROTECTION_ITERATIONS: u32 = 100_000;
/// PBKDF2 derived-key length in bytes — matches the docserver.
pub const PROTECTION_DKLEN: usize = 32;
/// Random salt length in bytes — matches the docserver.
pub const PROTECTION_SALT_LEN: usize = 16;

// ── SHA-512 (FIPS 180-4) ────────────────────────────────────────────────────

const K64: [u64; 80] = [
    0x428a2f98d728ae22,
    0x7137449123ef65cd,
    0xb5c0fbcfec4d3b2f,
    0xe9b5dba58189dbbc,
    0x3956c25bf348b538,
    0x59f111f1b605d019,
    0x923f82a4af194f9b,
    0xab1c5ed5da6d8118,
    0xd807aa98a3030242,
    0x12835b0145706fbe,
    0x243185be4ee4b28c,
    0x550c7dc3d5ffb4e2,
    0x72be5d74f27b896f,
    0x80deb1fe3b1696b1,
    0x9bdc06a725c71235,
    0xc19bf174cf692694,
    0xe49b69c19ef14ad2,
    0xefbe4786384f25e3,
    0x0fc19dc68b8cd5b5,
    0x240ca1cc77ac9c65,
    0x2de92c6f592b0275,
    0x4a7484aa6ea6e483,
    0x5cb0a9dcbd41fbd4,
    0x76f988da831153b5,
    0x983e5152ee66dfab,
    0xa831c66d2db43210,
    0xb00327c898fb213f,
    0xbf597fc7beef0ee4,
    0xc6e00bf33da88fc2,
    0xd5a79147930aa725,
    0x06ca6351e003826f,
    0x142929670a0e6e70,
    0x27b70a8546d22ffc,
    0x2e1b21385c26c926,
    0x4d2c6dfc5ac42aed,
    0x53380d139d95b3df,
    0x650a73548baf63de,
    0x766a0abb3c77b2a8,
    0x81c2c92e47edaee6,
    0x92722c851482353b,
    0xa2bfe8a14cf10364,
    0xa81a664bbc423001,
    0xc24b8b70d0f89791,
    0xc76c51a30654be30,
    0xd192e819d6ef5218,
    0xd69906245565a910,
    0xf40e35855771202a,
    0x106aa07032bbd1b8,
    0x19a4c116b8d2d0c8,
    0x1e376c085141ab53,
    0x2748774cdf8eeb99,
    0x34b0bcb5e19b48a8,
    0x391c0cb3c5c95a63,
    0x4ed8aa4ae3418acb,
    0x5b9cca4f7763e373,
    0x682e6ff3d6b2b8a3,
    0x748f82ee5defb2fc,
    0x78a5636f43172f60,
    0x84c87814a1f0ab72,
    0x8cc702081a6439ec,
    0x90befffa23631e28,
    0xa4506cebde82bde9,
    0xbef9a3f7b2c67915,
    0xc67178f2e372532b,
    0xca273eceea26619c,
    0xd186b8c721c0c207,
    0xeada7dd6cde0eb1e,
    0xf57d4f7fee6ed178,
    0x06f067aa72176fba,
    0x0a637dc5a2c898a6,
    0x113f9804bef90dae,
    0x1b710b35131c471b,
    0x28db77f523047d84,
    0x32caab7b40c72493,
    0x3c9ebe0a15c9bebc,
    0x431d67c49c100d4c,
    0x4cc5d4becb3e42b6,
    0x597f299cfc657e2a,
    0x5fcb6fab3ad6faec,
    0x6c44198c4a475817,
];

const H0: [u64; 8] = [
    0x6a09e667f3bcc908,
    0xbb67ae8584caa73b,
    0x3c6ef372fe94f82b,
    0xa54ff53a5f1d36f1,
    0x510e527fade682d1,
    0x9b05688c2b3e6c1f,
    0x1f83d9abfb41bd6b,
    0x5be0cd19137e2179,
];

/// One 128-byte block of the message expansion + compression function.
fn sha512_block(state: &mut [u64; 8], block: &[u8]) {
    debug_assert_eq!(block.len(), 128);
    let mut w = [0u64; 16];
    for (i, word) in w.iter_mut().enumerate() {
        let b = &block[i * 8..i * 8 + 8];
        *word = u64::from_be_bytes(b.try_into().expect("8 bytes"));
    }
    // Message schedule, expanded in place over the first 16 slots.
    let mut w_full = [0u64; 80];
    w_full[..16].copy_from_slice(&w);
    for i in 16..80 {
        let s0 =
            w_full[i - 15].rotate_right(1) ^ w_full[i - 15].rotate_right(8) ^ (w_full[i - 15] >> 7);
        let s1 =
            w_full[i - 2].rotate_right(19) ^ w_full[i - 2].rotate_right(61) ^ (w_full[i - 2] >> 6);
        w_full[i] = w_full[i - 16]
            .wrapping_add(s0)
            .wrapping_add(w_full[i - 7])
            .wrapping_add(s1);
    }
    let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = *state;
    for i in 0..80 {
        let s1 = e.rotate_right(14) ^ e.rotate_right(18) ^ e.rotate_right(41);
        let ch = (e & f) ^ ((!e) & g);
        let t1 = h
            .wrapping_add(s1)
            .wrapping_add(ch)
            .wrapping_add(K64[i])
            .wrapping_add(w_full[i]);
        let s0 = a.rotate_right(28) ^ a.rotate_right(34) ^ a.rotate_right(39);
        let maj = (a & b) ^ (a & c) ^ (b & c);
        let t2 = s0.wrapping_add(maj);
        h = g;
        g = f;
        f = e;
        e = d.wrapping_add(t1);
        d = c;
        c = b;
        b = a;
        a = t1.wrapping_add(t2);
    }
    let round = [a, b, c, d, e, f, g, h];
    for (s, r) in state.iter_mut().zip(round) {
        *s = s.wrapping_add(r);
    }
}

/// SHA-512 of `data`, 64 raw bytes.
pub fn sha512(data: &[u8]) -> [u8; 64] {
    let mut state = H0;
    // Padding: 0x80, zeros to ≡ 112 (mod 128), then the 128-bit BE bit length.
    let bit_len = (data.len() as u128) * 8;
    let mut padded = data.to_vec();
    padded.push(0x80);
    while padded.len() % 128 != 112 {
        padded.push(0);
    }
    padded.extend_from_slice(&bit_len.to_be_bytes());
    for block in padded.chunks(128) {
        sha512_block(&mut state, block);
    }
    let mut out = [0u8; 64];
    for (i, word) in state.iter().enumerate() {
        out[i * 8..i * 8 + 8].copy_from_slice(&word.to_be_bytes());
    }
    out
}

// ── HMAC-SHA512 (RFC 2104, 128-byte block) ──────────────────────────────────

fn hmac_sha512(key: &[u8], data: &[u8]) -> [u8; 64] {
    let mut k = [0u8; 128];
    if key.len() > 128 {
        k[..64].copy_from_slice(&sha512(key));
    } else {
        k[..key.len()].copy_from_slice(key);
    }
    let mut ipad = [0x36u8; 128];
    let mut opad = [0x5cu8; 128];
    for i in 0..128 {
        ipad[i] ^= k[i];
        opad[i] ^= k[i];
    }
    let mut inner = Vec::with_capacity(128 + data.len());
    inner.extend_from_slice(&ipad);
    inner.extend_from_slice(data);
    let mut outer = Vec::with_capacity(192);
    outer.extend_from_slice(&opad);
    outer.extend_from_slice(&sha512(&inner));
    sha512(&outer)
}

// ── PBKDF2-HMAC-SHA512 (single block, dkLen ≤ 64 — the docserver's shape) ──

/// U1 = PRF(P, S || INT(1)), Un = PRF(P, U(n-1)), T = U1 ⊕ … ⊕ Uc — the same
/// loop as `wo_docserver::docx_util::pbkdf2_fill`, byte for byte.
fn pbkdf2_fill(password: &[u8], salt: &[u8], iterations: u32, out: &mut [u8]) {
    debug_assert!(out.len() <= 64, "single-block PBKDF2");
    let mut mac_input = Vec::with_capacity(salt.len() + 4);
    mac_input.extend_from_slice(salt);
    mac_input.extend_from_slice(&1u32.to_be_bytes());
    let mut u = hmac_sha512(password, &mac_input);
    let mut t = u;
    for _ in 1..iterations {
        u = hmac_sha512(password, &u);
        for (a, b) in t.iter_mut().zip(u.iter()) {
            *a ^= *b;
        }
    }
    out.copy_from_slice(&t[..out.len()]);
}

// ── hex ─────────────────────────────────────────────────────────────────────

fn to_hex(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        s.push_str(&format!("{b:02x}"));
    }
    s
}

fn from_hex(s: &str) -> Option<Vec<u8>> {
    if !s.len().is_multiple_of(2) {
        return None;
    }
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok())
        .collect()
}

// ── the docserver-compatible API ────────────────────────────────────────────

/// Best-effort 16-byte salt without an OS RNG (this crate has no `getrandom`
/// dependency): a process-wide rotating counter, a stack address (ASLR) and,
/// off wasm, the wall clock, folded through SHA-512. The docserver mints real
/// random salts; a caller that already holds one passes it to
/// [`hash_protection_password`], so only fresh encrypts land here.
fn new_salt_hex() -> String {
    static COUNTER: AtomicU64 = AtomicU64::new(0x0dbe_ef00_d123_4567);
    #[cfg(not(target_arch = "wasm32"))]
    let wall = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    #[cfg(target_arch = "wasm32")]
    let wall = 0u64;
    let mut seed = Vec::with_capacity(32);
    for _ in 0..4 {
        let n = COUNTER.fetch_add(0x9e37_79b9_7f4a_7c15, Ordering::Relaxed);
        let addr = &n as *const u64 as u64;
        seed.extend_from_slice(&(n ^ addr.rotate_left(17) ^ wall.rotate_left(33)).to_be_bytes());
    }
    to_hex(&sha512(&seed)[..PROTECTION_SALT_LEN])
}

/// Derive `(salt_hex, hash_hex)` for a protection password — the same
/// signature and parameters as `wo_docserver::docx_util::hash_protection_password`.
/// A fresh best-effort salt is minted unless one is supplied (the verify path
/// reuses the stored salt).
pub fn hash_protection_password(password: &str, salt_hex: Option<&str>) -> (String, String) {
    let salt_hex = salt_hex.map(str::to_string).unwrap_or_else(new_salt_hex);
    let salt = from_hex(&salt_hex).unwrap_or_default();
    let mut dk = [0u8; PROTECTION_DKLEN];
    pbkdf2_fill(password.as_bytes(), &salt, PROTECTION_ITERATIONS, &mut dk);
    (salt_hex, to_hex(&dk))
}

/// Constant-time check of a supplied password against a stored hash — the
/// same rules as the docserver: anything empty or unparsable fails.
pub fn verify_protection_password(password: &str, salt_hex: &str, hash_hex: &str) -> bool {
    if password.is_empty() || salt_hex.is_empty() || hash_hex.is_empty() {
        return false;
    }
    let Some(salt) = from_hex(salt_hex) else {
        return false;
    };
    let mut dk = [0u8; PROTECTION_DKLEN];
    pbkdf2_fill(password.as_bytes(), &salt, PROTECTION_ITERATIONS, &mut dk);
    let a = &dk[..];
    let Some(b) = from_hex(hash_hex) else {
        return false;
    };
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

// ── the typed-settings operations ───────────────────────────────────────────

/// Apply password protection to the typed settings: `w:documentProtection
/// w:edit="readOnly"` + salt + hash. Clears the verbatim `raw_xml` capture —
/// the serializer emits raw XML unchanged when present, so the protection
/// would never reach the file without this. Errors on an empty password (an
/// encryption without a secret is not an encryption).
pub fn protect_settings(
    settings: &mut DocxSettings,
    password: &str,
) -> Result<(String, String), String> {
    if password.trim().is_empty() {
        return Err("a protection password is required".to_string());
    }
    let (salt, hash) = hash_protection_password(password, None);
    settings.protection = Some(DocxProtection::ReadOnly);
    settings.protection_salt = Some(salt.clone());
    settings.protection_hash = Some(hash.clone());
    settings.raw_xml = None;
    Ok((salt, hash))
}

/// Lift the protection from typed settings — including the verbatim capture,
/// which still carries the old element (clearing the typed fields alone would
/// leave the file protected).
pub fn unprotect_settings(settings: &mut DocxSettings) {
    settings.protection = None;
    settings.protection_salt = None;
    settings.protection_hash = None;
    settings.raw_xml = None;
}

/// Is the document protected at file level (the typed protection field set)?
pub fn is_protected(settings: Option<&DocxSettings>) -> bool {
    settings.and_then(|s| s.protection).is_some()
}

// ── tests ───────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{DocxBody, OoxmlDocument, OoxmlFormat};
    use crate::parser::OoxmlParser;
    use crate::serializer::OoxmlSerializer;

    fn hex(s: &str) -> String {
        s.to_string()
    }

    /// FIPS 180-4 vectors, cross-checked against the `sha2` crate.
    #[test]
    fn sha512_fips_vectors() {
        let e = hex("cf83e1357eefb8bdf1542850d66d8007d620e4050b5715dc83f4a921d36ce9ce47d0d13c5d85f2b0ff8318d2877eec2f63b931bd47417a81a538327af927da3e");
        assert_eq!(to_hex(&sha512(b"")), e);
        let abc = hex("ddaf35a193617abacc417349ae20413112e6fa4e89a97ea20a9eeee64b55d39a2192992a274fc1a836ba3c23a3feebbd454d4423643ce80e2a9ac94fa54ca49f");
        assert_eq!(to_hex(&sha512(b"abc")), abc);
        let long = hex("204a8fc6dda82f0a0ced7beb8e08a41657c16ef468b228a8279be331a703c33596fd15c13b1b07f9aa1d3bea57789ca031ad85c7a71dd70354ec631238ca3445");
        assert_eq!(
            to_hex(&sha512(
                b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"
            )),
            long
        );
        // Multi-block input (>128 bytes) exercises the chunked padding path.
        let multi = sha512(&[b'a'; 200]);
        assert_eq!(multi.len(), 64);
        assert_ne!(multi, sha512(&[b'a'; 201]));
    }

    /// RFC 4231-style HMAC vectors, cross-checked against the `hmac` crate —
    /// the third key is longer than the 128-byte block, forcing the
    /// hash-the-key path.
    #[test]
    fn hmac_sha512_vectors() {
        let fox = hex("b42af09057bac1e2d41708e48a902e09b5ff7f12ab428a4fe86653c73dd248fb82f948a549f7b791a5b41915ee4d1ec3935357e4e2317250d0372afa2ebeeb3a");
        assert_eq!(
            to_hex(&hmac_sha512(
                b"key",
                b"The quick brown fox jumps over the lazy dog"
            )),
            fox
        );
        let jefe = hex("164b7a7bfcf819e2e395fbe73b56e0a387bd64222e831fd610270cd7ea2505549758bf75c05a994a6d034f65f8f0e6fdcaeab1a34d4a6b4b636e070a38bce737");
        assert_eq!(
            to_hex(&hmac_sha512(b"Jefe", b"what do ya want for nothing?")),
            jefe
        );
        let long_key = "01234567890123456789012345678901234567890123456789012345678901234567890123456789012345678901234567890123456789012345678901234567";
        let lk = hex("059ae7cab5c9f5b878ce5188aab9c67b45bded30777bc7b589df3c0cf69d50c9e9fa508e9517f9702b10e7bde19aeeaafdb77e760fc53da17316a96a036f4c14");
        assert_eq!(
            to_hex(&hmac_sha512(long_key.as_bytes(), b"long key test")),
            lk
        );
    }

    /// PBKDF2-HMAC-SHA512, the docserver's parameters — the first vector is
    /// the known 1-iteration answer, the second is the "correct horse" proof
    /// computed with the `sha2`+`hmac` crates using the docserver's exact loop.
    #[test]
    fn pbkdf2_matches_the_reference_implementation() {
        let mut dk = [0u8; PROTECTION_DKLEN];
        pbkdf2_fill(b"password", b"salt", 1, &mut dk);
        assert_eq!(
            to_hex(&dk),
            "867f70cf1ade02cff3752599a3a53dc4af34c7a669815ae5d513554e1c8cf252"
        );
        pbkdf2_fill(
            b"correct horse",
            &from_hex("112233445566778899aabbccddeeff00").expect("16 bytes"),
            PROTECTION_ITERATIONS,
            &mut dk,
        );
        assert_eq!(
            to_hex(&dk),
            "cdf6c2a4279c05502fb5d854a99e9182c5cccf42df28f60b306822a4f9be7f58"
        );
    }

    #[test]
    fn hash_then_verify_round_trip() {
        let (salt, hash) = hash_protection_password("correct horse", None);
        assert_eq!(salt.len(), PROTECTION_SALT_LEN * 2);
        assert_eq!(hash.len(), PROTECTION_DKLEN * 2);
        assert!(verify_protection_password("correct horse", &salt, &hash));
        assert!(!verify_protection_password("wrong horse", &salt, &hash));
        // Same password, fresh salt → different hash (that is what a salt is for).
        let (salt2, hash2) = hash_protection_password("correct horse", None);
        assert_ne!(salt2, salt);
        assert_ne!(hash2, hash);
        // Malformed or empty inputs never verify.
        assert!(!verify_protection_password("", &salt, &hash));
        assert!(!verify_protection_password("correct horse", "", &hash));
        assert!(!verify_protection_password("correct horse", &salt, ""));
        assert!(!verify_protection_password("correct horse", "zz", &hash));
        // A stored (salt, hash) pair is reused verbatim on the verify path.
        let (same_salt, same_hash) = hash_protection_password("correct horse", Some(&salt));
        assert_eq!(same_salt, salt);
        assert_eq!(same_hash, hash);
    }

    #[test]
    fn protect_settings_stamps_the_typed_model_and_clears_raw_xml() {
        let mut settings = DocxSettings {
            raw_xml: Some("<w:settings/>".to_string()),
            ..Default::default()
        };
        let (salt, hash) = protect_settings(&mut settings, "s3cret").expect("protect");
        assert_eq!(settings.protection, Some(DocxProtection::ReadOnly));
        assert_eq!(settings.protection_salt.as_deref(), Some(salt.as_str()));
        assert_eq!(settings.protection_hash.as_deref(), Some(hash.as_str()));
        assert!(
            settings.raw_xml.is_none(),
            "raw_xml would shadow the typed write"
        );
        assert!(verify_protection_password("s3cret", &salt, &hash));
        assert!(is_protected(Some(&settings)));
        // An empty password is refused, and nothing was half-written.
        let mut clean = DocxSettings::default();
        assert!(protect_settings(&mut clean, "   ").is_err());
        assert_eq!(clean, DocxSettings::default());
    }

    #[test]
    fn unprotect_settings_clears_everything_including_raw_xml() {
        let mut settings = DocxSettings {
            raw_xml: Some(
                "<w:settings><w:documentProtection w:edit=\"readOnly\"/></w:settings>".to_string(),
            ),
            ..Default::default()
        };
        protect_settings(&mut settings, "s3cret").expect("protect");
        unprotect_settings(&mut settings);
        assert!(!is_protected(Some(&settings)));
        assert!(settings.protection_salt.is_none() && settings.protection_hash.is_none());
        assert!(
            settings.raw_xml.is_none(),
            "the verbatim capture still carries the element"
        );
    }

    /// The whole file-level encrypt: protect → serialize → RE-OPEN (parse) →
    /// the settings carry the protection, and the stored hash verifies the
    /// password (a re-open prompts). Serialize-again keeps it (raw_xml round
    /// trips verbatim), and unprotect → serialize → re-open is clean.
    #[test]
    fn protection_survives_a_serialize_reopen_round_trip() {
        let minimal = || OoxmlDocument {
            format: OoxmlFormat::Docx,
            version: "1.0".to_string(),
            content_types: vec![],
            main_part: Some("word/document.xml".to_string()),
            shared_strings: vec![],
            part_count: 1,
            core_properties: Default::default(),
            relationships: vec![],
            xlsx_workbook: None,
            docx_body: Some(DocxBody::new()),
        };

        // 1. protect
        let mut doc = minimal();
        let body = doc.docx_body.as_mut().expect("body");
        let mut settings = DocxSettings::default();
        let (salt, hash) = protect_settings(&mut settings, "open sesame").expect("protect");
        body.settings = Some(settings);

        // 2. serialize — the settings part carries the password form element
        let bytes = OoxmlSerializer::new()
            .serialize(&doc)
            .map_err(|e| e.to_string())
            .expect("serialize");

        // 3. re-open — the protection is there and verifies
        let reopened = OoxmlParser::new()
            .parse(&bytes)
            .map_err(|e| e.to_string())
            .expect("re-open");
        let settings = reopened
            .docx_body
            .as_ref()
            .and_then(|b| b.settings.as_ref())
            .expect("settings on re-open");
        assert_eq!(settings.protection, Some(DocxProtection::ReadOnly));
        assert_eq!(settings.protection_salt.as_deref(), Some(salt.as_str()));
        assert_eq!(settings.protection_hash.as_deref(), Some(hash.as_str()));
        assert!(
            verify_protection_password("open sesame", &salt, &hash),
            "the stored hash must verify the password (re-open prompts)"
        );
        assert!(!verify_protection_password("close sesame", &salt, &hash));
        assert!(is_protected(Some(settings)));

        // 4. serialize AGAIN from the re-opened model — the element survives
        let again = OoxmlSerializer::new()
            .serialize(&reopened)
            .map_err(|e| e.to_string())
            .expect("re-serialize");
        let twice = OoxmlParser::new()
            .parse(&again)
            .map_err(|e| e.to_string())
            .expect("second re-open");
        assert!(is_protected(
            twice.docx_body.as_ref().and_then(|b| b.settings.as_ref())
        ));

        // 5. unprotect → serialize → re-open: clean
        let mut doc = reopened;
        let mut settings = doc
            .docx_body
            .as_mut()
            .and_then(|b| b.settings.take())
            .expect("settings");
        unprotect_settings(&mut settings);
        doc.docx_body.as_mut().expect("body").settings = Some(settings);
        let bytes = OoxmlSerializer::new()
            .serialize(&doc)
            .map_err(|e| e.to_string())
            .expect("serialize unprotected");
        let clean = OoxmlParser::new()
            .parse(&bytes)
            .map_err(|e| e.to_string())
            .expect("re-open unprotected");
        assert!(
            !is_protected(clean.docx_body.as_ref().and_then(|b| b.settings.as_ref())),
            "unprotect must reach the file too"
        );
    }
}
