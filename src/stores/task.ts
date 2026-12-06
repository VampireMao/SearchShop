import { defineStore } from "pinia";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

import {
  api,
  type BrowserInfo,
  type LlmSettings,
  type LlmSettingsInput,
  type LlmTestResult,
  type Preferences,
  type Product,
  type SearchSpec,
  type TaskEvent,
  type TaskRow,
  type TaskStep,
} from "../api";

interface TaskState {
  tasks: TaskRow[];
  activeTask: TaskRow | null;
  steps: TaskStep[];
  products: Product[];
  running: boolean;
  query: string;
  browserInfo: BrowserInfo | null;
  extensionDir: string;
  llmSettings: LlmSettings | null;
  preferences: Preferences | null;
  settingsOpen: boolean;
  unlisten: UnlistenFn | null;
  unlistenBrowser: UnlistenFn | null;
}

function extractKeywords(input: string): string {
  return input
    .replace(/(帮我|帮忙|请)\s*(搜索|搜一下|搜|查找|找一下|找|查一下|查)/g, " ")
    .replace(/^(搜索|搜一下|搜|查找|找一下|找|查一下|查)\s*/g, " ")
    .replace(
      /^(?:(?:请问|请帮我|请|帮我|帮忙)\s*)?(?:我想要|我想买|我想找|我想看看|我要买|我要找|我需要|我要|想要|想买|想找|需要|求推荐|推荐一下|推荐(?=\s*一[款个台块]))(?:\s*一[款个台块])?\s*/g,
      " ",
    )
    .replace(/价格\s*\d+(\.\d+)?\s*(元|块)?\s*(以内|以下|内|左右|封顶)?/g, "")
    .replace(
      /(价格\s*)?(不超过|不高于|最多|低于|小于|预算)\s*\d+(\.\d+)?\s*(元|块)?/g,
      "",
    )
    .replace(/\d+(\.\d+)?\s*(元|块)\s*(以内|以下|内|左右|封顶)?/g, "")
    .replace(/价格\s*(?:≤|<=|<)\s*\d+(\.\d+)?/g, "")
    .replace(
      /评分\s*(?:≥|>=|>)?\s*\d+(\.\d+)?\s*(分)?\s*(以上|及以上|以下)?/g,
      "",
    )
    .replace(/\d+(\.\d+)?\s*分\s*(以上|及以上|以下)/g, "")
    .replace(
      /按(?:照)?\s*(?:销量|价格|综合|评分|好评|口碑|热销)(?:\s*从(?:低到高|高到低))?\s*(?:排序|排列)?/g,
      " ",
    )
    .replace(
      /(销量优先|热销|好评优先|口碑优先|价格从低到高|评分从高到低|评分从高|价格从高到低)(?:排序|排列)?/g,
      " ",
    )
    .replace(/从(?:低到高|高到低)(?:排序|排列)?/g, " ")
    .replace(/(最便宜|便宜的|低价|价格低|性价比高|划算)(的)?/g, " ")
    .replace(/[，,。！!？?]/g, " ")
    .replace(/\s+/g, " ")
    .replace(/^\s*(?:一[款个台块]\s*)?的*\s*/, "")
    .trim();
}

function detectSort(input: string): string {
  if (/销量|卖得最多|热销/.test(input)) return "sales_desc";
  if (/按(?:照)?评分|评分从高|好评优先|口碑优先/.test(input)) {
    return "rating_desc";
  }
  if (
    /最便宜|便宜|低价|价格低|性价比高|划算|价格从低|按(?:照)?价格/.test(
      input,
    )
  ) {
    return "price_asc";
  }
  return "relevance";
}

function parsePriceMax(input: string): number | null {
  const patterns = [
    /(\d+(?:\.\d+)?)\s*(?:元|块)\s*(?:以内|以下|内|左右|封顶)/,
    /(?:不超过|不高于|最多|低于|小于|预算)\s*(\d+(?:\.\d+)?)\s*(?:元|块)?/,
    /价格\s*(?:≤|<=|<)\s*(\d+(?:\.\d+)?)/,
  ];

  for (const pattern of patterns) {
    const match = input.match(pattern);
    if (!match) continue;
    const value = Number(match[1]);
    if (Number.isFinite(value) && value > 0) {
      return value;
    }
  }

  return null;
}

