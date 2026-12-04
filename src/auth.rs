use axum::{
    extract::{Request, State},
    http::{header, HeaderValue, StatusCode},
    middleware::Next,
    response::{IntoResponse, Response},
};
use base64::{engine::general_purpose::STANDARD, Engine};
use subtle::ConstantTimeEq;

use crate::{error::AppError, state::AppState};

pub async fn require_admin(
    State(state): State<AppState>,
    request: Request,
    next: Next,
) -> Response {
    let header = request.headers().get(header::AUTHORIZATION);
    if credentials_valid(
        header,
        &state.config.admin_user,
        &state.config.admin_password,
    ) {
        next.run(request).await
    } else {
        unauthorized()
    }
}

pub fn credentials_valid(header: Option<&HeaderValue>, user: &str, password: &str) -> bool {
    let Some(value) = header.and_then(|value| value.to_str().ok()) else {
        return false;
    };
    let Some(encoded) = value.strip_prefix("Basic ") else {
        return false;
    };
    let Ok(decoded) = STANDARD.decode(encoded.trim()) else {
        return false;
    };
    let Ok(decoded) = String::from_utf8(decoded) else {
        return false;
    };
    let Some((candidate_user, candidate_password)) = decoded.split_once(':') else {
        return false;
    };

    let user_matches = constant_time_eq(candidate_user.as_bytes(), user.as_bytes());
    let password_matches = constant_time_eq(candidate_password.as_bytes(), password.as_bytes());

    user_matches & password_matches
}

pub async fn ensure_same_origin(request: Request, next: Next) -> Response {
    let valid = request
        .headers()
        .get("x-requested-with")
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| value.eq_ignore_ascii_case("imgbored"));

    if valid {
        next.run(request).await
    } else {
        AppError::Forbidden("missing request header").into_response()
    }
}

fn constant_time_eq(left: &[u8], right: &[u8]) -> bool {
    if left.len() != right.len() {
        return false;
    }
    left.ct_eq(right).into()
}

fn unauthorized() -> Response {
    let mut response = (StatusCode::UNAUTHORIZED, "authentication required").into_response();
    response.headers_mut().insert(
        header::WWW_AUTHENTICATE,
        HeaderValue::from_static("Basic realm=\"imgbored\", charset=\"UTF-8\""),
    );
    response
}

#[cfg(test)]
mod tests {
    use super::*;

    fn header(value: &str) -> HeaderValue {
        HeaderValue::from_str(value).unwrap()
    }

    #[test]
    fn accepts_correct_credentials() {
        let value = format!("Basic {}", STANDARD.encode("admin:secret"));
        assert!(credentials_valid(Some(&header(&value)), "admin", "secret"));
    }

    #[test]
    fn rejects_wrong_password() {
        let value = format!("Basic {}", STANDARD.encode("admin:wrong"));
        assert!(!credentials_valid(Some(&header(&value)), "admin", "secret"));
    }

    #[test]
    fn rejects_malformed_headers() {
        assert!(!credentials_valid(None, "admin", "secret"));
        assert!(!credentials_valid(
            Some(&header("Bearer abc")),
            "admin",
            "secret"
        ));
        assert!(!credentials_valid(
            Some(&header("Basic !!!")),
            "admin",
            "secret"
        ));
        assert!(!credentials_valid(
            Some(&header(&format!("Basic {}", STANDARD.encode("no-colon")))),
            "admin",
            "secret"
        ));
    }
}
