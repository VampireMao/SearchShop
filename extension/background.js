const WS_URL = "ws://127.0.0.1:17890/agent?token=searchshop-local";
const TAOBAO_URLS = ["*://*.taobao.com/*", "*://*.tmall.com/*"];

let socket = null;
let reconnectTimer = null;
let currentTabId = null;
let dedicatedTabId = null;

function detectBrowser() {
  const ua = navigator.userAgent;
  if (ua.includes("Edg/")) return "Edge";
  if (ua.includes("Chrome/")) return "Chrome";
  return "浏览器";
}

function setBadge(text, color) {
  chrome.action.setBadgeText({ text });
  if (color) chrome.action.setBadgeBackgroundColor({ color });
}

function send(payload) {
  if (socket && socket.readyState === WebSocket.OPEN) {
    socket.send(JSON.stringify(payload));
  }
}

function connect() {
  if (
    socket &&
    (socket.readyState === WebSocket.OPEN ||
      socket.readyState === WebSocket.CONNECTING)
  ) {
    return;
  }

  socket = new WebSocket(WS_URL);

  socket.onopen = () => {
    setBadge("ON", "#16a34a");
    send({
      type: "hello",
      token: "searchshop-local",
      version: "0.1.3",
      browser: detectBrowser(),
    });
  };

  socket.onmessage = async (event) => {
    let message;
    try {
      message = JSON.parse(event.data);
    } catch {
      return;
    }

    if (message.type === "ping") {
      send({ type: "pong" });
      return;
    }

    if (!message.id || !message.action) return;

    try {
      const data = await handleCommand(message.action, message.payload || {});
      send({ id: message.id, ok: true, data });
    } catch (error) {
      send({
        id: message.id,
        ok: false,
        error: String((error && error.message) || error),
      });
    }
  };

  socket.onclose = () => {
    setBadge("OFF", "#9ca3af");
    socket = null;
    clearTimeout(reconnectTimer);
    reconnectTimer = setTimeout(connect, 3000);
  };

  socket.onerror = () => {
    try {
      socket.close();
    } catch {
      // ignore
    }
  };
}

async function handleCommand(action, payload) {
  switch (action) {
    case "open":
      return openTaobao(payload.url, payload.background === true);
    case "close":
      return closeSearchTab();
    case "state":
      return getPageState();
    case "extract":
      return extractProducts();
    case "next":
      return nextPage(payload.page);
    case "inspect":
      return inspectProduct(payload.url);
    case "focus":
      return focusTab();
    case "ping":
      return { ok: true };
    default:
      throw new Error(`未知命令: ${action}`);
  }
}

