use super::{body_of, header_of, ports::free_port, raw_request, start, status_of};
use asp_dot_rust::configuration::StaticFileConfiguration;
use std::fs;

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
