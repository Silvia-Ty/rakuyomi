use crate::net_log::{SendLogged, SendLoggedBlocking};
use log::warn;
use once_cell::sync::Lazy;
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::client::WebPkiServerVerifier;
use rustls::crypto::{verify_tls12_signature, verify_tls13_signature, WebPkiSupportedAlgorithms};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::CertificateError;
use rustls::SignatureScheme;
use std::sync::{Arc, RwLock};

/// Global proxy URL configuration. When set, all reqwest clients created
/// through [`client_builder`] will route traffic through this proxy.
static PROXY_URL: RwLock<Option<String>> = RwLock::new(None);

/// Set the global HTTP proxy URL. Pass `None` to disable the proxy.
///
/// This is typically called once at startup from the persisted settings,
/// and again whenever the user updates the proxy setting at runtime.
pub fn set_proxy_url(url: Option<String>) {
    match PROXY_URL.write() {
        Ok(mut guard) => *guard = url,
        Err(e) => warn!("PROXY_URL lock poisoned, cannot update proxy setting: {e}"),
    }
}

/// Read the currently configured proxy URL, if any.
pub fn proxy_url() -> Option<String> {
    match PROXY_URL.read() {
        Ok(guard) => guard.clone(),
        Err(e) => {
            warn!("PROXY_URL lock poisoned, returning None: {e}");
            None
        }
    }
}

fn apply_proxy(builder: reqwest::ClientBuilder) -> reqwest::ClientBuilder {
    let url = match PROXY_URL.read() {
        Ok(guard) => guard.clone(),
        Err(e) => {
            warn!("PROXY_URL lock poisoned, skipping proxy configuration: {e}");
            return builder;
        }
    };
    match url.as_ref() {
        Some(url) => match reqwest::Proxy::all(url) {
            Ok(proxy) => builder.proxy(proxy),
            Err(e) => {
                warn!("invalid proxy URL: {e}");
                builder
            }
        },
        None => builder,
    }
}

fn apply_proxy_blocking(
    builder: reqwest::blocking::ClientBuilder,
) -> reqwest::blocking::ClientBuilder {
    let url = match PROXY_URL.read() {
        Ok(guard) => guard.clone(),
        Err(e) => {
            warn!("PROXY_URL lock poisoned, skipping proxy configuration: {e}");
            return builder;
        }
    };
    match url.as_ref() {
        Some(url) => match reqwest::Proxy::all(url) {
            Ok(proxy) => builder.proxy(proxy),
            Err(e) => {
                warn!("invalid proxy URL: {e}");
                builder
            }
        },
        None => builder,
    }
}

fn base_tls_config() -> rustls::ClientConfig {
    static CONFIG: Lazy<rustls::ClientConfig> = Lazy::new(|| {
        let mut root_store = rustls::RootCertStore::empty();
        root_store.roots = webpki_roots::TLS_SERVER_ROOTS.to_vec();
        let webpki = WebPkiServerVerifier::builder_with_provider(
            Arc::new(root_store),
            Arc::new(rustls::crypto::ring::default_provider()),
        )
        .build()
        .expect("the WebPKI roots form a valid root store");
        base_config_builder()
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(IssuerFetchingVerifier { webpki }))
            .with_no_client_auth()
    });
    CONFIG.clone()
}

/// How many missing issuer certificates are fetched for one server at most.
const MAX_FETCHED_ISSUERS: usize = 3;

/// Verifies server certificates against the WebPKI roots like rustls does,
/// and, like browsers, fetches issuer certificates the server did not send.
///
/// Servers are supposed to send every certificate between their own and a
/// root. Many leave one out; browsers then download it from the address in
/// the certificate's "Authority Information Access" extension. Example:
/// sites with Let's Encrypt's YE1/YE2 certificates send them signed by
/// "ISRG Root YE", which is not a trusted root yet; the certificate of that
/// name signed by the trusted "ISRG Root X2" is only available at
/// `http://ye.i.lencr.org/`. The fetched certificates are only used as
/// intermediates, so the chain still has to end at a trusted root.
#[derive(Debug)]
struct IssuerFetchingVerifier {
    webpki: Arc<WebPkiServerVerifier>,
}

