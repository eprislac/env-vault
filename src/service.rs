use anyhow::Result;
use axum::{
    extract::Path,
    http::StatusCode,
    response::Json,
    routing::{delete, get, post},
    Router,
};
use daemonize::Daemonize;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::sync::Mutex;
use tracing::{error, info, warn};

const SERVICE_PORT: u16 = 54321;
const SERVICE_ADDR: &str = "127.0.0.1";

#[derive(Serialize, Deserialize)]
struct SecretRequest {
    name: String,
    value: Option<String>,
}

#[derive(Serialize, Deserialize)]
struct SecretResponse {
    success: bool,
    data: Option<String>,
    error: Option<String>,
}

struct AppState {
    #[allow(dead_code)]
    running: Mutex<bool>,
}

fn get_pid_file() -> PathBuf {
    crate::utils::get_data_dir().join("env-vault.pid")
}

fn get_log_file() -> PathBuf {
    crate::utils::get_data_dir().join("service.log")
}

pub async fn start_service(daemon: bool) -> Result<()> {
    crate::db::ensure_db_initialized().await?;
    crate::keychain::init_keychain()?;

    if daemon {
        info!(
            "Starting service in daemon mode on {}:{}",
            SERVICE_ADDR, SERVICE_PORT
        );
        daemonize_service()?;
    } else {
        info!("Starting service on {}:{}", SERVICE_ADDR, SERVICE_PORT);
        write_foreground_pid()?;
    }

    let result = run_service().await;
    if !daemon {
        remove_foreground_pid()?;
    }
    result
}

pub async fn install_service() -> Result<()> {
    #[cfg(target_os = "macos")]
    {
        use std::process::Command;

        remove_legacy_launch_agent().await?;

        const LABEL: &str = "com.env-vault.service";
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .ok_or_else(|| anyhow::anyhow!("HOME is not set"))?;
        let launch_agents = home.join("Library").join("LaunchAgents");
        fs::create_dir_all(&launch_agents)?;

        let data_dir = crate::utils::get_data_dir();
        fs::create_dir_all(&data_dir)?;

        let executable = std::env::current_exe()?.canonicalize()?;
        let plist_path = launch_agents.join(format!("{LABEL}.plist"));
        let plist = launch_agent_plist(&executable, &data_dir, &home);
        fs::write(&plist_path, plist)?;

        let uid = Command::new("id").arg("-u").output()?;
        if !uid.status.success() {
            anyhow::bail!(
                "Could not determine current user ID: {}",
                String::from_utf8_lossy(&uid.stderr).trim()
            );
        }
        let domain = format!("gui/{}", String::from_utf8_lossy(&uid.stdout).trim());
        let target = format!("{domain}/{LABEL}");
        let loaded = Command::new("launchctl")
            .arg("print")
            .arg(&target)
            .output()?;

        let was_loaded = loaded.status.success();
        if was_loaded {
            let unloaded = Command::new("launchctl")
                .arg("bootout")
                .arg(&target)
                .output()?;
            if !unloaded.status.success() {
                anyhow::bail!(
                    "Could not unload existing env-vault LaunchAgent: {}",
                    String::from_utf8_lossy(&unloaded.stderr).trim()
                );
            }
        }

        if get_pid_file().exists() {
            if was_loaded {
                fs::remove_file(get_pid_file())?;
            } else {
                stop_service().await?;
            }
        }

        let loaded = Command::new("launchctl")
            .arg("bootstrap")
            .arg(&domain)
            .arg(&plist_path)
            .output()?;
        if !loaded.status.success() {
            anyhow::bail!(
                "Could not load env-vault LaunchAgent: {}",
                String::from_utf8_lossy(&loaded.stderr).trim()
            );
        }

        let mut healthy = false;
        let mut last_error = None;
        for _ in 0..300 {
            match query_health().await {
                Ok(true) => {
                    healthy = true;
                    break;
                }
                Ok(false) => {}
                Err(error) => last_error = Some(error),
            }
            tokio::time::sleep(std::time::Duration::from_millis(200)).await;
        }

        if !healthy {
            let state = Command::new("launchctl")
                .arg("print")
                .arg(&target)
                .output()?;
            let health_error = last_error
                .map(|error| error.to_string())
                .unwrap_or_else(|| "health endpoint did not become ready".to_string());
            let launchctl_details = if state.status.success() {
                String::from_utf8_lossy(&state.stdout)
                    .lines()
                    .take(12)
                    .collect::<Vec<_>>()
                    .join("\n")
            } else {
                String::from_utf8_lossy(&state.stderr).trim().to_string()
            };
            anyhow::bail!(
                "Env-Vault LaunchAgent loaded but service did not become healthy within 60 seconds: \
                 {health_error}. \
                 Check {} and {}. launchctl: {}",
                data_dir.join("env-vault.log").display(),
                data_dir.join("service-error.log").display(),
                launchctl_details
            );
        }

        println!(
            "Installed and verified env-vault LaunchAgent at {}",
            plist_path.display()
        );
        Ok(())
    }

    #[cfg(not(target_os = "macos"))]
    {
        anyhow::bail!("The login service installer is currently supported on macOS only");
    }
}

