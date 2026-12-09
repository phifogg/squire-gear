//! The one request Squire makes to a server: the firmware check against ASUS Gear Link. It is sent only when asked
//! (`--check-firmware`, or the daily check once someone has turned it on) and carries the cable pids as decimal
//! numbers and nothing else: no serial, no versions, no user data; the User-Agent is "Squire".
//!
//! HTTPS through ureq + rustls (ring), with the certificates checked against the system's trust store, like any
//! other program on the machine.

use std::sync::Arc;
use std::time::Duration;

use serde_json::Value;
use squire_core::firmware::gearlink_url;
use ureq::tls::{RootCerts, TlsConfig};

/// How long the whole request may take.
pub const TIMEOUT: Duration = Duration::from_secs(10);

/// One GET to Gear Link for these cable pids; its answer as JSON (`parse_gearlink` reads it). No pids: no request,
/// an empty list. Errors (no network, a status other than 200, not JSON) come back as text for the caller to show.
pub fn fetch_gearlink(pids: &[u16]) -> Result<Value, String> {
    if pids.is_empty() {
        return Ok(Value::Array(Vec::new()));
    }
    // ring, not rustls' default aws-lc-rs (a cmake + C build on every runner); rustls marks ring deprecated for its
    // missing post-quantum key exchange, which a public version list does not need.
    #[allow(deprecated)]
    let provider = rustls::crypto::ring::default_provider();
    let tls = TlsConfig::builder()
        .root_certs(RootCerts::PlatformVerifier)
        .unversioned_rustls_crypto_provider(Arc::new(provider))
        .build();
    let agent = ureq::Agent::config_builder()
        .tls_config(tls)
        .timeout_global(Some(TIMEOUT))
        .user_agent("Squire")
        .build()
        .new_agent();
    let mut response = agent
        .get(&gearlink_url(pids))
        .header("Accept", "application/json")
        .call()
        .map_err(|e| e.to_string())?;
    let body = response.body_mut().read_to_string().map_err(|e| e.to_string())?;
    serde_json::from_str(&body).map_err(|e| format!("Gear Link answered something other than JSON: {e}"))
}