impl ServerCertVerifier for IssuerFetchingVerifier {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        intermediates: &[CertificateDer<'_>],
        server_name: &ServerName<'_>,
        ocsp_response: &[u8],
        now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        let first = self.webpki.verify_server_cert(
            end_entity,
            intermediates,
            server_name,
            ocsp_response,
            now,
        );
        if !is_unknown_issuer(&first) {
            return first;
        }
        let mut chain: Vec<CertificateDer<'_>> = intermediates.to_vec();
        for _ in 0..MAX_FETCHED_ISSUERS {
            let last = chain.last().unwrap_or(end_entity);
            let Some(url) = ca_issuers_url(last) else {
                return first;
            };
            let issuer = match fetch_issuer_certificate(&url) {
                Ok(issuer) => issuer,
                Err(e) => {
                    warn!("could not fetch the missing issuer certificate {url} for {server_name:?}: {e:#}");
                    return first;
                }
            };
            if chain.iter().any(|c| c.as_ref() == issuer.as_ref()) {
                return first;
            }
            chain.push(issuer);
            let result =
                self.webpki
                    .verify_server_cert(end_entity, &chain, server_name, ocsp_response, now);
            if !is_unknown_issuer(&result) {
                if result.is_ok() {
                    log::info!(
                        "verified {server_name:?} with the fetched issuer certificate {url}"
                    );
                }
                return result;
            }
        }
        first
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &rustls::DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        self.webpki.verify_tls12_signature(message, cert, dss)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &rustls::DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        self.webpki.verify_tls13_signature(message, cert, dss)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.webpki.supported_verify_schemes()
    }
}

fn is_unknown_issuer(result: &Result<ServerCertVerified, rustls::Error>) -> bool {
    matches!(
        result,
        Err(rustls::Error::InvalidCertificate(
            CertificateError::UnknownIssuer
        ))
    )
}

/// The "CA Issuers" address in the Authority Information Access extension
/// of a DER certificate: the OID id-ad-caIssuers (1.3.6.1.5.5.7.48.2)
/// followed by a URI (context tag 6).
fn ca_issuers_url(cert: &[u8]) -> Option<String> {
    const CA_ISSUERS_OID: [u8; 10] = [0x06, 0x08, 0x2b, 0x06, 0x01, 0x05, 0x05, 0x07, 0x30, 0x02];
    let start = cert
        .windows(CA_ISSUERS_OID.len())
        .position(|w| w == CA_ISSUERS_OID)?
        + CA_ISSUERS_OID.len();
    let rest = cert.get(start..)?;
    if *rest.first()? != 0x86 {
        return None;
    }
    let (len, header) = match *rest.get(1)? {
        n if n < 0x80 => (n as usize, 2),
        0x81 => (*rest.get(2)? as usize, 3),
        0x82 => (((*rest.get(2)? as usize) << 8) | *rest.get(3)? as usize, 4),
        _ => return None,
    };
    let url = std::str::from_utf8(rest.get(header..header + len)?).ok()?;
    // Issuer certificates are published over plain HTTP (RFC 5280); an
    // https address would need this very check again.
    url.starts_with("http://").then(|| url.to_string())
}

/// Fetched issuer certificates by address; they are the same for every
/// server that uses them.
static FETCHED_ISSUERS: Lazy<
    std::sync::Mutex<std::collections::HashMap<String, CertificateDer<'static>>>,
> = Lazy::new(Default::default);

/// Downloads an issuer certificate (DER or PEM). Runs on its own thread,
/// as certificate checks also happen inside async runtimes, where the
/// blocking client may not run.
fn fetch_issuer_certificate(url: &str) -> anyhow::Result<CertificateDer<'static>> {
    if let Some(cert) = FETCHED_ISSUERS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(url)
    {
        return Ok(cert.clone());
    }
    let owned_url = url.to_string();
    let body = std::thread::spawn(move || -> anyhow::Result<Vec<u8>> {
        let client = blocking_client_builder()
            .timeout(std::time::Duration::from_secs(10))
            .build()?;
        let response = client.get(&owned_url).send_logged()?.error_for_status()?;
        Ok(response.bytes()?.to_vec())
    })
    .join()
    .map_err(|_| anyhow::anyhow!("the download thread panicked"))??;

    let der = match std::str::from_utf8(&body) {
        Ok(text) if text.contains("-----BEGIN CERTIFICATE-----") => {
            use rustls::pki_types::pem::PemObject;
            CertificateDer::from_pem_slice(text.as_bytes())
                .map_err(|e| anyhow::anyhow!("not a PEM certificate: {e:?}"))?
                .into_owned()
        }
        _ => CertificateDer::from(body),
    };
    FETCHED_ISSUERS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(url.to_string(), der.clone());
    Ok(der)
}

fn base_config_builder() -> rustls::ConfigBuilder<rustls::ClientConfig, rustls::WantsVerifier> {
    static PROVIDER: Lazy<Arc<rustls::crypto::CryptoProvider>> =
        Lazy::new(|| Arc::new(rustls::crypto::ring::default_provider()));
    rustls::ClientConfig::builder_with_provider(PROVIDER.clone())
        .with_safe_default_protocol_versions()
        .expect("ring supports all safe default protocol versions")
}

