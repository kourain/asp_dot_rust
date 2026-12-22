use serde::Serialize;
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap};

use crate::controller::openapi::{ActionDoc, BodyEncoding, ParameterDoc, ParameterLocation, ProducesResponse, RequestBodyContent, RequestBodyDoc, SchemaFn};

/// Minimal OpenAPI 3.2 document built from registered routes.
#[derive(Debug, Clone, Serialize)]
pub struct OpenApiDocument {
    pub openapi: &'static str,
    pub info: OpenApiInfo,
    pub paths: BTreeMap<String, OpenApiPathItem>,
    #[serde(skip_serializing_if = "OpenApiComponents::is_empty")]
    pub components: OpenApiComponents,
}

/// Schemas that parameters, request bodies and responses reference with `$ref`.
#[derive(Debug, Clone, Default, Serialize)]
pub struct OpenApiComponents {
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub schemas: BTreeMap<String, Value>,
}

impl OpenApiComponents {
    fn is_empty(&self) -> bool {
        self.schemas.is_empty()
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct OpenApiInfo {
    pub title: String,
    pub version: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct OpenApiPathItem {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub get: Option<OpenApiOperation>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub post: Option<OpenApiOperation>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub put: Option<OpenApiOperation>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub delete: Option<OpenApiOperation>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub patch: Option<OpenApiOperation>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub options: Option<OpenApiOperation>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub head: Option<OpenApiOperation>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trace: Option<OpenApiOperation>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub query: Option<OpenApiOperation>,
    #[serde(rename = "additionalOperations", skip_serializing_if = "BTreeMap::is_empty")]
    pub additional_operations: BTreeMap<String, OpenApiOperation>,
}

#[derive(Debug, Clone, Serialize)]
pub struct OpenApiOperation {
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    #[serde(rename = "operationId")]
    pub operation_id: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub parameters: Vec<OpenApiParameter>,
    #[serde(rename = "requestBody", skip_serializing_if = "Option::is_none")]
    pub request_body: Option<OpenApiRequestBody>,
    pub responses: BTreeMap<String, OpenApiResponse>,
}

#[derive(Debug, Clone, Serialize)]
pub struct OpenApiParameter {
    pub name: String,
    #[serde(rename = "in")]
    pub location: &'static str,
    pub required: bool,
    pub schema: Value,
}

#[derive(Debug, Clone, Serialize)]
pub struct OpenApiRequestBody {
    pub required: bool,
    pub content: BTreeMap<String, OpenApiMediaType>,
}

#[derive(Debug, Clone, Serialize)]
pub struct OpenApiResponse {
    pub description: String,
    /// Media types of the body, empty for a response without a body.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub content: BTreeMap<String, OpenApiMediaType>,
}

#[derive(Debug, Clone, Serialize)]
pub struct OpenApiMediaType {
    pub schema: Value,
}

/// One registered operation used to build the document.
#[derive(Debug, Clone)]
pub struct RegisteredOperation {
    pub path: String,
    pub method: http::Method,
    pub controller_name: &'static str,
    pub action_name: &'static str,
    /// Responses from `#[produces]` and parameters from the action signature.
    /// Without a 2xx or 3xx response the document adds `200 OK`.
    pub doc: ActionDoc,
}

impl OpenApiDocument {
    /// Builds an OpenAPI 3.2 document from the list of registered operations.
    pub fn from_operations(title: impl Into<String>, version: impl Into<String>, operations: &[RegisteredOperation]) -> Self {
        let mut paths: BTreeMap<String, OpenApiPathItem> = BTreeMap::new();
        let operation_ids: Vec<_> = operations.iter().map(|op| format!("{}_{}", op.controller_name, op.action_name)).collect();
        let mut id_counts = HashMap::new();
        for id in &operation_ids {
            *id_counts.entry(id.as_str()).or_insert(0) += 1;
        }
        let mut schemas = Schemas::new();

        for (op, id) in operations.iter().zip(&operation_ids) {
            let mut responses: BTreeMap<_, _> = op.doc.produces.iter().map(|produces| (produces.status.to_string(), schemas.response(produces))).collect();
            // An action that declares no success response still answers 200 OK.
            if !op.doc.produces.iter().any(|produces| (200..400).contains(&produces.status)) {
                responses.insert("200".to_string(), OpenApiResponse { description: "OK".to_string(), content: BTreeMap::new() });
            }
            let operation = OpenApiOperation {
                tags: vec![op.controller_name.to_string()],
                operation_id: if id_counts[id.as_str()] == 1 { id.clone() } else { format!("{id}:{}:{}", op.method, op.path) },
                parameters: schemas.parameters(&op.path, &op.doc.parameters),
                request_body: op.doc.request_body.as_ref().map(|body| schemas.request_body(body)),
                responses,
            };

            let item = paths.entry(op.path.clone()).or_default();
            match op.method.as_str() {
                "GET" => item.get = Some(operation),
                "POST" => item.post = Some(operation),
                "PUT" => item.put = Some(operation),
                "DELETE" => item.delete = Some(operation),
                "PATCH" => item.patch = Some(operation),
                "OPTIONS" => item.options = Some(operation),
                "HEAD" => item.head = Some(operation),
                "TRACE" => item.trace = Some(operation),
                "QUERY" => item.query = Some(operation),
                method => {
                    item.additional_operations.insert(method.to_owned(), operation);
                }
            }
        }

        Self {
            openapi: "3.2.1",
            info: OpenApiInfo {
                title: title.into(),
                version: version.into(),
                description: None,
            },
            paths,
            components: schemas.into_components(),
        }
    }

    /// Serializes the document to a JSON string.
    pub fn to_json(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string_pretty(self)
    }
}

/// Builds the schemas of parameters, bodies and responses and collects the ones they reference.
struct Schemas {
    generator: schemars::SchemaGenerator,
}

impl Schemas {
    fn new() -> Self {
        let generator = schemars::generate::SchemaSettings::draft2020_12()
            .with(|settings| {
                settings.definitions_path = "/components/schemas".into();
                settings.meta_schema = None;
            })
            .into_generator();
        Self { generator }
    }

    /// The schema of a type, `{}` (any value) for a type without a `JsonSchema` impl.
    fn schema(&mut self, schema: Option<SchemaFn>) -> Value {
        schema.map_or_else(|| json!({}), |schema| schema(&mut self.generator).to_value())
    }

    fn is_text(schema: &Value) -> bool {
        schema.get("type").and_then(Value::as_str) == Some("string") && schema.get("format").is_none()
    }

    fn parameters(&mut self, path: &str, declared: &[ParameterDoc]) -> Vec<OpenApiParameter> {
        let parameter = |this: &mut Self, doc: &ParameterDoc| OpenApiParameter {
            name: doc.name.to_string(),
            location: match doc.location {
                ParameterLocation::Path => "path",
                ParameterLocation::Query => "query",
            },
            // A path parameter is always required.
            required: doc.required || doc.location == ParameterLocation::Path,
            schema: this.schema(doc.schema),
        };
        // Every `{name}` segment of the path, typed by its FromRoute<T> binder when the action has one.
        let mut parameters: Vec<_> = path_parameter_names(path)
            .into_iter()
            .map(|name| match declared.iter().find(|doc| doc.location == ParameterLocation::Path && doc.name == name) {
                Some(doc) => parameter(self, doc),
                None => OpenApiParameter { name, location: "path", required: true, schema: json!({ "type": "string" }) },
            })
            .collect();
        for doc in declared.iter().filter(|doc| doc.location == ParameterLocation::Query) {
            parameters.push(parameter(self, doc));
        }
        parameters
    }

    fn request_body(&mut self, body: &RequestBodyDoc) -> OpenApiRequestBody {
        let schema = match &body.content {
            RequestBodyContent::Whole(schema) => self.schema(*schema),
            RequestBodyContent::Fields(fields) => {
                let mut properties = serde_json::Map::new();
                let mut required = Vec::new();
                for field in fields {
                    properties.insert(field.name.to_string(), self.schema(field.schema));
                    if field.required {
                        required.push(Value::from(field.name));
                    }
                }
                let mut object = json!({ "type": "object", "properties": properties });
                if !required.is_empty() {
                    object["required"] = Value::Array(required);
                }
                object
            }
        };
        let media_types: &[&str] = match body.encoding {
            BodyEncoding::Form => &["application/x-www-form-urlencoded"],
            // Body<String> reads the raw text.
            BodyEncoding::Serialized if matches!(body.content, RequestBodyContent::Whole(_)) && Self::is_text(&schema) => &["text/plain"],
            BodyEncoding::Serialized => &["application/json", "application/xml"],
        };
        let content = media_types.iter().map(|media| (media.to_string(), OpenApiMediaType { schema: schema.clone() })).collect();
        OpenApiRequestBody { required: body.required, content }
    }

    fn response(&mut self, produces: &ProducesResponse) -> OpenApiResponse {
        let status = http::StatusCode::from_u16(produces.status).ok();
        let description = status.and_then(|status| status.canonical_reason()).unwrap_or("Response").to_string();
        let content = match produces.schema {
            None => BTreeMap::new(),
            Some(schema) => {
                let schema = schema(&mut self.generator).to_value();
                // Results send text as text/plain and negotiate other bodies, JSON by default.
                let media_type = if Self::is_text(&schema) { "text/plain" } else { "application/json" };
                BTreeMap::from([(media_type.to_string(), OpenApiMediaType { schema })])
            }
        };
        OpenApiResponse { description, content }
    }

    fn into_components(mut self) -> OpenApiComponents {
        OpenApiComponents { schemas: self.generator.take_definitions(true).into_iter().collect() }
    }
}

/// Extracts the `{name}` segments of a matchit path.
fn path_parameter_names(path: &str) -> Vec<String> {
    let mut names = Vec::new();
    let mut rest = path;
    while let Some(start) = rest.find('{') {
        let after = &rest[start + 1..];
        if let Some(end) = after.find('}') {
            let name = &after[..end];
            if !name.is_empty() {
                names.push(name.to_string());
            }
            rest = &after[end + 1..];
        } else {
            break;
        }
    }
    names
}
