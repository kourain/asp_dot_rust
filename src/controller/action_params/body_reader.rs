use crate::http_context::{HttpRequest, content_type_media};

use super::error::BindError;

/// Buffer once and leave the request cursor at the start for the next binder or the action.
pub(super) async fn read_body_for_binding(request: &mut HttpRequest) -> Result<&[u8], BindError> {
    request.body.buffer_to_end().await.map_err(|error| {
        if request.body.read_timed_out() {
            return BindError::RequestTimeout;
        }
        let mut cause: &(dyn std::error::Error + 'static) = &error;
        while !cause.is::<http_body_util::LengthLimitError>() {
            let Some(source) = cause.source() else { return BindError::BodyRead(error.to_string()) };
            cause = source;
        }
        BindError::PayloadTooLarge
    })?;
    request.seek_body(0).map_err(|e| BindError::BodyRead(e.to_string()))?;
    Ok(request.body.buffered())
}

/// A form binder accepts `application/x-www-form-urlencoded`, a missing or blank media type is accepted too.
pub(super) async fn read_form_text(request: &mut HttpRequest) -> Result<&str, BindError> {
    if let Some(media) = content_type_media(&request.headers).filter(|media| !media.eq_ignore_ascii_case("application/x-www-form-urlencoded")) {
        return Err(BindError::UnsupportedMediaType(media.to_ascii_lowercase()));
    }
    std::str::from_utf8(read_body_for_binding(request).await?).map_err(|_| BindError::InvalidUtf8)
}
