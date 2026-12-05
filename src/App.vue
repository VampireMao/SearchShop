<script setup lang="ts">
import { computed, onMounted, onUnmounted } from "vue";
import { NMessageProvider } from "naive-ui";

import QueryPanel from "./components/QueryPanel.vue";
import ResultPanel from "./components/ResultPanel.vue";
import RunPanel from "./components/RunPanel.vue";
import SettingsPanel from "./components/SettingsPanel.vue";
import { useTaskStore } from "./stores/task";

const store = useTaskStore();

const browserText = computed(() => {
  const info = store.browserInfo;
  if (info?.connected) {
    return `${info.kind} 已连接`;
  }
  return "淘宝 · 扩展未连接";
});

onMounted(() => {
  store.init().catch((error) => {
    console.error("初始化失败", error);
  });
});

onUnmounted(() => {
  store.cleanup();
});
</script>

<template>
  <NMessageProvider>
    <div class="app-shell">
      <header class="topbar">
        <div class="brand">
          <div class="brand-mark">S</div>
          <div>
            <div class="brand-name">SearchShop</div>
            <div class="brand-sub">AI 购物搜索工作台</div>
          </div>
        </div>

        <nav class="site-tabs">
          <button class="site-tab active">淘宝</button>
          <button class="site-tab" disabled>京东</button>
        </nav>

        <div class="topbar-right">
          <span
            class="status-dot"
            :class="{ ready: store.browserConnected }"
          ></span>
          <span class="status-text">{{ browserText }}</span>
          <span class="model-chip">DeepSeek</span>
          <button class="icon-btn" @click="store.openSettings()">
            设置
          </button>
        </div>
      </header>

      <main class="workspace">
        <QueryPanel />
        <RunPanel />
        <ResultPanel />
      </main>

      <footer class="statusbar">
        <span>SQLite 已连接</span>
        <span>浏览器扩展桥接 · 淘宝 5 页采集</span>
        <span class="statusbar-right">Tauri 2 · Rust</span>
      </footer>

      <SettingsPanel v-if="store.settingsOpen" />
    </div>
  </NMessageProvider>
</template>