pub async fn ensure_service_installed() -> Result<()> {
    #[cfg(target_os = "macos")]
    {
        remove_legacy_launch_agent().await?;
        if matches!(query_health().await, Ok(true)) {
            return Ok(());
        }

        install_service().await
    }

    #[cfg(not(target_os = "macos"))]
    {
        Ok(())
    }
}

async fn remove_legacy_launch_agent() -> Result<()> {
    #[cfg(target_os = "macos")]
    {
        use std::process::Command;

        const LEGACY_LABEL: &str = "com.envault.service";
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .ok_or_else(|| anyhow::anyhow!("HOME is not set"))?;
        let plist_path = home
            .join("Library")
            .join("LaunchAgents")
            .join(format!("{LEGACY_LABEL}.plist"));
        let uid = Command::new("id").arg("-u").output()?;
        if !uid.status.success() {
            anyhow::bail!(
                "Could not determine current user ID: {}",
                String::from_utf8_lossy(&uid.stderr).trim()
            );
        }

        let domain = format!("gui/{}", String::from_utf8_lossy(&uid.stdout).trim());
        let target = format!("{domain}/{LEGACY_LABEL}");
        let loaded = Command::new("launchctl")
            .arg("print")
            .arg(&target)
            .output()?;
        if loaded.status.success() {
            let unloaded = Command::new("launchctl")
                .arg("bootout")
                .arg(&target)
                .output()?;
            if !unloaded.status.success() {
                anyhow::bail!(
                    "Could not unload the previous env-vault LaunchAgent: {}",
                    String::from_utf8_lossy(&unloaded.stderr).trim()
                );
            }

            let mut stopped = false;
            for _ in 0..100 {
                if !matches!(query_health().await, Ok(true)) {
                    stopped = true;
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_millis(100)).await;
            }
            if !stopped {
                anyhow::bail!("The previous env-vault service did not stop after unloading");
            }
            let pid_file = get_pid_file();
            if pid_file.exists() {
                fs::remove_file(pid_file)?;
            }
        }

        if plist_path.exists() {
            fs::remove_file(plist_path)?;
        }
    }

    Ok(())
}

pub struct UninstallPlan {
    pub data_roots: Vec<PathBuf>,
    launch_agent_plists: Vec<PathBuf>,
}

