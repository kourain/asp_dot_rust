use http::{HeaderMap, HeaderName, HeaderValue, Method, StatusCode, header};
use std::{
    fs::Metadata,
    io,
    path::Path,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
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

/// The version of a file, which caches and interrupted downloads compare with their own.
struct FileVersion {
    etag: HeaderValue,
    /// In whole seconds, as in `Last-Modified`.
    modified: SystemTime,
}

impl FileVersion {
    /// `None` when the file system has no usable time for the file.
    fn of(metadata: &Metadata) -> Option<Self> {
        // The last second of the year 9999, which HTTP dates cannot exceed.
        const LAST_SECOND: u64 = 253_402_300_799;
        let age = metadata.modified().ok()?.duration_since(UNIX_EPOCH).ok().filter(|age| age.as_secs() <= LAST_SECOND)?;
        Some(Self {
            etag: HeaderValue::from_str(&format!("\"{:x}-{:x}\"", age.as_nanos(), metadata.len())).ok()?,
            modified: UNIX_EPOCH + Duration::from_secs(age.as_secs()),
        })
    }

    /// Tells if the entity tags in `name` include this version. A weak tag is only good enough to reuse a cached file.
    fn is_listed(&self, headers: &HeaderMap, name: HeaderName, allow_weak: bool) -> bool {
        headers.get_all(name).iter().filter_map(|tags| tags.to_str().ok()).flat_map(|tags| tags.split(',')).map(str::trim).any(|tag| {
            let tag = if allow_weak { tag.strip_prefix("W/").unwrap_or(tag) } else { tag };
            tag == "*" || tag.as_bytes() == self.etag.as_bytes()
        })
    }

    /// The status to answer with instead of the file, by the rules of RFC 9110, section 13.2.2.
    /// An entity tag decides before a date, which is less exact.
    fn precondition(&self, headers: &HeaderMap) -> Option<StatusCode> {
        let is_current = if headers.contains_key(header::IF_MATCH) {
            self.is_listed(headers, header::IF_MATCH, false)
        } else {
            http_date(headers, header::IF_UNMODIFIED_SINCE).is_none_or(|date| self.modified <= date)
        };
        if !is_current {
            return Some(StatusCode::PRECONDITION_FAILED);
        }
        let is_cached = if headers.contains_key(header::IF_NONE_MATCH) {
            self.is_listed(headers, header::IF_NONE_MATCH, true)
        } else {
            http_date(headers, header::IF_MODIFIED_SINCE).is_some_and(|date| self.modified <= date)
        };
        is_cached.then_some(StatusCode::NOT_MODIFIED)
    }

    /// Tells if a range can complete the part of the file that the client has.
    fn allows_range(&self, headers: &HeaderMap) -> bool {
        headers.get(header::IF_RANGE).is_some_and(|version| *version == self.etag) || http_date(headers, header::IF_RANGE) == Some(self.modified)
    }
}

fn http_date(headers: &HeaderMap, name: HeaderName) -> Option<SystemTime> {
    httpdate::parse_http_date(headers.get(name)?.to_str().ok()?).ok()
}

fn requested_range(headers: &HeaderMap, len: u64, version: Option<&FileVersion>) -> FileRange {
    let mut ranges = headers.get_all(header::RANGE).iter();
    let Some((unit, spec)) = ranges.next().and_then(|h| h.to_str().ok()).and_then(|s| s.trim().split_once('=')) else {
        return FileRange::Full;
    };
    let has_other_version = headers.contains_key(header::IF_RANGE) && !version.is_some_and(|version| version.allows_range(headers));
    // Multiple ranges fall back to a full GET.
    if has_other_version || ranges.next().is_some() || !unit.eq_ignore_ascii_case("bytes") || spec.contains(',') {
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

/// Describes the file in the headers. Returns `false` when a precondition of the request has already decided the response.
fn write_headers(path: &Path, version: Option<&FileVersion>, headers: &HeaderMap, response: &mut HttpResponse) -> bool {
    response.body.clear();
    if let Some(version) = version {
        match version.precondition(headers) {
            Some(StatusCode::PRECONDITION_FAILED) => {
                response.reset_error(StatusCode::PRECONDITION_FAILED);
                return false;
            }
            status => response.status_code = status.unwrap_or(StatusCode::OK),
        }
        response.headers.insert(header::ETAG, version.etag.clone());
        response.headers.insert_str(header::LAST_MODIFIED, httpdate::fmt_http_date(version.modified));
        if response.status_code == StatusCode::NOT_MODIFIED {
            return false;
        }
    }
    response.status_code = StatusCode::OK;
    response.headers.insert_str(header::ACCEPT_RANGES, "bytes");
    if let Some(extension) = path.extension().and_then(|extension| extension.to_str()) {
        response.headers.set_content_type(content_type_of(extension));
    }
    true
}

fn serve_head(path: &Path, metadata: &Metadata, headers: &HeaderMap, response: &mut HttpResponse) {
    if write_headers(path, FileVersion::of(metadata).as_ref(), headers, response) {
        response.headers.insert_val(header::CONTENT_LENGTH, metadata.len());
    }
}

async fn serve_get(path: &Path, headers: &HeaderMap, response: &mut HttpResponse) -> io::Result<()> {
    let mut file = File::open(path).await?;
    // The open file can be newer than the metadata that belong to its path.
    let metadata = file.metadata().await?;
    let version = FileVersion::of(&metadata);
    if !write_headers(path, version.as_ref(), headers, response) {
        return Ok(());
    }
    let file_len = metadata.len();
    match requested_range(headers, file_len, version.as_ref()) {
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
                let context: &mut crate::http_context::HttpContextValue = http_context;
                let response = &mut context.response;
                if context.request.method == Method::HEAD {
                    serve_head(&canonical, &metadata, &context.request.headers, response);
                } else if serve_get(&canonical, &context.request.headers, response).await.is_err() {
                    if response.has_started() {
                        response.abort();
                    } else {
                        response.reset_error(StatusCode::INTERNAL_SERVER_ERROR);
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
