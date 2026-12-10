use std::collections::BTreeMap;
use std::fs;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use render_core::security::{
    HttpPolicy, UrlSecurityPolicy, is_blocked_ip, resolve_and_pin_host, validate_file_uri_input,
    validate_redirect_chain, validate_url,
};
use render_core::{
    AuthorizedFileResolver, CompatibilityMode, DenyAllResolver, Engine, ErrorCode, MemoryResolver,
    RenderInput, RenderOptions, ResourceError, ResourceResolver,
};

fn temp_dir(name: &str) -> PathBuf {
    let mut dir = std::env::temp_dir();
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    dir.push(format!(
        "pdf_render_m6_{name}_{}_{nanos}",
        std::process::id()
    ));
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn file_resolver_blocks_traversal_encoded_schemes_and_remote_authority() {
    let dir = temp_dir("file_sec");
    let allowed = dir.join("allowed.txt");
    fs::write(&allowed, b"ok").unwrap();
    let resolver = AuthorizedFileResolver::with_directory(dir.clone());

    assert_eq!(resolver.resolve("allowed.txt", 1024).unwrap(), b"ok");

    let bad_uris = [
        "../secret.txt",
        "sub/../../secret.txt",
        "..\\secret.txt",
        "%2e%2e/secret.txt",
        "%2E%2E%2fsecret.txt",
        "allowed.txt%00.png",
        "file://attacker.local/etc/passwd",
        "file:///etc/passwd",
        "//attacker.local/evil.png",
        "http://127.0.0.1/evil.png",
        "https://example.com/evil.png",
        "ftp://example.com/evil.png",
        "javascript:alert(1)",
        "vbscript:msgbox(1)",
        "gopher://127.0.0.1:6379/_INFO",
        "dict://127.0.0.1:11211/stats",
        "ldap://127.0.0.1/dc=example",
        "data:image/png;base64,AAAA",
    ];
    for uri in bad_uris {
        let err = resolver.resolve(uri, 1024).unwrap_err();
        assert!(
            matches!(err, ResourceError::Denied(_)),
            "expected Denied for {uri}, got {err:?}"
        );
    }

    // Directory itself is not a regular file.
    let sub = dir.join("subdir");
    fs::create_dir_all(&sub).unwrap();
    assert!(matches!(
        resolver.resolve("subdir", 1024),
        Err(ResourceError::Denied(_))
    ));

    let _ = fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn file_resolver_blocks_escaping_symlinks() {
    let dir = temp_dir("symlink_sec");
    let outside = temp_dir("symlink_outside");
    let secret = outside.join("secret.png");
    fs::write(&secret, b"secret-bytes").unwrap();

    let link = dir.join("escape.png");
    std::os::unix::fs::symlink(&secret, &link).unwrap();

    let resolver = AuthorizedFileResolver::with_directory(dir.clone());
    let err = resolver.resolve("escape.png", 1024).unwrap_err();
    assert!(
        matches!(err, ResourceError::Denied(_)),
        "expected Denied for escaping symlink, got {err:?}"
    );

    // Explicitly validate validate_file_uri_input helper on file:///
    assert!(validate_file_uri_input("file:///tmp/x").is_ok());
    assert!(validate_file_uri_input("file://host/tmp/x").is_err());

    let _ = fs::remove_dir_all(&dir);
    let _ = fs::remove_dir_all(&outside);
}

#[test]
fn ssrf_ip_classification_and_obfuscated_hosts_blocked() {
    let blocked_ips = [
        IpAddr::V4(Ipv4Addr::new(127, 0, 0, 1)),
        IpAddr::V4(Ipv4Addr::new(10, 0, 0, 1)),
        IpAddr::V4(Ipv4Addr::new(172, 16, 5, 4)),
        IpAddr::V4(Ipv4Addr::new(192, 168, 1, 10)),
        IpAddr::V4(Ipv4Addr::new(169, 254, 169, 254)),
        IpAddr::V4(Ipv4Addr::new(100, 64, 0, 1)),
        IpAddr::V4(Ipv4Addr::new(0, 0, 0, 0)),
        IpAddr::V4(Ipv4Addr::new(224, 0, 0, 1)),
        IpAddr::V4(Ipv4Addr::new(255, 255, 255, 255)),
        IpAddr::V6(Ipv6Addr::LOCALHOST),
        IpAddr::V6(Ipv6Addr::UNSPECIFIED),
        IpAddr::V6("fe80::1".parse().unwrap()),
        IpAddr::V6("fc00::1".parse().unwrap()),
        IpAddr::V6("::ffff:127.0.0.1".parse().unwrap()),
        IpAddr::V6("::ffff:169.254.169.254".parse().unwrap()),
        IpAddr::V6("2002:7f00:0001::1".parse().unwrap()),
        IpAddr::V6("64:ff9b::169.254.169.254".parse().unwrap()),
        IpAddr::V6("64:ff9b:1::1".parse().unwrap()),
        IpAddr::V6("2001::1".parse().unwrap()),
        IpAddr::V6("100::1".parse().unwrap()),
    ];
    for ip in blocked_ips {
        assert!(is_blocked_ip(ip), "expected blocked IP: {ip}");
    }
    assert!(!is_blocked_ip(IpAddr::V4(Ipv4Addr::new(93, 184, 216, 34))));
    assert!(!is_blocked_ip(
        "2606:2800:220:1:248:1893:25c8:1946".parse().unwrap()
    ));

    // Default policy denies everything.
    assert!(
        validate_url(
            "https://assets.example.com/a.png",
            &UrlSecurityPolicy::DenyAll
        )
        .is_err()
    );

    let policy = UrlSecurityPolicy::RestrictedHttp(HttpPolicy {
        allowed_hosts: vec![
            "assets.example.com".to_string(),
            "127.0.0.1".to_string(),
            "::1".to_string(),
            "2130706433".to_string(),
        ],
        allow_http: false,
        max_redirects: 2,
        block_private_ips: true,
        enforce_dns_pinning: true,
    });

    let ipv6 = UrlSecurityPolicy::RestrictedHttp(HttpPolicy {
        allowed_hosts: vec!["2606:2800:220:1:248:1893:25c8:1946".to_string()],
        ..HttpPolicy::default()
    });
    assert!(validate_url("https://[2606:2800:220:1:248:1893:25c8:1946]:0/", &ipv6).is_err());
    assert!(validate_url("https://[2606:2800:220:1:248:1893:25c8:1946]:443/", &ipv6).is_ok());
    assert!(validate_url("https://assets.example.com/logo.png", &policy).is_ok());
    assert!(validate_url("http://assets.example.com/logo.png", &policy).is_err());
    assert!(validate_url("https://127.0.0.1/secret", &policy).is_err());
    assert!(validate_url("https://[::1]/secret", &policy).is_err());
    assert!(validate_url("https://2130706433/secret", &policy).is_err());
    assert!(validate_url("https://0x7f000001/secret", &policy).is_err());
    assert!(validate_url("https://0177.0.0.1/secret", &policy).is_err());
    assert!(validate_url("https://127.1/secret", &policy).is_err());
    assert!(validate_url("https://assets.example.com@127.0.0.1/secret", &policy).is_err());
}

#[test]
fn redirect_chain_and_dns_rebinding_protection() {
    let policy = UrlSecurityPolicy::RestrictedHttp(HttpPolicy {
        allowed_hosts: vec!["cdn.example.com".to_string(), "img.example.com".to_string()],
        allow_http: true,
        max_redirects: 2,
        block_private_ips: true,
        enforce_dns_pinning: true,
    });

    let public_ip = IpAddr::V4(Ipv4Addr::new(93, 184, 216, 34));
    let private_ip = IpAddr::V4(Ipv4Addr::new(169, 254, 169, 254));

    // Valid 1-hop HTTPS redirect with stable DNS pinning.
    let (final_url, pinned) = validate_redirect_chain(
        "https://cdn.example.com/a.png",
        &["https://img.example.com/b.png"],
        &policy,
        |_| Ok(vec![public_ip]),
    )
    .unwrap();
    assert_eq!(final_url.host, "img.example.com");
    assert_eq!(pinned, vec![public_ip]);

    // HTTPS -> HTTP downgrade rejected.
    assert!(
        validate_redirect_chain(
            "https://cdn.example.com/a.png",
            &["http://img.example.com/b.png"],
            &policy,
            |_| Ok(vec![public_ip]),
        )
        .is_err()
    );

    // Too many redirects rejected.
    assert!(
        validate_redirect_chain(
            "https://cdn.example.com/a.png",
            &[
                "https://img.example.com/1.png",
                "https://img.example.com/2.png",
                "https://img.example.com/3.png",
            ],
            &policy,
            |_| Ok(vec![public_ip]),
        )
        .is_err()
    );

    // DNS rebinding: first resolution returns public IP, second returns metadata IP!
    let calls = AtomicUsize::new(0);
    let rebind_err = resolve_and_pin_host("cdn.example.com", &policy, |_| {
        let n = calls.fetch_add(1, Ordering::SeqCst);
        if n == 0 {
            Ok(vec![public_ip])
        } else {
            Ok(vec![private_ip])
        }
    })
    .unwrap_err();
    assert!(matches!(rebind_err, ResourceError::Denied(_)));
}

#[test]
fn engine_denies_malicious_external_refs_and_isolates_tenant_caches() {
    let engine = Engine::default();

    // External image URL denied in strict mode.
    let html = r#"<!doctype html><html><body><img src="http://169.254.169.254/latest/meta-data/"/></body></html>"#;
    let err = engine
        .render(&RenderInput::from_bytes(html), &RenderOptions::default())
        .unwrap_err();
    assert!(matches!(
        err.code,
        ErrorCode::ResourceDenied | ErrorCode::IoError
    ));

    // Malicious <script> and <iframe> do not execute or fetch external resources.
    let script_html = r#"<!doctype html><html><body><script src="http://127.0.0.1:9999/evil.js">evil()</script><p>Safe</p></body></html>"#;
    let best_effort = RenderOptions {
        mode: CompatibilityMode::BestEffort,
        resolver: Arc::new(DenyAllResolver),
        ..RenderOptions::default()
    };
    let out = engine
        .render(&RenderInput::from_bytes(script_html), &best_effort)
        .unwrap();
    assert!(out.pdf.as_bytes().starts_with(b"%PDF-"));

    // Tenant cache isolation: rendering with tenant_id does not pollute shared Engine cache.
    let png_1x1: Vec<u8> = vec![
        0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44,
        0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F,
        0x15, 0xC4, 0x89, 0x00, 0x00, 0x00, 0x0A, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0x00,
        0x01, 0x00, 0x00, 0x05, 0x00, 0x01, 0x0D, 0x0A, 0x2D, 0xB4, 0x00, 0x00, 0x00, 0x00, 0x49,
        0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
    ];
    let mut entries = BTreeMap::new();
    entries.insert("pixel.png".to_string(), png_1x1);
    let resolver = Arc::new(MemoryResolver::new(entries));
    let img_html =
        r#"<!doctype html><html><body><img src="pixel.png" width="10" height="10"/></body></html>"#;

    let isolated_opts = RenderOptions {
        resolver,
        tenant_id: Some("tenant-alpha".to_string()),
        ..RenderOptions::default()
    };
    engine
        .render(&RenderInput::from_bytes(img_html), &isolated_opts)
        .unwrap();
    assert_eq!(engine.asset_cache().len_images(), 0);
    engine
        .inspect_layout(&RenderInput::from_bytes(img_html), &isolated_opts)
        .unwrap();
    assert_eq!(engine.asset_cache().len_images(), 0);
}