pub async fn prepare_uninstall() -> Result<UninstallPlan> {
    #[cfg(target_os = "macos")]
    {
        use std::process::Command;

        const LABELS: [&str; 2] = ["com.env-vault.service", "com.envault.service"];
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .ok_or_else(|| anyhow::anyhow!("HOME is not set"))?;
        let launch_agents = home.join("Library").join("LaunchAgents");
        let launch_agent_plists = LABELS
            .iter()
            .map(|label| launch_agents.join(format!("{label}.plist")))
            .collect::<Vec<_>>();

        let mut data_roots = Vec::new();
        for plist in &launch_agent_plists {
            if plist.exists() {
                if let Some(root) = data_root_from_plist(plist)? {
                    if !data_roots.contains(&root) {
                        data_roots.push(root);
                    }
                }
            }
        }

        let uid = Command::new("id").arg("-u").output()?;
        if !uid.status.success() {
            anyhow::bail!(
                "Could not determine current user ID: {}",
                String::from_utf8_lossy(&uid.stderr).trim()
            );
        }
        let domain = format!("gui/{}", String::from_utf8_lossy(&uid.stdout).trim());
        for label in LABELS {
            unload_launch_agent(&domain, label).await?;
        }

        for directory in crate::utils::app_data_directories(&data_roots) {
            stop_service_process(&directory.join("env-vault.pid"))?;
        }

        if matches!(query_health().await, Ok(true)) {
            anyhow::bail!("The env-vault service is still responding; refusing to delete its data");
        }

        Ok(UninstallPlan {
            data_roots,
            launch_agent_plists,
        })
    }

    #[cfg(not(target_os = "macos"))]
    {
        anyhow::bail!("Complete uninstall is currently supported on macOS only")
    }
}

pub fn finish_uninstall(plan: UninstallPlan) -> Result<()> {
    for plist in plan.launch_agent_plists {
        match fs::symlink_metadata(&plist) {
            Ok(_) => fs::remove_file(plist)?,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
    }
    Ok(())
}

#[cfg(target_os = "macos")]
async fn unload_launch_agent(domain: &str, label: &str) -> Result<()> {
    use std::process::Command;

    let target = format!("{domain}/{label}");
    if !launch_agent_loaded(&target)? {
        return Ok(());
    }

    let unloaded = Command::new("launchctl")
        .arg("bootout")
        .arg(&target)
        .output()?;
    if !unloaded.status.success() {
        anyhow::bail!(
            "Could not unload LaunchAgent {label}: {}",
            String::from_utf8_lossy(&unloaded.stderr).trim()
        );
    }

    for _ in 0..100 {
        if !launch_agent_loaded(&target)? {
            return Ok(());
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }

    anyhow::bail!("LaunchAgent {label} remained loaded after bootout")
}

#[cfg(target_os = "macos")]
fn launch_agent_loaded(target: &str) -> Result<bool> {
    use std::process::Command;

    let output = Command::new("launchctl")
        .arg("print")
        .arg(target)
        .output()?;
    if output.status.success() {
        return Ok(true);
    }

    let details = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stderr),
        String::from_utf8_lossy(&output.stdout)
    );
    if details.contains("Could not find service") || details.contains("No such process") {
        Ok(false)
    } else {
        anyhow::bail!("Could not inspect LaunchAgent {target}: {}", details.trim())
    }
}

#[cfg(target_os = "macos")]
fn data_root_from_plist(plist: &std::path::Path) -> Result<Option<PathBuf>> {
    use std::process::Command;

    let output = Command::new("/usr/libexec/PlistBuddy")
        .arg("-c")
        .arg("Print :EnvironmentVariables:XDG_DATA_HOME")
        .arg(plist)
        .output()?;
    if !output.status.success() {
        let error = format!(
            "{}{}",
            String::from_utf8_lossy(&output.stderr),
            String::from_utf8_lossy(&output.stdout)
        );
        if error.contains("Does Not Exist") {
            return Ok(None);
        }
        anyhow::bail!(
            "Could not read the data directory from {}: {}",
            plist.display(),
            error.trim()
        );
    }

    let root = PathBuf::from(String::from_utf8_lossy(&output.stdout).trim());
    if !root.is_absolute() {
        anyhow::bail!(
            "LaunchAgent {} contains a non-absolute XDG_DATA_HOME",
            plist.display()
        );
    }
    Ok(Some(root))
}

