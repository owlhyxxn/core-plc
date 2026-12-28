use crate::error::{Error, Result};
use aes::cipher::{block_padding::NoPadding, BlockDecryptMut, BlockEncryptMut, KeyIvInit};
use aes::{Aes128, Aes256};
use hmac::{Hmac, Mac};
use rand::{rngs::OsRng, RngCore};
use rsa::signature::{RandomizedSigner, SignatureEncoding, Signer, Verifier};
use rsa::traits::PublicKeyParts;
use rsa::{pkcs1v15, pss, Oaep, RsaPrivateKey, RsaPublicKey};
use sha1::Sha1;
use sha2::Sha256;

pub const NONCE_SIZE: usize = 32;
const HMAC_SIZE: usize = 32;
const AES_BLOCK: usize = 16;
const POLICY_URI: &str = "http://opcfoundation.org/UA/SecurityPolicy#";

fn failed(what: &str) -> Error {
    Error::Connection(format!("OPC-UA security check failed: {}", what))
}

pub fn random_nonce() -> Vec<u8> {
    let mut nonce = vec![0; NONCE_SIZE];
    OsRng.fill_bytes(&mut nonce);
    nonce
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SecurityMode {
    None = 1,
    Sign = 2,
    SignAndEncrypt = 3,
}

impl SecurityMode {
    pub fn from_name(name: &str) -> Option<Self> {
        [Self::None, Self::Sign, Self::SignAndEncrypt]
            .into_iter()
            .find(|m| format!("{:?}", m) == name)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SecurityPolicy {
    None,
    Basic256Sha256,
    Aes128Sha256RsaOaep,
    Aes256Sha256RsaPss,
}

impl SecurityPolicy {
    fn id(self) -> &'static str {
        match self {
            Self::None => "None",
            Self::Basic256Sha256 => "Basic256Sha256",
            Self::Aes128Sha256RsaOaep => "Aes128_Sha256_RsaOaep",
            Self::Aes256Sha256RsaPss => "Aes256_Sha256_RsaPss",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        let id = name.replace('-', "_");
        [
            Self::None,
            Self::Basic256Sha256,
            Self::Aes128Sha256RsaOaep,
            Self::Aes256Sha256RsaPss,
        ]
        .into_iter()
        .find(|p| p.id() == id)
    }

    pub fn from_uri(uri: &str) -> Option<Self> {
        Self::from_name(uri.strip_prefix(POLICY_URI)?)
    }

    pub fn uri(self) -> String {
        format!("{}{}", POLICY_URI, self.id())
    }

    pub fn signature_algorithm(self) -> &'static str {
        match self {
            Self::Aes256Sha256RsaPss => "http://opcfoundation.org/UA/security/rsa-pss-sha2-256",
            _ => "http://www.w3.org/2001/04/xmldsig-more#rsa-sha256",
        }
    }

    pub fn encryption_algorithm(self) -> &'static str {
        match self {
            Self::Aes256Sha256RsaPss => "http://opcfoundation.org/UA/security/rsa-oaep-sha2-256",
            _ => "http://www.w3.org/2001/04/xmlenc#rsa-oaep",
        }
    }

    fn oaep(self) -> Oaep {
        match self {
            Self::Aes256Sha256RsaPss => Oaep::new::<Sha256>(),
            _ => Oaep::new::<Sha1>(),
        }
    }

    fn plain_block(self, key: &RsaPublicKey) -> usize {
        let digest_size = if self == Self::Aes256Sha256RsaPss { 32 } else { 20 };
        key.size() - 2 * digest_size - 2
    }

    pub fn sign(self, key: &RsaPrivateKey, data: &[u8]) -> Result<Vec<u8>> {
        let signature = match self {
            Self::Aes256Sha256RsaPss => pss::BlindedSigningKey::<Sha256>::new(key.clone())
                .try_sign_with_rng(&mut OsRng, data)
                .map(|s| s.to_vec()),
            _ => pkcs1v15::SigningKey::<Sha256>::new(key.clone())
                .try_sign(data)
                .map(|s| s.to_vec()),
        };
        signature.map_err(|e| failed(&format!("cannot sign with the client key ({})", e)))
    }

    pub fn verify(self, key: &RsaPublicKey, data: &[u8], signature: &[u8]) -> Result<()> {
        let valid = match self {
            Self::Aes256Sha256RsaPss => pss::Signature::try_from(signature)
                .and_then(|s| pss::VerifyingKey::<Sha256>::new(key.clone()).verify(data, &s)),
            _ => pkcs1v15::Signature::try_from(signature)
                .and_then(|s| pkcs1v15::VerifyingKey::<Sha256>::new(key.clone()).verify(data, &s)),
        };
        valid.map_err(|_| failed("invalid server signature"))
    }

    pub fn encrypt(self, key: &RsaPublicKey, data: &[u8]) -> Result<Vec<u8>> {
        let mut out = Vec::with_capacity(data.len().div_ceil(self.plain_block(key)) * key.size());
        for block in data.chunks(self.plain_block(key)) {
            let encrypted = key
                .encrypt(&mut OsRng, self.oaep(), block)
                .map_err(|e| failed(&format!("cannot encrypt with the server key ({})", e)))?;
            out.extend(encrypted);
        }
        Ok(out)
    }

    fn decrypt(self, key: &RsaPrivateKey, data: &[u8]) -> Result<Vec<u8>> {
        if data.is_empty() || data.len() % key.size() != 0 {
            return Err(failed("invalid encrypted size"));
        }
        let mut out = Vec::with_capacity(data.len());
        for block in data.chunks(key.size()) {
            let plain = key
                .decrypt_blinded(&mut OsRng, self.oaep(), block)
                .map_err(|_| failed("cannot decrypt the server message"))?;
            out.extend(plain);
        }
        Ok(out)
    }

    pub fn encrypt_password(self, key: &RsaPublicKey, password: &str, server_nonce: &[u8]) -> Result<Vec<u8>> {
        let mut plain = ((password.len() + server_nonce.len()) as u32).to_le_bytes().to_vec();
        plain.extend(password.as_bytes());
        plain.extend(server_nonce);
        self.encrypt(key, &plain)
    }

    pub fn derive_keys(self, secret: &[u8], seed: &[u8]) -> ChannelKeys {
        let key_size = if self == Self::Aes128Sha256RsaOaep { 16 } else { 32 };
        let mut material = p_sha256(secret, seed, HMAC_SIZE + key_size + AES_BLOCK);
        let iv = material.split_off(HMAC_SIZE + key_size);
        let encryption = material.split_off(HMAC_SIZE);
        ChannelKeys {
            signing: material,
            encryption,
            iv,
        }
    }
}

fn hmac_sha256(key: &[u8], parts: &[&[u8]]) -> Hmac<Sha256> {
    let mut mac = Hmac::<Sha256>::new_from_slice(key).expect("HMAC accepts any key length");
    for part in parts {
        mac.update(part);
    }
    mac
}

fn p_sha256(secret: &[u8], seed: &[u8], len: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(len + HMAC_SIZE);
    let mut a = seed.to_vec();
    while out.len() < len {
        a = hmac_sha256(secret, &[&a]).finalize().into_bytes().to_vec();
        out.extend(hmac_sha256(secret, &[&a, seed]).finalize().into_bytes());
    }
    out.truncate(len);
    out
}

pub struct ChannelKeys {
    signing: Vec<u8>,
    encryption: Vec<u8>,
    iv: Vec<u8>,
}

pub enum Protection<'a> {
    None,
    Asymmetric {
        policy: SecurityPolicy,
        own_key: &'a RsaPrivateKey,
        peer_key: &'a RsaPublicKey,
    },
    Symmetric {
        keys: &'a ChannelKeys,
        encrypt: bool,
    },
}

