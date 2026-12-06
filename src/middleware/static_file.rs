use http::{Method, StatusCode};
use tokio::io::AsyncReadExt;

use crate::{Application, configuration::StaticFileConfiguration, dependency_injection::CfgOption, http_context::HttpHeaderExt, macros::middleware, middleware::MiddlewareNext};

pub struct StaticFileMiddleware {
    next: MiddlewareNext,
    static_dir_path: std::path::PathBuf,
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

    pub async fn invoke_async(&self, http_context: &mut crate::http_context::HttpContext) {
        let request_path = http_context.request.path().trim_start_matches('/');
        // Reject empty path and path traversal segments before joining.
        if (http_context.request.method == Method::GET || http_context.request.method == Method::HEAD)
            && !request_path.is_empty()
            && !request_path.split(['/', '\\']).any(|segment| segment == ".." || segment == ".")
            && let Ok(canonical) = self.static_dir_path.join(request_path).canonicalize()
            && let Ok(root) = self.static_dir_path.canonicalize()
            && let Ok(metadata) = tokio::fs::metadata(&canonical).await
            && canonical.starts_with(&root)
            && metadata.is_file()
        {
            if let Some(extension) = canonical.extension().and_then(|e| e.to_str()) {
                let content_type = match extension {
                    "html" => "text/html",
                    "css" => "text/css",
                    "js" => "application/javascript",
                    "png" => "image/png",
                    "jpg" | "jpeg" => "image/jpeg",
                    "gif" => "image/gif",
                    "json" => "application/json",
                    "mp3" => "audio/mpeg",
                    "mp4" => "video/mp4",
                    "opus" => "audio/opus",
                    "svg" => "image/svg+xml",
                    "txt" => "text/plain",
                    "wasm" => "application/wasm",
                    "woff" => "font/woff",
                    "woff2" => "font/woff2",
                    _ => "application/octet-stream",
                };
                http_context.response.headers.set_content_type(content_type);
            }
            http_context.response.status_code = StatusCode::OK;
            http_context.response.headers.set_content_length(metadata.len() as usize);
            match tokio::fs::File::open(&canonical).await {
                Ok(mut fopen) => {
                    if http_context.request.method == Method::GET {
                        let mut buf = Default::default();
                        _ = fopen.read_to_end(&mut buf).await;
                        http_context.response.body = buf;
                    }
                }
                Err(_) => {
                    http_context.response.status_code = StatusCode::INTERNAL_SERVER_ERROR;
                }
            }
            return;
        }
        self.next.next_async(http_context).await;
    }
}
impl Application {
    pub fn use_static_files(&mut self) -> &mut Self {
        self.use_middleware::<StaticFileMiddleware>();
        self
    }
}
