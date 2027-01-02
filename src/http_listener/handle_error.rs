#[cfg(panic = "abort")]
use crate::http_context::HttpHeaderExt;
use crate::{
    http_context::{HttpContext, HttpResponse, ResponseHead},
    logging::LOGGER,
    middleware::MiddlewareNext,
};
#[cfg(panic = "unwind")]
use futures_util::FutureExt;
use http::header;
#[cfg(panic = "unwind")]
use http::StatusCode;
use std::backtrace::{Backtrace, BacktraceStatus};
#[cfg(panic = "unwind")]
use std::{
    any::Any,
    cell::Cell,
    panic::{self, AssertUnwindSafe, Location},
    sync::{Arc, Once},
};
use tokio::sync::oneshot;
#[cfg(panic = "unwind")]
use ulid::Ulid;

#[cfg(panic = "unwind")]
pub(super) struct HandleError {
    connection_id: Arc<Ulid>,
    request_id: Ulid,
    /// The report built by the panic hook, read after the panic is caught.
    report: Cell<Option<String>>,
}

#[cfg(panic = "abort")]
pub(super) struct HandleError;

impl HandleError {
    pub(super) async fn run(
        middleware: MiddlewareNext,
        http_context: HttpContext,
        head_rx: oneshot::Receiver<ResponseHead>,
        request: std::sync::Arc<super::hyper::RequestGuard>,
    ) -> std::io::Result<ResponseHead> {
        // Finish synchronous requests inline. Once the pipeline yields it must
        // survive Hyper dropping the service future, even before the first write.
        let mut pipeline = Box::pin(Self::run_pipeline(middleware, http_context, request));
        let response = match futures::poll!(&mut pipeline) {
            std::task::Poll::Ready(result) => {
                result?;
                head_rx.await
            }
            std::task::Poll::Pending => {
                let mut task = tokio::spawn(pipeline);
                let mut head_rx = head_rx;
                tokio::select! {
                    head = &mut head_rx => {
                        if head.is_err() {
                            task.await.map_err(std::io::Error::other)??;
                        }
                        head
                    }
                    result = &mut task => {
                        result.map_err(std::io::Error::other)??;
                        head_rx.await
                    }
                }
            }
        };
        Ok(response.unwrap_or_else(|_| {
            LOGGER::error("Pipeline ended without a response");
            HttpResponse::internal_server_error()
        }))
    }

