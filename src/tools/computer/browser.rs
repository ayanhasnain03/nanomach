use std::process::Command;

use crate::tools::traits::ToolError;

pub fn open_url(url: &str, browser: &str) -> Result<String, ToolError> {
    let url = url.trim();
    if url.is_empty() {
        return Err(ToolError::InvalidArgs("url must not be empty".into()));
    }
    if url.contains('\0') {
        return Err(ToolError::InvalidArgs("url contains NUL".into()));
    }
    if !(url.starts_with("http://") || url.starts_with("https://") || url.starts_with("chrome://"))
    {
        return Err(ToolError::InvalidArgs(
            "url must start with http://, https://, or chrome://".into(),
        ));
    }

    let browser = browser.trim().to_ascii_lowercase();
    match browser.as_str() {
        "" | "default" => open_default(url),
        "chrome" | "google-chrome" | "chromium" => open_chrome(url),
        other => Err(ToolError::InvalidArgs(format!(
            "unknown browser `{other}` (default|chrome)"
        ))),
    }
}

fn open_default(url: &str) -> Result<String, ToolError> {
    #[cfg(windows)]
    {
        let status = Command::new("cmd")
            .args(["/C", "start", "", url])
            .status()
            .map_err(|e| ToolError::msg(format!("start failed: {e}")))?;
        if !status.success() {
            return Err(ToolError::msg(format!("start exited with {status}")));
        }
        Ok(format!("opened (default browser): {url}"))
    }
    #[cfg(target_os = "macos")]
    {
        let status = Command::new("open")
            .arg(url)
            .status()
            .map_err(|e| ToolError::msg(format!("open failed: {e}")))?;
        if !status.success() {
            return Err(ToolError::msg(format!("open exited with {status}")));
        }
        Ok(format!("opened (default browser): {url}"))
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let status = Command::new("xdg-open")
            .arg(url)
            .status()
            .map_err(|e| ToolError::msg(format!("xdg-open failed: {e}")))?;
        if !status.success() {
            return Err(ToolError::msg(format!("xdg-open exited with {status}")));
        }
        Ok(format!("opened (default browser): {url}"))
    }
}

fn open_chrome(url: &str) -> Result<String, ToolError> {
    #[cfg(windows)]
    {

        let attempts = [
            Command::new("chrome").args(["--new-tab", url]).status(),
            Command::new("cmd")
                .args(["/C", "start", "", "chrome", "--new-tab", url])
                .status(),
        ];
        for attempt in attempts {
            if let Ok(status) = attempt {
                if status.success() {
                    return Ok(format!("opened Chrome new tab: {url}"));
                }
            }
        }

        open_default(url)
    }
    #[cfg(target_os = "macos")]
    {
        let status = Command::new("open")
            .args(["-a", "Google Chrome", url])
            .status()
            .map_err(|e| ToolError::msg(format!("open chrome failed: {e}")))?;
        if status.success() {
            Ok(format!("opened Chrome: {url}"))
        } else {
            open_default(url)
        }
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        for bin in [
            "google-chrome",
            "google-chrome-stable",
            "chromium",
            "chromium-browser",
        ] {
            if let Ok(status) = Command::new(bin).args(["--new-tab", url]).status() {
                if status.success() {
                    return Ok(format!("opened {bin} new tab: {url}"));
                }
            }
        }
        open_default(url)
    }
}