function sleep(ms) {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

function isTaobaoUrl(url) {
  return /^https?:\/\/([^/]+\.)?(taobao|tmall)\.com(?::\d+)?(?:[/?#]|$)/i.test(
    url || ""
  );
}

function isTaobaoItemUrl(url) {
  return /^https?:\/\/(item\.taobao\.com|detail\.tmall\.com|item\.tmall\.com)\/item\.htm\?[^#]*\bid=\d+/i.test(
    url || ""
  );
}

async function inspectProduct(url) {
  const target = (url || "").trim();
  if (!isTaobaoItemUrl(target)) {
    throw new Error("只允许解析淘宝/天猫商品详情页");
  }

  const tab = await chrome.tabs.create({ url: target, active: false });
  if (!tab || tab.id === undefined) {
    throw new Error("无法打开商品详情页");
  }

  try {
    await waitForLoad(tab.id, 30000);
    await sleep(1800);
    const data = await execute(tab.id, readSkuOptions);
    if (!data || !Array.isArray(data.skus) || data.skus.length === 0) {
      throw new Error("没有在详情页解析到套餐价格");
    }
    return data;
  } finally {
    try {
      await chrome.tabs.remove(tab.id);
    } catch {
      // ignore
    }
  }
}

async function findTab() {
  if (dedicatedTabId !== null) {
    try {
      const tab = await chrome.tabs.get(dedicatedTabId);
      if (tab) return tab;
    } catch {
      // ignore
    }
    throw new Error("后台搜索标签页已关闭，请重新开始任务");
  }

  if (currentTabId !== null) {
    try {
      const tab = await chrome.tabs.get(currentTabId);
      if (tab && isTaobaoUrl(tab.url)) return tab;
    } catch {
      currentTabId = null;
    }
  }

  const active = await chrome.tabs.query({
    url: TAOBAO_URLS,
    active: true,
    currentWindow: true,
  });
  if (active.length > 0) {
    currentTabId = active[0].id;
    return active[0];
  }

  const all = await chrome.tabs.query({ url: TAOBAO_URLS });
  if (all.length > 0) {
    currentTabId = all[0].id;
    return all[0];
  }

  return null;
}

async function waitForLoad(tabId, timeoutMs = 20000) {
  await sleep(500);
  const start = Date.now();
  while (Date.now() - start < timeoutMs) {
    try {
      const tab = await chrome.tabs.get(tabId);
      if (tab.status === "complete") return tab;
    } catch {
      return null;
    }
    await sleep(500);
  }
  try {
    return await chrome.tabs.get(tabId);
  } catch {
    return null;
  }
}

async function openTaobao(url, background = false) {
  const target = url || "https://www.taobao.com";
  if (!isTaobaoUrl(target)) {
    throw new Error("只允许打开淘宝/天猫页面");
  }

  let tab;

  if (background) {
    if (dedicatedTabId !== null) {
      try {
        tab = await chrome.tabs.update(dedicatedTabId, {
          url: target,
          active: false,
        });
      } catch {
        dedicatedTabId = null;
      }
    }
    if (!tab) {
      tab = await chrome.tabs.create({ url: target, active: false });
    }
  } else if (dedicatedTabId !== null) {
    // 后台任务进行中，用户手动“打开淘宝”时另开前台标签页，避免打断任务。
    tab = await chrome.tabs.create({ url: target, active: true });
  } else {
    const existing = await findTab();
    if (existing) {
      tab = await chrome.tabs.update(existing.id, { url: target, active: true });
    } else {
      tab = await chrome.tabs.create({ url: target, active: true });
    }
  }

  if (!tab || tab.id === undefined) {
    throw new Error("无法打开淘宝标签页");
  }

  currentTabId = tab.id;
  if (background) {
    dedicatedTabId = tab.id;
  }

  await waitForLoad(tab.id);
  await sleep(background ? 400 : 1200);

  const updated = await chrome.tabs.get(tab.id);
  return {
    tabId: tab.id,
    url: updated.url || target,
    title: updated.title || "",
  };
}

async function closeSearchTab() {
  if (dedicatedTabId === null) {
    return { closed: false };
  }

  const id = dedicatedTabId;
  dedicatedTabId = null;
  if (currentTabId === id) {
    currentTabId = null;
  }

  try {
    await chrome.tabs.remove(id);
    return { closed: true };
  } catch {
    return { closed: false };
  }
}

async function execute(tabId, func) {
  const results = await chrome.scripting.executeScript({
    target: { tabId },
    func,
  });
  return results && results[0] ? results[0].result : null;
}

async function getPageState() {
  const tab = await findTab();
  if (!tab) throw new Error("没有打开的淘宝页面");
  return execute(tab.id, readPageState);
}

async function extractProducts() {
  const tab = await findTab();
  if (!tab) throw new Error("没有打开的淘宝页面");
  const result = await execute(tab.id, readProducts);
  return result || [];
}

function addPageParam(url, pageNo) {
  const page = String(pageNo);
  if (/[?&]page=\d+/.test(url)) {
    return url.replace(/([?&]page=)\d+/, `$1${page}`);
  }
  if (url.includes("?")) {
    return `${url}&page=${page}`;
  }
  return `${url}?page=${page}`;
}

async function nextPage(pageNo) {
  const tab = await findTab();
  if (!tab) throw new Error("没有打开的淘宝页面");

  const clicked = await execute(tab.id, clickNext);
  if (clicked) {
    await sleep(1600);
    await waitForLoad(tab.id);
    await sleep(1200);
    return { advanced: true };
  }

  const current = tab.url || "";
  const nextUrl = addPageParam(current, pageNo);
  if (nextUrl === current) {
    return { advanced: false };
  }

  await chrome.tabs.update(tab.id, { url: nextUrl });
  await waitForLoad(tab.id);
  await sleep(1200);
  return { advanced: true };
}

async function focusTab() {
  const tab = await findTab();
  if (!tab) throw new Error("没有打开的淘宝页面");

  await chrome.tabs.update(tab.id, { active: true });
  if (tab.windowId !== undefined && tab.windowId !== null) {
    await chrome.windows.update(tab.windowId, { focused: true });
  }
  return { ok: true };
}

// 以下函数会被注入到淘宝页面执行，必须保持自包含，不能引用外部变量。

function readPageState() {
  const text = ((document.body && document.body.innerText) || "").slice(
    0,
    30000,
  );
  const url = location.href;
  const loginPage = /login\.(taobao|tmall)\.com/i.test(url);
  const loginText = /亲，请登录|请登录|扫码登录|账号登录/.test(text);
  const userEl = document.querySelector(
    '[class*="nick"], [class*="Nick"], [class*="user-info"], [class*="userInfo"], [class*="site-nav-user"], [class*="UserName"], [class*="member"]',
  );
  const hasUserText =
    /我的淘宝|购物车|收藏夹|消息/.test(text) && !/亲，请登录/.test(text);
  const hasUser = !!(
    (userEl && (userEl.innerText || "").trim()) ||
    hasUserText
  );
  const risk =
    /验证码|滑块|安全验证|访问受限|异常流量|亲，小二正忙/.test(text) ||
    /punish|captcha|x5sec|sec\.taobao\.com/i.test(url);
  return {
    url,
    loginPage,
    loginText,
    hasUser,
    risk,
    title: document.title,
  };
}

async function readProducts() {
  const selector =
    'a[href*="item.taobao.com/item.htm"], a[href*="detail.tmall.com/item.htm"], a[href*="item.tmall.com/item.htm"]';
  const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
  const seen = new Set();
  const items = [];

  // 每滚过一屏就收集一次，避免虚拟列表把上面的行卸载后漏掉。
  const collectVisible = () => {
    const anchors = Array.from(document.querySelectorAll(selector));
    for (const a of anchors) {
      const href = a.href || "";
      const match = href.match(/[?&]id=(\d+)/);
      const itemId = match ? match[1] : "";
      if (!itemId || seen.has(itemId)) continue;
      seen.add(itemId);

      let card =
        a.closest(
          '[class*="Card--"], [class*="Card_"], [class*="doubleCard"], [class*="Card"]',
        ) || a.closest('[class*="item"]');
      if (!card && a.parentElement && a.parentElement.parentElement) {
        card = a.parentElement.parentElement.parentElement;
      }

      const text = ((card && card.innerText) || a.innerText || "").trim();
      const titleEl =
        card && card.querySelector('[class*="Title"], [class*="title"]');
      const img = (card && card.querySelector("img")) || a.querySelector("img");
      const title = (
        (titleEl && titleEl.innerText) ||
        a.getAttribute("title") ||
        (img && img.alt) ||
        a.innerText ||
        ""
      ).trim();

      const priceEl =
        card && card.querySelector('[class*="Price"], [class*="price"]');
      const priceMatch = text.match(/[¥￥]\s*[\d,.]+/);
      const priceText = (
        (priceEl && priceEl.innerText) ||
        (priceMatch && priceMatch[0]) ||
        ""
      ).trim();

      const salesEl =
        card &&
        card.querySelector(
          '[class*="Sales"], [class*="sales"], [class*="Deal"]',
        );
      const salesMatch = text.match(/[\d.,]+万?\+?\s*人(?:付款|收货|已买)/);
      const salesText = (
        (salesEl && salesEl.innerText) ||
        (salesMatch && salesMatch[0]) ||
        ""
      ).trim();

      const ratingMatch = text.match(/(\d\.\d)\s*(?:分|好评)/);
      const ratingText = ratingMatch ? ratingMatch[1] : "";

      const shopEl =
        card &&
        card.querySelector('[class*="Shop"], [class*="shop"], [class*="Store"]');
      const shopName = ((shopEl && shopEl.innerText) || "").trim();

      const imageUrl =
        (img && (img.currentSrc || img.src || img.getAttribute("data-src"))) ||
        "";
      const sponsored = /广告|掌柜热卖|热卖推荐/.test(text);

      items.push({
        itemId,
        title,
        priceText,
        salesText,
        ratingText,
        shopName,
        itemUrl: href,
        imageUrl,
        sponsored,
      });

      if (items.length >= 120) break;
    }
  };

  // 淘宝搜索页商品是懒加载的：一开始只渲染可视区，下面几行要滚动后才进 DOM。
  // 先收集首屏，再逐屏向下滚动并持续收集，最后再收一次底部。
  const scrollables = Array.from(document.querySelectorAll("div"))
    .filter((el) => {
      const style = getComputedStyle(el);
      return (
        /(auto|scroll)/.test(style.overflowY) &&
        el.scrollHeight > el.clientHeight + 200
      );
    })
    .sort((left, right) => right.scrollHeight - left.scrollHeight);
  const innerScroller =
    document.documentElement.scrollHeight <= window.innerHeight + 20
      ? scrollables[0] || null
      : null;

  if (innerScroller) {
    innerScroller.scrollTo(0, 0);
  } else {
    window.scrollTo(0, 0);
  }
  await sleep(300);
  collectVisible();

  let previous = items.length;
  for (let step = 0; step < 24; step += 1) {
    const delta = Math.max(240, window.innerHeight * 0.5);
    if (innerScroller) {
      innerScroller.scrollBy(0, delta);
    } else {
      window.scrollBy(0, delta);
    }
    await sleep(650);
    collectVisible();

    const atBottom = innerScroller
      ? innerScroller.scrollTop + innerScroller.clientHeight >=
        innerScroller.scrollHeight - 8
      : window.scrollY + window.innerHeight >=
        document.documentElement.scrollHeight - 8;

    if (atBottom) {
      await sleep(1500);
      collectVisible();
      if (items.length <= previous) break;
      previous = items.length;
    } else {
      previous = Math.max(previous, items.length);
    }
  }

  collectVisible();
  return items;
}

function clickNext() {
  const elements = Array.from(
    document.querySelectorAll('button, a, div[role="button"], span'),
  );
  const next = elements.find((el) => {
    const text = (
      (el.innerText || el.getAttribute("aria-label") || "") + ""
    ).trim();
    const disabled =
      el.disabled ||
      el.getAttribute("aria-disabled") === "true" ||
      String(el.className || "").includes("disabled");
    return /下一页|next/i.test(text) && !disabled;
  });

  if (!next) return false;
  next.scrollIntoView({ block: "center" });
  next.click();
  return true;
}

async function readSkuOptions() {
  const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

  const priceFromText = (text) => {
    const match = String(text || "").match(/[¥￥]\s*([\d,]+(?:\.\d+)?)/);
    return match ? Number(match[1].replace(/,/g, "")) : null;
  };

  const readPrice = () => {
    const selectors = [
      '[class*="Price--"]',
      '[class*="priceWrap"]',
      '[class*="Price"]',
      '[class*="price"]',
    ];
    for (const selector of selectors) {
      const elements = Array.from(document.querySelectorAll(selector));
      for (const element of elements) {
        const text = (element.innerText || "").trim();
        if (!text || text.length > 40) continue;
        const price = priceFromText(text);
        if (price && price > 0) return price;
      }
    }
    const match = (document.body.innerText || "").match(
      /[¥￥]\s*([\d,]+(?:\.\d+)?)/,
    );
    return match ? Number(match[1].replace(/,/g, "")) : null;
  };

  const selector = [
    '[class*="SkuItem"]',
    '[class*="skuItem"]',
    '[class*="Sku"] [class*="Item"]',
    '[class*="sku"] [class*="item"]',
    '[role="radio"]',
  ].join(",");

  const seen = new Set();
  const elements = [];
  for (const element of Array.from(document.querySelectorAll(selector))) {
    const name = (element.innerText || "").trim().replace(/\s+/g, " ");
    if (!name || name.length < 2 || name.length > 80 || seen.has(name)) continue;
    if (element.offsetParent === null) continue;
    const disabled =
      element.getAttribute("aria-disabled") === "true" ||
      String(element.className || "").includes("disabled");
    if (disabled) continue;
    seen.add(name);
    elements.push(element);
    if (elements.length >= 30) break;
  }

  const readShipping = () => {
    const pattern =
      /(?:快递费|快递|配送费|配送|物流费|物流|运费(?!险))\s*[:：]?\s*(?:至\s*\S{0,16}\s*)?(免运费|包邮|[¥￥]\s*[\d,]+(?:\.\d+)?)/;
    const selectors = [
      '[class*="Delivery"]',
      '[class*="delivery"]',
      '[class*="Logistics"]',
      '[class*="logistics"]',
      '[class*="Freight"]',
      '[class*="freight"]',
      '[class*="Shipping"]',
      '[class*="shipping"]',
    ];

    const parse = (text) => {
      const match = String(text || "").match(pattern);
      if (!match) return null;
      const value = match[1];
      if (value === "免运费" || value === "包邮") return 0;
      const price = Number(value.replace(/[¥￥,\s]/g, ""));
      return Number.isFinite(price) && price > 0 ? price : null;
    };

    for (const selector of selectors) {
      for (const element of Array.from(document.querySelectorAll(selector))) {
        const text = (element.innerText || "").trim();
        if (!text || text.length > 400) continue;
        const shipping = parse(text);
        if (shipping !== null) return shipping;
      }
    }

    const bodyText = (document.body.innerText || "").slice(0, 30000);
    for (const line of bodyText.split("\n")) {
      if (!/快递|运费|物流|配送/.test(line)) continue;
      const shipping = parse(line);
      if (shipping !== null) return shipping;
    }

    return null;
  };

  const skus = [];
  for (const element of elements) {
    try {
      element.scrollIntoView({ block: "center", inline: "nearest" });
      for (const type of ["mouseover", "mousedown", "mouseup", "click"]) {
        element.dispatchEvent(
          new MouseEvent(type, {
            bubbles: true,
            cancelable: true,
            view: window,
          }),
        );
      }
      await sleep(400);
      const name = (element.innerText || "").trim().replace(/\s+/g, " ");
      const price = readPrice();
      if (name && price && price > 0) {
        skus.push({ name, price });
      }
    } catch {
      // 单个套餐解析失败不影响其他套餐
    }
  }

  return { title: document.title, skus, shipping: readShipping() };
}

connect();
chrome.runtime.onStartup.addListener(connect);
chrome.runtime.onInstalled.addListener(connect);
chrome.action.onClicked.addListener(connect);

setInterval(() => {
  if (socket && socket.readyState === WebSocket.OPEN) {
    send({ type: "ping" });
  } else {
    connect();
  }
}, 20000);