    async fn run_pipeline(middleware: MiddlewareNext, mut http_context: HttpContext, request: std::sync::Arc<super::hyper::RequestGuard>) -> std::io::Result<()> {
        let start = std::time::Instant::now();
        let token = http_context.response.abort_token.clone();
        let pipeline = async {
            #[cfg(panic = "unwind")]
            let result = {
                let request = Self {
                    connection_id: http_context.request.connection_id.clone(),
                    request_id: *http_context.request.request_id,
                    report: Cell::new(None),
                };
                REQUEST_PANIC
                    .scope(request, async {
                        let payload = match AssertUnwindSafe(async { middleware.next_async(&mut http_context).await }).catch_unwind().await {
                            Ok(result) => return result,
                            Err(payload) => payload,
                        };
                        let report = REQUEST_PANIC.with(|request| {
                            request
                                .report
                                .take()
                                .unwrap_or_else(|| Self::format_message(&request.connection_id, &request.request_id, payload.as_ref(), None))
                        });
                        LOGGER::error(report);
                        if http_context.response.has_started() {
                            http_context.abort();
                        } else {
                            http_context.response.reset_error(StatusCode::INTERNAL_SERVER_ERROR);
                        }
                        Ok(())
                    })
                    .await
            };
            #[cfg(panic = "abort")]
            let result = {
                // Set the build strategy before middleware can send the response headers.
                http_context.response.headers.insert_str("X-AspRs-Panic", "abort");
                middleware.next_async(&mut http_context).await
            };
            // The handler may have cancelled and returned within a single poll.
            if token.is_cancelled() || request.is_aborted() {
                return;
            }
            #[cfg(feature = "controller")]
            let result = match result {
                Err(mut error) if !http_context.response.has_started() && error.action_result().is_some() => {
                    let action_result = error.take_action_result().expect("checked above");
                    let context: &mut crate::http_context::HttpContextValue = &mut http_context;
                    context.response.reset_error(action_result.status_code());
                    context.response.headers.remove(header::CONTENT_TYPE);
                    crate::controller::write_result(&context.request.headers, &mut context.response, action_result).await;
                    Ok(())
                }
                result => result,
            };
            if let Err(error) = result {
                // An error that carries its response was answered on purpose, unless the response has started.
                let handled = error.response().is_some() && !http_context.response.has_started();
                if !handled {
                    let message = format!("Request {}:{}, Unhandled request error: {error}", http_context.request.connection_id, *http_context.request.request_id);
                    LOGGER::error(Self::format_report(message, error.backtrace()));
                }
                if http_context.response.has_started() {
                    http_context.abort();
                } else {
                    let response = &mut http_context.response;
                    let error_response = error.into_response().unwrap_or_default();
                    response.reset_error(error_response.status_code);
                    response.headers.remove(header::CONTENT_TYPE);
                    response.headers.extend(error_response.headers);
                    response.body = error_response.body;
                    for name in [header::CONTENT_LENGTH, header::TRANSFER_ENCODING, header::TRAILER] {
                        response.headers.remove(name);
                    }
                }
            }

            if http_context.request.body.read_timed_out() {
                if http_context.response.has_started() {
                    http_context.abort();
                } else {
                    http_context.response.reset_error(http::StatusCode::REQUEST_TIMEOUT);
                    if http_context.request.http_version <= http::Version::HTTP_11 {
                        http_context.response.headers.insert(http::header::CONNECTION, http::HeaderValue::from_static("close"));
                    }
                }
            }

            LOGGER::info(format!(
                "{} {} {:?} {} {} in {:.3} ms",
                http_context.request.client_socket_addr,
                http_context.request.method,
                http_context.request.http_version,
                http_context.response.final_status(),
                http_context.request.uri,
                start.elapsed().as_secs_f64() * 1000.0
            ));
            if let Err(error) = http_context.response.complete_async().await {
                LOGGER::error(format!("Response not fully written: {error}"));
            }
        };

        tokio::select! {
            biased;
            () = request.wait_for_abort(&token) => {}
            () = pipeline => {}
        }
        // Drop the controller future first so the context has exclusive access again.
        if token.is_cancelled() || request.is_aborted() {
            http_context.abort();
            return Err(std::io::Error::new(std::io::ErrorKind::Interrupted, "request cancelled"));
        }
        Ok(())
    }

    #[cfg(panic = "unwind")]
    fn format_message(connection_id: &Ulid, request_id: &Ulid, payload: &(dyn Any + Send), location: Option<&Location<'_>>) -> String {
        let message = payload
            .downcast_ref::<&str>()
            .copied()
            .or_else(|| payload.downcast_ref::<String>().map(String::as_str))
            .unwrap_or("non-string panic payload");
        let origin = location.map(|location| format!(" at {location}")).unwrap_or_default();
        // The panic and the catch run on the same thread, so the current thread is the one that panicked.
        let thread = std::thread::current();
        let thread = thread.name().unwrap_or("unnamed");
        format!("Request {}:{}, Unhandled panic{origin} (thread {thread}): {message}", connection_id, request_id)
    }

    fn format_report(message: String, backtrace: &Backtrace) -> String {
        if backtrace.status() != BacktraceStatus::Captured {
            return message;
        }
        format!("{message}\nBacktrace:\n{}", Self::clean_request_backtrace(&backtrace.to_string()))
    }

