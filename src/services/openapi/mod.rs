mod document;
mod open_api_service;

pub use document::{OpenApiComponents, OpenApiDocument, OpenApiInfo, OpenApiMediaType, OpenApiOperation, OpenApiParameter, OpenApiPathItem, OpenApiRequestBody, OpenApiResponse, RegisteredOperation};
pub use open_api_service::OpenApiService;

use crate::ApplicationBuilder;

impl ApplicationBuilder {
    pub fn add_swagger_gen(&mut self) {
        self.service.add_singleton::<OpenApiService>();
    }
}
