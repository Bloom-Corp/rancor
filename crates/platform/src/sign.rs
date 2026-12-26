//! Signatures: whether something was published by whoever has the one key for it. Windows does the counting (ECDSA on the
//! curve P-256), so there is nothing of our own in it that could be wrong.
use windows::core::PCWSTR;
use windows::Win32::Foundation::NTSTATUS;
use windows::Win32::Security::Cryptography::*;

/// The two numbers a public key is made of, or a signature.
pub type Pair = [u8; 64];

/// From hexadecimal letters.
pub fn pair(hex: &str) -> Option<Pair> {
    let b = hex.trim().as_bytes();
    let mut out = [0u8; 64];
    if b.len() != 128 {
        return None;
    }
    for (o, two) in out.iter_mut().zip(b.chunks(2)) {
        let n = |c: u8| (c as char).to_digit(16);
        *o = (n(two[0])? * 16 + n(two[1])?) as u8;
    }
    Some(out)
}
pub fn hex(b: &[u8]) -> String {
    b.iter().map(|b| format!("{b:02x}")).collect()
}

fn sum(text: &[u8]) -> Option<[u8; 32]> {
    let mut s = [0u8; 32];
    unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, None, text, &mut s) }.is_ok().then_some(s)
}
struct Key(BCRYPT_KEY_HANDLE);
impl Drop for Key {
    fn drop(&mut self) {
        unsafe {
            let _ = BCryptDestroyKey(self.0);
        }
    }
}
fn import(kind: PCWSTR, magic: u32, numbers: &[u8]) -> Option<Key> {
    let mut blob = magic.to_le_bytes().to_vec();
    blob.extend(32u32.to_le_bytes());
    blob.extend(numbers);
    let mut k = BCRYPT_KEY_HANDLE::default();
    unsafe { BCryptImportKeyPair(BCRYPT_ECDSA_P256_ALG_HANDLE, None, kind, &mut k, &blob, 0) }.is_ok().then_some(Key(k))
}
/// Has the owner of this key signed exactly this?
pub fn genuine(key: &Pair, text: &[u8], signature: &Pair) -> bool {
    let (Some(k), Some(s)) = (import(BCRYPT_ECCPUBLIC_BLOB, BCRYPT_ECDSA_PUBLIC_P256_MAGIC, key), sum(text)) else { return false };
    unsafe { BCryptVerifySignature(k.0, None, &s, signature, BCRYPT_FLAGS(0)) }.is_ok()
}

/// For whoever publishes, and for the tests: the public part, and the secret number behind it.
pub fn make() -> Option<(Pair, [u8; 32])> {
    unsafe {
        let mut k = BCRYPT_KEY_HANDLE::default();
        let ok = |s: NTSTATUS| s.is_ok().then_some(());
        ok(BCryptGenerateKeyPair(BCRYPT_ECDSA_P256_ALG_HANDLE, &mut k, 256, 0))?;
        let k = Key(k);
        ok(BCryptFinalizeKeyPair(k.0, 0))?;
        let (mut b, mut n) = ([0u8; 104], 0u32);
        ok(BCryptExportKey(k.0, None, BCRYPT_ECCPRIVATE_BLOB, Some(&mut b), &mut n, 0))?;
        (n == 104).then_some(())?;
        Some((b[8..72].try_into().ok()?, b[72..].try_into().ok()?))
    }
}
pub fn sign(key: &Pair, secret: &[u8; 32], text: &[u8]) -> Option<Pair> {
    let all: Vec<u8> = key.iter().chain(secret).copied().collect();
    let (k, s) = (import(BCRYPT_ECCPRIVATE_BLOB, BCRYPT_ECDSA_PRIVATE_P256_MAGIC, &all)?, sum(text)?);
    let (mut out, mut n) = ([0u8; 64], 0u32);
    unsafe { BCryptSignHash(k.0, None, &s, Some(&mut out), &mut n, BCRYPT_FLAGS(0)) }.is_ok().then_some(())?;
    (n == 64).then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_what_was_signed_is_genuine() {
        let (key, secret) = make().unwrap();
        let (other, _) = make().unwrap();
        let text = b"Rancor 1.2.3 abc";
        let s = sign(&key, &secret, text).unwrap();
        assert!(genuine(&key, text, &s));
        assert!(!genuine(&key, b"Rancor 1.2.4 abc", &s), "another text");
        assert!(!genuine(&other, text, &s), "another key");
        let mut bent = s;
        bent[10] ^= 1;
        assert!(!genuine(&key, text, &bent));
        assert!(!genuine(&key, text, &[0; 64]) && !genuine(&[0; 64], text, &s));
    }
    /// The example of the standard itself (FIPS 186, P-256 with SHA-256; RFC 6979 A.2.5), so that others can check our signatures.
    #[test]
    fn as_everybody_counts() {
        let key = pair("60FED4BA255A9D31C961EB74C6356D68C049B8923B61FA6CE669622E60F29FB67903FE1008B8BC99A41AE9E95628BC64F2F1B20C2D7E9F5177A3C294D4462299").unwrap();
        let s = pair("EFD48B2AACB6A8FD1140DD9CD45E81D69D2C877B56AAF991C34D0EA84EAF3716F7CB1C942D657C41D436C7A1B6E29F65F3E900DBB9AFF4064DC4AB2F843ACDA8").unwrap();
        assert!(genuine(&key, b"sample", &s));
        assert!(!genuine(&key, b"Sample", &s));
        assert_eq!(pair(&hex(&s)), Some(s));
        assert!(pair("12").is_none() && pair(&"zz".repeat(64)).is_none());
    }
}
