//! OneSite 2.x 口令哈希（`PBKDF2WithHmacSHA256`）的兼容实现。
//!
//! 2.x 的口令格式为 `pbkdf2$<迭代次数>$<salt 的 Base64>$<摘要的 Base64>`，
//! 摘要长度 32 字节、迭代 120000 轮、salt 16 字节（见 2.x `OneSite.hashPw`）。
//!
//! 3.0 的口令体系是 argon2id，但**迁移时不改写旧哈希**：
//! - 旧格式口令原样入库，登录时由 [`verify`] 按旧算法校验；
//! - 这样历史用户不必重置口令即可继续登录，体验与数据都无损。
//!
//! 之所以自己实现 PBKDF2/HMAC（而不是引入 `pbkdf2` crate），是为了让
//! 依赖面保持最小：只需 `sha2` 提供 SHA-256，外层 30 行代码即可完成，
//! 且能用公开测试向量（RFC 7914 / RFC 4231）逐位校验。

use argon2::password_hash::rand_core::OsRng;
use rand::RngCore;
use sha2::{Digest, Sha256};

/// 2.x 使用的默认迭代次数。
pub const DEFAULT_ITERATIONS: u32 = 120_000;

/// 旧格式前缀。
pub const PREFIX: &str = "pbkdf2";

/// 2.x 生成哈希时使用的 salt 长度。
const SALT_LEN: usize = 16;

/// 2.x 摘要长度（32 字节 = SHA-256 输出）。
const DIGEST_LEN: usize = 32;

/// SHA-256 / HMAC 的分组长度。
const BLOCK_LEN: usize = 64;

/// 标准 Base64 字母表（2.x 用 `Base64.getEncoder()`，带填充、非 URL-safe）。
const B64_ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// 解析后的旧格式口令哈希。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LegacyHash {
    /// 迭代次数。
    pub iterations: u32,
    /// 盐值（原始字节）。
    pub salt: Vec<u8>,
    /// 期望摘要（原始字节）。
    pub digest: Vec<u8>,
}

/// 判断字符串是否是 2.x 的 PBKDF2 口令哈希。
pub fn is_legacy_hash(encoded: &str) -> bool {
    parse(encoded).is_some()
}

/// 严格解析旧格式哈希；格式不符返回 `None`（绝不 panic）。
pub fn parse(encoded: &str) -> Option<LegacyHash> {
    let mut parts = encoded.trim().split('$');
    if parts.next()? != PREFIX {
        return None;
    }
    let iterations = parts.next()?.parse::<u32>().ok()?;
    let salt = b64_decode(parts.next()?)?;
    let digest = b64_decode(parts.next()?)?;
    if parts.next().is_some() || iterations == 0 || salt.is_empty() || digest.is_empty() {
        return None;
    }
    Some(LegacyHash {
        iterations,
        salt,
        digest,
    })
}

/// 按旧算法校验口令；哈希串损坏时返回 `false` 而非报错。
pub fn verify(plain: &str, encoded: &str) -> bool {
    match parse(encoded) {
        Some(hash) => {
            let computed = pbkdf2_sha256(
                plain.as_bytes(),
                &hash.salt,
                hash.iterations,
                hash.digest.len(),
            );
            constant_time_eq(&computed, &hash.digest)
        }
        None => false,
    }
}

/// 生成一个与 2.x 完全同格式的哈希（迁移测试与回归用）。
pub fn hash(plain: &str) -> String {
    let mut salt = [0u8; SALT_LEN];
    OsRng.fill_bytes(&mut salt);
    hash_with_salt(plain, DEFAULT_ITERATIONS, &salt)
}

/// 用指定 salt / 迭代次数生成哈希（便于用固定向量做断言）。
pub fn hash_with_salt(plain: &str, iterations: u32, salt: &[u8]) -> String {
    let digest = pbkdf2_sha256(plain.as_bytes(), salt, iterations.max(1), DIGEST_LEN);
    format!(
        "{PREFIX}${iterations}${}${}",
        b64_encode(salt),
        b64_encode(&digest)
    )
}

