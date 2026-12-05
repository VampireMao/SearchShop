<script setup lang="ts">
import { computed, ref } from "vue";
import { useMessage } from "naive-ui";
import { save } from "@tauri-apps/plugin-dialog";
import { openUrl } from "@tauri-apps/plugin-opener";

import type { Product } from "../api";
import { useTaskStore } from "../stores/task";

const store = useTaskStore();
const message = useMessage();
const checkingId = ref<number | null>(null);

const rankingLabel = computed(() => {
  const step = store.steps.find((item) => item.kind === "rank");
  return step?.message ?? "尚未排序";
});

async function exportMarkdown() {
  if (!store.activeTask) {
    message.warning("先运行或选择一个任务");
    return;
  }

  try {
    const path = await save({
      defaultPath: `searchshop-${store.activeTask.id.slice(0, 8)}.md`,
      filters: [{ name: "Markdown", extensions: ["md"] }],
    });
    if (!path) return;
    await store.exportMarkdown(path);
    message.success("Markdown 已导出");
  } catch (error) {
    message.error(String(error));
  }
}

function openItem(url: string) {
  openUrl(url).catch(() => message.error("无法打开商品链接"));
}

function priceLabel(price: number) {
  if (!Number.isFinite(price)) return "-";
  return price.toFixed(2).replace(/\.?0+$/, "");
}

function salesLabel(sales: number | null) {
  if (sales === null) return "-";
  if (sales >= 10000) return `${(sales / 10000).toFixed(1)}万`;
  return String(sales);
}

async function checkPrice(product: Product) {
  checkingId.value = product.id;
  try {
    const updated = await store.checkPrice(product);
    message.success(`已核价：¥${priceLabel(updated.price)}`);
  } catch (error) {
    message.error(String(error));
  } finally {
    checkingId.value = null;
  }
}
</script>

<template>
  <section class="panel result-panel">
    <div class="panel-heading">
      <h2>
        结果 <span class="count">{{ store.products.length }}</span>
      </h2>
      <button
        class="text-btn"
        :disabled="store.products.length === 0"
        @click="exportMarkdown"
      >
        导出 Markdown
      </button>
    </div>

    <div class="result-meta">
      <span>排序：{{ rankingLabel }}</span>
      <span v-if="store.activeTask">
        任务 {{ store.activeTask.id.slice(0, 8) }}
      </span>
    </div>
    <div v-if="store.products.length > 0" class="price-hint">
      搜索卡片价格可能是最低 SKU（配件）价，可点「核价」确认主商品套餐价。
    </div>

    <div class="product-list">
      <article
        v-for="(product, index) in store.products"
        :key="product.id"
        class="product-card"
      >
        <div class="rank-badge">{{ product.rankNo ?? index + 1 }}</div>
        <div class="product-main">
          <div class="product-title">{{ product.title }}</div>
          <div class="product-meta">
            <span class="price">¥{{ priceLabel(product.price) }}</span>
            <span>销量 {{ salesLabel(product.sales) }}</span>
            <span>评分 {{ product.rating?.toFixed(1) ?? "-" }}</span>
            <span v-if="product.aiScore !== null" class="score">
              综合 {{ product.aiScore.toFixed(0) }}
            </span>
          </div>
          <div class="product-shop">{{ product.shopName ?? "未知店铺" }}</div>
          <div v-if="product.aiReason" class="ai-reason">
            <span class="ai-tag">AI</span>
            <span>{{ product.aiReason }}</span>
          </div>
        </div>
        <div class="product-actions">
          <button
            class="link-btn"
            :disabled="checkingId === product.id"
            @click="checkPrice(product)"
          >
            {{ checkingId === product.id ? "核价中…" : "核价" }}
          </button>
          <button class="link-btn" @click="openItem(product.itemUrl)">
            打开
          </button>
        </div>
      </article>

      <div v-if="store.products.length === 0" class="empty-state">
        <div class="empty-title">暂无结果</div>
        <div class="empty-copy">
          任务完成后，商品、价格和 AI 排序理由会出现在这里。
        </div>
      </div>
    </div>
  </section>
</template>
