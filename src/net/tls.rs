// SPDX-License-Identifier: GPL-3.0-only
//! HTTPS as LocalSend does it: every device has a self-signed certificate, and the SHA-256 of
//! that certificate (upper-case hex) is its fingerprint, the device ID. There is no CA: a
//! connection is trusted for being the device with that fingerprint, which the TLS handshake
//! proves (the peer must hold the certificate's private key).
//!
//! Both sides show their certificate: the server its own, and the client the same certificate
//! as a client certificate, so the receiver knows who is sending (the official apps require it).

use std::sync::Arc;

use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{CryptoProvider, verify_tls12_signature, verify_tls13_signature};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer, ServerName, UnixTime};
use rustls::server::danger::{ClientCertVerified, ClientCertVerifier};
use rustls::{DigitallySignedStruct, DistinguishedName, SignatureScheme};
use sha2::Digest;

/// This device's certificate and key.
#[derive(Clone)]
pub struct Identity {
    pub cert_der: Vec<u8>,
    pub key_der: Vec<u8>,
}

impl Identity {
    /// A new P-256 key and a self-signed certificate valid for 20 years.
    pub fn generate() -> anyhow::Result<Self> {
        let key = rcgen::KeyPair::generate()?;
        let mut params = rcgen::CertificateParams::new(Vec::<String>::new())?;
        params.distinguished_name = rcgen::DistinguishedName::new();
        params.distinguished_name.push(rcgen::DnType::CommonName, "SendCtrl User");
        let year = 1970 + (std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0) / 31_556_952) as i32;
        params.not_before = rcgen::date_time_ymd(year - 1, 1, 1);
        params.not_after = rcgen::date_time_ymd(year + 20, 1, 1);
        let cert = params.self_signed(&key)?;
        Ok(Self { cert_der: cert.der().to_vec(), key_der: key.serialize_der() })
    }

    pub fn fingerprint(&self) -> String {
        fingerprint(&self.cert_der)
    }

    fn key(&self) -> PrivateKeyDer<'static> {
        PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(self.key_der.clone()))
    }

    fn cert(&self) -> CertificateDer<'static> {
        CertificateDer::from(self.cert_der.clone())
    }
}

/// The LocalSend fingerprint of a certificate: SHA-256 of its DER, upper-case hex.
pub fn fingerprint(cert_der: &[u8]) -> String {
    hex::encode_upper(sha2::Sha256::digest(cert_der))
}

#[allow(deprecated)]
pub fn provider() -> Arc<CryptoProvider> {
    Arc::new(rustls::crypto::ring::default_provider())
}

/// Accepts any self-signed certificate, but only the one with `expected` fingerprint when given.
#[derive(Debug)]
struct PeerVerifier {
    expected: Option<String>,
    provider: Arc<CryptoProvider>,
}

impl ServerCertVerifier for PeerVerifier {
    fn verify_server_cert(&self, end_entity: &CertificateDer<'_>, _: &[CertificateDer<'_>], _: &ServerName<'_>, _: &[u8], _: UnixTime) -> Result<ServerCertVerified, rustls::Error> {
        if let Some(exp) = &self.expected {
            let got = fingerprint(end_entity);
            if !got.eq_ignore_ascii_case(exp) {
                return Err(rustls::Error::General(format!("certificate fingerprint mismatch: expected {exp}, got {got}")));
            }
        }
        Ok(ServerCertVerified::assertion())
    }
    fn verify_tls12_signature(&self, m: &[u8], c: &CertificateDer<'_>, d: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls12_signature(m, c, d, &self.provider.signature_verification_algorithms)
    }
    fn verify_tls13_signature(&self, m: &[u8], c: &CertificateDer<'_>, d: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls13_signature(m, c, d, &self.provider.signature_verification_algorithms)
    }
    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.provider.signature_verification_algorithms.supported_schemes()
    }
}

/// Asks every client for its certificate (optional, like LocalSend with web share on), and
/// takes any self-signed one: its fingerprint is checked against the sender's claim later.
#[derive(Debug)]
struct AnyClientCert {
    provider: Arc<CryptoProvider>,
}

impl ClientCertVerifier for AnyClientCert {
    fn offer_client_auth(&self) -> bool {
        true
    }
    fn client_auth_mandatory(&self) -> bool {
        false
    }
    fn root_hint_subjects(&self) -> &[DistinguishedName] {
        &[]
    }
    fn verify_client_cert(&self, _: &CertificateDer<'_>, _: &[CertificateDer<'_>], _: UnixTime) -> Result<ClientCertVerified, rustls::Error> {
        Ok(ClientCertVerified::assertion())
    }
    fn verify_tls12_signature(&self, m: &[u8], c: &CertificateDer<'_>, d: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls12_signature(m, c, d, &self.provider.signature_verification_algorithms)
    }
    fn verify_tls13_signature(&self, m: &[u8], c: &CertificateDer<'_>, d: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls13_signature(m, c, d, &self.provider.signature_verification_algorithms)
    }
    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.provider.signature_verification_algorithms.supported_schemes()
    }
}

pub fn server_config(id: &Identity) -> anyhow::Result<Arc<rustls::ServerConfig>> {
    let p = provider();
    let mut cfg = rustls::ServerConfig::builder_with_provider(p.clone())
        .with_safe_default_protocol_versions()?
        .with_client_cert_verifier(Arc::new(AnyClientCert { provider: p }))
        .with_single_cert(vec![id.cert()], id.key())?;
    cfg.alpn_protocols = vec![b"http/1.1".to_vec()];
    Ok(Arc::new(cfg))
}

pub fn client_config(id: &Identity, expected: Option<String>) -> anyhow::Result<rustls::ClientConfig> {
    let p = provider();
    let mut cfg = rustls::ClientConfig::builder_with_provider(p.clone())
        .with_safe_default_protocol_versions()?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(PeerVerifier { expected, provider: p }))
        .with_client_auth_cert(vec![id.cert()], id.key())?;
    cfg.alpn_protocols = vec![b"http/1.1".to_vec()];
    Ok(cfg)
}

/// An HTTP(S) client for talking to other devices. `expected`: pin the peer's fingerprint.
pub fn http_client(id: &Identity, expected: Option<String>, timeout: Option<std::time::Duration>) -> anyhow::Result<reqwest::Client> {
    let mut b = reqwest::Client::builder()
        // (No Referer: after a redirect it would give the full address here to the other server.)
        .referer(false)
        .use_preconfigured_tls(client_config(id, expected)?)
        .tls_info(true)
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .user_agent(concat!("SendCtrl/", env!("CARGO_PKG_VERSION")))
        .pool_max_idle_per_host(2);
    if let Some(t) = timeout {
        b = b.connect_timeout(t).timeout(t * 4);
    } else {
        b = b.connect_timeout(std::time::Duration::from_secs(8));
    }
    Ok(b.build()?)
}

/// The fingerprint of the server's certificate on an HTTPS response.
pub fn response_fingerprint(res: &reqwest::Response) -> Option<String> {
    res.extensions().get::<reqwest::tls::TlsInfo>().and_then(|i| i.peer_certificate()).map(fingerprint)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generates_identity_with_fingerprint() {
        let id = Identity::generate().unwrap();
        let fp = id.fingerprint();
        assert_eq!(fp.len(), 64);
        assert!(fp.chars().all(|c| c.is_ascii_digit() || c.is_ascii_uppercase()));
        server_config(&id).unwrap();
        client_config(&id, Some(fp)).unwrap();
    }
}
