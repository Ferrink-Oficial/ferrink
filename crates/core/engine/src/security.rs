//! Security policies for external URLs, SSRF protection, DNS pinning, and safe file URIs.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use crate::options::ResourceError;

/// Policy governing outbound network URLs (deny-by-default).
#[derive(Debug, Clone, Default, Eq, PartialEq)]
pub enum UrlSecurityPolicy {
    /// Deny every network URL (`http://`, `https://`, etc.).
    #[default]
    DenyAll,
    /// Allow only explicitly allowlisted HTTPS/HTTP hosts with SSRF and redirect protections.
    RestrictedHttp(HttpPolicy),
}

/// Configuration for [`UrlSecurityPolicy::RestrictedHttp`].
#[derive(Debug, Clone, Eq, PartialEq)]
pub struct HttpPolicy {
    pub allowed_hosts: Vec<String>,
    pub allow_http: bool,
    pub max_redirects: usize,
    pub block_private_ips: bool,
    pub enforce_dns_pinning: bool,
}

impl Default for HttpPolicy {
    fn default() -> Self {
        Self {
            allowed_hosts: Vec::new(),
            allow_http: false,
            max_redirects: 3,
            block_private_ips: true,
            enforce_dns_pinning: true,
        }
    }
}

/// Validated URL components after scheme, authority, and host checks.
#[derive(Debug, Clone, Eq, PartialEq)]
pub struct ValidatedUrl {
    pub scheme: String,
    pub host: String,
    pub port: u16,
    pub path_and_query: String,
}

/// Validates a file URI/path string before filesystem canonicalization.
///
/// Rejects null bytes, control characters, backslashes, percent-encoded traversal
/// (`%2e`, `%2f`, `%5c`, `%00`), non-file schemes (`http:`, `javascript:`, `data:`, etc.),
/// protocol-relative URLs (`//`), and remote `file://host/...` URIs.
pub fn validate_file_uri_input(uri: &str) -> Result<&str, ResourceError> {
    let trimmed = uri.trim();
    if trimmed.is_empty() {
        return Err(ResourceError::Denied("empty resource URI".to_string()));
    }
    if trimmed
        .bytes()
        .any(|b| b == 0 || b < 0x20 || b == 0x7f || b == b'\\')
    {
        return Err(ResourceError::Denied(format!(
            "invalid control character or backslash in resource URI: {}",
            sanitize_uri_for_log(uri)
        )));
    }

    let lower = trimmed.to_ascii_lowercase();
    for encoded in ["%00", "%2e", "%2f", "%5c"] {
        if lower.contains(encoded) {
            return Err(ResourceError::Denied(format!(
                "percent-encoded traversal or separator is not permitted: {}",
                sanitize_uri_for_log(uri)
            )));
        }
    }

    if lower.starts_with("//") {
        return Err(ResourceError::Denied(format!(
            "protocol-relative URI is not permitted: {}",
            sanitize_uri_for_log(uri)
        )));
    }

    let path_part = if let Some(colon_pos) = lower.find(':') {
        let scheme = &lower[..colon_pos];
        if scheme == "file" {
            let after = &trimmed[colon_pos + 1..];
            // Only local `file:///...` (empty authority) or `file:/...` is allowed;
            // `file://hostname/...` is rejected.
            if let Some(rest) = after.strip_prefix("//") {
                if !rest.starts_with('/') {
                    return Err(ResourceError::Denied(format!(
                        "remote file:// authority is not permitted: {}",
                        sanitize_uri_for_log(uri)
                    )));
                }
                rest
            } else {
                after
            }
        } else {
            return Err(ResourceError::Denied(format!(
                "network or inline scheme not authorized: {}",
                sanitize_uri_for_log(uri)
            )));
        }
    } else {
        trimmed
    };

    if std::path::Path::new(path_part)
        .components()
        .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        return Err(ResourceError::Denied(format!(
            "parent directory traversal (..) is not permitted: {}",
            sanitize_uri_for_log(uri)
        )));
    }

    Ok(path_part)
}

/// Returns `true` if `ip` belongs to a loopback, private, link-local, metadata,
/// CGNAT, multicast, unspecified, documentation, or reserved range.
pub fn is_blocked_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_blocked_ipv4(v4),
        IpAddr::V6(v6) => is_blocked_ipv6(v6),
    }
}

