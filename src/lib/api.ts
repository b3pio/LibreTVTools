import { invoke } from "@tauri-apps/api/core";

export interface SavedDevice {
  serial: string;
  name: string;
  lastUsed: number;
}

export interface Settings {
  adbPath: string | null;
  backupDir: string;
  captureDir: string;
  theme: "system" | "dark" | "light";
  grantPermissions: boolean;
  skipVerifier: boolean;
  liveScreen: boolean;
  mirrorSize: number;
  mirrorBitRate: number;
  mirrorSoftware: boolean;
  recordFormat: "mkv" | "mp4";
  checkUpdates: boolean;
  laterUpdate: string | null;
  devices: SavedDevice[];
}

export interface Update {
  version: string;
  notes: string;
  page: string;
  /** Missing when this copy cannot replace itself. */
  size: number | null;
  password: boolean;
}

export interface KnownDevice extends SavedDevice {
  link: "usb" | "network" | "emulator";
  state: string;
  saved: boolean;
}

export interface Found {
  address: string;
  wirelessDebugging: boolean;
}

export interface Info {
  manufacturer: string;
  model: string;
  codename: string;
  serialNumber: string;
  android: string;
  sdk: number;
  build: string;
  securityPatch: string;
  platform: string;
  abis: string[];
  bootloader: string;
  resolution: string;
  density: number;
  ip: string;
  mac: string;
  cpuCores: number;
  memoryTotal: number;
  memoryAvailable: number;
  storageTotal: number;
  storageAvailable: number;
  uptimeSeconds: number;
}

export interface Status {
  power: "awake" | "dreaming" | "asleep" | "unknown";
  privateDns: string | null;
  playProtect: boolean;
}

export type PowerAction = "wake" | "sleep" | "reboot" | "recovery" | "bootloader" | "off";

export interface AppInfo {
  package: string;
  label: string;
  versionName: string;
  versionCode: number;
  system: boolean;
  updatedSystem: boolean;
  installed: boolean;
  enabled: boolean;
  stopped: boolean;
  targetSdk: number;
  firstInstall: number;
  lastUpdate: number;
  installer: string;
  tv: boolean;
  launchable: boolean;
  paths: string[];
  size: number;
  permissions: string[];
  advice: Advice | null;
}

export interface Advice {
  verdict: "safe" | "optional" | "keep" | "unknown";
  about: string;
  without: string;
  /** From Universal Android Debloater, whose list was made for phones. */
  uad: boolean;
}

export interface Permission {
  name: string;
  granted: boolean;
  label: string;
  description: string;
  changeable: boolean;
}

export interface Access {
  id: string;
  label: string;
  permission: string | null;
  allowed: boolean;
}

export interface Volume {
  level: number;
  max: number;
}

export interface Media {
  playing: { package: string; title: string; paused: boolean } | null;
  volume: Volume | null;
}

export type LogLevel = "all" | "info" | "warning" | "error";

export type AppAction =
  | "open"
  | "stop"
  | "clearData"
  | "enable"
  | "disable"
  | "uninstall"
  | "uninstallSystem"
  | "putBack";

export interface SavedApp {
  package: string;
  label: string;
  versionName: string;
  installer: string;
  files: number;
  size: number;
}

export interface Backup {
  name: string;
  path: string;
  created: string;
  device: string;
  apps: SavedApp[];
}

export interface FileEntry {
  name: string;
  path: string;
  folder: boolean;
  size: number;
  modified: number;
}

export interface Tweak {
  id: string;
  group: string;
  title: string;
  help: string;
  choices: { value: string; label: string }[];
  custom: { placeholder: string; scale: number | null } | null;
  value: string | null;
  resettable: boolean;
  risky: boolean;
  command: string;
}

export interface HomeApp {
  package: string;
  component: string;
  stock: boolean;
}

export interface Homes {
  current: HomeApp | null;
  available: HomeApp[];
  stock: string[];
  disabledStock: string[];
}

