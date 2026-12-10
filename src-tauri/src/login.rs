use aes::cipher::{BlockDecrypt, BlockEncrypt, KeyInit};
use encoding_rs::GBK;
use reqwest::{header::HeaderValue, Client};
use serde::Serialize;
use serde_json::Value;
use std::{
    collections::HashMap,
    sync::{Mutex, OnceLock},
    time::{Duration, Instant},
};

struct LoginContext {
    nonce: String,
    key: String,
    verify_required: bool,
    block_time: i64,
}

fn contexts() -> &'static Mutex<HashMap<String, (LoginContext, Instant)>> {
    static CONTEXTS: OnceLock<Mutex<HashMap<String, (LoginContext, Instant)>>> = OnceLock::new();
    CONTEXTS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn save_context(base: &str, context: LoginContext) {
    if let Ok(mut cache) = contexts().lock() {
        cache.retain(|_, (_, created)| created.elapsed() < Duration::from_secs(120));
        cache.insert(base.to_string(), (context, Instant::now()));
    }
}

fn take_context(base: &str) -> Option<LoginContext> {
    contexts()
        .lock()
        .ok()?
        .remove(base)
        .and_then(|(context, created)| {
            (created.elapsed() < Duration::from_secs(120)).then_some(context)
        })
}

pub fn setting<'a>(settings: &'a Value, key: &str) -> &'a str {
    settings
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or_default()
}

pub fn client() -> Result<Client, String> {
    Client::builder()
        .danger_accept_invalid_certs(true)
        .redirect(reqwest::redirect::Policy::none())
        .cookie_store(true)
        .timeout(std::time::Duration::from_secs(60))
        .build()
        .map_err(|e| format!("创建 HTTP 客户端失败: {e}"))
}

pub fn server_url(settings: &Value) -> Result<String, String> {
    let raw = setting(settings, "server_url").trim().trim_end_matches('/');
    let url = reqwest::Url::parse(raw).map_err(|_| "请配置有效的服务器地址".to_string())?;
    if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none() {
        return Err("服务器地址必须使用 HTTP 或 HTTPS".into());
    }
    Ok(raw.to_string())
}