struct Blocks {
    plain: usize,
    cipher: usize,
    wide_padding: bool,
}

impl Protection<'_> {
    fn blocks(&self, receiving: bool) -> Option<Blocks> {
        match self {
            Self::None | Self::Symmetric { encrypt: false, .. } => None,
            Self::Symmetric { .. } => Some(Blocks {
                plain: AES_BLOCK,
                cipher: AES_BLOCK,
                wide_padding: false,
            }),
            Self::Asymmetric { policy, own_key, peer_key } => {
                let own_public;
                let key = if receiving {
                    own_public = own_key.to_public_key();
                    &own_public
                } else {
                    *peer_key
                };
                Some(Blocks {
                    plain: policy.plain_block(key),
                    cipher: key.size(),
                    wide_padding: key.size() > 256,
                })
            }
        }
    }

    fn signature_size(&self, receiving: bool) -> usize {
        match self {
            Self::None => 0,
            Self::Asymmetric { own_key, .. } if !receiving => own_key.size(),
            Self::Asymmetric { peer_key, .. } => peer_key.size(),
            Self::Symmetric { .. } => HMAC_SIZE,
        }
    }

    pub fn max_payload(&self, available: usize) -> usize {
        let signature = self.signature_size(false);
        match self.blocks(false) {
            Some(b) => (available / b.cipher * b.plain).saturating_sub(signature + 1 + usize::from(b.wide_padding)),
            None => available.saturating_sub(signature),
        }
    }

    pub fn seal(&self, header: &[u8], payload: &[u8]) -> Result<Vec<u8>> {
        let mut chunk = [header, payload].concat();
        let signature_size = self.signature_size(false);
        let mut size = chunk.len() + signature_size;

        if let Some(b) = self.blocks(false) {
            let unpadded = payload.len() + 1 + usize::from(b.wide_padding) + signature_size;
            let total = unpadded.next_multiple_of(b.plain);
            let padding = total - unpadded;
            let [low, high, ..] = padding.to_le_bytes();
            chunk.resize(chunk.len() + 1 + padding, low);
            if b.wide_padding {
                chunk.push(high);
            }
            size = header.len() + total / b.plain * b.cipher;
        }
        chunk[4..8].copy_from_slice(&(size as u32).to_le_bytes());

        match self {
            Self::None => {}
            Self::Asymmetric { policy, own_key, peer_key } => {
                let signature = policy.sign(own_key, &chunk)?;
                chunk.extend(signature);
                let encrypted = policy.encrypt(peer_key, &chunk[header.len()..])?;
                chunk.truncate(header.len());
                chunk.extend(encrypted);
            }
            Self::Symmetric { keys, encrypt } => {
                let signature = hmac_sha256(&keys.signing, &[&chunk]).finalize().into_bytes();
                chunk.extend(signature);
                if *encrypt {
                    keys.encrypt(&mut chunk[header.len()..])?;
                }
            }
        }
        debug_assert_eq!(chunk.len(), size);
        Ok(chunk)
    }

    pub fn open(&self, mut chunk: Vec<u8>, header_size: usize) -> Result<Vec<u8>> {
        match self {
            Self::Asymmetric { policy, own_key, .. } => {
                let plain = policy.decrypt(own_key, &chunk[header_size..])?;
                chunk.truncate(header_size);
                chunk.extend(plain);
            }
            Self::Symmetric { keys, encrypt: true } => keys.decrypt(&mut chunk[header_size..])?,
            _ => {}
        }

        let signature_at = chunk
            .len()
            .checked_sub(self.signature_size(true))
            .filter(|&at| at >= header_size)
            .ok_or_else(|| failed("message is too short"))?;
        let signature = chunk.split_off(signature_at);
        match self {
            Self::None => {}
            Self::Asymmetric { policy, peer_key, .. } => policy.verify(peer_key, &chunk, &signature)?,
            Self::Symmetric { keys, .. } => hmac_sha256(&keys.signing, &[&chunk])
                .verify_slice(&signature)
                .map_err(|_| failed("invalid message signature"))?,
        }

        let mut payload = chunk.split_off(header_size);
        if let Some(b) = self.blocks(true) {
            remove_padding(&mut payload, b.wide_padding).ok_or_else(|| failed("invalid padding"))?;
        }
        Ok(payload)
    }
}