fn is_blocked_ipv4(ip: Ipv4Addr) -> bool {
    let octets = ip.octets();
    let [a, b, c, _d] = octets;
    ip.is_unspecified() // 0.0.0.0/8
        || a == 0
        || ip.is_loopback() // 127.0.0.0/8
        || ip.is_private() // 10/8, 172.16/12, 192.168/16
        || ip.is_link_local() // 169.254.0.0/16 (includes cloud metadata 169.254.169.254)
        || (a == 100 && (64..=127).contains(&b)) // 100.64.0.0/10 CGNAT
        || (a == 192 && b == 0 && c == 0) // 192.0.0.0/24 IETF protocol assignments
        || (a == 192 && b == 0 && c == 2) // 192.0.2.0/24 TEST-NET-1
        || (a == 198 && (b == 18 || b == 19)) // 198.18.0.0/15 benchmark
        || (a == 198 && b == 51 && c == 100) // 198.51.100.0/24 TEST-NET-2
        || (a == 203 && b == 0 && c == 113) // 203.0.113.0/24 TEST-NET-3
        || ip.is_multicast() // 224.0.0.0/4
        || a >= 240 // 240.0.0.0/4 reserved & 255.255.255.255 broadcast
        || ip.is_broadcast()
}

fn is_blocked_ipv6(ip: Ipv6Addr) -> bool {
    if ip.is_unspecified() || ip.is_loopback() || ip.is_multicast() {
        return true;
    }
    if let Some(v4) = ip.to_ipv4_mapped() {
        return is_blocked_ipv4(v4);
    }
    let segs = ip.segments();
    // Deprecated IPv4-compatible `::/96`
    if segs[0..6] == [0, 0, 0, 0, 0, 0] && (segs[6] != 0 || segs[7] > 1) {
        let v4 = Ipv4Addr::new(
            (segs[6] >> 8) as u8,
            (segs[6] & 0xff) as u8,
            (segs[7] >> 8) as u8,
            (segs[7] & 0xff) as u8,
        );
        return is_blocked_ipv4(v4);
    }
    // Unique local addresses fc00::/7
    if (segs[0] & 0xfe00) == 0xfc00 {
        return true;
    }
    // Link-local fe80::/10
    if (segs[0] & 0xffc0) == 0xfe80 {
        return true;
    }
    // Site-local deprecated fec0::/10
    if (segs[0] & 0xffc0) == 0xfec0 {
        return true;
    }
    // Documentation 2001:db8::/32
    if segs[0] == 0x2001 && segs[1] == 0x0db8 {
        return true;
    }
    // Teredo 2001::/32
    if segs[0] == 0x2001 && segs[1] == 0x0000 {
        return true;
    }
    // Discard-only 100::/64
    if segs[0] == 0x0100 && segs[1] == 0 && segs[2] == 0 && segs[3] == 0 {
        return true;
    }
    // NAT64 well-known prefix 64:ff9b::/96 and local-use 64:ff9b:1::/48
    if segs[0] == 0x0064 && segs[1] == 0xff9b {
        if segs[2] == 0x0001 {
            return true;
        }
        if segs[2..6] == [0, 0, 0, 0] {
            let v4 = Ipv4Addr::new(
                (segs[6] >> 8) as u8,
                (segs[6] & 0xff) as u8,
                (segs[7] >> 8) as u8,
                (segs[7] & 0xff) as u8,
            );
            return is_blocked_ipv4(v4);
        }
    }
    // 6to4 2002::/16 carrying embedded IPv4
    if segs[0] == 0x2002 {
        let v4 = Ipv4Addr::new(
            (segs[1] >> 8) as u8,
            (segs[1] & 0xff) as u8,
            (segs[2] >> 8) as u8,
            (segs[2] & 0xff) as u8,
        );
        if is_blocked_ipv4(v4) {
            return true;
        }
    }
    false
}

/// Detects obfuscated numeric IPv4 representations (single integer `2130706433`,
/// hex `0x7f000001`, octal `0177.0.0.1`, or short forms `127.1`).
fn is_obfuscated_ip_host(host: &str) -> bool {
    if host.is_empty() || host.parse::<Ipv4Addr>().is_ok() {
        return false;
    }
    if host.starts_with("0x") || host.starts_with("0X") {
        return true;
    }
    if host.bytes().all(|b| b.is_ascii_digit()) {
        return true;
    }
    let parts: Vec<&str> = host.split('.').collect();
    if (2..=4).contains(&parts.len())
        && parts.iter().all(|part| {
            !part.is_empty()
                && (part.starts_with("0x")
                    || part.starts_with("0X")
                    || part.bytes().all(|b| b.is_ascii_digit()))
        })
    {
        return true;
    }
    false
}

