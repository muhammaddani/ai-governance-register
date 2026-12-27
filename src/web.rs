use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use axum::{
    Json, Router,
    body::to_bytes,
    extract::{DefaultBodyLimit, Path, Request, State},
    http::{HeaderMap, HeaderValue, Method, StatusCode, header},
    middleware::{self, Next},
    response::{Html, IntoResponse, Response},
    routing::{get, post},
};
use serde::Deserialize;
use serde_json::json;
use tokio::{sync::Semaphore, task::spawn_blocking};

use crate::{
    auth::{LoginLimiter, PasswordCheck, SESSION_AGE, Sessions},
    origin::Origin,
    store::Store,
};
use ai_governance_register::{
    audit::{self, Verification},
    model::{
        Action, Actor, AuditBundle, CaseView, DetailView, DomainError, RegisterView, RequestFields,
        Role,
    },
};

const COOKIE: &str = "registry_session";

#[derive(Clone)]
struct App {
    store: Arc<Store>,
    sessions: Arc<Sessions>,
    password_workers: Arc<Semaphore>,
    login_limiter: Arc<LoginLimiter>,
    password_check: Arc<PasswordCheck>,
    origin: Origin,
    demo: bool,
}

pub fn router(store: Store, demo: bool, origin: Origin) -> anyhow::Result<Router> {
    let app = App {
        store: Arc::new(store),
        sessions: Arc::new(Sessions::default()),
        password_workers: Arc::new(Semaphore::new(4)),
        login_limiter: Arc::new(LoginLimiter::default()),
        password_check: Arc::new(PasswordCheck::new()?),
        origin: origin.clone(),
        demo,
    };
    Ok(Router::new()
        .route(
            "/",
            get(|| async { Html(include_str!("../web/index.html")) }),
        )
        .route(
            "/assets/styles.css",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "text/css; charset=utf-8")],
                    include_str!("../web/styles.css"),
                )
            }),
        )
        .route(
            "/assets/app.js",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
                    include_str!("../web/app.js"),
                )
            }),
        )
        .route(
            "/health",
            get(|| async { Json(json!({"status":"ready", "version":env!("CARGO_PKG_VERSION")})) }),
        )
        .route("/api/config", get(config))
        .route("/api/session", get(session).post(login).delete(logout))
        .route("/api/cases", get(cases).post(create_case))
        .route("/api/cases/{id}", get(detail))
        .route("/api/cases/{id}/actions", post(apply))
        .route("/api/cases/{id}/export", get(export))
        .route("/api/cases/{id}/verification", get(verify_stored_audit))
        .route("/api/audit/verify", post(verify_audit))
        .layer(DefaultBodyLimit::max(16 * 1024))
        .layer(middleware::from_fn_with_state(origin, security_headers))
        .with_state(app))
}

async fn security_headers(State(origin): State<Origin>, request: Request, next: Next) -> Response {
    if !origin.accepts_host(request.uri(), request.headers()) {
        return ApiError(
            StatusCode::MISDIRECTED_REQUEST,
            "Alamat server tidak cocok dengan konfigurasi register.".into(),
        )
        .into_response();
    }
    if request.method() != Method::GET
        && request.method() != Method::HEAD
        && !origin.accepts_browser_origin(request.headers())
    {
        return ApiError(
            StatusCode::FORBIDDEN,
            "Permintaan berasal dari origin lain.".into(),
        )
        .into_response();
    }
    let mut response = next.run(request).await;
    let headers = response.headers_mut();
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static("default-src 'self'; script-src 'self'; style-src 'self'; img-src 'self'; connect-src 'self'; frame-ancestors 'none'; base-uri 'none'; form-action 'self'"),
    );
    response
}

#[derive(Debug)]
struct ApiError(StatusCode, String);

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.0, Json(json!({ "error": self.1 }))).into_response()
    }
}

impl From<anyhow::Error> for ApiError {
    fn from(error: anyhow::Error) -> Self {
        if let Some(domain) = error.downcast_ref::<DomainError>() {
            let status = match domain {
                DomainError::Invalid(_) => StatusCode::BAD_REQUEST,
                DomainError::Forbidden => StatusCode::FORBIDDEN,
                DomainError::NotFound => StatusCode::NOT_FOUND,
                DomainError::Conflict(_) => StatusCode::CONFLICT,
            };
            return Self(status, domain.to_string());
        }
        eprintln!("registry: {error:#}");
        Self(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Register belum bisa memproses permintaan.".into(),
        )
    }
}

