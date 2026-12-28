use crate::error::{Error, Result};
use rand::rngs::OsRng;
use rand::RngCore;
use rsa::pkcs8::{DecodePrivateKey, EncodePrivateKey, EncodePublicKey, LineEnding};
use rsa::signature::Keypair;
use rsa::traits::PublicKeyParts;
use rsa::{pkcs1v15, RsaPrivateKey, RsaPublicKey};
use sha1::{Digest, Sha1};
use sha2::Sha256;
use std::fs;
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::time::{Duration, SystemTime};
use tracing::{info, warn};
use x509_cert::builder::{Builder, CertificateBuilder, Profile};
use x509_cert::der::asn1::Ia5String;
use x509_cert::der::referenced::OwnedToRef;
use x509_cert::der::{pem, Decode, Encode};
use x509_cert::ext::pkix::name::GeneralName;
use x509_cert::ext::pkix::{BasicConstraints, ExtendedKeyUsage, KeyUsage, KeyUsages, SubjectAltName};
use x509_cert::name::Name;
use x509_cert::serial_number::SerialNumber;
use x509_cert::spki::SubjectPublicKeyInfoOwned;
use x509_cert::time::Validity;
use x509_cert::Certificate;

pub const APPLICATION_URI: &str = "urn:coreplc-opcua";
const KEY_BITS: usize = 2048;
const VALIDITY: Duration = Duration::from_secs(20 * 365 * 24 * 60 * 60);

fn config_error(what: impl std::fmt::Display) -> Error {
    Error::Config(format!("OPC-UA certificate: {}", what))
}

pub fn thumbprint(der: &[u8]) -> Vec<u8> {
    Sha1::digest(der).to_vec()
}

pub struct ClientCertificate {
    pub der: Vec<u8>,
    pub key: RsaPrivateKey,
    pub application_uri: String,
}

impl ClientCertificate {
    pub fn load_or_create(pki_dir: &Path) -> Result<Self> {
        let cert_path = pki_dir.join("own").join("cert.der");
        let key_path = pki_dir.join("private").join("private.pem");
        match (cert_path.exists(), key_path.exists()) {
            (true, true) => Self::load(&cert_path, &key_path),
            (false, false) => {
                let created = Self::create()?;
                created.save(&cert_path, &key_path).map_err(|e| {
                    config_error(format_args!("cannot write to {}: {}", pki_dir.display(), e))
                })?;
                info!("Created OPC-UA client certificate: {}", cert_path.display());
                Ok(created)
            }
            _ => Err(config_error(format_args!(
                "both {} and {} are required",
                cert_path.display(),
                key_path.display()
            ))),
        }
    }

    pub fn load(cert_path: &Path, key_path: &Path) -> Result<Self> {
        let mut der = fs::read(cert_path).map_err(|e| config_error(format_args!("{}: {}", cert_path.display(), e)))?;
        if der.starts_with(b"-----BEGIN") {
            (_, der) = pem::decode_vec(&der)
                .map_err(|e| config_error(format_args!("{}: {}", cert_path.display(), e)))?;
        }
        let pem = fs::read_to_string(key_path)
            .map_err(|e| config_error(format_args!("{}: {}", key_path.display(), e)))?;
        let key = RsaPrivateKey::from_pkcs8_pem(&pem)
            .map_err(|e| config_error(format_args!("{}: {}", key_path.display(), e)))?;
        let cert = Certificate::from_der(&der)
            .map_err(|e| config_error(format_args!("{}: {}", cert_path.display(), e)))?;
        if public_key(&cert).ok().as_ref() != Some(&key.to_public_key()) {
            return Err(config_error(format_args!(
                "{} does not belong to {}",
                key_path.display(),
                cert_path.display()
            )));
        }
        let application_uri = application_uri(&cert).unwrap_or_else(|| APPLICATION_URI.to_string());
        warn_if_expired(&cert, &format!("OPC-UA certificate {}", cert_path.display()));
        Ok(Self {
            der,
            key,
            application_uri,
        })
    }

    fn create() -> Result<Self> {
        let key = RsaPrivateKey::new(&mut OsRng, KEY_BITS).map_err(config_error)?;
        let der = Self::self_signed(&key).map_err(config_error)?;
        Ok(Self {
            der,
            key,
            application_uri: APPLICATION_URI.to_string(),
        })
    }

