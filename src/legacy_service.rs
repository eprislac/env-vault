use anyhow::Result;
use std::fs;
use std::path::PathBuf;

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
pub async fn cleanup_legacy_service() -> Result<()> {
    const LABELS: [&str; 2] = ["com.env-vault.service", "com.envault.service"];
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .ok_or_else(|| anyhow::anyhow!("HOME is not set"))?;
    let launch_agents = home.join("Library").join("LaunchAgents");
    let has_launch_agent = LABELS
        .iter()
        .any(|label| launch_agents.join(format!("{label}.plist")).exists());
    let has_pid_file = crate::utils::app_data_directories(&[])
        .iter()
        .any(|directory| directory.join("env-vault.pid").exists());
    if !has_launch_agent && !has_pid_file {
        return Ok(());
    }

    let plan = prepare_uninstall().await?;
    crate::keychain::remove_legacy_api_token_entry()?;
    finish_uninstall(plan)
}

#[cfg(not(target_os = "macos"))]
pub async fn cleanup_legacy_service() -> Result<()> {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_os = "macos")]
    #[test]
    fn uninstall_finds_xdg_data_home_in_launch_agent() {
        let plist = r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict><key>EnvironmentVariables</key><dict><key>XDG_DATA_HOME</key><string>/Users/test/custom-data</string></dict></dict></plist>"#;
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
