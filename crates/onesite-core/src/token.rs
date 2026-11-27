//! 会话令牌生成：32 字节 CSPRNG 随机数，十六进制编码后作为 Cookie 值。
//!
//! 令牌只在浏览器与 `sessions.token` 之间流转，不参与任何展示。

use std::fmt::Write as _;

use rand::RngCore;

/// 令牌熵（字节）。32 字节 = 256 bit，足以抵御在线爆破。
pub const TOKEN_BYTES: usize = 32;

/// 生成会话令牌（64 位十六进制字符串）。
pub fn generate_token() -> String {
    let mut buf = [0_u8; TOKEN_BYTES];
    rand::thread_rng().fill_bytes(&mut buf);
    let mut token = String::with_capacity(TOKEN_BYTES * 2);
    for byte in buf {
        let _ = write!(token, "{byte:02x}");
    }
    token
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn token_has_expected_shape() {
        let token = generate_token();
        assert_eq!(token.len(), TOKEN_BYTES * 2);
        assert!(token.bytes().all(|byte| byte.is_ascii_hexdigit()));
        assert!(token.bytes().all(|byte| !byte.is_ascii_uppercase()));
    }

    #[test]
    fn tokens_are_unique() {
        let tokens: HashSet<String> = (0..64).map(|_| generate_token()).collect();
        assert_eq!(tokens.len(), 64, "会话令牌不应重复");
    }
}