    fn clean_request_backtrace(backtrace: &str) -> String {
        use std::fmt::Write as _;

        fn frame_symbol(line: &str) -> Option<&str> {
            let (index, symbol) = line.split_once(": ")?;
            index.trim().parse::<usize>().ok()?;
            Some(symbol)
        }

        /// Returns the path of an `at <path>:<line>:<column>` line, with `/` as the separator.
        fn frame_path(line: &str) -> Option<String> {
            let mut path = line.trim_start().strip_prefix("at ")?;
            while let Some((rest, number)) = path.rsplit_once(':')
                && number.parse::<u32>().is_ok()
            {
                path = rest;
            }
            Some(path.replace('\\', "/"))
        }

        fn is_file(path: &str, file: &str) -> bool {
            path.strip_suffix(file.replace('\\', "/").as_str()).is_some_and(|parent| parent.is_empty() || parent.ends_with('/'))
        }

        let after_hook = backtrace
            .lines()
            .position(|line| frame_symbol(line).is_some_and(|symbol| symbol.starts_with("std::panicking::panic_with_hook")))
            .map_or(0, |index| index + 1);
        let handler_module = concat!(module_path!(), "::");
        let error_module = concat!(env!("CARGO_CRATE_NAME"), "::error::");
        let mut output = String::new();
        let mut frame_count = 0;
        let mut keep_location = false;
        let mut lines = backtrace.lines().skip(after_hook).peekable();
        while let Some(line) = lines.next() {
            if let Some(symbol) = frame_symbol(line) {
                // With `debug = "line-tables-only"`, DWARF names have no module path, such as `{async_block#0}` or `poll<..>`.
                // The source file identifies those frames.
                let path = lines.peek().and_then(|line| frame_path(line)).unwrap_or_default();
                // The receiver can be an MSVC impl number, HandleError or <HandleError>.
                let receiver = symbol.strip_prefix('<').unwrap_or(symbol);
                if matches!(receiver.strip_prefix(handler_module).and_then(|symbol| symbol.split("::").nth(1)), Some("run" | "run_pipeline"))
                    || is_file(&path, file!())
                {
                    break;
                }
                let runtime = [
                    "std::panicking::",
                    "core::panicking::",
                    "std::sys::backtrace::",
                    "std::backtrace::",
                    "std::backtrace_rs::",
                    "rust_begin_unwind",
                    "__rustc::rust_begin_unwind",
                ]
                .iter()
                .any(|prefix| receiver.starts_with(prefix))
                    || ["library/core/src/panicking.rs", "library/std/src/panicking.rs", "library/std/src/backtrace.rs"]
                        .iter()
                        .any(|file| is_file(&path, file));
                let error_conversion = frame_count == 0
                    && (receiver.starts_with(error_module)
                        || is_file(&path, crate::error::SOURCE_FILE)
                        || path.contains("library/core/src/convert/")
                        || receiver.starts_with("core::convert::")
                        || symbol.contains(" as core::convert::Into<")
                        || (receiver.starts_with("core::result::") && symbol.contains("::from_residual"))
                        || (is_file(&path, "library/core/src/result.rs") && symbol.starts_with("from_residual")));
                let future_adapter = (symbol.starts_with("core::future::future::") && symbol.contains("::poll"))
                    || ((symbol.starts_with("<alloc::boxed::Box<") || symbol.starts_with("<core::pin::Pin<")) && symbol.contains(" as core::future::future::Future>::poll"))
                    || (symbol.starts_with("poll<")
                        && ["library/core/src/future/future.rs", "library/alloc/src/boxed.rs"].iter().any(|file| is_file(&path, file)));
                keep_location = !runtime && !error_conversion && !future_adapter;
                if keep_location {
                    let _ = writeln!(output, "{frame_count:>4}: {symbol}");
                    frame_count += 1;
                }
            } else if keep_location && line.trim_start().starts_with("at ") {
                let _ = writeln!(output, "{line}");
            }
        }
        if frame_count == 0 {
            return backtrace.trim_end().to_owned();
        }
        output.truncate(output.trim_end().len());
        output
    }

    #[cfg(panic = "unwind")]
    pub(super) fn install_request_panic_hook() {
        static INSTALL: Once = Once::new();
        INSTALL.call_once(|| {
            let previous_hook = panic::take_hook();
            panic::set_hook(Box::new(move |info| {
                let in_request = REQUEST_PANIC
                    .try_with(|request| {
                        let message = Self::format_message(&request.connection_id, &request.request_id, info.payload(), info.location());
                        let report = Self::format_report(message, &Backtrace::force_capture());
                        request.report.set(Some(report));
                    })
                    .is_ok();
                if !in_request {
                    previous_hook(info);
                }
            }));
        });
    }
}

#[cfg(panic = "unwind")]
tokio::task_local! {
    static REQUEST_PANIC: HandleError;
}
