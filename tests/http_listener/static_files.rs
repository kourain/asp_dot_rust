use super::{body_of, header_of, raw_request, start, status_of};
use asp_dot_rust::configuration::{CorsConfiguration, StaticFileConfiguration};
use std::fs;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn static_files_serve_single_byte_ranges_and_forward_other_methods() {
    let root = std::env::temp_dir().join(format!("asp-static-{}", uuid::Uuid::now_v7()));
    fs::create_dir(&root).unwrap();
    fs::create_dir(root.join("assets")).unwrap();
    fs::write(root.join("sample.txt"), b"0123456789").unwrap();
    fs::write(root.join("empty.txt"), []).unwrap();
    let large = "0123456789".repeat(8000);
    fs::write(root.join("large.txt"), &large).unwrap();
    let port = 18726;
    start(
        port,
        |builder| {
            builder
                .configuration
                .insert(|cfg: &mut StaticFileConfiguration| cfg.static_files_directory = root.to_str().unwrap().to_owned());
            builder.configuration.insert(|cfg: &mut CorsConfiguration| {
                cfg.allow_origin("https://example.test");
            });
        },
        |app| {
            app.use_compression().use_static_files().use_cors();
        },
    )
    .await;

    for (range, expected, content_range) in [
        ("bytes=2-5", "2345", "bytes 2-5/10"),
        ("bytes=8-", "89", "bytes 8-9/10"),
        ("bytes=-3", "789", "bytes 7-9/10"),
        ("bytes=0-0", "0", "bytes 0-0/10"),
        ("bytes=9-100", "9", "bytes 9-9/10"),
        ("bytes=-100", "0123456789", "bytes 0-9/10"),
    ] {
        let response = raw_request(port, "GET", "/sample.txt", &format!("Range: {range}\r\n")).await;
        assert_eq!(status_of(&response), 206, "{range}");
        assert_eq!(body_of(&response), expected);
        assert_eq!(header_of(&response, "content-range").as_deref(), Some(content_range));
        assert_eq!(header_of(&response, "content-length"), Some(expected.len().to_string()));
        assert_eq!(header_of(&response, "accept-ranges").as_deref(), Some("bytes"));
    }
    for (path, range, size) in [("/sample.txt", "bytes=10-", 10), ("/sample.txt", "bytes=-0", 10), ("/empty.txt", "bytes=0-", 0)] {
        let response = raw_request(port, "GET", path, &format!("Range: {range}\r\n")).await;
        assert_eq!(status_of(&response), 416);
        assert_eq!(header_of(&response, "content-range"), Some(format!("bytes */{size}")));
        assert!(body_of(&response).is_empty());
    }
    for headers in [
        "",
        "Range: pages=1-2\r\n",
        "Range: bytes=1-2,4-5\r\n",
        "Range: bytes=invalid\r\n",
        "Range: bytes=1-2\r\nIf-Range: \"old\"\r\n",
    ] {
        let response = raw_request(port, "GET", "/sample.txt", headers).await;
        assert_eq!(status_of(&response), 200);
        assert_eq!(body_of(&response), "0123456789");
        assert!(header_of(&response, "content-range").is_none());
    }
    let response = raw_request(port, "GET", "/large.txt", "Range: bytes=7-70009\r\nAccept-Encoding: gzip\r\n").await;
    assert_eq!(status_of(&response), 206);
    assert_eq!(body_of(&response), &large[7..70010]);
    assert!(header_of(&response, "content-encoding").is_none());

    let full = raw_request(port, "GET", "/large.txt", "").await;
    assert_eq!(status_of(&full), 200);
    assert_eq!(body_of(&full), large);
    assert_eq!(header_of(&full, "content-length"), Some(large.len().to_string()));

    let head = raw_request(port, "HEAD", "/sample.txt", "Range: bytes=2-5\r\n").await;
    assert_eq!(status_of(&head), 200);
    assert_eq!(header_of(&head, "content-length").as_deref(), Some("10"));
    assert_eq!(header_of(&head, "content-type").as_deref(), Some("text/plain"));
    assert!(body_of(&head).is_empty());
    assert_eq!(status_of(&raw_request(port, "GET", "/assets", "").await), 404);
    assert_eq!(status_of(&raw_request(port, "POST", "/sample.txt", "").await), 404);
    let preflight = raw_request(port, "OPTIONS", "/sample.txt", "Origin: https://example.test\r\nAccess-Control-Request-Method: GET\r\n").await;
    assert_eq!(status_of(&preflight), 204);
    assert_eq!(header_of(&preflight, "access-control-allow-origin").as_deref(), Some("https://example.test"));
    let methods = header_of(&preflight, "access-control-allow-methods").unwrap();
    assert!(methods.split(", ").any(|method| method == "GET"), "{methods:?}");
    fs::remove_dir_all(root).unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn static_files_content_type_ignores_extension_case() {
    let root = std::env::temp_dir().join(format!("asp-static-type-{}", uuid::Uuid::now_v7()));
    fs::create_dir(&root).unwrap();
    let files = [
        ("LOGO.PNG", Some("image/png")),
        ("photo.Jpg", Some("image/jpeg")),
        ("app.mjs", Some("application/javascript")),
        ("icon.webp", Some("image/webp")),
        ("favicon.ico", Some("image/x-icon")),
        ("page.html", Some("text/html")),
        ("data.unknown", Some("application/octet-stream")),
        ("LICENSE", None),
    ];
    for (name, _) in files {
        fs::write(root.join(name), b"x").unwrap();
    }
    let port = 18733;
    start(
        port,
        |builder| {
            builder
                .configuration
                .insert(|cfg: &mut StaticFileConfiguration| cfg.static_files_directory = root.to_str().unwrap().to_owned());
        },
        |app| {
            app.use_static_files();
        },
    )
    .await;
    for (name, content_type) in files {
        let response = raw_request(port, "GET", &format!("/{name}"), "").await;
        assert_eq!(status_of(&response), 200, "{name}: {response}");
        assert_eq!(header_of(&response, "content-type").as_deref(), content_type, "{name}");
    }
    fs::remove_dir_all(root).unwrap();
}
