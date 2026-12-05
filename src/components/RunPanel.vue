<script setup lang="ts">
import { computed } from "vue";
import { useMessage } from "naive-ui";

import { statusLabel, useTaskStore } from "../stores/task";

const store = useTaskStore();
const message = useMessage();

const statusText = computed(() =>
  store.activeTask ? statusLabel(store.activeTask.status) : "空闲",
);

const statusClass = computed(() => {
  const status = store.activeTask?.status;
  if (status === "waiting_human") return "warning";
  if (status === "failed" || status === "cancelled") return "danger";
  if (status === "done") return "success";
  if (status === "running" || status === "queued") return "running";
  return "";
});

const isWaiting = computed(
  () => store.activeTask?.status === "waiting_human",
);

const browserLabel = computed(() => {
  const info = store.browserInfo;
  if (info?.connected) {
    return `${info.kind} 已连接`;
  }
  return "浏览器扩展未连接";
});

const browserMessage = computed(
  () =>
    store.browserInfo?.message ??
    "请先在 Edge/Chrome 扩展管理页加载 extension 目录",
);

function kindLabel(kind: string) {
  const labels: Record<string, string> = {
    parse: "解析",
    browser: "浏览器",
    login: "登录",
    collect: "采集",
    rank: "排序",
    export: "导出",
  };
  return labels[kind] ?? kind;
}

function formatTime(iso: string) {
  const date = new Date(iso);
  if (Number.isNaN(date.getTime())) return "";
  return date.toLocaleTimeString("zh-CN", {
    hour: "2-digit",
    minute: "2-digit",
  });
}

async function connect() {
  try {
    await store.connectBrowser();
    message.info("正在你的浏览器里打开淘宝。");
  } catch (error) {
    message.error(String(error));
  }
}

async function openExtension() {
  try {
    await store.openExtensionFolder();
  } catch (error) {
    message.error(String(error));
  }
}

async function focus() {
  try {
    await store.focusBrowser();
  } catch (error) {
    message.error(String(error));
  }
}

async function resume() {
  try {
    await store.resume();
    message.success("已通知 Agent 继续执行");
  } catch (error) {
    message.error(String(error));
  }
}
</script>

<template>
  <section class="panel run-panel">
    <div class="panel-heading">
      <h2>实时运行</h2>
      <span class="pill" :class="statusClass">{{ statusText }}</span>
    </div>

    <div class="progress-track">
      <div
        class="progress-fill"
        :style="{ width: `${store.progressPercent}%` }"
      ></div>
    </div>
    <div class="progress-meta">
      <span>
        第 {{ store.currentPage }} / {{ store.activeTask?.total ?? 5 }} 页
      </span>
      <span>{{ store.progressPercent }}%</span>
    </div>

    <div v-if="isWaiting" class="human-banner">
      <div class="human-copy">
        <strong>需要你操作</strong>
        <span>请在 Chrome / Edge 完成登录或验证码</span>
      </div>
      <div class="banner-actions">
        <button class="banner-btn ghost" @click="focus">聚焦浏览器</button>
        <button class="banner-btn" @click="resume">我已登录，继续</button>
      </div>
    </div>

    <div v-if="store.activeTask?.error" class="error-banner">
      {{ store.activeTask.error }}
    </div>

    <div class="timeline">
      <div
        v-for="step in store.steps"
        :key="step.id"
        class="timeline-item"
        :class="step.status"
      >
        <span class="timeline-icon">
          {{
            step.status === "done"
              ? "✓"
              : step.status === "active"
                ? "●"
                : "○"
          }}
        </span>
        <div class="timeline-body">
          <div class="timeline-message">{{ step.message }}</div>
          <div class="timeline-meta">
            {{ kindLabel(step.kind) }} · {{ formatTime(step.createdAt) }}
          </div>
        </div>
      </div>

      <div v-if="store.steps.length === 0" class="empty-state">
        <div class="empty-title">等待任务</div>
        <div class="empty-copy">
          在左侧输入需求并点击“开始搜索”。首次使用先连接淘宝，在弹出的浏览器里登录。
        </div>
      </div>
    </div>

    <div class="browser-card">
      <div class="browser-copy">
        <div class="browser-title">{{ browserLabel }}</div>
        <div class="browser-sub">{{ browserMessage }}</div>
      </div>
      <div class="browser-actions">
        <template v-if="store.browserConnected">
          <button class="browser-btn secondary" @click="connect">
            打开淘宝
          </button>
          <button class="browser-btn" @click="focus">聚焦浏览器</button>
        </template>
        <button v-else class="browser-btn" @click="openExtension">
          打开扩展目录
        </button>
      </div>
    </div>
  </section>
</template>
