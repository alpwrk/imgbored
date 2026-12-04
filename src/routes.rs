use askama::Template;
use axum::{
    extract::{DefaultBodyLimit, Multipart, Path, Request, State},
    http::{header, HeaderMap, HeaderName, HeaderValue, StatusCode},
    middleware::{self, Next},
    response::{Html, IntoResponse, Redirect, Response},
    routing::{delete, get, post},
    Json, Router,
};
use tower_http::trace::TraceLayer;

use crate::{
    auth,
    db::{self, ImageRow},
    error::AppError,
    images,
    state::AppState,
};

const APP_CSS: &str = include_str!("../static/app.css");
const APP_JS: &str = include_str!("../static/app.js");
const FAVICON: &str = include_str!("../static/favicon.svg");
const CURSOR: &[u8] = include_bytes!("../static/cursor.png");

#[derive(Template)]
#[template(path = "gallery.html")]
struct GalleryTemplate {
    images: Vec<ImageRow>,
    admin: bool,
}

pub fn router(state: AppState) -> Router {
    let admin_api = Router::new()
        .route("/api/admin/upload", post(upload))
        .route("/api/admin/images/{id}", delete(remove_image))
        .route_layer(middleware::from_fn(auth::ensure_same_origin));

    let admin = Router::new()
        .route("/admin", get(admin_dashboard))
        .merge(admin_api)
        .layer(middleware::from_fn_with_state(
            state.clone(),
            auth::require_admin,
        ));

    Router::new()
        .route("/", get(public_gallery))
        .route("/healthz", get(healthz))
        .route("/admindash", get(redirect_admin))
        .route("/admin/logout", get(logout))
        .route("/media/{file}", get(media))
        .route("/thumb/{file}", get(thumbnail))
        .route("/static/app.css", get(stylesheet))
        .route("/static/app.js", get(script))
        .route("/static/favicon.svg", get(favicon))
        .route("/static/cursor.png", get(cursor))
        .merge(admin)
        .layer(DefaultBodyLimit::max(
            state.config.max_upload_bytes + 2 * 1024 * 1024,
        ))
        .layer(middleware::from_fn(security_headers))
        .layer(TraceLayer::new_for_http())
        .with_state(state)
}

async fn public_gallery(State(state): State<AppState>) -> Result<Response, AppError> {
    let images = db::list_images(&state.pool).await?;
    let html = GalleryTemplate {
        images,
        admin: false,
    }
    .render()?;
    Ok(html_response(html, "no-cache"))
}

async fn admin_dashboard(State(state): State<AppState>) -> Result<Response, AppError> {
    let images = db::list_images(&state.pool).await?;
    let html = GalleryTemplate {
        images,
        admin: true,
    }
    .render()?;
    Ok(html_response(html, "no-store"))
}

async fn upload(
    State(state): State<AppState>,
    mut multipart: Multipart,
) -> Result<Response, AppError> {
    let mut uploaded = Vec::new();

    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(|error| AppError::bad_request(format!("invalid multipart body: {error}")))?
    {
        if field.file_name().is_none() {
            continue;
        }

        let data = field
            .bytes()
            .await
            .map_err(|error| AppError::bad_request(format!("could not read upload: {error}")))?;

        if data.is_empty() {
            return Err(AppError::bad_request("empty upload"));
        }
        if data.len() > state.config.max_upload_bytes {
            return Err(AppError::PayloadTooLarge);
        }

        let id = images::new_id();
        let config = (*state.config).clone();

        let row = tokio::task::spawn_blocking(move || images::ingest(&data, &id, &config))
            .await
            .map_err(AppError::internal)?
            .map_err(|error| match error {
                images::IngestError::Invalid(message) => AppError::bad_request(message),
                images::IngestError::Internal(error) => AppError::Internal(error),
            })?;

        if let Err(error) = db::insert_image(&state.pool, &row).await {
            images::remove_files(&state.config, &row.id);
            return Err(error.into());
        }

        uploaded.push(row);
    }

    if uploaded.is_empty() {
        return Err(AppError::bad_request("no image files in request"));
    }

    Ok(Json(uploaded).into_response())
}

