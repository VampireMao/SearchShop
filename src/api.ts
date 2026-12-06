import { invoke } from "@tauri-apps/api/core";

export interface SearchSpec {
  site: string;
  keywords: string;
  priceMin?: number | null;
  priceMax?: number | null;
  minRating?: number | null;
  sort: string;
  exclude: string[];
  topN: number;
  maxPages: number;
}

export interface TaskRow {
  id: string;
  site: string;
  query: string;
  status: string;
  progress: number;
  total: number;
  error: string | null;
  createdAt: string;
  finishedAt: string | null;
}

export interface TaskStep {
  id: number;
  taskId: string;
  seq: number;
  kind: string;
  status: string;
  message: string;
  screenshotPath: string | null;
  createdAt: string;
}

export interface Product {
  id: number;
  taskId: string;
  siteItemId: string;
  title: string;
  price: number;
  sales: number | null;
  rating: number | null;
  shopName: string | null;
  itemUrl: string;
  imageUrl: string | null;
  sponsored: boolean;
  aiScore: number | null;
  aiReason: string | null;
  rankNo: number | null;
}

export interface TaskDetail {
  task: TaskRow;
  steps: TaskStep[];
  products: Product[];
}

export interface TaskEvent {
  taskId: string;
  kind: string;
  status: string;
  message: string;
  progress: number;
  total: number;
  step: TaskStep | null;
  product: Product | null;
}

export interface AppInfo {
  version: string;
  demoMode: boolean;
}

export interface BrowserInfo {
  kind: string;
  path: string;
  connected: boolean;
  message: string;
}

export interface Preferences {
  backgroundSearch: boolean;
}

export interface LlmSettings {
  provider: string;
  baseUrl: string;
  model: string;
  temperature: number;
  apiKeySet: boolean;
  configured: boolean;
}

export interface LlmSettingsInput {
  provider: string;
  baseUrl: string;
  model: string;
  temperature: number;
  apiKey?: string | null;
}

export interface LlmTestResult {
  ok: boolean;
  latencyMs: number;
  message: string;
}

export const api = {
  listTasks: () => invoke<TaskRow[]>("list_tasks"),
  getTask: (taskId: string) => invoke<TaskDetail>("get_task", { taskId }),
  createTask: (spec: SearchSpec, rawQuery?: string) =>
    invoke<TaskRow>("create_task", { spec, rawQuery: rawQuery ?? null }),
  cancelTask: (taskId: string) => invoke<void>("cancel_task", { taskId }),
  checkProductPrice: (productId: number) =>
    invoke<Product>("check_product_price", { productId }),
  exportMarkdown: (taskId: string, path?: string) =>
    invoke<string>("export_markdown", { taskId, path: path ?? null }),
  connectBrowser: () => invoke<void>("connect_browser"),
  focusBrowser: () => invoke<void>("focus_browser"),
  resumeTask: (taskId: string) => invoke<void>("resume_task", { taskId }),
  browserStatus: () => invoke<BrowserInfo | null>("browser_status"),
  extensionDir: () => invoke<string>("extension_dir"),
  openExtensionFolder: (path: string) =>
    invoke<void>("open_extension_folder", { path }),
  getPreferences: () => invoke<Preferences>("get_preferences"),
  savePreferences: (preferences: Preferences) =>
    invoke<Preferences>("save_preferences", { preferences }),
  getLlmSettings: () => invoke<LlmSettings>("get_llm_settings"),
  saveLlmSettings: (input: LlmSettingsInput) =>
    invoke<LlmSettings>("save_llm_settings", { input }),
  testLlmConnection: (input: LlmSettingsInput) =>
    invoke<LlmTestResult>("test_llm_connection", { input }),
  appInfo: () => invoke<AppInfo>("app_info"),
};
