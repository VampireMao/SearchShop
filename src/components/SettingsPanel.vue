<script setup lang="ts">
import { onMounted, reactive, ref, watch } from "vue";
import { useMessage } from "naive-ui";

import type { LlmTestResult } from "../api";
import { useTaskStore } from "../stores/task";

const store = useTaskStore();
const message = useMessage();

const presets = [
  {
    value: "deepseek",
    label: "DeepSeek",
    baseUrl: "https://api.deepseek.com/v1",
    model: "deepseek-chat",
  },
  {
    value: "openai",
    label: "OpenAI",
    baseUrl: "https://api.openai.com/v1",
    model: "gpt-4o-mini",
  },
  {
    value: "ollama",
    label: "Ollama 本地",
    baseUrl: "http://127.0.0.1:11434/v1",
    model: "qwen2.5:7b",
  },
  {
    value: "custom",
    label: "自定义 OpenAI 兼容",
    baseUrl: "",
    model: "",
  },
];

const form = reactive({
  provider: "deepseek",
  baseUrl: "https://api.deepseek.com/v1",
  model: "deepseek-chat",
  temperature: 0.2,
  apiKey: "",
});

const testResult = ref<LlmTestResult | null>(null);
const testing = ref(false);
const saving = ref(false);
const backgroundSearch = ref(true);

function fillForm() {
  const settings = store.llmSettings;
  if (!settings) return;
  form.provider = settings.provider || "custom";
  form.baseUrl = settings.baseUrl;
  form.model = settings.model;
  form.temperature = settings.temperature;
}

onMounted(async () => {
  if (!store.preferences) {
    await store.loadPreferences();
  }
  if (!store.llmSettings) {
    await store.loadLlmSettings();
  }
});

watch(
  () => store.llmSettings,
  () => {
    fillForm();
  },
  { immediate: true },
);

watch(
  () => store.preferences,
  (preferences) => {
    if (preferences) {
      backgroundSearch.value = preferences.backgroundSearch;
    }
  },
  { immediate: true },
);

async function onBackgroundToggle() {
  try {
    await store.savePreferences({
      backgroundSearch: backgroundSearch.value,
    });
    message.success(
      backgroundSearch.value ? "已切换为后台搜索" : "已切换为当前标签页搜索",
    );
  } catch (error) {
    message.error(String(error));
    backgroundSearch.value = store.preferences?.backgroundSearch ?? true;
  }
}

function onProviderChange() {
  const preset = presets.find((item) => item.value === form.provider);
  if (preset && preset.value !== "custom") {
    form.baseUrl = preset.baseUrl;
    form.model = preset.model;
  }
  testResult.value = null;
}

function payload() {
  return {
    provider: form.provider,
    baseUrl: form.baseUrl.trim(),
    model: form.model.trim(),
    temperature: Number(form.temperature) || 0,
    apiKey: form.apiKey.trim() || null,
  };
}

async function save() {
  saving.value = true;
  try {
    await store.saveLlmSettings(payload());
    form.apiKey = "";
    fillForm();
    message.success("模型设置已保存");
  } catch (error) {
    message.error(String(error));
  } finally {
    saving.value = false;
  }
}

async function test() {
  testing.value = true;
  testResult.value = null;
  try {
    testResult.value = await store.testLlmConnection(payload());
  } catch (error) {
    testResult.value = {
      ok: false,
      latencyMs: 0,
      message: String(error),
    };
  } finally {
    testing.value = false;
  }
}

function close() {
  store.closeSettings();
}
</script>

<template>
  <div class="modal-backdrop" @click.self="close">
    <section class="settings-modal" aria-label="模型设置">
      <header class="settings-head">
        <div>
          <h2>设置</h2>
          <p>
            配置模型接口与搜索标签页行为。模型兼容 OpenAI 的
            <code>/chat/completions</code> 接口：DeepSeek、OpenAI、Ollama
            或任意自建服务都可以。
          </p>
        </div>
        <button class="icon-btn" @click="close">关闭</button>
      </header>

      <div class="form-grid">
        <label class="form-field">
          <span>服务商</span>
          <select v-model="form.provider" @change="onProviderChange">
            <option
              v-for="preset in presets"
              :key="preset.value"
              :value="preset.value"
            >
              {{ preset.label }}
            </option>
          </select>
        </label>

        <label class="form-field">
          <span>Base URL</span>
          <input
            v-model="form.baseUrl"
            placeholder="https://api.deepseek.com/v1"
            spellcheck="false"
          />
        </label>

        <label class="form-field">
          <span>模型名称</span>
          <input
            v-model="form.model"
            placeholder="deepseek-chat"
            spellcheck="false"
          />
        </label>

        <label class="form-field">
          <span>API Key</span>
          <input
            v-model="form.apiKey"
            type="password"
            :placeholder="
              store.llmSettings?.apiKeySet
                ? '已保存，留空则不修改'
                : 'sk-...'
            "
            autocomplete="off"
          />
        </label>

        <label class="form-field">
          <span>Temperature</span>
          <input
            v-model.number="form.temperature"
            type="number"
            min="0"
            max="2"
            step="0.1"
          />
        </label>

        <div class="form-field">
          <span>搜索标签页</span>
          <label class="switch-row">
            <input
              v-model="backgroundSearch"
              type="checkbox"
              @change="onBackgroundToggle"
            />
            <span>在后台标签页搜索（登录/验证时自动切前台）</span>
          </label>
        </div>
      </div>

      <p class="settings-hint">
        本地模型示例：Base URL 填 http://127.0.0.1:11434/v1，模型填
        qwen2.5:7b。API Key 存在 Windows 凭据管理器，不写入 SQLite。
      </p>

      <div v-if="testResult" class="test-result" :class="{ ok: testResult.ok }">
        {{ testResult.ok ? "✓" : "✕" }} {{ testResult.message }}
      </div>

      <div class="settings-actions">
        <button
          class="secondary-btn"
          :disabled="testing || saving"
          @click="test"
        >
          {{ testing ? "测试中…" : "测试连接" }}
        </button>
        <button
          class="primary-btn settings-save"
          :disabled="saving || testing"
          @click="save"
        >
          {{ saving ? "保存中…" : "保存" }}
        </button>
      </div>
    </section>
  </div>
</template>