    fn self_signed(key: &RsaPrivateKey) -> std::result::Result<Vec<u8>, Box<dyn std::error::Error>> {
        let signer = pkcs1v15::SigningKey::<Sha256>::new(key.clone());
        let public_key = signer.verifying_key().to_public_key_der()?;
        let mut serial = [0; 16];
        OsRng.fill_bytes(&mut serial);
        serial[0] = serial[0] & 0x7F | 0x40;
        let from = SystemTime::now() - Duration::from_secs(24 * 60 * 60);

        let mut builder = CertificateBuilder::new(
            Profile::Manual { issuer: None },
            SerialNumber::new(&serial)?,
            Validity {
                not_before: from.try_into()?,
                not_after: (from + VALIDITY).try_into()?,
            },
            Name::from_str("CN=coreplc-opcua")?,
            SubjectPublicKeyInfoOwned::from_der(public_key.as_bytes())?,
            &signer,
        )?;
        builder.add_extension(&SubjectAltName(vec![
            GeneralName::UniformResourceIdentifier(Ia5String::new(APPLICATION_URI)?),
            GeneralName::DnsName(Ia5String::new("localhost")?),
        ]))?;
        builder.add_extension(&BasicConstraints {
            ca: false,
            path_len_constraint: None,
        })?;
        builder.add_extension(&KeyUsage(
            KeyUsages::DigitalSignature
                | KeyUsages::NonRepudiation
                | KeyUsages::KeyEncipherment
                | KeyUsages::DataEncipherment
                | KeyUsages::KeyCertSign,
        ))?;
        builder.add_extension(&ExtendedKeyUsage(vec![
            x509_cert::der::oid::db::rfc5280::ID_KP_CLIENT_AUTH,
            x509_cert::der::oid::db::rfc5280::ID_KP_SERVER_AUTH,
        ]))?;
        Ok(builder.build::<pkcs1v15::Signature>()?.to_der()?)
    }

    fn save(&self, cert_path: &Path, key_path: &Path) -> std::io::Result<()> {
        for dir in [cert_path, key_path].iter().filter_map(|p| p.parent()) {
            fs::create_dir_all(dir)?;
        }
        let pem = self
            .key
            .to_pkcs8_pem(LineEnding::LF)
            .map_err(std::io::Error::other)?;
        write_private(key_path, pem.as_bytes())?;
        fs::write(cert_path, &self.der)
    }
}

fn write_private(path: &Path, data: &[u8]) -> std::io::Result<()> {
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    std::io::Write::write_all(&mut options.open(path)?, data)
}

fn public_key(cert: &Certificate) -> std::result::Result<RsaPublicKey, String> {
    RsaPublicKey::try_from(cert.tbs_certificate.subject_public_key_info.owned_to_ref()).map_err(|e| e.to_string())
}

fn application_uri(cert: &Certificate) -> Option<String> {
    let (_, names) = cert.tbs_certificate.get::<SubjectAltName>().ok()??;
    names.0.iter().find_map(|name| match name {
        GeneralName::UniformResourceIdentifier(uri) => Some(uri.to_string()),
        _ => None,
    })
}

fn warn_if_expired(cert: &Certificate, what: &str) {
    let validity = &cert.tbs_certificate.validity;
    let now = SystemTime::now();
    if now < validity.not_before.to_system_time() || now > validity.not_after.to_system_time() {
        warn!(
            "{} is outside its validity period ({} ~ {})",
            what, validity.not_before, validity.not_after
        );
    }
}

pub struct ServerCertificate {
    pub der: Vec<u8>,
    pub key: RsaPublicKey,
    cert: Certificate,
}

impl ServerCertificate {
    pub fn parse(data: &[u8]) -> Result<Self> {
        let invalid = |e: String| Error::Connection(format!("Invalid server certificate: {}", e));
        let der = first_der(data).ok_or_else(|| invalid("truncated data".to_string()))?;
        let cert = Certificate::from_der(der).map_err(|e| invalid(e.to_string()))?;
        let key = public_key(&cert).map_err(invalid)?;
        let bits = key.size() * 8;
        if !(2048..=4096).contains(&bits) {
            return Err(invalid(format!("{}-bit RSA key is not allowed (2048-4096)", bits)));
        }
        Ok(Self {
            der: der.to_vec(),
            key,
            cert,
        })
    }