type ApiResult<T> = Result<T, ApiError>;

async fn background<T: Send + 'static>(
    work: impl FnOnce() -> ApiResult<T> + Send + 'static,
) -> ApiResult<T> {
    spawn_blocking(work).await.map_err(anyhow::Error::from)?
}

fn cookie(headers: &HeaderMap) -> Option<&str> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|header| header.to_str().ok())
        .flat_map(|cookies| cookies.split(';'))
        .filter_map(|item| item.trim().split_once('='))
        .find_map(|(name, value)| (name == COOKIE && value.len() == 64).then_some(value))
}

fn actor(app: &App, headers: &HeaderMap) -> ApiResult<Actor> {
    cookie(headers)
        .and_then(|token| app.sessions.actor(token))
        .ok_or_else(|| {
            ApiError(
                StatusCode::UNAUTHORIZED,
                "Masuk untuk membuka register.".into(),
            )
        })
}

fn check_mutation(headers: &HeaderMap) -> ApiResult<()> {
    if headers
        .get("x-registry-intent")
        .and_then(|value| value.to_str().ok())
        == Some("write")
    {
        return Ok(());
    }
    Err(ApiError(
        StatusCode::FORBIDDEN,
        "Permintaan perubahan harus berasal dari register.".into(),
    ))
}

async fn config(State(app): State<App>) -> Json<serde_json::Value> {
    Json(json!({"demo": app.demo}))
}