fn remove_padding(payload: &mut Vec<u8>, wide: bool) -> Option<()> {
    let high = if wide { payload.pop()? } else { 0 };
    let low = *payload.last()?;
    let size = usize::from(u16::from_le_bytes([low, high])) + 1;
    let start = payload.len().checked_sub(size)?;
    if payload[start..].iter().any(|&b| b != low) {
        return None;
    }
    payload.truncate(start);
    Some(())
}

impl ChannelKeys {
    fn encrypt(&self, data: &mut [u8]) -> Result<()> {
        let len = data.len();
        let done = match self.encryption.len() {
            16 => cbc::Encryptor::<Aes128>::new_from_slices(&self.encryption, &self.iv)
                .map(|c| c.encrypt_padded_mut::<NoPadding>(data, len).is_ok()),
            _ => cbc::Encryptor::<Aes256>::new_from_slices(&self.encryption, &self.iv)
                .map(|c| c.encrypt_padded_mut::<NoPadding>(data, len).is_ok()),
        };
        done.ok().filter(|ok| *ok).map(|_| ()).ok_or_else(|| failed("cannot encrypt"))
    }

    fn decrypt(&self, data: &mut [u8]) -> Result<()> {
        let done = match self.encryption.len() {
            16 => cbc::Decryptor::<Aes128>::new_from_slices(&self.encryption, &self.iv)
                .map(|c| c.decrypt_padded_mut::<NoPadding>(data).is_ok()),
            _ => cbc::Decryptor::<Aes256>::new_from_slices(&self.encryption, &self.iv)
                .map(|c| c.decrypt_padded_mut::<NoPadding>(data).is_ok()),
        };
        done.ok().filter(|ok| *ok).map(|_| ()).ok_or_else(|| failed("invalid encrypted size"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const POLICIES: [SecurityPolicy; 3] = [
        SecurityPolicy::Basic256Sha256,
        SecurityPolicy::Aes128Sha256RsaOaep,
        SecurityPolicy::Aes256Sha256RsaPss,
    ];

    fn header() -> Vec<u8> {
        b"MSGF\0\0\0\0\x01\0\0\0".to_vec()
    }

    fn declared_size(chunk: &[u8]) -> usize {
        u32::from_le_bytes(chunk[4..8].try_into().unwrap()) as usize
    }

    #[test]
    fn names_and_uris() {
        for p in POLICIES {
            assert_eq!(SecurityPolicy::from_uri(&p.uri()), Some(p));
        }
        assert_eq!(
            SecurityPolicy::from_name("Aes128-Sha256-RsaOaep"),
            Some(SecurityPolicy::Aes128Sha256RsaOaep)
        );
        assert_eq!(SecurityPolicy::from_name("Basic128Rsa15"), None);
        assert_eq!(SecurityMode::from_name("SignAndEncrypt"), Some(SecurityMode::SignAndEncrypt));
        assert_eq!(SecurityMode::from_name("sign"), None);
    }

    #[test]
    fn p_sha256_known_vector() {
        let hex = |s: &str| -> Vec<u8> {
            (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect()
        };
        let secret = hex("9bbe436ba940f017b17652849a71db35");
        let seed = [b"test label".to_vec(), hex("a0ba9f936cda311827a6f796ffd5198c")].concat();
        let expected = hex(
            "e3f229ba727be17b8d122620557cd453c2aab21d07c3d495329b52d4e61edb5a6b301791e90d35c9c9a46b4e14baf9af\
             0fa022f7077def17abfd3797c0564bab4fbc91666e9def9b97fce34f796789baa48082d122ee42c5a72e5a5110fff701\
             87347b66",
        );
        assert_eq!(p_sha256(&secret, &seed, expected.len()), expected);
    }

    #[test]
    fn symmetric_chunks_round_trip_and_detect_tampering() {
        for policy in POLICIES {
            let keys = policy.derive_keys(&[1; 32], &[2; 32]);
            for encrypt in [false, true] {
                let p = Protection::Symmetric { keys: &keys, encrypt };
                for len in [0, 1, 14, 15, 16, 17, 300] {
                    let payload = vec![7; len];
                    let chunk = p.seal(&header(), &payload).unwrap();
                    assert_eq!(declared_size(&chunk), chunk.len());
                    assert_eq!(p.open(chunk.clone(), 12).unwrap(), payload);
                    for at in [8, 12, chunk.len() - 1] {
                        let mut bad = chunk.clone();
                        bad[at] ^= 1;
                        assert!(p.open(bad, 12).is_err());
                    }
                }
                assert!(p.open(header(), 12).is_err());
            }
        }
    }

    #[test]
    fn asymmetric_chunks_round_trip_with_different_key_sizes() {
        let small = RsaPrivateKey::new(&mut OsRng, 2048).unwrap();
        let large = RsaPrivateKey::new(&mut OsRng, 2176).unwrap();
        for policy in POLICIES {
            for (from, to) in [(&small, &large), (&large, &small)] {
                let (from_public, to_public) = (from.to_public_key(), to.to_public_key());
                let sender = Protection::Asymmetric { policy, own_key: from, peer_key: &to_public };
                let receiver = Protection::Asymmetric { policy, own_key: to, peer_key: &from_public };
                for len in [1, 132, 500] {
                    let chunk = sender.seal(&header(), &vec![9; len]).unwrap();
                    assert_eq!(declared_size(&chunk), chunk.len());
                    assert_eq!(receiver.open(chunk, 12).unwrap(), vec![9; len]);
                }
            }
        }
    }

    #[test]
    fn encrypted_password_layout() {
        let key = RsaPrivateKey::new(&mut OsRng, 2048).unwrap();
        for password in ["비밀번호", &"p".repeat(300)] {
            for policy in POLICIES {
                let encrypted = policy.encrypt_password(&key.to_public_key(), password, &[5; 32]).unwrap();
                let plain = policy.decrypt(&key, &encrypted).unwrap();
                assert_eq!(plain[..4], ((password.len() + 32) as u32).to_le_bytes());
                assert_eq!(&plain[4..plain.len() - 32], password.as_bytes());
                assert_eq!(plain[plain.len() - 32..], [5; 32]);
            }
        }
    }

    #[test]
    fn max_payload_fits_exactly() {
        let keys = SecurityPolicy::Basic256Sha256.derive_keys(&[1; 32], &[2; 32]);
        for p in [
            Protection::None,
            Protection::Symmetric { keys: &keys, encrypt: false },
            Protection::Symmetric { keys: &keys, encrypt: true },
        ] {
            for available in [200, 201, 208, 215] {
                let max = p.max_payload(available);
                assert!(p.seal(&header(), &vec![0; max]).unwrap().len() <= 12 + available);
                assert!(p.seal(&header(), &vec![0; max + 1]).unwrap().len() > 12 + available);
            }
        }
    }
}
