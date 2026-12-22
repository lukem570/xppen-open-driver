//! The `xppen-driver` systemd user service and what it reports.

use std::process::Command;

use xppen_driver::config;

pub const SERVICE: &str = "xppen-driver";

#[derive(Default, Clone)]
pub struct ServiceState {
    pub loaded: bool,
    pub active: String,
    pub enabled: bool,
    /// Profile the running driver reports it is using.
    pub running_profile: Option<String>,
}

pub fn systemctl(args: &[&str]) -> Result<String, String> {
    let out = Command::new("systemctl").arg("--user").args(args).output().map_err(|e| format!("systemctl: {e}"))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

pub fn query_service() -> ServiceState {
    let mut st = ServiceState::default();
    if let Ok(out) = systemctl(&["show", SERVICE, "-p", "LoadState", "-p", "ActiveState", "-p", "UnitFileState"]) {
        for line in out.lines() {
            match line.split_once('=') {
                Some(("LoadState", v)) => st.loaded = v == "loaded",
                Some(("ActiveState", v)) => st.active = v.to_string(),
                Some(("UnitFileState", v)) => st.enabled = v == "enabled",
                _ => {}
            }
        }
    }
    if st.active == "active" {
        st.running_profile = config::state_path()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
    }
    st
}