async fn remove_image(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<StatusCode, AppError> {
    if !images::is_valid_id(&id) {
        return Err(AppError::NotFound);
    }

    if db::delete_image(&state.pool, &id).await? {
        images::remove_files(&state.config, &id);
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(AppError::NotFound)
    }
}

async fn media(
    State(state): State<AppState>,
    Path(file): Path<String>,
) -> Result<Response, AppError> {
    serve_media(
        state.config.media_dir.as_path(),
        &file,
        "public, max-age=31536000, immutable",
    )
    .await
}

async fn thumbnail(
    State(state): State<AppState>,
    Path(file): Path<String>,
) -> Result<Response, AppError> {
    serve_media(
        state.config.thumb_dir.as_path(),
        &file,
        "public, max-age=31536000, immutable",
    )
    .await
}

async fn serve_media(
    directory: &std::path::Path,
    file: &str,
    cache_control: &'static str,
) -> Result<Response, AppError> {
    let Some(id) = file.strip_suffix(".jpg") else {
        return Err(AppError::NotFound);
    };
    if !images::is_valid_id(id) {
        return Err(AppError::NotFound);
    }

    match tokio::fs::read(directory.join(format!("{id}.jpg"))).await {
        Ok(bytes) => {
            let mut headers = HeaderMap::new();
            headers.insert(header::CONTENT_TYPE, HeaderValue::from_static("image/jpeg"));
            headers.insert(
                header::CACHE_CONTROL,
                HeaderValue::from_static(cache_control),
            );
            Ok((headers, bytes).into_response())
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            Ok(StatusCode::NOT_FOUND.into_response())
        }
        Err(error) => Err(error.into()),
    }
}

async fn healthz() -> &'static str {
    "ok"
}

async fn redirect_admin() -> Redirect {
    Redirect::permanent("/admin")
}

async fn stylesheet() -> Response {
    static_asset(APP_CSS, "text/css; charset=utf-8")
}

async fn script() -> Response {
    static_asset(APP_JS, "text/javascript; charset=utf-8")
}

async fn favicon() -> Response {
    static_asset(FAVICON, "image/svg+xml")
}

async fn cursor() -> Response {
    static_bytes(CURSOR, "image/png")
}

fn static_asset(body: &'static str, content_type: &'static str) -> Response {
    static_bytes(body.as_bytes(), content_type)
}

fn static_bytes(body: &'static [u8], content_type: &'static str) -> Response {
    let mut headers = HeaderMap::new();
    headers.insert(header::CONTENT_TYPE, HeaderValue::from_static(content_type));
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    (headers, body).into_response()
}

/// Basic auth cannot reliably clear credentials from the browser. Returning
/// 401 again at least re-opens the browser's login prompt.
async fn logout() -> Response {
    let mut response = (StatusCode::UNAUTHORIZED, "signed out").into_response();
    response.headers_mut().insert(
        header::WWW_AUTHENTICATE,
        HeaderValue::from_static("Basic realm=\"imgbored\", charset=\"UTF-8\""),
    );
    response
}

fn html_response(html: String, cache_control: &'static str) -> Response {
    let mut response = Html(html).into_response();
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static(cache_control),
    );
    response
}

