import { invoke } from "@tauri-apps/api/core";
import { openUrl } from "@tauri-apps/plugin-opener";
import type {
  AppSettings,
  MacRecord,
  NewMacRecord,
  SyncLog,
  SyncResult,
} from "./types";

export const getSettings = () => invoke<AppSettings>("get_settings");

export const saveSettings = (settings: Partial<AppSettings>) =>
  invoke<void>("save_settings", { settings });

export const listMacs = () => invoke<MacRecord[]>("list_macs");

export const addMac = (record: NewMacRecord) =>
  invoke<void>("add_mac", { record });

export const updateMac = (id: number, record: NewMacRecord) =>
  invoke<void>("update_mac", { id, record });

export const deleteMacs = (ids: number[]) =>
  invoke<number>("delete_macs", { ids });

export const clearMacs = () => invoke<void>("clear_macs");

export const bulkAddMacs = (records: NewMacRecord[]) =>
  invoke<number>("bulk_add_macs", { records });

export const listSyncLogs = () => invoke<SyncLog[]>("list_sync_logs");

export const syncNow = () => invoke<SyncResult>("sync_now");

export const testLogin = (settings: AppSettings) =>
  invoke<{ message: string; password_days_left: number | null }>("test_login", { settings });

export const getLoginCaptcha = (settings: AppSettings) =>
  invoke<{ required: boolean; svg: string | null }>("get_login_captcha", { settings });

export interface UpdateInfo {
  current_tag: string;
  latest_tag: string;
  latest_name: string;
  release_notes: string;
  release_url: string;
  published_at: string | null;
  download_url: string | null;
  update_available: boolean;
}

export const checkForUpdates = () => invoke<UpdateInfo>("check_for_updates");
export const openExternalUrl = (url: string) => openUrl(url);
export const importMacConf = (content: number[]) =>
  invoke<number>("import_mac_conf", { content });

export const exportMacConf = () => invoke<number[]>("export_mac_conf");
