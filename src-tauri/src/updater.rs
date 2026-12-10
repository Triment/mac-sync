use serde::{Deserialize, Serialize};

const REPOSITORY: &str = "Triment/mac-sync";

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    name: String,
    body: Option<String>,
    html_url: String,
    published_at: Option<String>,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    browser_download_url: String,
}

#[derive(Serialize)]
pub struct UpdateInfo {
    current_tag: String,
    latest_tag: String,
    latest_name: String,
    release_notes: String,
    release_url: String,
    published_at: Option<String>,
    download_url: Option<String>,
    update_available: bool,
}

fn build_number(tag: &str) -> Option<u64> {
    tag.strip_prefix("build-")?.parse().ok()
}

fn platform_asset(assets: &[Asset]) -> Option<String> {
    #[cfg(target_os = "macos")]
    let suffix = ".dmg";
    #[cfg(target_os = "windows")]
    let suffix = "-setup.exe";
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let suffix = "";
    if suffix.is_empty() {
        return None;
    }
    assets
        .iter()
        .find(|asset| asset.name.ends_with(suffix))
        .map(|asset| asset.browser_download_url.clone())
}

#[tauri::command]
pub async fn check_for_updates() -> Result<UpdateInfo, String> {
    let current_tag = option_env!("SYNC_MAC_RELEASE_TAG")
        .unwrap_or("build-0")
        .to_string();
    let response = reqwest::Client::builder()
        .user_agent("SyncMac-Update-Checker")
        .timeout(std::time::Duration::from_secs(15))
        .build()
        .map_err(|e| e.to_string())?
        .get(format!(
            "https://api.github.com/repos/{REPOSITORY}/releases/latest"
        ))
        .send()
        .await
        .map_err(|e| format!("检查 GitHub Release 失败：{}", e.without_url()))?;
    if !response.status().is_success() {
        return Err(format!("GitHub Release 返回 HTTP {}", response.status()));
    }
    let body = response
        .bytes()
        .await
        .map_err(|_| "读取 GitHub Release 信息失败".to_string())?;
    let release: Release =
        serde_json::from_slice(&body).map_err(|_| "无法解析 GitHub Release 信息".to_string())?;
    if build_number(&release.tag_name).is_none() {
        return Err(format!(
            "Release 标签格式不受支持：{}（预期 build-N）",
            release.tag_name
        ));
    }
    let update_available = build_number(&release.tag_name) > build_number(&current_tag);
    Ok(UpdateInfo {
        current_tag,
        latest_tag: release.tag_name,
        latest_name: release.name,
        release_notes: release.body.unwrap_or_default(),
        release_url: release.html_url,
        published_at: release.published_at,
        download_url: platform_asset(&release.assets),
        update_available,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_build_tags_numerically() {
        assert_eq!(build_number("build-4"), Some(4));
        assert!(build_number("build-12") > build_number("build-9"));
        assert_eq!(build_number("v1.0.0"), None);
    }
}