// 与页面 pa_aes_encode 一致：UTF-8 密钥、ECB、ZeroPadding、十六进制密文。
// 整块明文不额外补一个块（与 PKCS#7 不同）。
fn encrypt(value: &str, key: &str) -> Result<String, String> {
    let mut bytes = value.as_bytes().to_vec();
    bytes.resize(bytes.len().div_ceil(16) * 16, 0);
    macro_rules! encode {
        ($cipher:ty) => {{
            let cipher = <$cipher>::new_from_slice(key.as_bytes())
                .map_err(|_| "服务器返回了无效的登录密钥".to_string())?;
            for chunk in bytes.chunks_exact_mut(16) {
                cipher.encrypt_block(chunk.into());
            }
        }};
    }
    match key.len() {
        16 => encode!(aes::Aes128),
        24 => encode!(aes::Aes192),
        32 => encode!(aes::Aes256),
        _ => return Err("服务器返回了无效的登录密钥".into()),
    }
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

fn decrypt_hex(value: &str, key: &str) -> Result<String, String> {
    if value.len() % 32 != 0 {
        return Err("验证码响应格式无效".into());
    }
    let mut bytes = Vec::with_capacity(value.len() / 2);
    for pair in value.as_bytes().chunks_exact(2) {
        let hex = std::str::from_utf8(pair).map_err(|_| "验证码响应格式无效")?;
        bytes.push(u8::from_str_radix(hex, 16).map_err(|_| "验证码响应格式无效")?);
    }
    macro_rules! decode {
        ($cipher:ty) => {{
            let cipher = <$cipher>::new_from_slice(key.as_bytes())
                .map_err(|_| "服务器返回了无效的登录密钥".to_string())?;
            for chunk in bytes.chunks_exact_mut(16) {
                cipher.decrypt_block(chunk.into());
            }
        }};
    }
    match key.len() {
        16 => decode!(aes::Aes128),
        24 => decode!(aes::Aes192),
        32 => decode!(aes::Aes256),
        _ => return Err("服务器返回了无效的登录密钥".into()),
    }
    while bytes.last() == Some(&0) {
        bytes.pop();
    }
    String::from_utf8(bytes).map_err(|_| "验证码解密结果不是有效文本".into())
}

fn captcha_svg(code: &str) -> String {
    let text_width = code.chars().count() * 18;
    let start_x = (90usize.saturating_sub(text_width)) / 2;
    let chars = code
        .chars()
        .enumerate()
        .map(|(i, ch)| {
            let x = start_x + i * 18;
            format!("<text x=\"{x}\" y=\"21\">{ch}</text>")
        })
        .collect::<String>();
    format!("<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"90\" height=\"30\" viewBox=\"0 0 90 30\"><rect width=\"90\" height=\"30\" fill=\"white\"/><g stroke=\"#666\" stroke-width=\".8\"><path d=\"M3 8L84 23M20 29L65 2M2 25L80 6M40 1L89 19\"/></g><g fill=\"#333\" font-family=\"monospace\" font-size=\"20\" font-weight=\"bold\">{chars}</g></svg>")
}

#[derive(Serialize)]
pub struct CaptchaResult {
    required: bool,
    svg: Option<String>,
}

#[tauri::command]
pub async fn get_login_captcha(settings: Value) -> Result<CaptchaResult, String> {
    let base = server_url(&settings)?;
    if let Ok(mut cache) = contexts().lock() {
        cache.remove(&base);
    }
    let client = client()?;
    prepare_login_page(&client, &base).await?;
    let config = login_request(&client, &base, &[("action", "load_login_config")]).await?;
    if config["code"].as_i64() != Some(0) {
        return Err("获取登录配置失败".into());
    }
    let data = &config["data"];
    let context = LoginContext {
        nonce: setting(data, "login_nonce").to_string(),
        key: setting(data, "login_key").to_string(),
        verify_required: data["verify_code"].as_i64() == Some(1),
        block_time: data["blockTime"].as_i64().unwrap_or(0),
    };
    if context.key.is_empty() || context.nonce.is_empty() {
        return Err("登录配置缺少 login_nonce 或 login_key".into());
    }
    if !context.verify_required {
        save_context(&base, context);
        return Ok(CaptchaResult {
            required: false,
            svg: None,
        });
    }
    let response = login_request(&client, &base, &[("action", "get_authcode")]).await?;
    if response["code"].as_i64() != Some(0) {
        return Err("获取验证码失败".into());
    }
    let code = decrypt_hex(setting(&response, "data"), &context.key)?;
    if code.is_empty()
        || code.chars().count() > 8
        || !code.chars().all(|c| c.is_ascii_alphanumeric())
    {
        return Err("服务器返回了无法显示的验证码".into());
    }
    save_context(&base, context);
    Ok(CaptchaResult {
        required: true,
        svg: Some(captcha_svg(&code)),
    })
}

async fn login_request(
    client: &Client,
    base: &str,
    params: &[(&str, &str)],
) -> Result<Value, String> {
    let response = client
        .post(format!("{base}/login/user.cgi"))
        .query(params)
        .header("Content-Type", "text/html; charset=GB2312")
        .header("Referer", format!("{base}/login/login.cgi"))
        .header("Cache-Control", "no-cache")
        .send()
        .await
        // 请求 URL 含账号密文，不写入错误或同步日志。
        .map_err(|e| format!("登录请求失败: {}", e.without_url()))?;
    if !response.status().is_success() {
        return Err(format!("登录接口返回 HTTP {}", response.status().as_u16()));
    }
    let body = response
        .bytes()
        .await
        .map_err(|e| format!("读取登录响应失败: {}", e.without_url()))?;
    let (text, _, _) = GBK.decode(&body);
    serde_json::from_str(&text)
        .map_err(|_| "登录接口未返回有效 JSON，请检查服务器地址或固件版本".into())
}

pub async fn prepare_login_page(client: &Client, base: &str) -> Result<(), String> {
    let response = client
        .get(format!("{base}/login/login.cgi"))
        .header(
            "Accept",
            "text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8",
        )
        .header("Cache-Control", "no-cache")
        .send()
        .await
        .map_err(|e| format!("打开登录页失败: {}", e.without_url()))?;
    if !response.status().is_success() {
        return Err(format!("登录页返回 HTTP {}", response.status().as_u16()));
    }
    Ok(())
}

pub struct Session {
    pub token: HeaderValue,
    pub password_days_left: Option<i64>,
}

pub async fn authenticate(
    client: &Client,
    base: &str,
    settings: &Value,
) -> Result<Session, String> {
    let username = setting(settings, "username");
    let password = setting(settings, "password");
    if username.is_empty() || password.is_empty() {
        return Err("请输入原始用户名和密码（不要填旧抓包中的密文）".into());
    }
    prepare_login_page(client, base).await?;
    let context = if let Some(context) = take_context(base) {
        context
    } else {
        let config = login_request(client, base, &[("action", "load_login_config")]).await?;
        if config["code"].as_i64() != Some(0) {
            return Err("获取登录配置失败".into());
        }
        let data = &config["data"];
        let context = LoginContext {
            nonce: setting(data, "login_nonce").to_string(),
            key: setting(data, "login_key").to_string(),
            verify_required: data["verify_code"].as_i64() == Some(1),
            block_time: data["blockTime"].as_i64().unwrap_or(0),
        };
        if context.verify_required {
            return Err("服务器要求验证码，请先获取验证码并输入后重试".into());
        }
        context
    };
    if context.block_time > 0 {
        return Err(format!("登录已锁定，请 {} 秒后重试", context.block_time));
    }
    let nonce = &context.nonce;
    let key = &context.key;
    if nonce.is_empty() || key.is_empty() {
        return Err("登录配置缺少 login_nonce 或 login_key，无法使用动态密钥登录".into());
    }
    let verify_code = setting(settings, "verify_code").to_lowercase();
    let email_code = setting(settings, "email_code").to_lowercase();
    if context.verify_required && verify_code.is_empty() {
        return Err("服务器要求验证码，请先获取验证码并输入后重试".into());
    }
    let username = encrypt(username, key)?;
    let password = encrypt(password, key)?;
    let result = login_request(
        client,
        base,
        &[
            ("username", &username),
            ("password", &password),
            ("auth_type_name", setting(settings, "auth_type_name")),
            ("verify_code", &verify_code),
            ("email_code", &email_code),
            ("action", setting(settings, "action")),
            ("palang", setting(settings, "palang")),
            ("login_nonce", nonce),
        ],
    )
    .await?;
    parse_session(&result)
}

fn parse_session(result: &Value) -> Result<Session, String> {
    match result["code"].as_i64() {
        Some(0) => {}
        Some(2) => return Err("密码已到期，请先在网页修改密码后重试".into()),
        Some(3) => return Err("登录已锁定，请稍后重试".into()),
        Some(5) => return Err("服务器要求邮箱验证，请先在网页完成验证".into()),
        code => {
            return Err(format!(
                "登录失败（code={}）：{}",
                code.map(|c| c.to_string()).unwrap_or_else(|| "缺失".into()),
                setting(&result, "msg")
            ))
        }
    }
    let token = setting(&result, "token");
    if token.is_empty() {
        return Err("登录成功响应缺少 token".into());
    }
    Ok(Session {
        token: HeaderValue::from_str(token).map_err(|_| "登录响应 token 格式无效".to_string())?,
        password_days_left: result["pwleft"].as_i64(),
    })
}

#[derive(Serialize)]
pub struct LoginCheck {
    message: String,
    password_days_left: Option<i64>,
}

#[tauri::command]
pub async fn test_login(settings: Value) -> Result<LoginCheck, String> {
    let base = server_url(&settings)?;
    let session = authenticate(&client()?, &base, &settings).await?;
    Ok(LoginCheck {
        message: "登录成功，已取得认证令牌".into(),
        password_days_left: session.password_days_left,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encryption_matches_device_javascript() {
        let key = "0123456789abcdef";
        for (input, expected) in [
            ("admin", "04130ad7e7c45d225413a12d5a0ced86"),
            ("1234567890123456", "bd3b4c8c399317baff56135852c1286c"),
            (
                "中文密码abcdefghijklmnop",
                "07a59a6cb11aa54c24fdf23ad026fd7969f459263cc9f9bf2d705efee0be65a5",
            ),
        ] {
            assert_eq!(encrypt(input, key).unwrap(), expected);
        }
        assert!(encrypt("admin", "bad-key").is_err());
    }

    #[test]
    fn decrypts_encrypted_authcode_and_rejects_bad_payloads() {
        let key = "0123456789abcdef";
        let ciphertext = encrypt("A7kQ", key).unwrap();
        assert_eq!(decrypt_hex(&ciphertext, key).unwrap(), "A7kQ");
        assert!(decrypt_hex("xyz", key).is_err());
        assert!(decrypt_hex("00", key).is_err());
        assert!(captcha_svg("A7kQ").contains("<text"));
    }

    #[test]
    fn validates_business_status_and_token() {
        let session =
            parse_session(&serde_json::json!({"code":0,"token":"test-token","pwleft":73})).unwrap();
        assert_eq!(session.token, "test-token");
        assert_eq!(session.password_days_left, Some(73));
        let error = parse_session(&serde_json::json!({"code":1,"msg":"Auth_Fail"}))
            .err()
            .unwrap();
        assert!(error.contains("Auth_Fail"));
        let error = parse_session(&serde_json::json!({"code":0})).err().unwrap();
        assert!(error.contains("缺少 token"));
        assert!(parse_session(&serde_json::json!({"code":0,"token":"bad\nvalue"})).is_err());
    }
}