#[cfg(target_os = "macos")]
fn stop_service_process(pid_file: &std::path::Path) -> Result<()> {
    use std::process::Command;

    if !pid_file.exists() {
        return Ok(());
    }

    let pid: u32 = fs::read_to_string(pid_file)?.trim().parse()?;
    if pid == 0 || pid == std::process::id() {
        anyhow::bail!("Refusing to stop invalid service PID {pid}");
    }

    let Some(command_line) = service_process_command(pid)? else {
        fs::remove_file(pid_file)?;
        return Ok(());
    };
    if !is_env_vault_service(pid, &command_line)? {
        anyhow::bail!(
            "PID file {} refers to another process; refusing to stop it",
            pid_file.display()
        );
    }

    let stopped = Command::new("kill")
        .arg("-TERM")
        .arg(pid.to_string())
        .output()?;
    if !stopped.status.success() && service_process_command(pid)?.is_some() {
        anyhow::bail!(
            "Could not stop env-vault service PID {pid}: {}",
            String::from_utf8_lossy(&stopped.stderr).trim()
        );
    }

    for _ in 0..50 {
        if service_process_command(pid)?.is_none() {
            fs::remove_file(pid_file)?;
            return Ok(());
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    anyhow::bail!("env-vault service PID {pid} did not stop; data was left intact")
}

#[cfg(target_os = "macos")]
fn service_process_command(pid: u32) -> Result<Option<String>> {
    use std::process::Command;

    let output = Command::new("ps")
        .arg("-p")
        .arg(pid.to_string())
        .arg("-o")
        .arg("command=")
        .output()?;
    if !output.status.success() {
        return Ok(None);
    }
    let command = String::from_utf8_lossy(&output.stdout).trim().to_string();
    Ok((!command.is_empty()).then_some(command))
}

#[cfg(target_os = "macos")]
fn is_env_vault_service(pid: u32, command_line: &str) -> Result<bool> {
    use std::process::Command;

    let output = Command::new("ps")
        .arg("-p")
        .arg(pid.to_string())
        .arg("-o")
        .arg("comm=")
        .output()?;
    if !output.status.success() {
        return Ok(false);
    }

    let executable = String::from_utf8_lossy(&output.stdout);
    let name = std::path::Path::new(executable.trim())
        .file_name()
        .map(|name| name.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let command = command_line.to_lowercase();
    Ok((name == "env-vault" || name == "envault")
        && command.contains("service")
        && command.contains("start"))
}

fn launch_agent_plist(
    executable: &std::path::Path,
    data_dir: &std::path::Path,
    home: &std::path::Path,
) -> String {
    let executable = xml_escape(&executable.to_string_lossy());
    let stdout = xml_escape(&data_dir.join("service.log").to_string_lossy());
    let stderr = xml_escape(&data_dir.join("service-error.log").to_string_lossy());
    let home = xml_escape(&home.to_string_lossy());
    let data_root = xml_escape(&data_dir.parent().unwrap_or(data_dir).to_string_lossy());

    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>Label</key>
    <string>com.env-vault.service</string>
    <key>ProgramArguments</key>
    <array>
        <string>{executable}</string>
        <string>service</string>
        <string>start</string>
    </array>
    <key>EnvironmentVariables</key>
    <dict>
        <key>HOME</key>
        <string>{home}</string>
        <key>XDG_DATA_HOME</key>
        <string>{data_root}</string>
    </dict>
    <key>RunAtLoad</key>
    <true/>
    <key>StandardOutPath</key>
    <string>{stdout}</string>
    <key>StandardErrorPath</key>
    <string>{stderr}</string>
</dict>
</plist>
"#
    )
}

fn xml_escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

fn write_foreground_pid() -> Result<()> {
    let pid_file = get_pid_file();
    if let Some(parent) = pid_file.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(pid_file, std::process::id().to_string())?;
    Ok(())
}

fn remove_foreground_pid() -> Result<()> {
    let pid_file = get_pid_file();
    if pid_file.exists() {
        let pid = fs::read_to_string(&pid_file)?;
        if pid.trim() == std::process::id().to_string() {
            fs::remove_file(pid_file)?;
        }
    }
    Ok(())
}

fn daemonize_service() -> Result<()> {
    let pid_file = get_pid_file();
    let log_file = get_log_file();

    // Ensure parent directories exist
    if let Some(parent) = pid_file.parent() {
        fs::create_dir_all(parent)?;
    }

    let daemonize = Daemonize::new()
        .pid_file(&pid_file)
        .chown_pid_file(true)
        .stdout(fs::File::create(&log_file)?)
        .stderr(fs::File::create(&log_file)?);

    match daemonize.start() {
        Ok(_) => {
            println!(
                "Service started in background (PID: {}, Log: {})",
                pid_file.display(),
                log_file.display()
            );
            info!("Service daemonized successfully");
            Ok(())
        }
        Err(e) => {
            error!("Failed to daemonize service: {}", e);
            Err(anyhow::anyhow!("Failed to daemonize service: {}", e))
        }
    }
}

async fn run_service() -> Result<()> {
    let state = Arc::new(AppState {
        running: Mutex::new(true),
    });

    let app = Router::new()
        .route("/healthz", get(healthz))
        .route("/get/:name", get(get_secret))
        .route("/set", post(set_secret))
        .route("/list", get(list_secrets))
        .route("/delete/:name", delete(delete_secret))
        .with_state(state);

    let listener =
        tokio::net::TcpListener::bind(format!("{}:{}", SERVICE_ADDR, SERVICE_PORT)).await?;

    info!("Service listening on {}:{}", SERVICE_ADDR, SERVICE_PORT);

    axum::serve(listener, app).await?;

    Ok(())
}

pub async fn stop_service() -> Result<()> {
    let pid_file = get_pid_file();

    if !pid_file.exists() {
        warn!("No PID file found at {}", pid_file.display());
        println!("Service is not running (no PID file found)");
        return Ok(());
    }

    // Read the PID from the file
    let pid_str = fs::read_to_string(&pid_file)?;
    let pid: u32 = pid_str.trim().parse()?;

    info!("Stopping service with PID: {}", pid);

    // Send SIGTERM to the process
    #[cfg(unix)]
    {
        use std::process::Command;
        Command::new("kill")
            .arg("-TERM")
            .arg(pid.to_string())
            .output()?;
        println!("Sent SIGTERM to service (PID: {})", pid);
    }

    // Remove the PID file
    fs::remove_file(&pid_file)?;
    info!("Service stopped successfully");

    Ok(())
}

pub async fn service_status() -> Result<()> {
    let pid_file = get_pid_file();

    if !pid_file.exists() {
        println!("Service: NOT RUNNING (no PID file found)");
        info!("Service status check: not running");
        return Ok(());
    }

    let pid_str = fs::read_to_string(&pid_file)?;
    let pid: u32 = pid_str.trim().parse()?;

    // Check if process is actually running
    #[cfg(unix)]
    {
        use std::process::Command;
        let output = Command::new("kill")
            .arg("-0")
            .arg(pid.to_string())
            .output()?;

        if output.status.success() {
            println!("Service: RUNNING (PID: {})", pid);
            println!("Address: {}:{}", SERVICE_ADDR, SERVICE_PORT);

            // Try to query the healthz endpoint
            match query_health().await {
                Ok(healthy) => {
                    if healthy {
                        println!("Status: ✅ HEALTHY");
                    } else {
                        println!("Status: ⚠️  UNHEALTHY");
                    }
                }
                Err(_) => {
                    println!("Status: ⚠️  UNREACHABLE");
                }
            }
            info!("Service status check: running (PID: {})", pid);
        } else {
            println!("Service: DEAD (stale PID file)");
            println!("Cleaning up stale PID file...");
            fs::remove_file(&pid_file)?;
            info!("Service status check: dead/stale");
        }
    }

    #[cfg(not(unix))]
    {
        println!(
            "Service: RUNNING (PID: {}) [status check limited on this platform]",
            pid
        );
    }

    Ok(())
}

async fn query_health() -> Result<bool> {
    let url = format!("http://{}:{}/healthz", SERVICE_ADDR, SERVICE_PORT);
    let client = reqwest::Client::new();
    let response = client
        .get(&url)
        .timeout(std::time::Duration::from_secs(2))
        .send()
        .await?;
    Ok(response.status().is_success())
}

// Handler functions
async fn healthz() -> (StatusCode, Json<serde_json::Value>) {
    (
        StatusCode::OK,
        Json(json!({"status": "healthy", "version": "0.1.0"})),
    )
}

async fn get_secret(Path(name): Path<String>) -> (StatusCode, Json<SecretResponse>) {
    match crate::db::get_secret(&name).await {
        Ok(Some((encrypted_data, iv, tag, _))) => match crate::keychain::get_key() {
            Ok(key) => match crate::encryption::decrypt(&encrypted_data, &iv, &tag, &key) {
                Ok(plaintext) => {
                    info!("Retrieved secret: {}", name);
                    (
                        StatusCode::OK,
                        Json(SecretResponse {
                            success: true,
                            data: Some(plaintext),
                            error: None,
                        }),
                    )
                }
                Err(e) => {
                    error!("Decryption failed for secret {}: {}", name, e);
                    (
                        StatusCode::INTERNAL_SERVER_ERROR,
                        Json(SecretResponse {
                            success: false,
                            data: None,
                            error: Some(format!("Decryption failed: {}", e)),
                        }),
                    )
                }
            },
            Err(e) => {
                error!("Failed to get encryption key: {}", e);
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(SecretResponse {
                        success: false,
                        data: None,
                        error: Some(format!("Failed to get encryption key: {}", e)),
                    }),
                )
            }
        },
        Ok(None) => {
            info!("Secret not found: {}", name);
            (
                StatusCode::NOT_FOUND,
                Json(SecretResponse {
                    success: false,
                    data: None,
                    error: Some(format!("Secret '{}' not found", name)),
                }),
            )
        }
        Err(e) => {
            error!("Database error retrieving secret {}: {}", name, e);
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(SecretResponse {
                    success: false,
                    data: None,
                    error: Some(format!("Database error: {}", e)),
                }),
            )
        }
    }
}

