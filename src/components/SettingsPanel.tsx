import { useEffect, useState } from "react";
import type { AppSettings } from "../types";
import { getLoginCaptcha, testLogin } from "../api";

/** 可选值列表（带 datalist，既可选择也可手动输入） */
const AUTH_TYPES = ["local"];
const ACTIONS = ["local_login"];
const PALANGS = ["ch", "en"];

interface Props {
  settings: AppSettings | null;
  onSave: (settings: Partial<AppSettings>) => Promise<void>;
}

export default function SettingsPanel({ settings, onSave }: Props) {
  const [form, setForm] = useState<AppSettings | null>(settings);
  const [showPwd, setShowPwd] = useState(false);
  const [saving, setSaving] = useState(false);
  const [testing, setTesting] = useState(false);
  const [loginResult, setLoginResult] = useState("");
  const [captchaSvg, setCaptchaSvg] = useState<string | null>(null);
  const [captchaLoading, setCaptchaLoading] = useState(false);

  useEffect(() => {
    setForm(settings);
  }, [settings]);

  if (!form) {
    return (
      <div className="card">
        <h2>服务器与登录</h2>
        <p className="hint">加载中…</p>
      </div>
    );
  }

  const set = <K extends keyof AppSettings>(key: K, value: AppSettings[K]) =>
    setForm((f) => (f ? { ...f, [key]: value } : f));

  const handleSave = async () => {
    setSaving(true);
    try {
      await onSave({
        ...form,
        // 不记住密码时不保存密码
        password: form.remember ? form.password : "",
      });
    } finally {
      setSaving(false);
    }
  };

  return (
    <div className="card">
      <h2>服务器与登录</h2>

      <div className="field">
        <label>服务器地址（自签名 HTTPS 已兼容）</label>
        <input
          type="text"
          value={form.server_url}
          placeholder="https://xx.xx.xx.xx:1443"
          onChange={(e) => set("server_url", e.target.value.trim())}
        />
      </div>

      <div className="field">
        <label>用户名（原始账号）</label>
        <input
          type="text"
          value={form.username}
          onChange={(e) => set("username", e.target.value.trim())}
        />
      </div>

      <div className="field">
        <label>密码（原始密码）</label>
        <div style={{ display: "flex", gap: 6 }}>
          <input
            type={showPwd ? "text" : "password"}
            style={{ flex: 1 }}
            value={form.password}
            onChange={(e) => set("password", e.target.value)}
          />
          <button type="button" className="ghost" onClick={() => setShowPwd((v) => !v)}>
            {showPwd ? "隐藏" : "显示"}
          </button>
        </div>
      </div>

      <div className="field">
        <label>认证方式（auth_type_name）</label>
        <input
          list="auth-type-options"
          value={form.auth_type_name}
          onChange={(e) => set("auth_type_name", e.target.value.trim())}
        />
        <datalist id="auth-type-options">
          {AUTH_TYPES.map((v) => (
            <option key={v} value={v} />
          ))}
        </datalist>
      </div>

      <div className="field">
        <label>验证码（verify_code）</label>
        <input
          type="text"
          value={form.verify_code}
          onChange={(e) => set("verify_code", e.target.value)}
        />
        <div style={{ display: "flex", alignItems: "center", gap: 8, marginTop: 6 }}>
          {captchaSvg && <img src={`data:image/svg+xml,${encodeURIComponent(captchaSvg)}`} alt="登录验证码" width="90" height="30" />}
          <button
            type="button"
            className="ghost"
            disabled={captchaLoading}
            onClick={async () => {
              setCaptchaLoading(true);
              setLoginResult("");
              set("verify_code", "");
              try {
                const result = await getLoginCaptcha(form);
                setCaptchaSvg(result.svg);
                if (!result.required) setLoginResult("当前登录不需要验证码");
              } catch (e) {
                setCaptchaSvg(null);
                setLoginResult(String(e));
              } finally {
                setCaptchaLoading(false);
              }
            }}
          >
            {captchaLoading ? "获取中…" : captchaSvg ? "换一张" : "获取验证码"}
          </button>
        </div>
      </div>
      <div className="field">
        <label>邮箱验证码（email_code）</label>
        <input
          type="text"
          value={form.email_code}
          onChange={(e) => set("email_code", e.target.value)}
        />
      </div>
      <div className="field">
        <label>登录动作（action）</label>
        <input
          list="action-options"
          value={form.action}
          onChange={(e) => set("action", e.target.value.trim())}
        />
        <datalist id="action-options">
          {ACTIONS.map((v) => (
            <option key={v} value={v} />
          ))}
        </datalist>
      </div>
      <div className="field">
        <label>语言（palang）</label>
        <input
          list="palang-options"
          value={form.palang}
          onChange={(e) => set("palang", e.target.value.trim())}
        />
        <datalist id="palang-options">
          {PALANGS.map((v) => (
            <option key={v} value={v} />
          ))}
        </datalist>
      </div>

      <label className="checkbox-field">
        <input
          type="checkbox"
          checked={form.remember}
          onChange={(e) => set("remember", e.target.checked)}
        />
        记住账号密码（保存在本地数据库）
      </label>

      <button
        className="ghost full-width"
        disabled={testing}
        onClick={async () => {
          setTesting(true);
          setLoginResult("");
          try {
            const result = await testLogin(form);
            setLoginResult(result.message);
          } catch (e) {
            setLoginResult(String(e));
          } finally {
            setTesting(false);
          }
        }}
      >
        {testing ? "正在测试登录…" : "测试登录"}
      </button>
      {loginResult && <p className="hint" role="status">{loginResult}</p>}

      <button
        className="primary full-width"
        onClick={handleSave}
        disabled={saving}
      >
        {saving ? "保存中…" : "保存设置"}
      </button>
      <p className="hint" style={{ marginTop: 10 }}>
        请填写原始账号密码，旧抓包中的密文不能复用。测试登录使用当前输入，
        不上传数据；保存设置后，同步会自动获取动态密钥并登录，上传
        <code>mac.conf</code>（GB2312 编码，覆盖导入）。
      </p>
    </div>
  );
}
