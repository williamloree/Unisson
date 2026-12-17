//! Vérification du certificat par épinglage (« trust on first use »).
//!
//! Les serveurs auto-hébergés utilisent le plus souvent un certificat auto-signé :
//! la chaîne de confiance habituelle ne s'applique pas. Le client mémorise
//! l'empreinte SHA-256 du certificat lors de la première connexion acceptée par
//! l'utilisateur, puis refuse tout certificat différent. La signature de la
//! poignée de main reste vérifiée normalement.

use parking_lot::Mutex;
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{verify_tls12_signature, verify_tls13_signature, CryptoProvider};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{DigitallySignedStruct, SignatureScheme};
use std::sync::Arc;
use unisson_protocol::{certificate_fingerprint, normalize_fingerprint};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TrustOutcome {
    Unknown { fingerprint: String },
    Mismatch { expected: String, actual: String },
}

#[derive(Debug)]
pub struct PinVerifier {
    pinned: Option<String>,
    accept_any: bool,
    provider: Arc<CryptoProvider>,
    pub seen: Mutex<Option<String>>,
    pub outcome: Mutex<Option<TrustOutcome>>,
}

impl PinVerifier {
    pub fn new(pinned: Option<&str>, accept_any: bool, provider: Arc<CryptoProvider>) -> Self {
        Self {
            pinned: pinned.map(normalize_fingerprint),
            accept_any,
            provider,
            seen: Mutex::new(None),
            outcome: Mutex::new(None),
        }
    }
}

impl ServerCertVerifier for PinVerifier {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        let actual = certificate_fingerprint(end_entity);
        *self.seen.lock() = Some(actual.clone());
        if self.accept_any {
            return Ok(ServerCertVerified::assertion());
        }
        match &self.pinned {
            Some(expected) if *expected == actual => Ok(ServerCertVerified::assertion()),
            Some(expected) => {
                *self.outcome.lock() = Some(TrustOutcome::Mismatch {
                    expected: expected.clone(),
                    actual,
                });
                Err(rustls::Error::General("certificat différent de celui mémorisé".into()))
            }
            None => {
                *self.outcome.lock() = Some(TrustOutcome::Unknown { fingerprint: actual });
                Err(rustls::Error::General("certificat inconnu".into()))
            }
        }
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls12_signature(message, cert, dss, &self.provider.signature_verification_algorithms)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls13_signature(message, cert, dss, &self.provider.signature_verification_algorithms)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.provider
            .signature_verification_algorithms
            .supported_schemes()
    }
}