/// Validates an external URL against `policy` without performing network I/O.
pub fn validate_url(url: &str, policy: &UrlSecurityPolicy) -> Result<ValidatedUrl, ResourceError> {
    let trimmed = url.trim();
    if trimmed.is_empty()
        || trimmed
            .bytes()
            .any(|b| b == 0 || b < 0x20 || b == 0x7f || b == b'\\')
    {
        return Err(ResourceError::Denied(format!(
            "invalid characters in URL: {}",
            sanitize_uri_for_log(url)
        )));
    }

    let Some(colon) = trimmed.find("://") else {
        return Err(ResourceError::Denied(format!(
            "URL scheme not permitted: {}",
            sanitize_uri_for_log(url)
        )));
    };
    let scheme = trimmed[..colon].to_ascii_lowercase();
    let rest = &trimmed[colon + 3..];
    if rest.is_empty() {
        return Err(ResourceError::Denied(format!(
            "missing host in URL: {}",
            sanitize_uri_for_log(url)
        )));
    }

    let (authority, path_and_query) = match rest.find(['/', '?', '#']) {
        Some(idx) => (&rest[..idx], &rest[idx..]),
        None => (rest, "/"),
    };

    if authority.contains('@') {
        return Err(ResourceError::Denied(format!(
            "userinfo (@) in URL authority is forbidden: {}",
            sanitize_uri_for_log(url)
        )));
    }

    let (host, port) = parse_authority(authority, &scheme, url)?;

    let HttpPolicy {
        allowed_hosts,
        allow_http,
        block_private_ips,
        ..
    } = match policy {
        UrlSecurityPolicy::DenyAll => {
            return Err(ResourceError::Denied(format!(
                "external URL denied by policy: {}",
                sanitize_uri_for_log(url)
            )));
        }
        UrlSecurityPolicy::RestrictedHttp(http) => http,
    };

    match scheme.as_str() {
        "https" => {}
        "http" if *allow_http => {}
        _ => {
            return Err(ResourceError::Denied(format!(
                "URL scheme '{scheme}' is not authorized: {}",
                sanitize_uri_for_log(url)
            )));
        }
    }

    if is_obfuscated_ip_host(&host) {
        return Err(ResourceError::Denied(format!(
            "obfuscated IP host '{host}' is forbidden"
        )));
    }

    if let Ok(ip) = host.parse::<IpAddr>()
        && *block_private_ips
        && is_blocked_ip(ip)
    {
        return Err(ResourceError::Denied(format!(
            "SSRF blocked private/reserved IP host '{host}'"
        )));
    }

    let host_lower = host.to_ascii_lowercase();
    let allowed = allowed_hosts.iter().any(|pattern| {
        let p = pattern.to_ascii_lowercase();
        if let Some(suffix) = p.strip_prefix("*.") {
            host_lower == suffix || host_lower.ends_with(&format!(".{suffix}"))
        } else {
            host_lower == p
        }
    });
    if !allowed {
        return Err(ResourceError::Denied(format!(
            "host '{host_lower}' is not in URL allowlist"
        )));
    }

    Ok(ValidatedUrl {
        scheme,
        host: host_lower,
        port,
        path_and_query: path_and_query.to_string(),
    })
}