/// Creates a reqwest ClientBuilder configured with the standard WebPKI root trust store
/// and the currently configured global proxy.
pub fn client_builder() -> reqwest::ClientBuilder {
    apply_proxy(
        reqwest::Client::builder()
            .user_agent(concat!("rakuyomi/", env!("CARGO_PKG_VERSION")))
            .use_preconfigured_tls(base_tls_config()),
    )
}

/// Creates a blocking reqwest ClientBuilder configured with the standard
/// WebPKI root trust store and the currently configured global proxy.
pub fn blocking_client_builder() -> reqwest::blocking::ClientBuilder {
    apply_proxy_blocking(
        reqwest::blocking::Client::builder()
            .user_agent(concat!("rakuyomi/", env!("CARGO_PKG_VERSION")))
            .use_preconfigured_tls(base_tls_config()),
    )
}

/// Creates a reqwest ClientBuilder that disables certificate validation.
///
/// # Warning
/// This builder accepts all certificates without verification and should **only** be used
/// for testing or non-production scenarios where certificate validation is not required.
/// Using this in production bypasses critical security checks.
pub fn client_builder_insecure() -> reqwest::ClientBuilder {
    static CONFIG: Lazy<rustls::ClientConfig> = Lazy::new(|| {
        base_config_builder()
            .dangerous()
            .with_custom_certificate_verifier(VERIFIER.clone())
            .with_no_client_auth()
    });
    apply_proxy(
        reqwest::Client::builder()
            .user_agent(concat!("rakuyomi/", env!("CARGO_PKG_VERSION")))
            .use_preconfigured_tls(CONFIG.clone()),
    )
}

/// Test whether a given proxy URL is reachable by making a lightweight HTTP request
/// through it. Returns `Ok(())` on success, or an error describing what went wrong.
///
/// Uses a clean client without the global proxy to ensure the candidate proxy
/// is tested in isolation.
pub async fn test_proxy(proxy_url: &str) -> anyhow::Result<()> {
    let proxy = reqwest::Proxy::all(proxy_url)?;
    let client = reqwest::Client::builder()
        .use_preconfigured_tls(base_tls_config())
        .proxy(proxy)
        .timeout(std::time::Duration::from_secs(15))
        .build()?;
    let resp = client.get("https://example.com").send_logged().await?;
    if resp.status().is_success() {
        Ok(())
    } else {
        anyhow::bail!("proxy returned HTTP {}", resp.status());
    }
}

static VERIFIER: Lazy<Arc<AcceptAllVerifier>> = Lazy::new(|| {
    let provider = rustls::crypto::ring::default_provider();
    Arc::new(AcceptAllVerifier(
        provider.signature_verification_algorithms,
    ))
});

#[derive(Debug)]
struct AcceptAllVerifier(WebPkiSupportedAlgorithms);

