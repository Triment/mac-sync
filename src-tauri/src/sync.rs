use crate::{db, login};
use encoding_rs::GBK;
use reqwest::multipart;
use serde::Serialize;
use std::sync::Mutex;
use std::time::Instant;
use tauri::State;

#[derive(Debug, Clone, Serialize)]
pub struct SyncResult {
    pub success: bool,
    pub status: u16,
    /// 本次同步的 MAC 条数
    pub count: usize,
    /// 服务器响应（已按 GB2312 解码）
    pub response: String,
    /// 耗时（毫秒）
    pub duration_ms: u128,
    pub error: Option<String>,
}

/// 生成 mac.conf 内容（与 absort.js 一致：`{mac} {工号}-{姓名}`，换行分隔）
pub fn build_conf(records: &[db::MacRecord]) -> String {
    records
        .iter()
        .map(|r| format!("{} {}-{}", r.mac, r.staff_id, r.name))
        .collect::<Vec<_>>()
        .join("\n")
}

#[tauri::command]
pub async fn sync_now(state: State<'_, Mutex<rusqlite::Connection>>) -> Result<SyncResult, String> {
    // 先在锁内取出设置与数据，避免长时间占用数据库锁
    let (settings, records) = {
        let conn = state.lock().map_err(|e| e.to_string())?;
        let settings = db::read_settings(&conn);
        let records = conn
            .prepare("SELECT id, mac, name, staff_id, remark, created_at, updated_at FROM mac_records ORDER BY id")
            .and_then(|mut stmt| {
                stmt.query_map([], |row| {
                    Ok(db::MacRecord {
                        id: row.get(0)?,
                        mac: row.get(1)?,
                        name: row.get(2)?,
                        staff_id: row.get(3)?,
                        remark: row.get(4)?,
                        created_at: row.get(5)?,
                        updated_at: row.get(6)?,
                    })
                })
                .map(|rows| rows.flatten().collect::<Vec<_>>())
            })
            .map_err(|e| e.to_string())?;
        (settings, records)
    };

    let result = do_sync(&settings, &records).await;

    // 写同步日志
    if let Ok(conn) = state.lock() {
        db::write_sync_log(
            &conn,
            result.success,
            result.count as i64,
            result.error.as_deref().unwrap_or("ok"),
            &result.response,
        );
    }
    Ok(result)
}