async fn session(State(app): State<App>, headers: HeaderMap) -> ApiResult<Json<Actor>> {
    Ok(Json(actor(&app, &headers)?))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Credentials {
    username: String,
    password: String,
}

enum Login {
    Accepted(Actor),
    Refused,
    Blocked(Duration),
}

fn check_login(
    store: &Store,
    limiter: &LoginLimiter,
    check: &PasswordCheck,
    credentials: &Credentials,
) -> anyhow::Result<Login> {
    let username = credentials.username.trim();
    let user = store.user(username)?;
    if let Some(wait) = limiter.admit(username, user.is_some(), Instant::now())? {
        return Ok(Login::Blocked(wait));
    }
    let Some(actor) = check.actor(user, &credentials.password) else {
        return Ok(Login::Refused);
    };
    limiter.reset(username);
    Ok(Login::Accepted(actor))
}

fn login_blocked(wait: Duration) -> Response {
    let seconds = wait.as_millis().div_ceil(1000);
    (
        StatusCode::TOO_MANY_REQUESTS,
        [(header::RETRY_AFTER, seconds.to_string())],
        Json(json!({ "error": format!(
            "Terlalu banyak percobaan masuk untuk akun ini. Coba lagi dalam {} menit.",
            seconds.div_ceil(60)
        ) })),
    )
        .into_response()
}

async fn login(
    State(app): State<App>,
    headers: HeaderMap,
    Json(credentials): Json<Credentials>,
) -> ApiResult<Response> {
    check_mutation(&headers)?;
    let store = Arc::clone(&app.store);
    let limiter = Arc::clone(&app.login_limiter);
    let check = Arc::clone(&app.password_check);
    let outcome = if credentials.username.len() > 48 || credentials.password.len() > 256 {
        Login::Refused
    } else {
        let permit = app.password_workers.try_acquire_owned().map_err(|_| {
            ApiError(
                StatusCode::SERVICE_UNAVAILABLE,
                "Layanan masuk sedang sibuk. Coba lagi sebentar.".into(),
            )
        })?;
        background(move || {
            let _permit = permit;
            check_login(&store, &limiter, &check, &credentials).map_err(ApiError::from)
        })
        .await?
    };
    let authenticated = match outcome {
        Login::Accepted(actor) => actor,
        Login::Refused => {
            return Err(ApiError(
                StatusCode::UNAUTHORIZED,
                "Nama pengguna atau kata sandi salah.".into(),
            ));
        }
        Login::Blocked(wait) => return Ok(login_blocked(wait)),
    };

    let token = app.sessions.issue(authenticated.clone())?;
    if let Some(previous) = cookie(&headers) {
        app.sessions.revoke(previous);
    }
    let cookie_header = format!(
        "{COOKIE}={token}; Path=/; HttpOnly; SameSite=Strict; Max-Age={}{}",
        SESSION_AGE.as_secs(),
        app.origin.cookie_suffix()
    );
    Ok(([(header::SET_COOKIE, cookie_header)], Json(authenticated)).into_response())
}

async fn logout(State(app): State<App>, headers: HeaderMap) -> ApiResult<Response> {
    check_mutation(&headers)?;
    if let Some(token) = cookie(&headers) {
        app.sessions.revoke(token);
    }
    let clear = format!(
        "{COOKIE}=; Path=/; HttpOnly; SameSite=Strict; Max-Age=0{}",
        app.origin.cookie_suffix()
    );
    Ok((StatusCode::NO_CONTENT, [(header::SET_COOKIE, clear)]).into_response())
}

async fn cases(State(app): State<App>, headers: HeaderMap) -> ApiResult<Json<RegisterView>> {
    let user = actor(&app, &headers)?;
    let cases = background(move || {
        Ok(app
            .store
            .cases(&user)?
            .into_iter()
            .map(|case| CaseView::new(case, &user))
            .collect())
    })
    .await?;
    Ok(Json(RegisterView {
        today: time::OffsetDateTime::now_utc().date().to_string(),
        cases,
    }))
}

async fn detail(
    State(app): State<App>,
    headers: HeaderMap,
    Path(id): Path<u64>,
) -> ApiResult<Json<DetailView>> {
    let user = actor(&app, &headers)?;
    background(move || {
        let (case, audit) = app.store.detail(id, &user)?;
        Ok(Json(DetailView {
            case: CaseView::new(case, &user),
            audit,
        }))
    })
    .await
}

async fn create_case(
    State(app): State<App>,
    headers: HeaderMap,
    Json(fields): Json<RequestFields>,
) -> ApiResult<(StatusCode, Json<CaseView>)> {
    check_mutation(&headers)?;
    let user = actor(&app, &headers)?;
    background(move || {
        let case = app.store.create_case(&user, fields)?;
        Ok((StatusCode::CREATED, Json(CaseView::new(case, &user))))
    })
    .await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Update {
    revision: u64,
    command: Action,
}

async fn apply(
    State(app): State<App>,
    headers: HeaderMap,
    Path(id): Path<u64>,
    Json(update): Json<Update>,
) -> ApiResult<Json<CaseView>> {
    check_mutation(&headers)?;
    let user = actor(&app, &headers)?;
    background(move || {
        let case = app
            .store
            .apply(&user, id, update.revision, update.command)?;
        Ok(Json(CaseView::new(case, &user)))
    })
    .await
}

async fn export(
    State(app): State<App>,
    headers: HeaderMap,
    Path(id): Path<u64>,
) -> ApiResult<Response> {
    let user = actor(&app, &headers)?;
    background(move || {
        let (case, audit) = app.store.detail(id, &user)?;
        let download = format!("attachment; filename=\"ai-register-{id}.json\"");
        let payload = AuditBundle::new(case, audit);
        Ok(([(header::CONTENT_DISPOSITION, download)], Json(payload)).into_response())
    })
    .await
}

async fn verify_stored_audit(
    State(app): State<App>,
    headers: HeaderMap,
    Path(id): Path<u64>,
) -> ApiResult<Json<Verification>> {
    let user = require_auditor(&app, &headers)?;
    background(move || {
        let (case, audit) = app.store.detail(id, &user)?;
        verify_bundle(&AuditBundle::new(case, audit))
    })
    .await
}

fn require_auditor(app: &App, headers: &HeaderMap) -> ApiResult<Actor> {
    let user = actor(app, headers)?;
    if user.role != Role::Auditor {
        return Err(anyhow::Error::from(DomainError::Forbidden).into());
    }
    Ok(user)
}

fn verify_bundle(bundle: &AuditBundle) -> ApiResult<Json<Verification>> {
    audit::verify(bundle)
        .map(Json)
        .map_err(|error| ApiError(StatusCode::UNPROCESSABLE_ENTITY, format!("{error:#}")))
}

async fn verify_audit(State(app): State<App>, request: Request) -> ApiResult<Json<Verification>> {
    check_mutation(request.headers())?;
    require_auditor(&app, request.headers())?;
    let bytes = to_bytes(request.into_body(), 5 * 1024 * 1024)
        .await
        .map_err(|_| {
            ApiError(
                StatusCode::PAYLOAD_TOO_LARGE,
                "Berkas audit melebihi batas 5 MiB atau tidak dapat dibaca.".into(),
            )
        })?;
    background(move || {
        let bundle: AuditBundle = serde_json::from_slice(&bytes).map_err(|_| {
            ApiError(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Format paket audit JSON tidak valid.".into(),
            )
        })?;
        verify_bundle(&bundle)
    })
    .await
}