export type Source =
  | { kind: "github"; repo: string; asset: string; prerelease: boolean }
  | { kind: "fdroid" }
  | { kind: "gitlab"; project: string; asset: string }
  | { kind: "itch"; page: string; asset: string }
  | { kind: "url"; url: string }
  | { kind: "play" };

export interface CatalogEntry {
  id: string;
  name: string;
  category: string;
  summary: string;
  package: string;
  source: Source;
  homepage: string;
  grants: string[];
  access: string[];
  next: string | null;
  warning: string | null;
  replaces: string | null;
  retired: { package: string; reason: string }[];
  start: string | null;
}

export interface Download {
  version: string;
  file: string;
  url: string;
  size: number | null;
  published: string | null;
  sha256: string | null;
}

export type ToolId = "adb" | "scrcpy";

export interface ToolInfo {
  tool: ToolId;
  name: string;
  summary: string;
  source: string;
  checked: boolean;
  version: string | null;
  path: string | null;
}

export interface Job {
  id: number;
  title: string;
  stopLabel: string;
  state: "running" | "waiting" | "done" | "failed" | "cancelled";
  progress: number | null;
  message: string;
  log: string[];
  path: string | null;
}

export const api = {
  settings: () => invoke<Settings>("get_settings"),
  saveSettings: (settings: Settings) => invoke<Settings>("save_settings", { settings }),
  findUpdate: () => invoke<Update | null>("find_update"),
  installUpdate: () => invoke<number>("install_update"),
  adbStatus: () => invoke<{ path: string; version: string } | null>("adb_status"),
  tools: () => invoke<ToolInfo[]>("list_tools"),
  installTool: (tool: ToolId) => invoke<number>("install_tool", { tool }),

  devices: () => invoke<KnownDevice[]>("list_devices"),
  connect: (address: string) => invoke<string>("connect_device", { address }),
  moveToNetwork: (serial: string) => invoke<string>("move_to_network", { serial }),
  disconnect: (serial: string) => invoke<void>("disconnect_device", { serial }),
  renameDevice: (serial: string, name: string) => invoke<void>("rename_device", { serial, name }),
  forgetDevice: (serial: string) => invoke<void>("forget_device", { serial }),
  pair: (address: string, code: string) => invoke<void>("pair_device", { address, code }),
  scan: () => invoke<Found[]>("scan_network"),
  importOldTool: (folder: string) => invoke<{ devices: number; backups: number }>("import_old_tool", { folder }),

  info: (serial: string) => invoke<Info>("device_info", { serial }),
  status: (serial: string) => invoke<Status>("device_status", { serial }),
  power: (serial: string, action: PowerAction) => invoke<void>("device_power", { serial, action }),

  key: (serial: string, key: string, long = false) => invoke<void>("press_key", { serial, key, long }),
  typeText: (serial: string, text: string, enter = false) => invoke<void>("type_text", { serial, text, enter }),
  search: (serial: string, query: string) => invoke<void>("search_tv", { serial, query }),
  openLink: (serial: string, url: string) => invoke<void>("open_link", { serial, url }),
  openTvSettings: (serial: string, screen: string) => invoke<void>("open_tv_settings", { serial, screen }),
  media: (serial: string) => invoke<Media>("media", { serial }),
  setVolume: (serial: string, level: number) => invoke<Volume>("set_volume", { serial, level }),
  screenshot: (serial: string) => invoke<ArrayBuffer>("screenshot", { serial }),
  saveScreenshot: (serial: string) => invoke<string>("save_screenshot", { serial }),
  record: (serial: string) => invoke<number>("record_screen", { serial }),
  mirror: (serial: string, record: boolean) => invoke<number>("mirror_screen", { serial, record }),

  apps: (serial: string) => invoke<AppInfo[]>("list_apps", { serial }),
  icons: (serial: string) => invoke<Record<string, string>>("app_icons", { serial }),
  permissions: (serial: string, pkg: string) => invoke<Permission[]>("app_permissions", { serial, package: pkg }),
  setPermission: (serial: string, pkg: string, permission: string, granted: boolean) =>
    invoke<void>("set_permission", { serial, package: pkg, permission, granted }),
  access: (serial: string, pkg: string) => invoke<Access[]>("app_access", { serial, package: pkg }),
  setAccess: (serial: string, pkg: string, id: string, allowed: boolean) =>
    invoke<void>("set_access", { serial, package: pkg, id, allowed }),
  appAction: (serial: string, pkg: string, action: AppAction) =>
    invoke<void>("app_action", { serial, package: pkg, action }),
  changeApps: (serial: string, packages: string[], change: "turnOff" | "remove" | "restore") =>
    invoke<number>("change_apps", { serial, packages, change }),
  installApps: (serial: string, paths: string[]) => invoke<number>("install_apps", { serial, paths }),

  backUp: (serial: string, packages: string[]) => invoke<number>("back_up_apps", { serial, packages }),
  backups: () => invoke<Backup[]>("list_backups"),
  restore: (serial: string, backup: string, packages: string[]) =>
    invoke<number>("restore_apps", { serial, backup, packages }),

  roots: (serial: string) => invoke<{ name: string; path: string }[]>("storage_roots", { serial }),
  folder: (serial: string, path: string) => invoke<FileEntry[]>("list_folder", { serial, path }),
  makeFolder: (serial: string, path: string) => invoke<void>("make_folder", { serial, path }),
  renameFile: (serial: string, from: string, to: string) => invoke<void>("rename_file", { serial, from, to }),
  deleteFiles: (serial: string, paths: string[]) => invoke<void>("delete_files", { serial, paths }),
  transfer: (serial: string, paths: string[], folder: string, keep: boolean) =>
    invoke<number>("transfer_files", { serial, paths, folder, keep }),
  openFile: (serial: string, path: string) => invoke<void>("open_file", { serial, path }),
  push: (serial: string, paths: string[], folder: string) => invoke<number>("push_files", { serial, paths, folder }),
  pull: (serial: string, paths: string[], folder: string) => invoke<number>("pull_files", { serial, paths, folder }),

  tweaks: (serial: string) => invoke<Tweak[]>("list_tweaks", { serial }),
  setTweak: (serial: string, id: string, value: string | null) => invoke<number>("set_tweak", { serial, id, value }),
  keepTweak: () => invoke<boolean>("keep_tweak"),
  undoTweak: () => invoke<boolean>("undo_tweak"),
  startScreensaver: (serial: string) => invoke<void>("start_screensaver", { serial }),
  upkeep: (serial: string, task: "caches" | "compile" | "stopApps" | "storage") => invoke<number>("run_upkeep", { serial, task }),

  homes: (serial: string) => invoke<Homes>("list_homes", { serial }),
  setHome: (serial: string, component: string, disableStock: boolean) =>
    invoke<boolean>("set_home", { serial, component, disableStock }),
  restoreHome: (serial: string) => invoke<void>("restore_home", { serial }),

  catalog: () => invoke<CatalogEntry[]>("list_catalog"),
  findDownload: (serial: string, id: string) => invoke<Download | null>("find_download", { serial, id }),
  installFromCatalog: (serial: string, id: string) => invoke<number>("install_from_catalog", { serial, id }),
  startService: (serial: string, id: string) => invoke<number>("start_catalog_service", { serial, id }),

  command: (serial: string, command: string) => invoke<{ code: number; output: string }>("run_command", { serial, command }),
  log: (serial: string, level: LogLevel, pkg: string | null) => invoke<string>("read_log", { serial, level, package: pkg }),
  saveLog: (serial: string, level: LogLevel, pkg: string | null) => invoke<string>("save_log", { serial, level, package: pkg }),
  terminal: (serial: string) => invoke<void>("open_terminal", { serial }),

  jobs: () => invoke<Job[]>("list_jobs"),
  cancelJob: (id: number) => invoke<void>("cancel_job", { id }),
  clearJobs: () => invoke<void>("clear_jobs"),
  showInFolder: (path: string) => invoke<void>("show_in_folder", { path }),
  openWeb: (url: string) => invoke<void>("open_web", { url }),
  stopAndQuit: () => invoke<void>("stop_and_quit"),
};
