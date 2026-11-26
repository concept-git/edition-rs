use std::net::IpAddr;

/// A hostname a site may claim. It is not primary until both checks pass.
pub struct CustomHostname(String);

impl CustomHostname {
    pub fn parse(raw: &str) -> Result<Self, &'static str> {
        let hostname = raw.trim().trim_end_matches('.').to_ascii_lowercase();
        if hostname.is_empty()
            || hostname.len() > 253
            || !hostname.contains('.')
            || hostname.starts_with('.')
            || hostname.ends_with('.')
            || hostname.contains("..")
            || hostname.parse::<IpAddr>().is_ok()
        {
            return Err("hostname is invalid");
        }
        let labels_ok = hostname.split('.').all(|label| {
            let bytes = label.as_bytes();
            !bytes.is_empty()
                && bytes.len() <= 63
                && !label.starts_with('-')
                && !label.ends_with('-')
                && bytes
                    .iter()
                    .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || *byte == b'-')
        });
        if !labels_ok {
            return Err("hostname is invalid");
        }
        Ok(Self(hostname))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Both checks have to pass before this hostname may replace the primary one.
pub fn admit_primary(dns_passed: bool, certificate_passed: bool) -> Result<(), &'static str> {
    if dns_passed && certificate_passed {
        Ok(())
    } else {
        Err("dns or the certificate has not passed")
    }
}