fn parse_authority(
    authority: &str,
    scheme: &str,
    full_url: &str,
) -> Result<(String, u16), ResourceError> {
    let safe_url = sanitize_uri_for_log(full_url);
    let default_port = if scheme == "https" { 443 } else { 80 };
    if let Some(after_open) = authority.strip_prefix('[') {
        let Some(close_idx) = after_open.find(']') else {
            return Err(ResourceError::Denied(format!(
                "malformed IPv6 host in URL: {safe_url}"
            )));
        };
        let ip_str = &after_open[..close_idx];
        let ip: Ipv6Addr = ip_str.parse().map_err(|_| {
            ResourceError::Denied(format!("invalid IPv6 literal in URL: {safe_url}"))
        })?;
        let remainder = &after_open[close_idx + 1..];
        let port = if remainder.is_empty() {
            default_port
        } else if let Some(port_str) = remainder.strip_prefix(':') {
            port_str
                .parse::<u16>()
                .map_err(|_| ResourceError::Denied(format!("invalid port in URL: {safe_url}")))?
        } else {
            return Err(ResourceError::Denied(format!(
                "invalid IPv6 authority suffix in URL: {safe_url}"
            )));
        };
        if port == 0 {
            return Err(ResourceError::Denied(format!(
                "port 0 is forbidden in URL: {safe_url}"
            )));
        }
        return Ok((ip.to_string(), port));
    }

    let (host, port) = match authority.rsplit_once(':') {
        Some((h, p)) => {
            let parsed_port = p
                .parse::<u16>()
                .map_err(|_| ResourceError::Denied(format!("invalid port in URL: {safe_url}")))?;
            (h, parsed_port)
        }
        None => (authority, default_port),
    };
    if port == 0 {
        return Err(ResourceError::Denied(format!(
            "port 0 is forbidden in URL: {safe_url}"
        )));
    }
    if host.is_empty()
        || !host
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-')
    {
        return Err(ResourceError::Denied(format!(
            "invalid host characters in URL: {safe_url}"
        )));
    }
    Ok((host.to_string(), port))
}

/// Resolves `host` via `dns_lookup` and verifies no blocked IP or DNS rebinding occurs.
pub fn resolve_and_pin_host<F>(
    host: &str,
    policy: &UrlSecurityPolicy,
    mut dns_lookup: F,
) -> Result<Vec<IpAddr>, ResourceError>
where
    F: FnMut(&str) -> Result<Vec<IpAddr>, ResourceError>,
{
    let http = match policy {
        UrlSecurityPolicy::DenyAll => {
            return Err(ResourceError::Denied(format!(
                "DNS resolution denied by policy for '{host}'"
            )));
        }
        UrlSecurityPolicy::RestrictedHttp(http) => http,
    };

    if let Ok(ip) = host.parse::<IpAddr>() {
        if http.block_private_ips && is_blocked_ip(ip) {
            return Err(ResourceError::Denied(format!("blocked IP literal '{ip}'")));
        }
        return Ok(vec![ip]);
    }

    let first = dns_lookup(host)?;
    if first.is_empty() {
        return Err(ResourceError::NotFound(format!(
            "DNS returned no addresses for '{host}'"
        )));
    }
    for ip in &first {
        if http.block_private_ips && is_blocked_ip(*ip) {
            return Err(ResourceError::Denied(format!(
                "DNS resolved '{host}' to blocked IP {ip}"
            )));
        }
    }

    if http.enforce_dns_pinning {
        let second = dns_lookup(host)?;
        if second.is_empty() {
            return Err(ResourceError::Denied(format!(
                "DNS rebinding detected for '{host}': empty pinned lookup"
            )));
        }
        for ip in &second {
            if http.block_private_ips && is_blocked_ip(*ip) {
                return Err(ResourceError::Denied(format!(
                    "DNS rebinding detected for '{host}': resolved to blocked IP {ip}"
                )));
            }
            if !first.contains(ip) {
                return Err(ResourceError::Denied(format!(
                    "DNS rebinding detected for '{host}': pinned IP set changed ({first:?} -> {second:?})"
                )));
            }
        }
    }

    Ok(first)
}

/// Validates an initial URL and every redirect hop against `policy` and `dns_lookup`.
pub fn validate_redirect_chain<F>(
    initial_url: &str,
    redirect_hops: &[&str],
    policy: &UrlSecurityPolicy,
    mut dns_lookup: F,
) -> Result<(ValidatedUrl, Vec<IpAddr>), ResourceError>
where
    F: FnMut(&str) -> Result<Vec<IpAddr>, ResourceError>,
{
    let http = match policy {
        UrlSecurityPolicy::DenyAll => {
            return Err(ResourceError::Denied(format!(
                "network access denied by policy: {}",
                sanitize_uri_for_log(initial_url)
            )));
        }
        UrlSecurityPolicy::RestrictedHttp(http) => http,
    };

    if redirect_hops.len() > http.max_redirects {
        return Err(ResourceError::Denied(format!(
            "redirect count ({}) exceeds max_redirects ({})",
            redirect_hops.len(),
            http.max_redirects
        )));
    }

    let mut current = validate_url(initial_url, policy)?;
    let mut pinned = resolve_and_pin_host(&current.host, policy, &mut dns_lookup)?;

    for hop in redirect_hops {
        let next = validate_url(hop, policy)?;
        if current.scheme == "https" && next.scheme != "https" {
            return Err(ResourceError::Denied(format!(
                "HTTPS-to-HTTP redirect downgrade forbidden: {}",
                sanitize_uri_for_log(hop)
            )));
        }
        pinned = resolve_and_pin_host(&next.host, policy, &mut dns_lookup)?;
        current = next;
    }

    Ok((current, pinned))
}