function parseMinRating(input: string): number | null {
  const patterns = [
    /评分\s*(?:≥|>=|>)?\s*(\d(?:\.\d+)?)\s*分?\s*(?:以上|及以上|\+)/,
    /(\d(?:\.\d+)?)\s*分\s*(?:以上|及以上)/,
  ];

  for (const pattern of patterns) {
    const match = input.match(pattern);
    if (!match) continue;
    const value = Number(match[1]);
    if (Number.isFinite(value) && value > 0) {
      return value;
    }
  }

  return null;
}

export function statusLabel(status: string): string {
  switch (status) {
    case "queued":
      return "排队中";
    case "running":
      return "运行中";
    case "waiting_human":
      return "等待人工";
    case "done":
      return "已完成";
    case "failed":
      return "失败";
    case "cancelled":
      return "已取消";
    default:
      return status;
  }
}

export const useTaskStore = defineStore("task", {
  state: (): TaskState => ({
    tasks: [],
    activeTask: null,
    steps: [],
    products: [],
    running: false,
    query: "500 元以内机械键盘，评分 4.8 以上，按销量",
    browserInfo: null,
    extensionDir: "",
    llmSettings: null,
    preferences: null,
    settingsOpen: false,
    unlisten: null,
    unlistenBrowser: null,
  }),

  getters: {
    progressPercent(state): number {
      if (!state.activeTask || state.activeTask.total <= 0) return 0;
      return Math.min(
        100,
        Math.round((state.activeTask.progress / state.activeTask.total) * 100),
      );
    },
    currentPage(state): number {
      if (!state.activeTask) return 0;
      return Math.min(state.activeTask.progress, state.activeTask.total);
    },
    browserConnected(state): boolean {
      return !!state.browserInfo?.connected;
    },
  },

  actions: {
    async init() {
      await this.bindEvents();
      await this.bindBrowserEvents();
      await this.refreshBrowserStatus();
      await this.loadExtensionDir();
      await this.loadPreferences();
      await this.refreshTasks();
      if (this.tasks.length > 0) {
        await this.selectTask(this.tasks[0].id);
      }
    },

    async bindEvents() {
      if (this.unlisten) return;
      this.unlisten = await listen<TaskEvent>("task://event", (event) => {
        const payload = event.payload;

        if (!this.activeTask || payload.taskId !== this.activeTask.id) {
          if (payload.kind === "done" || payload.kind === "error") {
            void this.refreshTasks();
          }
          return;
        }

        if (payload.kind === "state") {
          this.activeTask.status = payload.status;
          if (payload.status === "failed") {
            this.activeTask.error = payload.message;
          }
          this.running = ["queued", "running", "waiting_human"].includes(
            payload.status,
          );
          return;
        }

        if (payload.kind === "step" && payload.step) {
          const index = this.steps.findIndex(
            (step) => step.id === payload.step!.id,
          );
          if (index >= 0) {
            this.steps[index] = payload.step;
          } else {
            this.steps.push(payload.step);
          }
          return;
        }

        if (payload.kind === "progress") {
          this.activeTask.progress = payload.progress;
          this.activeTask.total = payload.total;
          return;
        }

        if (payload.kind === "product" && payload.product) {
          if (!this.products.some((item) => item.id === payload.product!.id)) {
            this.products.push(payload.product);
            this.products.sort(
              (a, b) => (a.rankNo ?? 9999) - (b.rankNo ?? 9999),
            );
          }
          return;
        }

        if (payload.kind === "done") {
          this.running = false;
          void this.refreshTasks();
          void this.selectTask(payload.taskId);
          return;
        }

        if (payload.kind === "error") {
          this.running = false;
          this.activeTask.status = "failed";
          this.activeTask.error = payload.message;
          void this.refreshTasks();
        }
      });
    },

    async bindBrowserEvents() {
      if (this.unlistenBrowser) return;
      this.unlistenBrowser = await listen<BrowserInfo>(
        "browser://status",
        (event) => {
          this.browserInfo = event.payload;
        },
      );
    },

    async refreshBrowserStatus() {
      try {
        this.browserInfo = await api.browserStatus();
      } catch {
        this.browserInfo = null;
      }
    },

    async loadExtensionDir() {
      try {
        this.extensionDir = await api.extensionDir();
      } catch {
        this.extensionDir = "";
      }
    },

    async openSettings() {
      await this.loadPreferences();
      await this.loadLlmSettings();
      this.settingsOpen = true;
    },

    async loadPreferences() {
      try {
        this.preferences = await api.getPreferences();
      } catch {
        this.preferences = null;
      }
    },

    async savePreferences(preferences: Preferences) {
      this.preferences = await api.savePreferences(preferences);
      return this.preferences;
    },

    closeSettings() {
      this.settingsOpen = false;
    },

    async loadLlmSettings() {
      try {
        this.llmSettings = await api.getLlmSettings();
      } catch {
        this.llmSettings = null;
      }
    },

    async saveLlmSettings(input: LlmSettingsInput) {
      const settings = await api.saveLlmSettings(input);
      this.llmSettings = settings;
      return settings;
    },

    async testLlmConnection(input: LlmSettingsInput): Promise<LlmTestResult> {
      return api.testLlmConnection(input);
    },

    async openExtensionFolder() {
      if (!this.extensionDir) {
        await this.loadExtensionDir();
      }
      if (!this.extensionDir) {
        throw new Error("未找到 extension 目录");
      }
      await api.openExtensionFolder(this.extensionDir);
    },

    async refreshTasks() {
      this.tasks = await api.listTasks();
    },

    async start() {
      const raw = this.query.trim();
      if (!raw || this.running) return;
      if (!this.browserConnected) {
        throw new Error(
          "浏览器扩展未连接：请先在 Edge/Chrome 加载 extension 目录。",
        );
      }

      const priceMax = parsePriceMax(raw);
      const minRating = parseMinRating(raw);
      const keywords = extractKeywords(raw) || raw;
      const spec: SearchSpec = {
        site: "taobao",
        keywords,
        priceMax,
        minRating,
        sort: detectSort(raw),
        exclude: [],
        topN: 20,
        maxPages: 5,
      };

      const task = await api.createTask(spec, raw);
      this.activeTask = task;
      this.steps = [];
      this.products = [];
      this.running = true;
      await this.refreshTasks();
    },

    async selectTask(taskId: string) {
      const detail = await api.getTask(taskId);
      this.activeTask = detail.task;
      this.steps = detail.steps;
      this.products = detail.products;
      this.running = ["queued", "running", "waiting_human"].includes(
        detail.task.status,
      );
    },

    async cancel() {
      if (!this.activeTask) return;
      await api.cancelTask(this.activeTask.id);
      this.running = false;
      this.activeTask.status = "cancelled";
      await this.refreshTasks();
    },

    async checkPrice(product: Product) {
      const updated = await api.checkProductPrice(product.id);
      const index = this.products.findIndex((item) => item.id === updated.id);
      if (index >= 0) {
        this.products[index] = updated;
      }
      return updated;
    },

    async exportMarkdown(path?: string) {
      if (!this.activeTask) return "";
      return api.exportMarkdown(this.activeTask.id, path);
    },

    async connectBrowser() {
      if (!this.browserConnected) {
        throw new Error(
          "浏览器扩展未连接：请先在 Edge/Chrome 加载 extension 目录。",
        );
      }
      await api.connectBrowser();
    },

    async focusBrowser() {
      if (!this.browserConnected) {
        throw new Error("浏览器扩展未连接");
      }
      await api.focusBrowser();
    },

    async resume() {
      if (!this.activeTask) return;
      await api.resumeTask(this.activeTask.id);
    },

    cleanup() {
      this.unlisten?.();
      this.unlistenBrowser?.();
      this.unlisten = null;
      this.unlistenBrowser = null;
    },
  },
});