    pub fn check_trust(&self, pki_dir: &Path, auto_trust: bool) -> Result<()> {
        let trusted = pki_dir.join("trusted");
        let rejected = pki_dir.join("rejected");
        let io_error = |e: std::io::Error| config_error(format_args!("{}: {}", pki_dir.display(), e));
        fs::create_dir_all(&trusted).map_err(io_error)?;
        fs::create_dir_all(&rejected).map_err(io_error)?;

        let is_trusted = fs::read_dir(&trusted)
            .map_err(io_error)?
            .flatten()
            .any(|entry| fs::read(entry.path()).is_ok_and(|data| data == self.der));
        if is_trusted {
            warn_if_expired(&self.cert, "OPC-UA server certificate");
            return Ok(());
        }
        if auto_trust {
            let path = self.path_in(&trusted);
            fs::write(&path, &self.der).map_err(io_error)?;
            warn!("Trusted a new OPC-UA server certificate: {}", path.display());
            return Ok(());
        }
        let path = self.path_in(&rejected);
        fs::write(&path, &self.der).map_err(io_error)?;
        Err(Error::Connection(format!(
            "Server certificate is not trusted. Check {} and move it to {}",
            path.display(),
            trusted.display()
        )))
    }

    fn path_in(&self, dir: &Path) -> PathBuf {
        dir.join(format!("{:x}.der", Sha1::digest(&self.der)))
    }
}

fn first_der(data: &[u8]) -> Option<&[u8]> {
    let first = usize::from(*data.get(1)?);
    let (header, len) = match first {
        0..=0x7F => (2, first),
        0x81..=0x84 => {
            let count = first & 0x7F;
            let len = data.get(2..2 + count)?.iter().fold(0, |n, b| n << 8 | usize::from(*b));
            (2 + count, len)
        }
        _ => return None,
    };
    data.get(..header.checked_add(len)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("coreplc-opcua-cert-{}-{}", name, std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn created_certificate_is_reused() {
        let dir = temp_dir("own");
        let created = ClientCertificate::load_or_create(&dir).unwrap();
        let loaded = ClientCertificate::load_or_create(&dir).unwrap();
        assert_eq!(created.der, loaded.der);
        assert_eq!(loaded.application_uri, APPLICATION_URI);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(dir.join("private/private.pem")).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }

        fs::remove_file(dir.join("private/private.pem")).unwrap();
        assert!(ClientCertificate::load_or_create(&dir).is_err());
        assert_eq!(fs::read(dir.join("own/cert.der")).unwrap(), created.der);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn pem_certificate_and_wrong_key() {
        let dir = temp_dir("pem");
        let user = ClientCertificate::load_or_create(&dir).unwrap();
        let (cert_path, key_path) = (dir.join("user.pem"), dir.join("private/private.pem"));
        let text = pem::encode_string("CERTIFICATE", LineEnding::CRLF, &user.der).unwrap();
        fs::write(&cert_path, text).unwrap();
        assert_eq!(ClientCertificate::load(&cert_path, &key_path).unwrap().der, user.der);

        let other = ClientCertificate::create().unwrap();
        fs::write(&cert_path, other.der).unwrap();
        let e = ClientCertificate::load(&cert_path, &key_path).err().unwrap().to_string();
        assert!(e.contains("does not belong to"), "{e}");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn certificate_chain_and_trust_list() {
        let dir = temp_dir("trust");
        let der = ClientCertificate::create().unwrap().der;
        let server = ServerCertificate::parse(&[der.clone(), der.clone()].concat()).unwrap();
        assert_eq!(server.der, der);

        assert!(server.check_trust(&dir, false).is_err());
        assert!(server.path_in(&dir.join("rejected")).exists());
        server.check_trust(&dir, true).unwrap();
        server.check_trust(&dir, false).unwrap();
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn broken_certificates_are_errors() {
        for data in [&[][..], &[0x30], &[0x30, 0x82, 0xFF], &[0x30, 0x80, 0, 0], &[0x30, 0x02, 1, 1]] {
            assert!(ServerCertificate::parse(data).is_err());
        }
    }
}