/// Sanitizes a resource URI for safe inclusion in default errors and logs by stripping
/// `data:` payloads, URL userinfo, query strings, fragments, secrets, and common PII.
pub fn sanitize_uri_for_log(uri: &str) -> String {
    let cleaned: String = uri
        .trim()
        .chars()
        .map(|ch| if ch.is_control() { ' ' } else { ch })
        .collect();
    if cleaned
        .as_bytes()
        .get(..5)
        .is_some_and(|p| p.eq_ignore_ascii_case(b"data:"))
    {
        let rest = &cleaned[5..];
        let end = rest.find([',', ';']).unwrap_or(rest.len());
        let mime_raw = rest[..end].trim();
        let mime = if mime_raw.is_empty() {
            "text/plain".to_string()
        } else {
            truncate_utf8(mime_raw, 40)
        };
        return format!("data:{mime};[REDACTED]");
    }
    let mut out = redact_url_userinfo(&cleaned);
    out = redact_url_query_and_fragment(&out, true);
    out = redact_secrets_and_pii(&out);
    truncate_utf8(&out, 200)
}

/// Sanitizes free-form error and operational log text to prevent leaking secrets,
/// credentials, `data:` payloads, URL queries, HTML/XML fragments, emails, CPFs,
/// SSNs, JWTs, or Luhn-valid payment card numbers (LGPD/GDPR privacy by design).
pub fn sanitize_for_log(raw: &str) -> String {
    let mut out: String = raw
        .chars()
        .map(|ch| if ch.is_control() { ' ' } else { ch })
        .collect();

    out = redact_html_or_xml(&out);
    if out == "[HTML/XML_CONTENT_REDACTED]" {
        return out;
    }

    out = redact_data_uris(&out);
    out = redact_url_userinfo(&out);
    out = redact_url_query_and_fragment(&out, false);
    out = redact_secrets_and_pii(&out);

    truncate_utf8(&out, 200)
}

fn truncate_utf8(s: &str, max_bytes: usize) -> String {
    if s.len() <= max_bytes {
        return s.to_string();
    }
    let mut end = max_bytes;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}...", &s[..end])
}

fn is_bare_tag_name(s: &str) -> bool {
    let bytes = s.as_bytes();
    !bytes.is_empty()
        && bytes.len() <= 20
        && bytes[0].is_ascii_alphabetic()
        && bytes[1..]
            .iter()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b':'))
}

