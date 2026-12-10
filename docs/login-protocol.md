# 新版 Panabit 登录协议

依据：`登录.har`（95 条请求）、设备当前公开登录页面及其 `f=js` / `f=crypto` 脚本。HAR 从登录提交开始，未包含初始化配置请求；初始化步骤由设备脚本及实际配置接口响应补齐。文档不保存抓包中的凭证或动态密钥。

## 请求流程

1. `POST /login/user.cgi?action=load_login_config`，空请求体。
2. 检查 JSON `code == 0`，从 `data` 取出 `login_nonce`、`login_key`，并检查 `blockTime`。当前设备返回的 nonce 和 key 均为 16 字符。
3. 用本次配置中的 key 分别加密原始用户名、密码。
4. `POST /login/user.cgi`，参数放在 URL query 中，请求体为空：

   ```text
   username=<加密用户名>
   password=<加密密码>
   auth_type_name=local
   verify_code=<转小写>
   email_code=<转小写>
   action=local_login
   palang=ch
   login_nonce=<步骤 1 返回的 nonce>
   ```

   页面请求头包括 `Content-Type: text/html; charset=GB2312` 和登录页 Referer。客户端对 query 正确进行 URL 编码。

5. 响应结构：`{"code":0,"msg":"Auth_OK","pwleft":73,"token":"<令牌>"}`。必须同时满足 `code == 0` 和 token 非空。HTTP 200 不能单独作为认证成功依据。
6. 后续 CGI 请求使用 `Auth-Token: <令牌>`。HAR 第 0 条登录响应没有 Set-Cookie；第 17、28、60 条业务请求的 Auth-Token 均与登录 token 一致，没有 Cookie。页面使用 sessionStorage 保存 token，再通过 XMLHttpRequest / jQuery 注入请求头。

## 加密规则

设备 `pa_aes_encode(value, login_key)` 使用：

- 明文与 key 均按 UTF-8 编码，key 直接作为 AES 原始密钥，不做 MD5 或口令派生。
- AES ECB 模式，不使用 IV。
- ZeroPadding：按 UTF-8 字节数补零至 16 字节倍数，整块明文不额外补块。
- 输出小写十六进制密文，非 Base64。
- `get_authcode` 返回的验证码也使用同一 AES-ECB / ZeroPadding 规则加密；客户端按十六进制解码后反向 AES 解密，并去掉尾部补零。

设备内置的默认 key 用于网页本地缓存；本次登录使用配置接口给出的动态 key。旧脚本中的固定密文不适合作为新版设置输入，必须重新填写原始账号密码。

与设备原版脚本对照的测试向量（虚构凭证）：key 为 `0123456789abcdef`，明文 `admin` 对应 `04130ad7e7c45d225413a12d5a0ced86`。

## 客户端实现与验证范围

`src-tauri/src/login.rs` 实现动态配置、AES 加密、业务状态及 token 校验；同步上传改用 Auth-Token。设置页增加“测试登录”，使用当前输入而不保存设置、不上传 MAC 文件。每次同步重新登录，不持久化 token。

上传前会复现浏览器的页面上下文：先用 Auth-Token 访问 `/`，再访问 `/cgi-bin/App/webauth2.0/webmain`，最后 POST `/cgi-bin/App/webauth2.0/ajax_freemac`。设备对任一步返回 302 时均停止上传并报告鉴权跳转，避免把登录页当作上传成功。

错误分支依据设备脚本：code 2 需要修改密码，code 3 登录锁定，code 5 需要邮箱验证。设置页可请求 `action=get_authcode`、解密并绘制验证码；验证码对应的 `login_key`、`login_nonce` 配置在内存中保留 120 秒，登录时复用后即清除。用户输入验证码后登录请求会转为小写提交。邮箱验证的多步交互未实现，客户端提示在网页处理，不自动重试失败登录。

已实际读取设备公开登录配置并取回、解密验证码；短文本、整块文本和中文加密结果与原版 JavaScript 对照。Rust 测试覆盖加密样本、验证码解密和失败状态处理。前端生产构建通过。未使用原始账号密码完成真实登录，未执行 MAC 覆盖导入。

此 HAR 没有 MAC 导入请求。上传路径和 multipart 字段沿用项目已有实现，仅更新认证头；新版设备对导入接口的兼容性及其业务成功响应仍需实际联调确认。
