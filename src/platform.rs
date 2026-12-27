pub fn status_line() -> String {
    format!(
        "platform — {} · shell {}",
        platform_label(),
        shell_hint()
    )
}

pub fn platform_label() -> String {
    format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH)
}

pub fn shell_hint() -> &'static str {
    if cfg!(windows) {
        "powershell / cmd"
    } else if cfg!(target_os = "macos") {
        "zsh / bash"
    } else {
        "bash / sh"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn label_non_empty() {
        assert!(!platform_label().is_empty());
    }
}
