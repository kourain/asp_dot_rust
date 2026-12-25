use super::{body_of, header_of, ports::free_port, raw_request, start, status_of};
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

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn static_files_skip_private_names() {
    let root = std::env::temp_dir().join(format!("asp-static-private-{}", uuid::Uuid::now_v7()));
    for folder in [".git", ".well-known/.git", "docs/.well-known"] {
        fs::create_dir_all(root.join(folder)).unwrap();
    }
    for file in ["page.txt", "a..b.txt", ".well-known/security.txt", ".env", ".git/config", ".well-known/.git/config", "docs/.well-known/x.txt", "docs/.htpasswd"] {
        fs::write(root.join(file), b"content").unwrap();
    }
    let port = free_port();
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

    let mut expected = vec![
        ("/page.txt", 200),
        ("/a..b.txt", 200),
        ("/.well-known/security.txt", 200),
        ("/.env", 404),
        ("/%2Eenv", 404),
        ("/.git/config", 404),
        ("/page.txt/../.env", 404),
        ("/.well-known/.git/config", 404),
        ("/docs/.well-known/x.txt", 404),
        ("/docs/.htpasswd", 404),
    ];
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        for (name, attribute) in [("hidden.txt", 0x2), ("system.txt", 0x4)] {
            fs::OpenOptions::new().write(true).create_new(true).attributes(attribute).open(root.join(name)).unwrap();
        }
        fs::write(root.join("page.txt:note"), b"stream").unwrap();
        expected.extend([
            ("/hidden.txt", 404),
            ("/system.txt", 404),
            ("/page.txt:note", 404),
            ("/page.txt::$DATA", 404),
            ("/page.txt%3A%3A$DATA", 404),
            ("/page.txt.", 404),
            ("/page.txt%20", 404),
            ("/docs%5C.htpasswd", 404),
        ]);
        // Volumes without short names do not have this one.
        if root.join("ENV~1").exists() {
            expected.push(("/ENV~1", 404));
        }
    }
    #[cfg(unix)]
    {
        // The way Kubernetes mounts a ConfigMap: the published name links into a dot folder.
        fs::create_dir(root.join("..data")).unwrap();
        fs::write(root.join("..data/config.json"), b"{}").unwrap();
        std::os::unix::fs::symlink("..data/config.json", root.join("config.json")).unwrap();
        expected.extend([("/config.json", 200), ("/..data/config.json", 404)]);
    }
    for (path, status) in expected {
        let response = raw_request(port, "GET", path, "").await;
        assert_eq!(status_of(&response), status, "{path}: {response}");
    }
    fs::remove_dir_all(root).unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn static_files_are_sent_again_only_when_they_have_changed() {
    let root = std::env::temp_dir().join(format!("asp-static-version-{}", uuid::Uuid::now_v7()));
    fs::create_dir(&root).unwrap();
    let path = root.join("page.txt");
    let write = |content: &str, seconds: u64| {
        fs::write(&path, content).unwrap();
        let time = std::time::UNIX_EPOCH + std::time::Duration::new(seconds, 500_000_000);
        fs::File::options().write(true).open(&path).unwrap().set_modified(time).unwrap();
    };
    // Sun, 06 Nov 1994 08:49:37 GMT
    write("0123456789", 784_111_777);
    let port = free_port();
    start(
        port,
        |builder| _ = builder.configuration.insert(|cfg: &mut StaticFileConfiguration| cfg.static_files_directory = root.to_str().unwrap().to_owned()),
        |app| _ = app.use_static_files(),
    )
    .await;

    let first = raw_request(port, "GET", "/page.txt", "").await;
    let etag = header_of(&first, "etag").unwrap();
    assert!(etag.starts_with('"') && etag.ends_with('"'), "{etag}");
    assert_eq!(header_of(&first, "last-modified").as_deref(), Some("Sun, 06 Nov 1994 08:49:37 GMT"));
    let head = raw_request(port, "HEAD", "/page.txt", "").await;
    assert_eq!(header_of(&head, "etag").as_ref(), Some(&etag));

    let (same, before, after) = ("Sun, 06 Nov 1994 08:49:37 GMT", "Sun, 06 Nov 1994 08:49:36 GMT", "Mon, 07 Nov 1994 08:49:37 GMT");
    let range = "Range: bytes=2-5\r\n";
    for (headers, status) in [
        (format!("If-None-Match: {etag}\r\n"), 304),
        (format!("If-None-Match: \"old\", W/{etag}\r\n"), 304),
        ("If-None-Match: *\r\n".to_owned(), 304),
        ("If-None-Match: \"old\"\r\n".to_owned(), 200),
        (format!("If-Modified-Since: {same}\r\n"), 304),
        (format!("If-Modified-Since: {after}\r\n"), 304),
        (format!("If-Modified-Since: {before}\r\n"), 200),
        ("If-Modified-Since: yesterday\r\n".to_owned(), 200),
        // The tag is more exact than the date.
        (format!("If-None-Match: \"old\"\r\nIf-Modified-Since: {same}\r\n"), 200),
        (format!("If-None-Match: {etag}\r\n{range}"), 304),
        (format!("If-Match: {etag}\r\n"), 200),
        (format!("If-Match: W/{etag}\r\n"), 412),
        ("If-Match: \"old\"\r\n".to_owned(), 412),
        (format!("If-Unmodified-Since: {same}\r\n"), 200),
        (format!("If-Unmodified-Since: {before}\r\n"), 412),
        (format!("{range}If-Range: {etag}\r\n"), 206),
        (format!("{range}If-Range: {same}\r\n"), 206),
        (format!("{range}If-Range: W/{etag}\r\n"), 200),
        (format!("{range}If-Range: {after}\r\n"), 200),
        (format!("{range}If-Range: \"old\"\r\n"), 200),
    ] {
        for method in ["GET", "HEAD"] {
            // HEAD ignores ranges.
            let status = if method == "HEAD" && status == 206 { 200 } else { status };
            let response = raw_request(port, method, "/page.txt", &headers).await;
            assert_eq!(status_of(&response), status, "{method} {headers}: {response}");
            if status == 304 {
                assert_eq!(header_of(&response, "etag").as_ref(), Some(&etag), "{response}");
                for name in ["content-length", "content-type", "accept-ranges"] {
                    assert_eq!(header_of(&response, name), None, "{response}");
                }
            }
            let body = match (method, status) {
                ("GET", 200) => "0123456789",
                ("GET", 206) => "2345",
                ("GET", 412) => "Precondition Failed",
                _ => "",
            };
            assert_eq!(body_of(&response), body, "{method} {headers}");
        }
    }

    // A change within the same second and with the same length still changes the tag.
    write("9876543210", 784_111_777);
    fs::File::options().write(true).open(&path).unwrap().set_modified(std::time::UNIX_EPOCH + std::time::Duration::new(784_111_777, 600_000_000)).unwrap();
    let changed = raw_request(port, "GET", "/page.txt", &format!("If-None-Match: {etag}\r\n")).await;
    assert_eq!((status_of(&changed), body_of(&changed)), (200, "9876543210"));
    fs::remove_dir_all(root).unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_compressed_static_file_is_not_sent_again() {
    let root = std::env::temp_dir().join(format!("asp-static-compressed-{}", uuid::Uuid::now_v7()));
    fs::create_dir(&root).unwrap();
    fs::write(root.join("page.txt"), "text ".repeat(100)).unwrap();
    let port = free_port();
    start(
        port,
        |builder| _ = builder.configuration.insert(|cfg: &mut StaticFileConfiguration| cfg.static_files_directory = root.to_str().unwrap().to_owned()),
        |app| _ = app.use_compression().use_static_files(),
    )
    .await;
    let head = |response: Vec<u8>| String::from_utf8_lossy(&response).into_owned();
    let request = async |headers: &str| {
        let mut socket = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        let request = format!("GET /page.txt HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\nAccept-Encoding: gzip\r\n{headers}\r\n");
        tokio::io::AsyncWriteExt::write_all(&mut socket, request.as_bytes()).await.unwrap();
        let mut response = Vec::new();
        tokio::io::AsyncReadExt::read_to_end(&mut socket, &mut response).await.unwrap();
        head(response)
    };
    let first = request("").await;
    assert_eq!(header_of(&first, "content-encoding").as_deref(), Some("gzip"));
    let etag = header_of(&first, "etag").unwrap();
    assert!(etag.starts_with("W/\""), "{etag}");
    assert_eq!(status_of(&request(&format!("If-None-Match: {etag}\r\n")).await), 304);
    fs::remove_dir_all(root).unwrap();
}
