//! Certificat TLS du serveur : chargement ou génération auto-signée.

use anyhow::{bail, Context, Result};
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use std::path::Path;
use unisson_protocol::certificate_fingerprint;

pub struct TlsMaterial {
    pub certs: Vec<CertificateDer<'static>>,
    pub key: PrivateKeyDer<'static>,
    /// Empreinte SHA-256 du certificat feuille, à communiquer aux utilisateurs.
    pub fingerprint: String,
}

/// Génère un certificat auto-signé s'il n'existe pas. Renvoie `true` s'il a été créé.
pub fn ensure_self_signed(cert_path: &Path, key_path: &Path) -> Result<bool> {
    if cert_path.exists() && key_path.exists() {
        return Ok(false);
    }
    if cert_path.exists() != key_path.exists() {
        bail!(
            "certificat ou clé manquant ({} / {}) : supprimer le fichier restant pour en régénérer",
            cert_path.display(),
            key_path.display()
        );
    }
    if let Some(dir) = cert_path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let generated =
        rcgen::generate_simple_self_signed(vec!["unisson".to_string(), "localhost".to_string()])
            .context("génération du certificat")?;
    std::fs::write(cert_path, generated.cert.pem())?;
    write_private(key_path, generated.key_pair.serialize_pem().as_bytes())?;
    Ok(true)
}

fn write_private(path: &Path, data: &[u8]) -> Result<()> {
    #[cfg(unix)]
    {
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;
        let mut f = std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(path)?;
        f.write_all(data)?;
        Ok(())
    }
    #[cfg(not(unix))]
    {
        std::fs::write(path, data)?;
        Ok(())
    }
}

pub fn load(cert_path: &Path, key_path: &Path) -> Result<TlsMaterial> {
    let cert_pem = std::fs::read(cert_path)
        .with_context(|| format!("lecture du certificat {}", cert_path.display()))?;
    let key_pem = std::fs::read(key_path)
        .with_context(|| format!("lecture de la clé {}", key_path.display()))?;
    let certs = CertificateDer::pem_slice_iter(&cert_pem)
        .collect::<Result<Vec<_>, _>>()
        .with_context(|| format!("certificat illisible {}", cert_path.display()))?;
    let Some(leaf) = certs.first() else {
        bail!("aucun certificat dans {}", cert_path.display());
    };
    let fingerprint = certificate_fingerprint(leaf);
    let key = PrivateKeyDer::from_pem_slice(&key_pem)
        .with_context(|| format!("clé privée illisible {}", key_path.display()))?;
    Ok(TlsMaterial {
        certs,
        key,
        fingerprint,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generate_then_load() {
        let dir = tempfile::tempdir().unwrap();
        let (c, k) = (dir.path().join("tls/cert.pem"), dir.path().join("tls/key.pem"));
        assert!(ensure_self_signed(&c, &k).unwrap());
        assert!(!ensure_self_signed(&c, &k).unwrap());
        let m = load(&c, &k).unwrap();
        assert_eq!(m.certs.len(), 1);
        assert_eq!(m.fingerprint.len(), 95);
    }
}
