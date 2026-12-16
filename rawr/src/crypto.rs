//! File-data encryption: AES-256-CBC, key from PBKDF2-HMAC-SHA256.
//!
//! Structure (record layout, 16-byte salt and IV, binary-log iteration count)
//! follows the RARLAB technote. The KDF hash and the zero padding were
//! determined black-box against the official `unrar` binary.

use aes::cipher::{block_padding::NoPadding, BlockEncryptMut, KeyIvInit};
use hmac::Hmac;
use sha2::Sha256;

type Aes256CbcEnc = cbc::Encryptor<aes::Aes256>;

/// Default iteration count: 2^15.
pub const KDF_LOG2: u8 = 15;

pub struct FileCipher {
    password: Vec<u8>,
    pub salt: [u8; 16],
    pub iv: [u8; 16],
    key: [u8; 32],
}

fn random<const N: usize>() -> std::io::Result<[u8; N]> {
    let mut b = [0u8; N];
    getrandom::getrandom(&mut b).map_err(|e| std::io::Error::other(e.to_string()))?;
    Ok(b)
}

pub fn derive_key(password: &[u8], salt: &[u8; 16], log2: u8) -> [u8; 32] {
    let mut key = [0u8; 32];
    pbkdf2::pbkdf2::<Hmac<Sha256>>(password, salt, 1u32 << log2, &mut key)
        .expect("hmac accepts any key length");
    key
}

/// Archive-wide header encryption state.
#[derive(Clone)]
pub struct HeaderCipher {
    salt: [u8; 16],
    key: [u8; 32],
    check: [u8; 12],
}

impl HeaderCipher {
    pub fn new(password: &[u8]) -> std::io::Result<Self> {
        let salt = random::<16>()?;
        Ok(HeaderCipher {
            key: derive_key(password, &salt, KDF_LOG2),
            check: check_value(password, &salt),
            salt,
        })
    }

    /// Body of the archive-encryption header (type 4).
    pub fn header_body(&self) -> Vec<u8> {
        let mut b = Vec::new();
        crate::vint::put(&mut b, 4); // header type
        crate::vint::put(&mut b, 0); // header flags
        crate::vint::put(&mut b, 0); // encryption version
        crate::vint::put(&mut b, 1); // flags: check value present
        b.push(KDF_LOG2);
        b.extend_from_slice(&self.salt);
        b.extend_from_slice(&self.check);
        b
    }

    /// Encrypt one serialized header: random IV, then the zero-padded data.
    pub fn seal(&self, plain: &[u8]) -> std::io::Result<Vec<u8>> {
        let iv = random::<16>()?;
        let mut buf = plain.to_vec();
        buf.resize(plain.len().div_ceil(16) * 16, 0);
        let n = buf.len();
        Aes256CbcEnc::new(&self.key.into(), &iv.into())
            .encrypt_padded_mut::<NoPadding>(&mut buf, n)
            .expect("buffer is block aligned");
        let mut out = iv.to_vec();
        out.extend_from_slice(&buf);
        Ok(out)
    }

    /// On-disk size of a sealed header whose plain form has `len` bytes.
    pub fn sealed_len(len: usize) -> usize {
        16 + len.div_ceil(16) * 16
    }
}

/// 12-byte password check: 8 bytes folded from an extra PBKDF2 stretch,
/// then 4 bytes of checksum over them.
fn check_value(password: &[u8], salt: &[u8; 16]) -> [u8; 12] {
    let mut full = [0u8; 32];
    pbkdf2::pbkdf2::<Hmac<Sha256>>(password, salt, (1u32 << KDF_LOG2) + 32, &mut full)
        .expect("hmac accepts any key length");
    let mut out = [0u8; 12];
    for (i, b) in full.iter().enumerate() {
        out[i % 8] ^= b;
    }
    let sum = <Sha256 as sha2::Digest>::digest(&out[..8]);
    out[8..].copy_from_slice(&sum[..4]);
    out
}

impl FileCipher {
    /// Fresh random salt and IV for one file.
    pub fn new(password: &[u8]) -> std::io::Result<Self> {
        let salt = random::<16>()?;
        let iv = random::<16>()?;
        Ok(FileCipher {
            password: password.to_vec(),
            key: derive_key(password, &salt, KDF_LOG2),
            salt,
            iv,
        })
    }

    /// Encrypt `data`, zero-padded to a multiple of 16 bytes.
    pub fn encrypt(&self, data: &[u8]) -> Vec<u8> {
        let mut buf = data.to_vec();
        buf.resize(data.len().div_ceil(16) * 16, 0);
        let n = buf.len();
        Aes256CbcEnc::new(&self.key.into(), &self.iv.into())
            .encrypt_padded_mut::<NoPadding>(&mut buf, n)
            .expect("buffer is block aligned");
        buf
    }

    fn check_value(&self) -> [u8; 12] {
        check_value(&self.password, &self.salt)
    }

    /// Like [`FileCipher::encrypt`], in 4 MiB pieces so a cancel is noticed
    /// quickly (CBC continues from the last ciphertext block); `None` = cancelled.
    pub(crate) fn encrypt_ctl(
        &self,
        data: &[u8],
        ctl: Option<&crate::progress::Progress>,
    ) -> Option<Vec<u8>> {
        if ctl.is_none() {
            return Some(self.encrypt(data));
        }
        let mut buf = data.to_vec();
        buf.resize(data.len().div_ceil(16) * 16, 0);
        let mut iv = self.iv;
        for chunk in buf.chunks_mut(4 << 20) {
            if !crate::progress::proceed(ctl) {
                return None;
            }
            let n = chunk.len();
            Aes256CbcEnc::new(&self.key.into(), &iv.into())
                .encrypt_padded_mut::<NoPadding>(chunk, n)
                .expect("buffer is block aligned");
            iv.copy_from_slice(&chunk[n - 16..]);
        }
        Some(buf)
    }

    /// The file-encryption extra record data (without size/type framing).
    pub fn record(&self) -> Vec<u8> {
        let mut d = Vec::new();
        crate::vint::put(&mut d, 0); // version: AES-256
        crate::vint::put(&mut d, 1); // flags: password check value present
        d.push(KDF_LOG2);
        d.extend_from_slice(&self.salt);
        d.extend_from_slice(&self.iv);
        d.extend_from_slice(&self.check_value());
        d
    }
}