async fn set_secret(Json(payload): Json<SecretRequest>) -> (StatusCode, Json<SecretResponse>) {
    if payload.name.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(SecretResponse {
                success: false,
                data: None,
                error: Some("Secret name cannot be empty".to_string()),
            }),
        );
    }

    let value = payload.value.unwrap_or_default();

    match crate::keychain::get_key() {
        Ok(key) => match crate::encryption::encrypt(value.as_bytes(), &key) {
            Ok((encrypted_data, iv, tag)) => {
                match crate::db::insert_secret(&payload.name, &encrypted_data, &iv, &tag).await {
                    Ok(_) => {
                        info!("Set secret: {}", payload.name);
                        (
                            StatusCode::OK,
                            Json(SecretResponse {
                                success: true,
                                data: Some(format!("Secret '{}' saved", payload.name)),
                                error: None,
                            }),
                        )
                    }
                    Err(e) => {
                        error!("Failed to save secret {}: {}", payload.name, e);
                        (
                            StatusCode::INTERNAL_SERVER_ERROR,
                            Json(SecretResponse {
                                success: false,
                                data: None,
                                error: Some(format!("Failed to save secret: {}", e)),
                            }),
                        )
                    }
                }
            }
            Err(e) => {
                error!("Encryption failed: {}", e);
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(SecretResponse {
                        success: false,
                        data: None,
                        error: Some(format!("Encryption failed: {}", e)),
                    }),
                )
            }
        },
        Err(e) => {
            error!("Failed to get encryption key: {}", e);
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(SecretResponse {
                    success: false,
                    data: None,
                    error: Some(format!("Failed to get encryption key: {}", e)),
                }),
            )
        }
    }
}

