use http::{header, HeaderMap, Method, StatusCode};
use std::{io, path::Path};
use tokio::fs::File;
use tokio::io::{AsyncReadExt, AsyncSeekExt};

use crate::{Application, AspResult, configuration::StaticFileConfiguration, dependency_injection::CfgOption, http_context::{HttpHeaderExt, HttpResponse}, macros::middleware, middleware::MiddlewareNext};

pub struct StaticFileMiddleware {
    next: MiddlewareNext,
    static_dir_path: std::path::PathBuf,
}

const FILE_CHUNK_SIZE: u64 = 64 * 1024;

enum FileRange {
    Full,
    Partial { start: u64, end: u64 },
    Unsatisfiable,
}

fn byte_offset(text: &str) -> Option<u64> {
    if text.is_empty() || !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    // Offsets beyond u64::MAX are beyond any file we can open.
    Some(text.parse().unwrap_or(u64::MAX))
}

fn requested_range(headers: &HeaderMap, len: u64) -> FileRange {
    let mut ranges = headers.get_all(header::RANGE).iter();
    let Some((unit, spec)) = ranges.next().and_then(|h| h.to_str().ok()).and_then(|s| s.trim().split_once('=')) else {
        return FileRange::Full;
    };
    // Static files have no validators for If-Range. Multiple ranges fall back to a full GET.
    if headers.contains_key(header::IF_RANGE) || ranges.next().is_some() || !unit.eq_ignore_ascii_case("bytes") || spec.contains(',') {
        return FileRange::Full;
    }
    let Some((first, last)) = spec.split_once('-') else {
        return FileRange::Full;
    };
    if first.is_empty() {
        return match byte_offset(last) {
            None => FileRange::Full,
            Some(0) => FileRange::Unsatisfiable,
            Some(_) if len == 0 => FileRange::Full,
            Some(count) => FileRange::Partial {
                start: len.saturating_sub(count),
                end: len - 1,
            },
        };
    }
    let Some(start) = byte_offset(first) else {
        return FileRange::Full;
    };
    let end = if last.is_empty() {
        u64::MAX
    } else {
        match byte_offset(last) {
            Some(end) if end >= start => end,
            _ => return FileRange::Full,
        }
    };
    if start >= len {
        return FileRange::Unsatisfiable;
    }
    FileRange::Partial { start, end: end.min(len - 1) }
}

/// Names that are not served: `.env`, `.git/config` and the like. `/.well-known/` is public by RFC 8615.
fn has_private_name(path: &Path) -> bool {
    path.strip_prefix(".well-known").unwrap_or(path).iter().any(|name| {
        let name = name.as_encoded_bytes();
        // Windows opens `a.txt` for `a.txt.` and `a.txt `, and one of its data streams for `a.txt:name`.
        name.starts_with(b".") || cfg!(windows) && (name.ends_with(b".") || name.ends_with(b" ") || name.contains(&b':'))
    })
}

/// Tells if Windows marks the file as hidden or as a system file.
#[cfg(windows)]
fn is_hidden(metadata: &std::fs::Metadata) -> bool {
    const HIDDEN: u32 = 0x2;
    const SYSTEM: u32 = 0x4;
    std::os::windows::fs::MetadataExt::file_attributes(metadata) & (HIDDEN | SYSTEM) != 0
}

#[cfg(not(windows))]
fn is_hidden(_: &std::fs::Metadata) -> bool {
    false
}

fn content_type_of(extension: &str) -> &'static str {
    match extension.to_ascii_lowercase().as_str() {
        "html" | "htm" => "text/html",
        "css" => "text/css",
        "csv" => "text/csv",
        "js" | "mjs" => "application/javascript",
        "json" | "map" => "application/json",
        "webmanifest" => "application/manifest+json",
        "xml" => "application/xml",
        "pdf" => "application/pdf",
        "zip" => "application/zip",
        "avif" => "image/avif",
        "gif" => "image/gif",
        "ico" => "image/x-icon",
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        "svg" => "image/svg+xml",
        "webp" => "image/webp",
        "mp3" => "audio/mpeg",
        "opus" => "audio/opus",
        "wav" => "audio/wav",
        "mp4" => "video/mp4",
        "webm" => "video/webm",
        "txt" => "text/plain",
        "wasm" => "application/wasm",
        "otf" => "font/otf",
        "ttf" => "font/ttf",
        "woff" => "font/woff",
        "woff2" => "font/woff2",
        _ => "application/octet-stream",
    }
}