async fn security_headers(request: Request, next: Next) -> Response {
    let mut response = next.run(request).await;
    let headers = response.headers_mut();

    headers.insert(
        HeaderName::from_static("x-content-type-options"),
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(
        HeaderName::from_static("x-frame-options"),
        HeaderValue::from_static("DENY"),
    );
    headers.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    headers.insert(
        HeaderName::from_static("content-security-policy"),
        HeaderValue::from_static(
            "default-src 'self'; img-src 'self'; style-src 'self'; script-src 'self'; \
             base-uri 'none'; form-action 'self'; frame-ancestors 'none'",
        ),
    );

    response
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{config::Config, db};
    use axum::body::Body;
    use axum::http::Request as HttpRequest;
    use base64::{engine::general_purpose::STANDARD, Engine};
    use http_body_util::BodyExt;
    use tower::ServiceExt;

    async fn test_app() -> (Router, tempfile::TempDir) {
        let directory = tempfile::tempdir().unwrap();
        let config = Config {
            bind: "127.0.0.1:0".parse().unwrap(),
            data_dir: directory.path().to_path_buf(),
            media_dir: directory.path().join("media"),
            thumb_dir: directory.path().join("thumbs"),
            admin_user: "admin".into(),
            admin_password: "secret".into(),
            admin_password_generated: false,
            max_upload_bytes: 10 * 1024 * 1024,
            seed_demo: false,
            seed_count: 0,
        };
        config.ensure_dirs().unwrap();

        let pool = db::connect(&config).await.unwrap();
        db::migrate(&pool).await.unwrap();
        db::insert_image(
            &pool,
            &db::ImageRow {
                id: "abcdefghijkl".into(),
                width: 2000,
                height: 1000,
                thumb_width: 800,
                thumb_height: 400,
            },
        )
        .await
        .unwrap();

        let state = AppState {
            pool,
            config: std::sync::Arc::new(config),
        };

        (router(state), directory)
    }

    fn basic_auth() -> String {
        format!("Basic {}", STANDARD.encode("admin:secret"))
    }

    #[tokio::test]
    async fn public_gallery_is_open() {
        let (app, _directory) = test_app().await;
        let response = app
            .oneshot(HttpRequest::get("/").body(Body::empty()).unwrap())
            .await
            .unwrap();

        assert_eq!(response.status(), StatusCode::OK);
        let body = response.into_body().collect().await.unwrap().to_bytes();
        let html = String::from_utf8(body.to_vec()).unwrap();
        assert!(html.contains("/thumb/abcdefghijkl.jpg"));
        assert!(!html.contains("adminbar"));
    }

    #[tokio::test]
    async fn admin_dashboard_requires_auth() {
        let (app, _directory) = test_app().await;

        let response = app
            .clone()
            .oneshot(HttpRequest::get("/admin").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
        assert!(response.headers().contains_key(header::WWW_AUTHENTICATE));

        let response = app
            .oneshot(
                HttpRequest::get("/admin")
                    .header(header::AUTHORIZATION, basic_auth())
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let body = response.into_body().collect().await.unwrap().to_bytes();
        let html = String::from_utf8(body.to_vec()).unwrap();
        assert!(html.contains("adminbar"));
    }

    #[tokio::test]
    async fn old_admin_url_redirects() {
        let (app, _directory) = test_app().await;

        let response = app
            .oneshot(HttpRequest::get("/admindash").body(Body::empty()).unwrap())
            .await
            .unwrap();

        assert_eq!(response.status(), StatusCode::PERMANENT_REDIRECT);
        assert_eq!(response.headers().get(header::LOCATION).unwrap(), "/admin");
    }

    #[tokio::test]
    async fn static_assets_are_embedded() {
        let (app, _directory) = test_app().await;

        let response = app
            .clone()
            .oneshot(
                HttpRequest::get("/static/app.css")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response.headers().get(header::CONTENT_TYPE).unwrap(),
            "text/css; charset=utf-8"
        );

        let response = app
            .oneshot(
                HttpRequest::get("/static/cursor.png")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response.headers().get(header::CONTENT_TYPE).unwrap(),
            "image/png"
        );
    }

    #[tokio::test]
    async fn upload_requires_csrf_header() {
        let (app, _directory) = test_app().await;

        let response = app
            .oneshot(
                HttpRequest::post("/api/admin/upload")
                    .header(header::AUTHORIZATION, basic_auth())
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(response.status(), StatusCode::FORBIDDEN);
    }

    #[tokio::test]
    async fn delete_requires_auth() {
        let (app, _directory) = test_app().await;

        let response = app
            .oneshot(
                HttpRequest::delete("/api/admin/images/abcdefghijkl")
                    .header("x-requested-with", "imgbored")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    }
}
