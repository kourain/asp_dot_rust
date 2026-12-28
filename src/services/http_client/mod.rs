//! Sends HTTP requests to other servers, like `IHttpClientFactory` in ASP.NET Core.

mod application_http_client;
mod content;
mod error;
mod factory;
mod handler;
mod client;
mod options;
mod request;
mod response;

pub use content::HttpContent;
pub use error::HttpRequestError;
pub use factory::HttpClientFactory;
pub use client::HttpClient;
pub use options::{HttpClientFactoryOptions, HttpClientOptions};
pub use request::HttpRequestMessage;
pub use response::HttpResponseMessage;