impl ServerCertVerifier for AcceptAllVerifier {
    fn verify_server_cert(
        &self,
        _end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &rustls::DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls12_signature(message, cert, dss, &self.0)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &rustls::DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls13_signature(message, cert, dss, &self.0)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.0.supported_schemes()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    /// The proxy tests share the global `PROXY_URL`, so they must not run in
    /// parallel or they race each other.
    static PROXY_LOCK: Mutex<()> = Mutex::new(());

    #[tokio::test]
    #[ignore] // requires network
    async fn async_client_builds_and_requests_https() {
        let client = client_builder()
            .timeout(std::time::Duration::from_secs(10))
            .build()
            .expect("failed to build async client");
        let resp = client
            .get("https://example.com")
            .send()
            .await
            .expect("async HTTPS request failed");
        assert!(resp.status().is_success());
    }

    #[tokio::test]
    #[ignore] // requires network
    async fn tls_works_without_system_certs() {
        let orig_cert_dir = std::env::var_os("SSL_CERT_DIR");
        let orig_cert_file = std::env::var_os("SSL_CERT_FILE");
        unsafe {
            std::env::set_var("SSL_CERT_DIR", "/nonexistent");
            std::env::set_var("SSL_CERT_FILE", "/nonexistent");
        }
        let client = client_builder()
            .timeout(std::time::Duration::from_secs(10))
            .build()
            .expect("failed to build client without system certs");
        let resp = client
            .get("https://example.com")
            .send()
            .await
            .expect("HTTPS request failed without system certs");
        assert!(resp.status().is_success());
        unsafe {
            match orig_cert_dir {
                Some(v) => std::env::set_var("SSL_CERT_DIR", v),
                None => std::env::remove_var("SSL_CERT_DIR"),
            }
            match orig_cert_file {
                Some(v) => std::env::set_var("SSL_CERT_FILE", v),
                None => std::env::remove_var("SSL_CERT_FILE"),
            }
        }
    }

    /// These sites send their Let's Encrypt YE1/YE2 certificate without the
    /// "ISRG Root YE" certificate signed by the trusted ISRG Root X2.
    #[tokio::test]
    #[ignore] // requires network
    async fn missing_issuer_certificate_is_fetched() {
        // The sites close the connection for the "rakuyomi/..." User-Agent.
        let client = client_builder()
            .user_agent(crate::util::DEFAULT_USER_AGENT)
            .timeout(std::time::Duration::from_secs(20))
            .build()
            .expect("failed to build client");
        for url in ["https://pandamtl.com", "https://rainofsnow.com"] {
            let resp = client
                .get(url)
                .send()
                .await
                .unwrap_or_else(|e| panic!("{url}: {e:?}"));
            println!("{url} status {}", resp.status());
        }
    }

    #[tokio::test]
    #[ignore] // requires network
    async fn invalid_proxy_url_ignored() {
        set_proxy_url(Some("not-a-valid-url".to_string()));
        let client = client_builder()
            .timeout(std::time::Duration::from_secs(5))
            .build()
            .expect("builder should succeed even with invalid proxy URL");
        let _ = client.get("https://example.com").send().await;
        set_proxy_url(None);
    }

    #[tokio::test]
    #[ignore] // requires network
    async fn no_proxy_by_default() {
        set_proxy_url(None);
        assert_eq!(proxy_url(), None);
        let client = client_builder()
            .timeout(std::time::Duration::from_secs(5))
            .build()
            .expect("builder should succeed without proxy");
        let resp = client.get("https://example.com").send().await;
        assert!(resp.is_ok());
    }

    #[tokio::test]
    #[ignore] // requires network
    async fn insecure_builder_works() {
        let client = client_builder_insecure()
            .timeout(std::time::Duration::from_secs(10))
            .build()
            .expect("failed to build insecure client");
        let resp = client.get("https://example.com").send().await;
        assert!(
            resp.is_ok(),
            "insecure client should be able to make requests"
        );
    }

    #[test]
    fn proxy_set_and_get() {
        let _guard = PROXY_LOCK.lock().unwrap();
        set_proxy_url(Some("http://127.0.0.1:8080".to_string()));
        assert_eq!(proxy_url(), Some("http://127.0.0.1:8080".to_string()));
        set_proxy_url(None);
        assert_eq!(proxy_url(), None);
    }

    #[test]
    fn proxy_switching() {
        let _guard = PROXY_LOCK.lock().unwrap();
        set_proxy_url(Some("http://proxy1:8080".to_string()));
        assert_eq!(proxy_url(), Some("http://proxy1:8080".to_string()));
        set_proxy_url(Some("http://proxy2:3128".to_string()));
        assert_eq!(proxy_url(), Some("http://proxy2:3128".to_string()));
        set_proxy_url(None);
        assert_eq!(proxy_url(), None);
    }

    #[tokio::test]
    #[ignore] // requires network
    async fn proxy_applied_to_builder() {
        set_proxy_url(Some("http://127.0.0.1:9999".to_string()));
        let client = client_builder()
            .timeout(std::time::Duration::from_secs(5))
            .build()
            .expect("failed to build client with proxy");
        let result = client.get("https://example.com").send().await;
        assert!(
            result.is_err(),
            "request through non-existent proxy should fail"
        );
        set_proxy_url(None);
    }

    #[test]
    fn builder_creates_valid_client() {
        let _guard = PROXY_LOCK.lock().unwrap();
        let client = client_builder()
            .timeout(std::time::Duration::from_secs(5))
            .build();
        assert!(
            client.is_ok(),
            "client_builder should produce a valid client"
        );
    }

    #[test]
    fn insecure_builder_creates_valid_client() {
        let _guard = PROXY_LOCK.lock().unwrap();
        let client = client_builder_insecure()
            .timeout(std::time::Duration::from_secs(5))
            .build();
        assert!(
            client.is_ok(),
            "client_builder_insecure should produce a valid client"
        );
    }

    #[test]
    fn proxy_builder_creates_valid_client() {
        let _guard = PROXY_LOCK.lock().unwrap();
        set_proxy_url(Some("http://127.0.0.1:8080".to_string()));
        let client = client_builder()
            .timeout(std::time::Duration::from_secs(5))
            .build();
        assert!(
            client.is_ok(),
            "client_builder with proxy should produce a valid client"
        );
        set_proxy_url(None);
    }

    #[test]
    fn invalid_proxy_does_not_break_builder() {
        let _guard = PROXY_LOCK.lock().unwrap();
        set_proxy_url(Some("not-a-valid-url://??".to_string()));
        let client = client_builder()
            .timeout(std::time::Duration::from_secs(5))
            .build();
        assert!(
            client.is_ok(),
            "invalid proxy URL should not prevent client creation"
        );
        set_proxy_url(None);
    }
}
