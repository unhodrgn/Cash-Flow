use utoipa::OpenApi;

use crate::routes::health;

#[derive(OpenApi)]
#[openapi(
    info(
        title = "Cash Flow API",
        version = "0.1.0",
        description = "JSON API for the Cash Flow app"
    ),
    paths(health::health)
)]
struct ApiDoc;

pub fn openapi() -> utoipa::openapi::OpenApi {
    let mut doc = ApiDoc::openapi();
    // utoipa copies the license from Cargo.toml, which has none (the owner has not chosen one).
    doc.info.license = None;
    doc
}
