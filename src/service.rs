use anyhow::Result;
use axum::{
    extract::State,
    http::StatusCode,
    response::IntoResponse,
    routing::{get, post},
    Json, Router,
};
use std::net::SocketAddr;
use tokio::signal;
use tracing::{info, warn};

use crate::db;
use crate::encryption;
use crate::keychain;

type AppState = std::sync::Arc<crate::db::DbPool>;

pub async fn start_service() -> Result<()> {
    info!("Starting envault service on 127.0.0.1:54321");
    
    // Ensure database is initialized
    crate::db::ensure_db_initialized().await?;
    
    // Initialize keychain
    crate::keychain::init_keychain()?;
    
    // Create database pool
    let data_dir = crate::utils::get_data_dir();
    let db_path = data_dir.join("secrets.db");
    let pool = crate::db::init_pool(&db_path).await?;
    let state = std::sync::Arc::new(pool);
    
    // Build router
    let app = Router::new()
        .route("/healthz", get(healthz))
        .route("/get", post(get_secret))
        .route("/set", post(set_secret))
        .route("/delete", post(delete_secret))
        .route("/list", get(list_secrets_handler))
        .with_state(state);
    
    // Start server
    let addr = SocketAddr::from(([127, 0, 0, 1], 54321));
    info!("Server listening on {}", addr);
    
    let listener = tokio::net::TcpListener::bind(&addr).await?;
    axum::serve(listener, app.into_make_service())
        .with_graceful_shutdown(shutdown_signal())
        .await?;
    
    Ok(())
}

pub async fn stop_service() -> Result<()> {
    // TODO: Implement service stop logic
    warn!("Service stop not implemented yet");
    Ok(())
}

pub async fn service_status() -> Result<()> {
    // TODO: Implement service status check
    warn!("Service status check not implemented yet");
    Ok(())
}

async fn healthz() -> impl IntoResponse {
    StatusCode::OK
}

async fn get_secret(
    State(_pool): State<AppState>,
    Json(payload): Json<GetRequest>,
) -> impl IntoResponse {
    match db::get_secret(&payload.name).await {
        Ok(Some((encrypted_data, iv, tag, _created_at))) => {
            match keychain::get_key() {
                Ok(key) => {
                    match encryption::decrypt(&encrypted_data, &iv, &tag, &key) {
                        Ok(plaintext) => Json(GetResponse {
                            success: true,
                            plaintext,
                            error: None,
                        }),
                        Err(e) => Json(GetResponse {
                            success: false,
                            plaintext: String::new(),
                            error: Some(format!("Decryption failed: {}", e)),
                        }),
                    }
                }
                Err(e) => Json(GetResponse {
                    success: false,
                    plaintext: String::new(),
                    error: Some(format!("Failed to get key: {}", e)),
                }),
            }
        }
        Ok(None) => Json(GetResponse {
            success: false,
            plaintext: String::new(),
            error: Some(format!("Secret '{}' not found", payload.name)),
        }),
        Err(e) => Json(GetResponse {
            success: false,
            plaintext: String::new(),
            error: Some(format!("Database error: {}", e)),
        }),
    }
}

async fn set_secret(
    State(_pool): State<AppState>,
    Json(payload): Json<SetRequest>,
) -> impl IntoResponse {
    match keychain::get_key() {
        Ok(key) => {
            let (encrypted_data, iv, tag) = match encryption::encrypt(payload.value.as_bytes(), &key) {
                Ok(result) => result,
                Err(e) => {
                    return Json(SetResponse {
                        success: false,
                        error: Some(format!("Encryption failed: {}", e)),
                    });
                }
            };
            
            match db::insert_secret(&payload.name, &encrypted_data, &iv, &tag).await {
                Ok(()) => Json(SetResponse {
                    success: true,
                    error: None,
                }),
                Err(e) => Json(SetResponse {
                    success: false,
                    error: Some(format!("Database error: {}", e)),
                }),
            }
        }
        Err(e) => Json(SetResponse {
            success: false,
            error: Some(format!("Failed to get key: {}", e)),
        }),
    }
}

async fn delete_secret(
    State(_pool): State<AppState>,
    Json(payload): Json<DeleteRequest>,
) -> impl IntoResponse {
    match db::delete_secret(&payload.name).await {
        Ok(true) => Json(DeleteResponse {
            success: true,
            error: None,
        }),
        Ok(false) => Json(DeleteResponse {
            success: false,
            error: Some(format!("Secret '{}' not found", payload.name)),
        }),
        Err(e) => Json(DeleteResponse {
            success: false,
            error: Some(format!("Database error: {}", e)),
        }),
    }
}

async fn list_secrets_handler(State(_pool): State<AppState>) -> impl IntoResponse {
    match db::list_secrets().await {
        Ok(secrets) => Json(ListResponse {
            success: true,
            secrets: secrets.into_iter().map(|(name, _)| (name, String::new())).collect(),
            error: None,
        }),
        Err(e) => Json(ListResponse {
            success: false,
            secrets: vec![],
            error: Some(format!("Database error: {}", e)),
        }),
    }
}

async fn shutdown_signal() {
    signal::ctrl_c()
        .await
        .expect("Failed to install Ctrl+C handler");
}

#[derive(serde::Deserialize)]
struct GetRequest {
    name: String,
}

#[derive(serde::Serialize)]
struct GetResponse {
    success: bool,
    plaintext: String,
    error: Option<String>,
}

#[derive(serde::Deserialize)]
struct SetRequest {
    name: String,
    value: String,
}

#[derive(serde::Serialize)]
struct SetResponse {
    success: bool,
    error: Option<String>,
}

#[derive(serde::Deserialize)]
struct DeleteRequest {
    name: String,
}

#[derive(serde::Serialize)]
struct DeleteResponse {
    success: bool,
    error: Option<String>,
}

#[derive(serde::Serialize)]
struct ListResponse {
    success: bool,
    secrets: Vec<(String, String)>,
    error: Option<String>,
}