async fn send_file(file: &mut File, response: &mut HttpResponse, length: u64) -> io::Result<()> {
    let mut reader = file.take(length);
    let mut buffer = vec![0; length.min(FILE_CHUNK_SIZE) as usize];
    response.headers.insert_val(header::CONTENT_LENGTH, length);
    while reader.limit() > 0 {
        let count = reader.read(&mut buffer).await?;
        if count == 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        response.write_async(&buffer[..count]).await?;
    }
    Ok(())
}

async fn serve_get(path: &Path, headers: &HeaderMap, response: &mut HttpResponse) -> io::Result<()> {
    let mut file = File::open(path).await?;
    let file_len = file.metadata().await?.len();
    match requested_range(headers, file_len) {
        // Keep small responses available to buffered middleware such as compression.
        FileRange::Full if file_len <= FILE_CHUNK_SIZE => {
            response.body.resize(file_len as usize, 0);
            file.read_exact(&mut response.body).await?;
            response.headers.set_content_length(response.body.len());
        }
        FileRange::Full => send_file(&mut file, response, file_len).await?,
        FileRange::Partial { start, end } => {
            file.seek(io::SeekFrom::Start(start)).await?;
            response.status_code = StatusCode::PARTIAL_CONTENT;
            response.headers.insert_val(header::CONTENT_RANGE, format!("bytes {start}-{end}/{file_len}"));
            send_file(&mut file, response, end - start + 1).await?;
        }
        FileRange::Unsatisfiable => {
            response.status_code = StatusCode::RANGE_NOT_SATISFIABLE;
            response.headers.insert_val(header::CONTENT_RANGE, format!("bytes */{file_len}"));
            response.headers.set_content_length(0);
        }
    }
    Ok(())
}

#[middleware]
impl StaticFileMiddleware {
    pub fn new(next: MiddlewareNext, config: CfgOption<StaticFileConfiguration>) -> Self {
        let config = config.unwrap_or_default();
        let static_dir_path = std::path::Path::new(&config.static_files_directory);
        if !static_dir_path.is_dir() {
            panic!(
                "Static files directory {} does not exist or is not a directory, static file middleware will not serve any files",
                static_dir_path.display()
            );
        }
        StaticFileMiddleware {
            next,
            static_dir_path: static_dir_path.to_path_buf(),
        }
    }

    pub async fn invoke_async(&self, http_context: &mut crate::http_context::HttpContext) -> AspResult {
        {
            let path = http_context.request.path();
            let request_path = path.trim_start_matches('/');
            // Reject empty path and path traversal segments before joining.
            if (http_context.request.method == Method::GET || http_context.request.method == Method::HEAD)
                && !request_path.is_empty()
                && !request_path.split(['/', '\\']).any(|segment| segment == ".." || segment == ".")
                && Path::new(request_path).components().all(|part| matches!(part, std::path::Component::Normal(_)))
                && !has_private_name(Path::new(request_path))
                && let Ok(canonical) = self.static_dir_path.join(request_path).canonicalize()
                && let Ok(root) = self.static_dir_path.canonicalize()
                && let Ok(metadata) = tokio::fs::metadata(&canonical).await
                && let Ok(file_path) = canonical.strip_prefix(&root)
                // Windows also finds `.env` by its short name `ENV~1`.
                && !(cfg!(windows) && request_path.contains('~') && has_private_name(file_path))
                && metadata.is_file()
                && !is_hidden(&metadata)
            {
                if let Some(extension) = canonical.extension().and_then(|e| e.to_str()) {
                    http_context.response.headers.set_content_type(content_type_of(extension));
                }
                let context: &mut crate::http_context::HttpContextValue = http_context;
                let response = &mut context.response;
                response.body.clear();
                response.status_code = StatusCode::OK;
                response.headers.insert_str(header::ACCEPT_RANGES, "bytes");
                if context.request.method == Method::HEAD {
                    response.headers.insert_val(header::CONTENT_LENGTH, metadata.len());
                } else if serve_get(&canonical, &context.request.headers, response).await.is_err() {
                    if response.has_started() {
                        response.abort();
                    } else {
                        response.body.clear();
                        response.headers.remove(header::CONTENT_RANGE);
                        response.headers.set_content_length(0);
                        response.status_code = StatusCode::INTERNAL_SERVER_ERROR;
                    }
                }
                return Ok(());
            }
        }
        self.next.next_async(http_context).await
    }
}
impl Application {
    pub fn use_static_files(&mut self) -> &mut Self {
        self.use_middleware::<StaticFileMiddleware>();
        self
    }
}
