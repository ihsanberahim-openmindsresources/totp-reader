use std::fs;
use std::path::{Path, PathBuf};

/// Returns the destination directory where totp-reader executable will be installed for CLI use.
/// Windows: %USERPROFILE%\.totp-reader\bin
/// Unix: $HOME/.local/bin
pub fn get_cli_install_dir() -> Result<PathBuf, String> {
    #[cfg(windows)]
    {
        let user_profile = std::env::var("USERPROFILE")
            .map_err(|_| "Could not find USERPROFILE environment variable".to_string())?;
        Ok(PathBuf::from(user_profile).join(".totp-reader").join("bin"))
    }
    #[cfg(not(windows))]
    {
        let home = std::env::var("HOME")
            .map_err(|_| "Could not find HOME environment variable".to_string())?;
        Ok(PathBuf::from(home).join(".local").join("bin"))
    }
}

/// Copies the running executable to the CLI install directory.
pub fn install_binary_to_cli_dir() -> Result<PathBuf, String> {
    let current_exe = std::env::current_exe()
        .map_err(|e| format!("Failed to get current executable path: {e}"))?;

    let install_dir = get_cli_install_dir()?;
    fs::create_dir_all(&install_dir)
        .map_err(|e| format!("Failed to create install directory {:?}: {e}", install_dir))?;

    let file_name = current_exe
        .file_name()
        .unwrap_or_else(|| std::ffi::OsStr::new("totp-reader.exe"));
    let target_path = install_dir.join(file_name);

    // If target is the same as current_exe, no copy needed
    if current_exe != target_path {
        fs::copy(&current_exe, &target_path)
            .map_err(|e| format!("Failed to copy binary to {:?}: {e}", target_path))?;
    }

    Ok(target_path)
}

/// Ensures the CLI install dir is in the user's PATH.
/// On Windows, modifies HKCU\Environment Path via PowerShell or setx.
/// On Unix, ensures ~/.local/bin is instructed.
pub fn add_dir_to_user_path(dir: &Path) -> Result<bool, String> {
    #[cfg(windows)]
    {
        let dir_str = dir.to_str().ok_or("Invalid directory path encoding")?;
        // Check current User PATH via registry or env
        let output = std::process::Command::new("powershell")
            .args([
                "-NoProfile",
                "-Command",
                &format!(
                    "$target = '{}'; \
                     $current = [Environment]::GetEnvironmentVariable('Path', [EnvironmentVariableTarget]::User); \
                     $paths = if ($current) {{ $current.Split(';') }} else {{ @() }}; \
                     if ($paths -contains $target) {{ \
                         Write-Output 'ALREADY_EXISTS' \
                     }} else {{ \
                         $newPath = if ($current) {{ $current.TrimEnd(';') + ';' + $target }} else {{ $target }}; \
                         [Environment]::SetEnvironmentVariable('Path', $newPath, [EnvironmentVariableTarget]::User); \
                         Write-Output 'ADDED' \
                     }}",
                    dir_str.replace('\'', "''")
                ),
            ])
            .output()
            .map_err(|e| format!("Failed to execute PowerShell to configure PATH: {e}"))?;

        let result = String::from_utf8_lossy(&output.stdout).trim().to_string();
        if result.contains("ADDED") {
            Ok(true)
        } else if result.contains("ALREADY_EXISTS") {
            Ok(false)
        } else {
            let err = String::from_utf8_lossy(&output.stderr);
            if !err.is_empty() {
                Err(format!("PowerShell error: {err}"))
            } else {
                Ok(false)
            }
        }
    }
    #[cfg(not(windows))]
    {
        // On Unix, ~/.local/bin is often already in PATH or user shell profiles
        Ok(false)
    }
}

pub const AGENT_SKILL_CONTENT: &str = r#"---
name: totp-reader
description: "Retrieve 2FA / TOTP authentication codes for automated logins and API verifications using the local totp-reader CLI."
---

# TOTP Reader CLI

Use `totp-reader` to fetch 2FA/TOTP verification codes when performing automated logins or testing:

1. List available accounts (JSON format):
   ```bash
   totp-reader --list --json
   ```

2. Fetch current 6-digit TOTP code:
   ```bash
   totp-reader --code <issuer_or_account>
   ```

3. Copy directly to clipboard:
   ```bash
   totp-reader --copy <issuer_or_account>
   ```
"#;

/// Installs the agent skill to known agent skill locations:
/// 1. Antigravity / Gemini CLI: ~/.gemini/antigravity/skills/totp-reader/SKILL.md
/// 2. Claude Code: ~/.claude/skills/totp-reader/SKILL.md
/// 3. Local Workspace: .agents/skills/totp-reader/SKILL.md
pub fn install_agent_skills() -> Vec<PathBuf> {
    let mut installed_paths = Vec::new();

    let mut candidate_dirs: Vec<PathBuf> = Vec::new();

    // 1. User home dirs
    #[cfg(windows)]
    let home_opt = std::env::var("USERPROFILE").ok().map(PathBuf::from);
    #[cfg(not(windows))]
    let home_opt = std::env::var("HOME").ok().map(PathBuf::from);

    if let Some(home) = home_opt {
        // Antigravity global skills
        candidate_dirs.push(home.join(".gemini").join("antigravity").join("skills").join("totp-reader"));
        // Claude Code skills
        candidate_dirs.push(home.join(".claude").join("skills").join("totp-reader"));
    }

    // Local workspace .agents/skills
    candidate_dirs.push(PathBuf::from(".agents").join("skills").join("totp-reader"));

    for dir in candidate_dirs {
        if let Ok(_) = fs::create_dir_all(&dir) {
            let skill_file = dir.join("SKILL.md");
            if fs::write(&skill_file, AGENT_SKILL_CONTENT).is_ok() {
                installed_paths.push(skill_file);
            }
        }
    }

    installed_paths
}

/// Full all-in-one setup runner
pub fn perform_full_installation() -> Result<String, String> {
    let target_bin = install_binary_to_cli_dir()?;
    let path_added = add_dir_to_user_path(target_bin.parent().unwrap_or(Path::new(".")))?;
    let skills = install_agent_skills();

    let mut msg = format!("Installed binary to {:?}.", target_bin);
    if path_added {
        msg.push_str(" Added to User PATH (restart terminal to take effect).");
    } else {
        msg.push_str(" (Already in PATH).");
    }

    if !skills.is_empty() {
        msg.push_str(&format!(" Registered Agent Skill in {} location(s).", skills.len()));
    }

    Ok(msg)
}
