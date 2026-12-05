<script setup lang="ts">
import { useMessage } from "naive-ui";

import { statusLabel, useTaskStore } from "../stores/task";

const store = useTaskStore();
const message = useMessage();

async function start() {
  try {
    await store.start();
  } catch (error) {
    message.error(String(error));
  }
}

async function cancel() {
  try {
    await store.cancel();
  } catch (error) {
    message.error(String(error));
  }
}

async function select(taskId: string) {
  try {
    await store.selectTask(taskId);
  } catch (error) {
    message.error(String(error));
  }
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

function formatTime(iso: string) {
  const date = new Date(iso);
  if (Number.isNaN(date.getTime())) return "";
  return date.toLocaleTimeString("zh-CN", {
    hour: "2-digit",
    minute: "2-digit",
  });
}
</script>

<template>
  <section class="panel query-panel">
    <div class="panel-heading">
      <h2>搜索需求</h2>
      <span class="caption">自然语言 → SearchSpec</span>
    </div>

    <label class="field-label" for="query">告诉 Agent 你想找什么</label>
    <textarea
      id="query"
      v-model="store.query"
      class="query-input"
      rows="4"
      placeholder="例如：500 元以内机械键盘，评分 4.8 以上，按销量"
    />

    <div class="action-row">
      <button
        class="primary-btn"
        :disabled="
          store.running || !store.query.trim() || !store.browserConnected
        "
        @click="start"
      >
        {{ store.running ? "运行中…" : "开始搜索" }}
      </button>
      <button v-if="store.running" class="secondary-btn" @click="cancel">
        取消
      </button>
    </div>

    <div class="hint-box">
      <strong>
        {{
          store.browserConnected
            ? `${store.browserInfo?.kind} 已连接`
            : "需要加载浏览器扩展"
        }}
      </strong>
      <template v-if="store.browserConnected">
        <span>
          扩展已在你的日常浏览器里运行。开始搜索会打开淘宝搜索页，采集 5 页并做本地综合排序。
        </span>
        <button class="hint-btn" @click="connect">打开淘宝</button>
      </template>
      <template v-else>
        <span>
          1. 打开 Edge/Chrome 扩展管理页，开启开发者模式<br />
          2. 点击“加载解压扩展”，选择下面的 extension 目录<br />
          3. 回到这里，连接状态会自动变绿
        </span>
        <code v-if="store.extensionDir" class="extension-path">
          {{ store.extensionDir }}
        </code>
        <button class="hint-btn" @click="openExtension">打开扩展目录</button>
      </template>
    </div>

    <div class="history">
      <div class="section-label">历史任务</div>
      <button
        v-for="task in store.tasks"
        :key="task.id"
        class="history-item"
        :class="{ active: store.activeTask?.id === task.id }"
        @click="select(task.id)"
      >
        <span class="history-query">{{ task.query }}</span>
        <span class="history-meta">
          {{ statusLabel(task.status) }} · {{ formatTime(task.createdAt) }}
        </span>
      </button>
      <div v-if="store.tasks.length === 0" class="empty-hint">
        还没有任务，点击“开始搜索”试试。
      </div>
    </div>
  </section>
</template>
