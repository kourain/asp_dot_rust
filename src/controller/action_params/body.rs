use serde::de::DeserializeOwned;

use crate::http_context::{BodyFormat, HttpContext, content_type_media};

use super::{
    body_error::{body_error, failed_at, is_malformed_json, is_malformed_xml},
    body_reader::read_body_for_binding,
    error::BindError,
};

/// Deserializes the whole JSON or XML body into `T`. A missing or empty media type defaults to JSON.
/// `Body<String>` reads raw UTF-8 and also accepts `text/plain`. Invalid data or an unsupported media type returns HTTP 422.
/// The body stays available to the action and other binders. Use [`FromBody`](super::FromBody) for one field.
pub struct Body<T>(pub T);

/// The format of the request body. A missing or empty media type means JSON.
pub(super) fn body_format(http_context: &HttpContext) -> Result<BodyFormat, BindError> {
    let media = content_type_media(&http_context.request.headers).unwrap_or("application/json");
    BodyFormat::of(media).ok_or_else(|| BindError::UnsupportedMediaType(media.to_ascii_lowercase()))
}

impl Body<String> {
    /// Read the request body as a UTF-8 string (no serde).
    pub async fn bind(http_context: &mut HttpContext) -> Result<Self, BindError> {
        let media = content_type_media(&http_context.request.headers).unwrap_or("text/plain");
        if !media.eq_ignore_ascii_case("text/plain") && BodyFormat::of(media).is_none() {
            return Err(BindError::UnsupportedMediaType(media.to_ascii_lowercase()));
        }
        let bytes = read_body_for_binding(&mut http_context.request).await?;
        let text = std::str::from_utf8(bytes).map_err(|_| BindError::InvalidUtf8)?.to_owned();
        Ok(Body(text))
    }
}

impl<T: DeserializeOwned> Body<T> {
    /// Read and deserialize the request body into `T` with serde (JSON / XML).
    pub async fn bind_serde(http_context: &mut HttpContext) -> Result<Self, BindError> {
        let format = body_format(http_context)?;
        let bytes = read_body_for_binding(&mut http_context.request).await?;

        let value = match format {
            BodyFormat::Json => serde_json::from_slice(bytes).map_err(|error| {
                let path = if is_malformed_json(&error) { None } else { failed_at::<T>(&mut serde_json::Deserializer::from_slice(bytes)) };
                body_error(None, path, error.to_string())
            })?,
            BodyFormat::Xml => quick_xml::de::from_reader(bytes).map_err(|error| {
                let path = if is_malformed_xml(&error) { None } else { failed_at::<T>(&mut quick_xml::de::Deserializer::from_reader(bytes)) };
                body_error(None, path, error.to_string())
            })?,
        };

        Ok(Body(value))
    }
}

impl<T: DeserializeOwned> super::BindSerdeBody for Body<T> {
    fn bind(ctx: &mut HttpContext) -> impl std::future::Future<Output = Result<Self, BindError>> + Send {
        Self::bind_serde(ctx)
    }
}
