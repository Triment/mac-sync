import { useCallback, useEffect, useState } from "react";
import MacTable from "./components/MacTable";
import SettingsPanel from "./components/SettingsPanel";
import SyncPanel from "./components/SyncPanel";
import * as api from "./api";
import type {
  AppSettings,
  MacRecord,
  NewMacRecord,
  SyncLog,
  SyncResult,
} from "./types";

interface Toast {
  kind: "ok" | "fail";
  text: string;
}

export default function App() {
  const [settings, setSettings] = useState<AppSettings | null>(null);
  const [records, setRecords] = useState<MacRecord[]>([]);
  const [logs, setLogs] = useState<SyncLog[]>([]);
  const [result, setResult] = useState<SyncResult | null>(null);
  const [syncing, setSyncing] = useState(false);
  const [toast, setToast] = useState<Toast | null>(null);
  const [updateInfo, setUpdateInfo] = useState<api.UpdateInfo | null>(null);
  const [updateOpen, setUpdateOpen] = useState(false);
  const [checkingUpdates, setCheckingUpdates] = useState(false);

  const showToast = useCallback((kind: "ok" | "fail", text: string) => {
    setToast({ kind, text });
    window.setTimeout(() => setToast(null), 3000);
  }, []);

  const refreshRecords = useCallback(async () => {
    try {
      setRecords(await api.listMacs());
    } catch (e) {
      showToast("fail", "读取数据失败: " + String(e));
    }
  }, [showToast]);

  const refreshLogs = useCallback(async () => {
    try {
      setLogs(await api.listSyncLogs());
    } catch {
      // 日志加载失败不提示，避免干扰
    }
  }, []);

  useEffect(() => {
    api
      .getSettings()
      .then(setSettings)
      .catch((e) => showToast("fail", "读取设置失败: " + String(e)));
    refreshRecords();
    refreshLogs();
  }, [refreshRecords, refreshLogs, showToast]);

  useEffect(() => {
    setCheckingUpdates(true);
    api.checkForUpdates()
      .then((info) => {
        setUpdateInfo(info);
        if (info.update_available) setUpdateOpen(true);
      })
      .catch(() => {})
      .finally(() => setCheckingUpdates(false));
  }, []);

  /** 执行一次同步并刷新结果与日志 */
  const runSync = useCallback(async (): Promise<SyncResult | null> => {
    setSyncing(true);
    try {
      const r = await api.syncNow();
      setResult(r);
      refreshLogs();
      showToast(
        r.success ? "ok" : "fail",
        r.success ? `同步成功（${r.count} 条）` : `同步失败：${r.error ?? r.status}`,
      );
      return r;
    } catch (e) {
      const msg = String(e);
      showToast("fail", "同步失败: " + msg);
      setResult({
        success: false,
        status: 0,
        count: 0,
        response: "",
        duration_ms: 0,
        error: msg,
      });
      refreshLogs();
      return null;
    } finally {
      setSyncing(false);
    }
  }, [refreshLogs, showToast]);

  /** 数据变更后：刷新列表，并在开启自动同步时触发同步 */
  const afterChange = useCallback(async () => {
    await refreshRecords();
    if (settings?.auto_sync) {
      await runSync();
    }
  }, [refreshRecords, runSync, settings?.auto_sync]);

  const handleSaveSettings = useCallback(
    async (s: Partial<AppSettings>) => {
      try {
        await api.saveSettings(s);
        const merged = await api.getSettings();
        setSettings(merged);
        showToast("ok", "设置已保存");
      } catch (e) {
        showToast("fail", "保存设置失败: " + String(e));
        throw e;
      }
    },
    [showToast],
  );

  const handleAdd = useCallback(
    async (record: NewMacRecord) => {
      try {
        await api.addMac(record);
        showToast("ok", "已添加");
        await afterChange();
      } catch (e) {
        showToast("fail", String(e));
        throw e;
      }
    },
    [afterChange, showToast],
  );

  const handleUpdate = useCallback(
    async (id: number, record: NewMacRecord) => {
      try {
        await api.updateMac(id, record);
        showToast("ok", "已更新");
        await afterChange();
      } catch (e) {
        showToast("fail", String(e));
        throw e;
      }
    },
    [afterChange, showToast],
  );

  const handleDelete = useCallback(
    async (ids: number[]) => {
      try {
        const n = await api.deleteMacs(ids);
        showToast("ok", `已删除 ${n} 条`);
        await afterChange();
      } catch (e) {
        showToast("fail", "删除失败: " + String(e));
        await refreshRecords();
      }
    },
    [afterChange, refreshRecords, showToast],
  );

  const handleClear = useCallback(async () => {
    try {
      await api.clearMacs();
      showToast("ok", "已清空");
      await afterChange();
    } catch (e) {
      showToast("fail", "清空失败: " + String(e));
    }
  }, [afterChange, showToast]);

  const handleImport = useCallback(
    async (items: NewMacRecord[]) => {
      if (items.length === 0) {
        showToast("fail", "Excel 中没有解析到 MAC 数据（请确认列格式）");
        return;
      }
      try {
        const n = await api.bulkAddMacs(items);
        showToast("ok", `导入完成：解析 ${items.length} 条，新增 ${n} 条（重复已跳过）`);
        await afterChange();
      } catch (e) {
        showToast("fail", "导入失败: " + String(e));
        await refreshRecords();
      }
    },
    [afterChange, refreshRecords, showToast],
  );

  const handleImportMacConf = useCallback(async (content: number[]) => {
    const added = await api.importMacConf(content);
    await refreshRecords();
    showToast("ok", `免认证 MAC.conf 导入完成，新增 ${added} 条（重复已跳过）`);
  }, [refreshRecords, showToast]);

  const handleExportMacConf = useCallback(async () => {
    try {
      const bytes = await api.exportMacConf();
      if (bytes.length === 0) {
        showToast("fail", "没有可导出的 MAC 数据");
        return;
      }
      const blob = new Blob([new Uint8Array(bytes)], { type: "text/plain;charset=gb2312" });
      const url = URL.createObjectURL(blob);
      const link = document.createElement("a");
      link.href = url;
      link.download = "免认证MAC.conf";
      link.click();
      URL.revokeObjectURL(url);
      showToast("ok", `已导出 ${bytes.length} 字节的免认证 MAC.conf`);
    } catch (e) {
      showToast("fail", "导出失败: " + String(e));
    }
  }, [showToast]);

  const refreshUpdates = async () => {
    setCheckingUpdates(true);
    try {
      const info = await api.checkForUpdates();
      setUpdateInfo(info);
      setUpdateOpen(true);
    } catch (e) {
      showToast("fail", `检查更新失败：${String(e)}`);
    } finally {
      setCheckingUpdates(false);
    }
  };

  const badgeClass = syncing
    ? "sync-badge busy"
    : result
      ? `sync-badge ${result.success ? "ok" : "fail"}`
      : "sync-badge";
  const badgeText = syncing
    ? "同步中…"
    : result
      ? result.success
        ? "已同步"
        : "同步失败"
      : "尚未同步";

  return (
    <div className="app">
      <header className="header">
        <h1>MAC 同步管理</h1>
        <span className={badgeClass}>{badgeText}</span>
        <button className="ghost" onClick={() => updateInfo && setUpdateOpen(true)} disabled={!updateInfo}>
          {updateInfo?.update_available ? `发现更新 ${updateInfo.latest_tag}` : "更新日志"}
        </button>
        <button className="ghost" onClick={refreshUpdates} disabled={checkingUpdates} title="检查 GitHub Releases">
          {checkingUpdates ? "检查中…" : "检查更新"}
        </button>
        <div className="spacer" />
        <button
          className="primary"
          onClick={() => runSync()}
          disabled={syncing}
        >
          {syncing ? "同步中…" : "⟳ 立即同步"}
        </button>
      </header>

      <div className="main">
        <aside className="sidebar">
          <SettingsPanel settings={settings} onSave={handleSaveSettings} />
        </aside>

        <main className="content">
          <MacTable
            records={records}
            onAdd={handleAdd}
            onUpdate={handleUpdate}
            onDelete={handleDelete}
            onClear={handleClear}
            onImport={handleImport}
            onImportMacConf={handleImportMacConf}
            onExportMacConf={handleExportMacConf}
          />
          <SyncPanel
            syncing={syncing}
            onSync={() => runSync()}
            result={result}
            logs={logs}
            autoSync={settings?.auto_sync ?? false}
            onAutoSyncChange={(v) => {
              if (settings) {
                setSettings({ ...settings, auto_sync: v });
                handleSaveSettings({ auto_sync: v }).catch(() => {});
              }
            }}
          />
        </main>
      </div>

      {toast && <div className={`toast ${toast.kind}`}>{toast.text}</div>}
      {updateOpen && updateInfo && (
        <div className="modal-mask" onClick={() => setUpdateOpen(false)}>
          <section className="modal update-modal" onClick={(e) => e.stopPropagation()}>
            <h3>{updateInfo.update_available ? `发现新版本 ${updateInfo.latest_tag}` : `更新日志 · ${updateInfo.latest_tag}`}</h3>
            <p className="hint">{updateInfo.latest_name}{updateInfo.published_at ? ` · ${new Date(updateInfo.published_at).toLocaleString()}` : ""}</p>
            <pre className="release-notes">{updateInfo.release_notes || "此 Release 暂无更新说明。"}</pre>
            <div className="modal-actions">
              {updateInfo.update_available && (
                <button className="primary" onClick={() => api.openExternalUrl(updateInfo.download_url ?? updateInfo.release_url)}>
                  {updateInfo.download_url ? "下载更新" : "打开 Release"}
                </button>
              )}
              <button onClick={() => setUpdateOpen(false)}>关闭</button>
            </div>
          </section>
        </div>
      )}
    </div>
  );
}