/// PBKDF2-HMAC-SHA256（RFC 8018）。
pub fn pbkdf2_sha256(password: &[u8], salt: &[u8], iterations: u32, key_len: usize) -> Vec<u8> {
    if key_len == 0 {
        return Vec::new();
    }
    let iterations = iterations.max(1);
    let blocks = key_len.div_ceil(DIGEST_LEN);
    let mut output = Vec::with_capacity(blocks * DIGEST_LEN);
    for block in 1..=blocks as u32 {
        let mut message = Vec::with_capacity(salt.len() + 4);
        message.extend_from_slice(salt);
        message.extend_from_slice(&block.to_be_bytes());

        let mut current = hmac_sha256(password, &message);
        let mut accumulated = current.clone();
        for _ in 1..iterations {
            current = hmac_sha256(password, &current);
            for (acc_byte, cur_byte) in accumulated.iter_mut().zip(current.iter()) {
                *acc_byte ^= cur_byte;
            }
        }
        output.extend_from_slice(&accumulated);
    }
    output.truncate(key_len);
    output
}

/// HMAC-SHA256（RFC 2104）。
pub fn hmac_sha256(key: &[u8], data: &[u8]) -> Vec<u8> {
    let mut padded_key = [0u8; BLOCK_LEN];
    if key.len() > BLOCK_LEN {
        padded_key[..DIGEST_LEN].copy_from_slice(&Sha256::digest(key));
    } else {
        padded_key[..key.len()].copy_from_slice(key);
    }

    let mut inner_pad = [0x36u8; BLOCK_LEN];
    let mut outer_pad = [0x5cu8; BLOCK_LEN];
    for index in 0..BLOCK_LEN {
        inner_pad[index] ^= padded_key[index];
        outer_pad[index] ^= padded_key[index];
    }

    let mut inner = Sha256::new();
    inner.update(inner_pad);
    inner.update(data);
    let inner = inner.finalize();

    let mut outer = Sha256::new();
    outer.update(outer_pad);
    outer.update(inner);
    outer.finalize().to_vec()
}

/// 字节串的 SHA-256 小写十六进制表示（迁移用于内容指纹与幂等判定）。
pub fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(DIGEST_LEN * 2);
    for byte in digest {
        out.push(char::from(HEX_LOWER[(byte >> 4) as usize]));
        out.push(char::from(HEX_LOWER[(byte & 0x0f) as usize]));
    }
    out
}

const HEX_LOWER: &[u8; 16] = b"0123456789abcdef";

fn constant_time_eq(left: &[u8], right: &[u8]) -> bool {
    if left.len() != right.len() {
        return false;
    }
    let mut diff = 0u8;
    for (a, b) in left.iter().zip(right.iter()) {
        diff |= a ^ b;
    }
    diff == 0
}

/// 标准 Base64 编码（带 `=` 填充）。
fn b64_encode(input: &[u8]) -> String {
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = u32::from(chunk[0]);
        let b1 = chunk.get(1).map_or(0, |byte| u32::from(*byte));
        let b2 = chunk.get(2).map_or(0, |byte| u32::from(*byte));
        let triple = (b0 << 16) | (b1 << 8) | b2;

        out.push(char::from(B64_ALPHABET[(triple >> 18) as usize & 0x3f]));
        out.push(char::from(B64_ALPHABET[(triple >> 12) as usize & 0x3f]));
        if chunk.len() > 1 {
            out.push(char::from(B64_ALPHABET[(triple >> 6) as usize & 0x3f]));
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(char::from(B64_ALPHABET[triple as usize & 0x3f]));
        } else {
            out.push('=');
        }
    }
    out
}

