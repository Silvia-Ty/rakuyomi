use crate::build_info::get_build_info;
use axum::{
    extract::State,
    routing::{get, post},
    Json, Router,
};
use serde::Deserialize;
use shared::log_err::LogErr;
use shared::usecases::{check_update, install_update};

use crate::state::State as AppState;
use crate::AppError;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/update/check", get(check_for_updates))
        .route("/update/bridge-version", get(bridge_version_handler))
        .route("/update/install", post(install_update_handler))
}

/// Reads the version the Rakuyomi Bridge app writes to `bridge_version` in
/// the server home folder when it starts the server. `None` outside the
/// Bridge, or with a Bridge too old to write the file.
fn installed_bridge_version(state: &AppState) -> Option<String> {
    let home_path = state.settings_path.parent()?;
    let version = std::fs::read_to_string(home_path.join("bridge_version"))
        .log_ok("reading bridge version")?;
    let version = version.trim();
    (!version.is_empty()).then(|| version.to_string())
}

async fn check_for_updates(
    State(state): State<AppState>,
) -> Result<Json<check_update::CheckUpdateResponse>, crate::AppError> {
    let build_info = get_build_info()
        .ok_or_else(|| AppError::Other(anyhow::anyhow!("Could not get build info")))?;

    let response =
        check_update::check_update(build_info.version, installed_bridge_version(&state)).await?;
    Ok(Json(response))
}

async fn bridge_version_handler(State(state): State<AppState>) -> Json<Option<String>> {
    Json(installed_bridge_version(&state))
}

#[derive(Deserialize)]
struct InstallUpdateRequest {
    version: String,
}

#[axum_macros::debug_handler]
async fn install_update_handler(
    Json(request): Json<InstallUpdateRequest>,
) -> Result<Json<()>, crate::AppError> {
    let build_info = get_build_info()
        .ok_or_else(|| AppError::Other(anyhow::anyhow!("Could not get build info")))?;

    install_update::install_update(request.version, build_info.build).await?;
    Ok(Json(()))
}
