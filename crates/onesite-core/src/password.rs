//! 口令哈希、校验与随机口令生成（argon2id）。
//!
//! 首次启动创建的管理员使用一次性随机口令，必须人工转录，因此字符集
//! 剔除了 `I/l/1/O/0` 等易混淆字符。

use argon2::password_hash::rand_core::OsRng;
use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use argon2::Argon2;
use rand::Rng;

use crate::error::CoreError;

/// 随机口令字符集（去除易混淆字符）。
const PASSWORD_ALPHABET: &[u8] = b"abcdefghijkmnpqrstuvwxyzABCDEFGHJKLMNPQRSTUVWXYZ23456789";

/// 自动生成口令的默认长度。
pub const GENERATED_PASSWORD_LEN: usize = 16;

/// 用 argon2id（默认参数）生成 PHC 字符串。
pub fn hash_password(plain: &str) -> Result<String, CoreError> {
    let salt = SaltString::generate(&mut OsRng);
    Argon2::default()
        .hash_password(plain.as_bytes(), &salt)
        .map(|hash| hash.to_string())
        .map_err(|err| CoreError::Password(format!("生成口令哈希失败：{err}")))
}

/// 校验口令是否与 PHC 字符串匹配；哈希串损坏时返回 `false` 而非报错。
///
/// 兼容 2.x 迁移数据：`pbkdf2$...` 形式的历史哈希交由
/// [`crate::legacy_hash::verify`] 按旧算法校验，其余按 argon2id 校验。
/// 这样从 2.x 导入的用户无需重置口令即可继续登录。
pub fn verify_password(plain: &str, encoded: &str) -> bool {
    if encoded.starts_with("pbkdf2$") {
        return crate::legacy_hash::verify(plain, encoded);
    }
    match PasswordHash::new(encoded) {
        Ok(parsed) => Argon2::default()
            .verify_password(plain.as_bytes(), &parsed)
            .is_ok(),
        Err(_) => false,
    }
}

/// 该哈希是否来自 2.x 的 PBKDF2（迁移时用于判定能否直接复用）。
pub fn is_legacy_hash(encoded: &str) -> bool {
    crate::legacy_hash::is_legacy_hash(encoded)
}

/// 该哈希是否可被当前程序校验（argon2id 或 2.x PBKDF2）。
pub fn is_usable_hash(encoded: &str) -> bool {
    is_legacy_hash(encoded) || encoded.starts_with("$argon2")
}

/// 生成指定长度的随机口令。
pub fn generate_password(len: usize) -> String {
    let mut rng = rand::thread_rng();
    let mut password = String::with_capacity(len);
    for _ in 0..len {
        let index = rng.gen_range(0..PASSWORD_ALPHABET.len());
        password.push(char::from(PASSWORD_ALPHABET[index]));
    }
    password
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hash_then_verify_succeeds() {
        let hash = hash_password("S3cret-Passw0rd").expect("哈希应成功");
        assert!(hash.starts_with("$argon2"));
        assert!(verify_password("S3cret-Passw0rd", &hash));
    }

    #[test]
    fn wrong_password_is_rejected() {
        let hash = hash_password("correct-horse").expect("哈希应成功");
        assert!(!verify_password("correct-hors", &hash));
        assert!(!verify_password("", &hash));
    }

    #[test]
    fn same_password_gets_different_salt() {
        let first = hash_password("same-password").expect("哈希应成功");
        let second = hash_password("same-password").expect("哈希应成功");
        assert_ne!(first, second, "随机 salt 应让同一口令产生不同哈希");
        assert!(verify_password("same-password", &first));
        assert!(verify_password("same-password", &second));
    }

    #[test]
    fn broken_hash_is_rejected_without_panic() {
        assert!(!verify_password("anything", "not-a-phc-string"));
        assert!(!verify_password("anything", ""));
    }

    #[test]
    fn legacy_pbkdf2_hash_still_verifies() {
        // 2.x 迁移数据的典型哈希（口令 123456，固定 salt）
        let legacy =
            "pbkdf2$120000$MDEyMzQ1Njc4OWFiY2RlZg==$ML6x4XaogR/t8nc3v9BTbNSUVIuMLa3SlKcHxX9/rvI=";
        assert!(verify_password("123456", legacy));
        assert!(!verify_password("1234567", legacy));
        assert!(is_legacy_hash(legacy));
        assert!(is_usable_hash(legacy));
    }

    #[test]
    fn argon2_hash_is_not_legacy() {
        let hash = hash_password("whatever").expect("哈希应成功");
        assert!(!is_legacy_hash(&hash));
        assert!(is_usable_hash(&hash));
    }

    #[test]
    fn generated_password_shape() {
        let password = generate_password(GENERATED_PASSWORD_LEN);
        assert_eq!(password.chars().count(), GENERATED_PASSWORD_LEN);
        assert!(password
            .bytes()
            .all(|byte| PASSWORD_ALPHABET.contains(&byte)));
        assert!(generate_password(0).is_empty());
    }

    #[test]
    fn generated_passwords_differ() {
        let samples: std::collections::HashSet<String> = (0..8)
            .map(|_| generate_password(GENERATED_PASSWORD_LEN))
            .collect();
        assert_eq!(samples.len(), 8, "随机口令不应重复");
    }

    #[test]
    fn generated_password_can_be_used_to_login() {
        let password = generate_password(GENERATED_PASSWORD_LEN);
        let hash = hash_password(&password).expect("哈希应成功");
        assert!(verify_password(&password, &hash));
    }
}