async fn do_sync(settings: &serde_json::Value, records: &[db::MacRecord]) -> SyncResult {
    let start = Instant::now();
    let count = records.len();
    let fail = |err: String| SyncResult {
        success: false,
        status: 0,
        count,
        response: String::new(),
        duration_ms: start.elapsed().as_millis(),
        error: Some(err),
    };

    let server_url = match login::server_url(settings) {
        Ok(url) => url,
        Err(e) => return fail(e),
    };
    if records.is_empty() {
        return fail("本地没有 MAC 数据，请先添加或导入".into());
    }

    let client = match login::client() {
        Ok(client) => client,
        Err(e) => return fail(e),
    };
    let session = match login::authenticate(&client, &server_url, settings).await {
        Ok(session) => session,
        Err(e) => return fail(e),
    };

    // 新版设备把会话落在 Set-Cookie；reqwest Cookie Store 会在登录、首页、
    // webmain 和上传之间自动复用它。保留 Auth-Token 仅用于兼容旧接口。

    // 浏览器登录后会先打开 webmain，再调用 ajax_freemac。设备 httpd
    // 会在这个页面请求中建立/校验 Auth-Token 对应的应用上下文；直接
    // POST 上传会被旧固件返回 302 directed。
    let origin = match reqwest::Url::parse(&server_url) {
        Ok(url) => url.origin().ascii_serialization(),
        Err(_) => return fail("服务器地址无效".into()),
    };
    let root_url = format!("{server_url}/");
    let root = match client
        .get(&root_url)
        .header("Auth-Token", session.token.clone())
        .header(
            "Accept",
            "text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8",
        )
        .header("Referer", format!("{server_url}/login/login.cgi"))
        .send()
        .await
    {
        Ok(response) => response,
        Err(e) => return fail(format!("打开设备首页失败: {}", e.without_url())),
    };
    if !root.status().is_success() {
        return fail(format!(
            "登录令牌未通过设备首页校验（HTTP {}）",
            root.status().as_u16()
        ));
    }
    let webmain_url = format!("{server_url}/cgi-bin/App/webauth2.0/webmain");
    let webmain = match client
        .get(&webmain_url)
        .header("Auth-Token", session.token.clone())
        .header("Origin", origin.clone())
        .header(
            "Accept",
            "text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8",
        )
        .header("Referer", format!("{server_url}/"))
        .send()
        .await
    {
        Ok(response) => response,
        Err(e) => return fail(format!("打开 MAC 管理页面失败: {}", e.without_url())),
    };
    if !webmain.status().is_success() {
        let location = webmain
            .headers()
            .get(reqwest::header::LOCATION)
            .and_then(|value| value.to_str().ok())
            .unwrap_or("（未返回 Location）")
            .split(['?', '#'])
            .next()
            .unwrap_or_default();
        return fail(format!(
            "登录令牌未通过 MAC 管理页面校验（HTTP {}，跳转到 {location}）",
            webmain.status().as_u16()
        ));
    }

    // 2. 生成 mac.conf 内容并编码为 GB2312
    let conf = build_conf(records);
    let (conf_bytes, _, had_errors) = GBK.encode(&conf);
    if had_errors {
        return fail("mac.conf 内容包含无法编码为 GB2312 的字符".into());
    }

    // 3. 上传（multipart，字段与 absort.js 中的抓包一致）
    let fake_path = multipart::Part::text("C:\\fakepath\\mac.conf");
    let action_part = multipart::Part::text("import_freemac");
    let type_part = multipart::Part::text("cover");
    let file_part = multipart::Part::bytes(conf_bytes.into_owned())
        .file_name("mac.conf")
        .mime_str("application/octet-stream")
        .unwrap();
    let form = multipart::Form::new()
        .part("file", fake_path)
        .part("action", action_part)
        .part("type", type_part)
        .part("file", file_part);

    let upload_url = format!("{server_url}/cgi-bin/App/webauth2.0/ajax_freemac");
    let upload_res = client
        .post(&upload_url)
        .header("Auth-Token", session.token)
        .header("Origin", origin)
        .header("X-Requested-With", "XMLHttpRequest")
        .header("Accept", "application/json, text/javascript, */*; q=0.01")
        .header(
            "Referer",
            format!("{server_url}/cgi-bin/App/webauth2.0/webmain"),
        )
        .multipart(form)
        .send()
        .await;

    let upload_res = match upload_res {
        Ok(r) => r,
        Err(e) => return fail(format!("上传请求失败: {e}")),
    };
    let status = upload_res.status().as_u16();
    let redirect_location = upload_res
        .headers()
        .get(reqwest::header::LOCATION)
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);
    let body = match upload_res.bytes().await {
        Ok(body) => body,
        Err(e) => return fail(format!("读取上传响应失败: {}", e.without_url())),
    };
    // 响应按 GB2312 解码
    let (text, _, _) = GBK.decode(&body);

    let error = upload_error(status, redirect_location.as_deref(), &text);
    let success = error.is_none();
    SyncResult {
        success,
        status,
        count,
        response: text.into_owned(),
        duration_ms: start.elapsed().as_millis(),
        error,
    }
}

fn upload_error(status: u16, location: Option<&str>, text: &str) -> Option<String> {
    if (300..400).contains(&status) {
        let target = location.unwrap_or("（未返回 Location）");
        let target = target.split(['?', '#']).next().unwrap_or_default();
        return Some(format!(
            "上传返回 HTTP {status}，跳转目标：{target}。导入尚未确认成功"
        ));
    }
    if status != 200 {
        return Some(format!("上传返回 HTTP {status}"));
    }
    let result: serde_json::Value = match serde_json::from_str(text) {
        Ok(result) => result,
        Err(_) => return Some("上传未返回 JSON，可能是登录页或错误页面；导入尚未确认成功".into()),
    };
    if result["code"].as_i64() == Some(0) {
        None
    } else {
        Some(format!(
            "导入失败（code={}）：{}",
            result["code"],
            result["msg"].as_str().unwrap_or("服务器未提供错误信息")
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_recorded_upload_success_only() {
        assert!(
            upload_error(200, None, r#"{ "code": 0, "msg": "操作成功", "data": ""}"#).is_none()
        );
        assert!(upload_error(200, None, r#"{"code":1,"msg":"失败"}"#).is_some());
        assert!(upload_error(200, None, "<HTML>login</HTML>").is_some());
        let error = upload_error(302, Some("/login/login.cgi?token=secret"), "302 Found").unwrap();
        assert!(error.contains("/login/login.cgi"));
        assert!(!error.contains("secret"));
    }
}
