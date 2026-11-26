//! DNS and certificate checks. Hickory and rustls are called from this adapter.

use std::io::Read;
use std::sync::Arc;
use std::time::Duration;

use rustls::ClientConfig;
use rustls::RootCertStore;
use rustls::client::ClientConnection;
use rustls::pki_types::ServerName;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

use crate::usecase::{CertificateCheck, DnsLookup};

const CHECK_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Clone, Copy)]
pub struct HickoryDns;

impl DnsLookup for HickoryDns {
    async fn points_at(&self, hostname: &str, target: &str) -> Result<bool, String> {
        let hostname = hostname.to_string();
        let target = target.to_string();
        match tokio::time::timeout(CHECK_TIMEOUT, cname_points_at(hostname, target)).await {
            Ok(result) => result,
            Err(_) => Ok(false),
        }
    }
}

async fn cname_points_at(hostname: String, target: String) -> Result<bool, String> {
    use hickory_resolver::TokioResolver;
    use hickory_resolver::proto::rr::{RData, RecordType};

    let mut builder = TokioResolver::builder_tokio().map_err(|err| err.to_string())?;
    builder.options_mut().preserve_intermediates = true;
    let resolver = builder.build();
    let lookup = match resolver.lookup(hostname, RecordType::CNAME).await {
        Ok(lookup) => lookup,
        Err(_) => return Ok(false),
    };
    let expected = normalize(&target);
    Ok(lookup.iter().any(|data| match data {
        RData::CNAME(cname) => normalize(&cname.0.to_utf8()) == expected,
        _ => false,
    }))
}

#[derive(Clone, Copy)]
pub struct RustlsCertificates;

impl CertificateCheck for RustlsCertificates {
    async fn trusted(&self, hostname: &str) -> Result<bool, String> {
        let hostname = hostname.to_string();
        match tokio::time::timeout(CHECK_TIMEOUT, certificate_trusted(hostname)).await {
            Ok(result) => result,
            Err(_) => Ok(false),
        }
    }
}

async fn certificate_trusted(hostname: String) -> Result<bool, String> {
    let server_name = match ServerName::try_from(hostname.clone()) {
        Ok(name) => name.to_owned(),
        Err(_) => return Ok(false),
    };
    let config = client_config()?;
    let mut connection = match ClientConnection::new(config, server_name) {
        Ok(connection) => connection,
        Err(err) => return Err(err.to_string()),
    };
    let mut tcp = match TcpStream::connect((hostname.as_str(), 443)).await {
        Ok(tcp) => tcp,
        Err(_) => return Ok(false),
    };
    let mut incoming = [0u8; 8192];
    let mut outgoing = Vec::new();
    for _ in 0..12 {
        outgoing.clear();
        while connection.wants_write() {
            let before = outgoing.len();
            if connection.write_tls(&mut outgoing).is_err() {
                return Ok(false);
            }
            if outgoing.len() == before {
                break;
            }
        }
        if !outgoing.is_empty() && tcp.write_all(&outgoing).await.is_err() {
            return Ok(false);
        }
        if !connection.is_handshaking() {
            return Ok(connection
                .peer_certificates()
                .is_some_and(|chain| !chain.is_empty()));
        }
        if !connection.wants_read() {
            return Ok(false);
        }
        let read = match tcp.read(&mut incoming).await {
            Ok(0) | Err(_) => return Ok(false),
            Ok(read) => read,
        };
        if connection.read_tls(&mut &incoming[..read]).is_err() {
            return Ok(false);
        }
        let state = match connection.process_new_packets() {
            Ok(state) => state,
            Err(_) => return Ok(false),
        };
        if state.plaintext_bytes_to_read() > 0 {
            let mut plain = vec![0u8; state.plaintext_bytes_to_read()];
            let _ = connection.reader().read(&mut plain);
        }
    }
    Ok(false)
}

fn client_config() -> Result<Arc<ClientConfig>, String> {
    let mut roots = RootCertStore::empty();
    roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    Ok(Arc::new(
        ClientConfig::builder()
            .with_root_certificates(roots)
            .with_no_client_auth(),
    ))
}

fn normalize(name: &str) -> String {
    name.trim().trim_end_matches('.').to_ascii_lowercase()
}