async fn list_secrets() -> (StatusCode, Json<serde_json::Value>) {
    match crate::db::list_secrets().await {
        Ok(secrets) => {
            let secret_names: Vec<String> = secrets.into_iter().map(|(name, _)| name).collect();
            info!("Listed {} secrets", secret_names.len());
            (
                StatusCode::OK,
                Json(json!({
                    "success": true,
                    "count": secret_names.len(),
                    "secrets": secret_names
                })),
            )
        }
        Err(e) => {
            error!("Failed to list secrets: {}", e);
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({
                    "success": false,
                    "error": format!("Failed to list secrets: {}", e)
                })),
            )
        }
    }
}

async fn delete_secret(Path(name): Path<String>) -> (StatusCode, Json<SecretResponse>) {
    match crate::db::delete_secret(&name).await {
        Ok(true) => {
            info!("Deleted secret: {}", name);
            (
                StatusCode::OK,
                Json(SecretResponse {
                    success: true,
                    data: Some(format!("Secret '{}' deleted", name)),
                    error: None,
                }),
            )
        }
        Ok(false) => {
            info!("Secret not found for deletion: {}", name);
            (
                StatusCode::NOT_FOUND,
                Json(SecretResponse {
                    success: false,
                    data: None,
                    error: Some(format!("Secret '{}' not found", name)),
                }),
            )
        }
        Err(e) => {
            error!("Failed to delete secret {}: {}", name, e);
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(SecretResponse {
                    success: false,
                    data: None,
                    error: Some(format!("Failed to delete secret: {}", e)),
                }),
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn launch_agent_escapes_paths_and_starts_service_at_login() {
        let plist = launch_agent_plist(
            std::path::Path::new("/Applications/Env-Vault & Tools/env-vault"),
            std::path::Path::new("/Users/test/.local/share/env-vault"),
            std::path::Path::new("/Users/test"),
        );

        assert!(plist.contains("/Applications/Env-Vault &amp; Tools/env-vault"));
        assert!(plist.contains(
            "<key>XDG_DATA_HOME</key>\n        <string>/Users/test/.local/share</string>"
        ));
        assert!(plist.contains("<key>RunAtLoad</key>\n    <true/>"));
        assert!(plist.contains("<string>service</string>\n        <string>start</string>"));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn launch_agent_plist_is_valid_macos_property_list() {
        let plist = launch_agent_plist(
            std::path::Path::new("/usr/local/bin/env-vault"),
            std::path::Path::new("/Users/test/.local/share/env-vault"),
            std::path::Path::new("/Users/test"),
        );
        let file = tempfile::NamedTempFile::new().unwrap();
        fs::write(file.path(), plist).unwrap();

        let output = std::process::Command::new("plutil")
            .arg("-lint")
            .arg(file.path())
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "plutil rejected the generated agent: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn uninstall_finds_xdg_data_home_in_launch_agent() {
        let plist = launch_agent_plist(
            std::path::Path::new("/usr/local/bin/env-vault"),
            std::path::Path::new("/Users/test/custom-data/env-vault"),
            std::path::Path::new("/Users/test"),
        );
        let file = tempfile::NamedTempFile::new().unwrap();
        fs::write(file.path(), plist).unwrap();

        assert_eq!(
            data_root_from_plist(file.path()).unwrap(),
            Some(PathBuf::from("/Users/test/custom-data"))
        );
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn uninstall_handles_launch_agent_without_data_home_override() {
        let file = tempfile::NamedTempFile::new().unwrap();
        fs::write(
            file.path(),
            r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict><key>Label</key><string>legacy</string></dict></plist>"#,
        )
        .unwrap();

        assert_eq!(data_root_from_plist(file.path()).unwrap(), None);
    }
}