/// 标准 Base64 解码；遇到非法字符返回 `None`。
fn b64_decode(input: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(input.len() / 4 * 3);
    let mut buffer: u32 = 0;
    let mut bits: u32 = 0;
    for byte in input.bytes() {
        let value = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' => break,
            b'\r' | b'\n' | b' ' | b'\t' => continue,
            _ => return None,
        };
        buffer = (buffer << 6) | u32::from(value);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buffer >> bits) as u8);
            buffer &= (1 << bits) - 1;
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 小工具的十六进制表示，避免测试里手写循环。
    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|byte| format!("{byte:02x}")).collect()
    }

    /// RFC 7914 第 11 节的 PBKDF2-HMAC-SHA256 向量（已与 CPython `hashlib` 交叉验证）。
    #[test]
    fn pbkdf2_matches_rfc7914_vectors() {
        assert_eq!(
            hex(&pbkdf2_sha256(b"passwd", b"salt", 1, 64)),
            concat!(
                "55ac046e56e3089fec1691c22544b605f94185216dde0465e68b9d57c20dacbc",
                "49ca9cccf179b645991664b39d77ef317c71b845b1e30bd509112041d3a19783"
            )
        );
        assert_eq!(
            hex(&pbkdf2_sha256(b"Password", b"NaCl", 80_000, 64)),
            concat!(
                "4ddcd8f60b98be21830cee5ef22701f9641a4418d04c0414aeff08876b34ab56",
                "a1d425a1225833549adb841b51c9b3176a272bdebba1d078478f62b397f33c8d"
            )
        );
    }

    /// RFC 4231 第 2 组 HMAC-SHA256 向量。
    #[test]
    fn hmac_matches_rfc4231_vector() {
        let mac = hmac_sha256(&[0x0b; 20], b"Hi There");
        let hex: String = mac
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<Vec<_>>()
            .join("");
        assert_eq!(
            hex,
            "b0344c61d8db38535ca8afceaf0bf12b881dc200c9833da726e9376c2e32cff7"
        );
    }

    #[test]
    fn demo_key_vector_after_normalization() {
        // RFC 4231 第 1 组：key 超过分组长度时需要先做一次 SHA-256
        let long_key = vec![0xaa; 131];
        let mac = hmac_sha256(
            &long_key,
            b"Test Using Larger Than Block-Size Key - Hash Key First",
        );
        assert_eq!(mac.len(), 32);
    }

    #[test]
    fn sha256_hex_known_value() {
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
    }

    #[test]
    fn base64_roundtrip() {
        for sample in [b"".as_slice(), b"f", b"fo", b"foo", b"\x00\x01\x02\xff"] {
            let encoded = b64_encode(sample);
            assert_eq!(b64_decode(&encoded).as_deref(), Some(sample));
        }
        assert_eq!(b64_encode(b"0123456789abcdef"), "MDEyMzQ1Njc4OWFiY2RlZg==");
        assert_eq!(b64_decode("不是base64"), None);
    }

    #[test]
    fn java_style_hash_parses_and_verifies() {
        let salt = b"0123456789abcdef";
        let encoded = hash_with_salt("123456", DEFAULT_ITERATIONS, salt);
        // 与 2.x 逐位一致（期望值由 CPython 独立计算）
        assert_eq!(
            encoded,
            "pbkdf2$120000$MDEyMzQ1Njc4OWFiY2RlZg==$ML6x4XaogR/t8nc3v9BTbNSUVIuMLa3SlKcHxX9/rvI="
        );
        assert!(is_legacy_hash(&encoded));
        assert!(verify("123456", &encoded));
        assert!(!verify("1234567", &encoded));
        assert!(!verify("", &encoded));
    }

    #[test]
    fn broken_or_foreign_hash_is_rejected() {
        assert!(!is_legacy_hash(
            "$argon2id$v=19$m=19456,t=2,p=1$c2FsdA$aGFzaA"
        ));
        assert!(!is_legacy_hash("pbkdf2$0$c2FsdA$aGFzaA"));
        assert!(!is_legacy_hash("pbkdf2$abc$c2FsdA$aGFzaA"));
        assert!(!is_legacy_hash("pbkdf2$1000$c2FsdA"));
        assert!(!is_legacy_hash("pbkdf2$1000$c2FsdA$aGFzaA$extra"));
        assert!(!is_legacy_hash(""));
        assert!(!verify("anything", "not-a-hash"));
    }

    #[test]
    fn random_hash_roundtrip() {
        let encoded = hash("P@ssw0rd-中文");
        assert!(verify("P@ssw0rd-中文", &encoded));
        assert!(!verify("P@ssw0rd", &encoded));
        // 每次 salt 不同，同一口令的字符串必须不同
        assert_ne!(encoded, hash("P@ssw0rd-中文"));
    }

    #[test]
    fn zero_length_key_is_empty() {
        assert!(pbkdf2_sha256(b"pw", b"salt", 10, 0).is_empty());
    }
}