fn redact_html_or_xml(s: &str) -> String {
    let trimmed = s.trim_start();
    if trimmed.starts_with('<') {
        if trimmed.starts_with("<!") || trimmed.starts_with("<?") || trimmed.starts_with("</") {
            return "[HTML/XML_CONTENT_REDACTED]".to_string();
        }
        match trimmed.find('>') {
            None => return "[HTML/XML_CONTENT_REDACTED]".to_string(),
            Some(gt) if !is_bare_tag_name(&trimmed[1..gt]) || s.contains("</") => {
                return "[HTML/XML_CONTENT_REDACTED]".to_string();
            }
            Some(_) => {}
        }
    }

    let bytes = s.as_bytes();
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'<'
            && i + 1 < bytes.len()
            && (bytes[i + 1].is_ascii_alphabetic() || matches!(bytes[i + 1], b'/' | b'!' | b'?'))
        {
            let Some(rel_gt) = s[i + 1..].find('>') else {
                out.push_str("[HTML/XML_CONTENT_REDACTED]");
                break;
            };
            let gt = i + 1 + rel_gt;
            let inner = &s[i + 1..gt];
            let tag_name = if inner
                .as_bytes()
                .first()
                .is_some_and(u8::is_ascii_alphabetic)
            {
                let name_len = inner
                    .bytes()
                    .take_while(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b':'))
                    .count();
                &inner[..name_len]
            } else {
                ""
            };
            if !tag_name.is_empty() {
                let needle = format!("</{tag_name}>");
                let after = &s[gt + 1..];
                if let Some(rel_close) = after
                    .to_ascii_lowercase()
                    .find(&needle.to_ascii_lowercase())
                {
                    out.push_str("[HTML/XML_CONTENT_REDACTED]");
                    i = gt + 1 + rel_close + needle.len();
                    continue;
                }
            }
            if is_bare_tag_name(inner) {
                out.push_str(&s[i..=gt]);
            } else {
                out.push_str("[HTML/XML_CONTENT_REDACTED]");
            }
            i = gt + 1;
            continue;
        }
        let ch = s[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn redact_data_uris(input: &str) -> String {
    let mut out = input.to_string();
    let mut search_from = 0usize;
    while search_from < out.len() {
        let lower = out[search_from..].to_ascii_lowercase();
        let Some(rel) = lower.find("data:") else {
            break;
        };
        let pos = search_from + rel;
        let is_boundary = pos == 0 || !out.as_bytes()[pos - 1].is_ascii_alphanumeric();
        if !is_boundary {
            search_from = pos + 5;
            continue;
        }
        let end = out[pos..]
            .find([' ', '"', '\'', ')'])
            .map_or(out.len(), |d| pos + d);
        let replacement = sanitize_uri_for_log(&out[pos..end]);
        out.replace_range(pos..end, &replacement);
        search_from = pos + replacement.len();
    }
    out
}

fn redact_url_userinfo(input: &str) -> String {
    let mut out = input.to_string();
    let mut search_from = 0usize;
    while let Some(rel) = out[search_from..].find("://") {
        let auth_start = search_from + rel + 3;
        let after = &out[auth_start..];
        let auth_end_rel = after
            .find(['/', '?', '#', ' ', '"', '\''])
            .unwrap_or(after.len());
        let auth = &after[..auth_end_rel];
        if let Some(at_rel) = auth.rfind('@') {
            let at_abs = auth_start + at_rel;
            let repl = "[REDACTED_AUTH]";
            out.replace_range(auth_start..at_abs, repl);
            search_from = auth_start + repl.len() + 1;
        } else {
            search_from = auth_start + auth_end_rel;
        }
    }
    out
}

fn redact_url_query_and_fragment(input: &str, strip_fragment: bool) -> String {
    let mut out = input.to_string();
    let mut search_from = 0usize;
    while let Some(rel_q) = out[search_from..].find('?') {
        let q = search_from + rel_q;
        let token_start = out[..q].rfind([' ', '"', '\'', '(']).map_or(0, |s| s + 1);
        let token_prefix = &out[token_start..q];
        if token_prefix.contains("://") || token_prefix.contains('/') {
            let suffix_end = out[q..]
                .find([' ', '"', '\'', ')'])
                .map_or(out.len(), |s| q + s);
            let repl = "?[REDACTED]";
            out.replace_range(q..suffix_end, repl);
            search_from = q + repl.len();
        } else {
            search_from = q + 1;
        }
    }
    if strip_fragment && let Some(hash_pos) = out.find('#') {
        let suffix_end = out[hash_pos..]
            .find([' ', '"', '\'', ')'])
            .map_or(out.len(), |s| hash_pos + s);
        out.replace_range(hash_pos..suffix_end, "#[REDACTED]");
    }
    out
}

fn redact_secrets_and_pii(input: &str) -> String {
    let mut out = input.to_string();
    let lower = out.to_ascii_lowercase();
    for marker in [
        "bearer ",
        "authorization:",
        "password=",
        "\"password\":",
        "secret=",
        "\"secret\":",
        "token=",
        "\"token\":",
        "api_key=",
        "cookie:",
        "sig=",
        "sas=",
        "canary-",
    ] {
        if let Some(pos) = lower.find(marker) {
            out.truncate(pos);
            out.push_str("[REDACTED]");
            break;
        }
    }

    out = redact_jwts(&out);
    out = redact_emails(&out);
    out = redact_cpf(&out);
    out = redact_ssn(&out);
    out = redact_cards(&out);
    out
}

fn redact_jwts(input: &str) -> String {
    let mut parts = Vec::new();
    for tok in input.split(' ') {
        let trimmed = tok.trim_matches(|c: char| matches!(c, '"' | '\'' | ',' | ';' | '(' | ')'));
        if is_jwt_like(trimmed) {
            parts.push(tok.replacen(trimmed, "[JWT_REDACTED]", 1));
        } else {
            parts.push(tok.to_string());
        }
    }
    parts.join(" ")
}

fn is_jwt_like(s: &str) -> bool {
    if !s.starts_with("eyJ") {
        return false;
    }
    let mut segs = s.split('.');
    let (Some(a), Some(b), Some(c), None) = (segs.next(), segs.next(), segs.next(), segs.next())
    else {
        return false;
    };
    let b64url = |x: &str| {
        x.len() >= 4
            && x.bytes()
                .all(|ch| ch.is_ascii_alphanumeric() || ch == b'-' || ch == b'_')
    };
    b64url(a) && b64url(b) && b64url(c)
}

fn redact_emails(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;
    while i < bytes.len() {
        let is_local =
            |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'%' | b'+' | b'-');
        let is_dom = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-');
        if is_local(bytes[i]) {
            let start = i;
            while i < bytes.len() && is_local(bytes[i]) {
                i += 1;
            }
            if i < bytes.len() && bytes[i] == b'@' && i > start {
                let dom_start = i + 1;
                let mut j = dom_start;
                while j < bytes.len() && is_dom(bytes[j]) {
                    j += 1;
                }
                let dom = &input[dom_start..j];
                if let Some(dot) = dom.rfind('.')
                    && dot > 0
                    && dom.len() - dot > 2
                    && dom[dot + 1..].bytes().all(|b| b.is_ascii_alphabetic())
                {
                    out.push_str("[EMAIL_REDACTED]");
                    i = j;
                    continue;
                }
            }
            out.push_str(&input[start..i]);
        } else {
            let ch = input[i..].chars().next().unwrap();
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    out
}

fn redact_cpf(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;
    while i < bytes.len() {
        if i + 14 <= bytes.len()
            && is_digits(&bytes[i..i + 3])
            && bytes[i + 3] == b'.'
            && is_digits(&bytes[i + 4..i + 7])
            && bytes[i + 7] == b'.'
            && is_digits(&bytes[i + 8..i + 11])
            && bytes[i + 11] == b'-'
            && is_digits(&bytes[i + 12..i + 14])
            && (i == 0 || !bytes[i - 1].is_ascii_digit())
            && (i + 14 == bytes.len() || !bytes[i + 14].is_ascii_digit())
        {
            out.push_str("[CPF_REDACTED]");
            i += 14;
        } else {
            let ch = input[i..].chars().next().unwrap();
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    out
}

fn redact_ssn(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;
    while i < bytes.len() {
        if i + 11 <= bytes.len()
            && is_digits(&bytes[i..i + 3])
            && bytes[i + 3] == b'-'
            && is_digits(&bytes[i + 4..i + 6])
            && bytes[i + 6] == b'-'
            && is_digits(&bytes[i + 7..i + 11])
            && (i == 0 || !bytes[i - 1].is_ascii_digit())
            && (i + 11 == bytes.len() || !bytes[i + 11].is_ascii_digit())
        {
            out.push_str("[SSN_REDACTED]");
            i += 11;
        } else {
            let ch = input[i..].chars().next().unwrap();
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    out
}

fn redact_cards(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i].is_ascii_digit() && (i == 0 || !bytes[i - 1].is_ascii_digit()) {
            let mut j = i;
            let mut digits = Vec::new();
            let mut last_digit_end = i;
            while j < bytes.len() {
                if bytes[j].is_ascii_digit() {
                    digits.push(bytes[j] - b'0');
                    j += 1;
                    last_digit_end = j;
                } else if matches!(bytes[j], b' ' | b'-')
                    && j + 1 < bytes.len()
                    && bytes[j + 1].is_ascii_digit()
                {
                    j += 1;
                } else {
                    break;
                }
            }
            if (13..=19).contains(&digits.len()) && luhn_valid(&digits) {
                out.push_str("[CARD_REDACTED]");
                i = last_digit_end;
                continue;
            }
            out.push_str(&input[i..last_digit_end]);
            i = last_digit_end;
        } else {
            let ch = input[i..].chars().next().unwrap();
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    out
}

fn is_digits(slice: &[u8]) -> bool {
    slice.iter().all(u8::is_ascii_digit)
}

fn luhn_valid(digits: &[u8]) -> bool {
    let mut sum = 0u32;
    let mut double = false;
    for &d in digits.iter().rev() {
        let mut val = u32::from(d);
        if double {
            val *= 2;
            if val > 9 {
                val -= 9;
            }
        }
        sum += val;
        double = !double;
    }
    sum.is_multiple_of(10)
}
