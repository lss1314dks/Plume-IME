const encoder = new TextEncoder();

const DEFAULT_SETTINGS = {
  remember: true,
  chinese_punctuation: true,
  fuzzy: false,
  learning: true,
  page: 5,
  font: 16,
  theme: 'System',
  fuzzy_retroflex: true,
  fuzzy_nasals: true,
  fuzzy_n_l: true,
  emoji_picker: true,
  emoji_history: true,
  literal_protection: true,
  app_rules: [],
  domain_packs: { ai: false, frontend: false, backend: false, database: false, cli: false },
  mixed_learning: true,
  slash_templates: true,
};

const DEFAULT_PACK_STATS = [
  { id: 'ai', name: 'AI 与大模型', summary: '覆盖大模型、RAG、Agent 与训练推理框架', examples: 'DeepSeek · PyTorch · LangChain', count: 32 },
  { id: 'frontend', name: '前端开发', summary: '覆盖主流框架、构建工具、样式与桌面端技术', examples: 'Next.js · Tailwind CSS · Vitest', count: 39 },
  { id: 'backend', name: '后端与云原生', summary: '覆盖 Web 框架、网关、消息队列与可观测栈', examples: 'FastAPI · gRPC · Kubernetes', count: 36 },
  { id: 'database', name: '数据库与存储', summary: '覆盖关系型、分析型、向量库与 ORM 工具', examples: 'PostgreSQL · ClickHouse · Drizzle', count: 31 },
  { id: 'cli', name: '命令行与运维', summary: '覆盖容器编排、构建系统与常用终端工具', examples: 'kubectl · Terraform · ripgrep', count: 38 },
];

const APP_RULE_MODES = [
  { value: 'follow_global', label: '跟随全局' },
  { value: 'remember_last', label: '记住上次' },
  { value: 'force_chinese', label: '进入时中文' },
  { value: 'force_english', label: '进入时英文' },
];

const APP_RULE_PRESETS = [
  { label: 'VS Code · 英文', app: 'code.exe', mode: 'force_english' },
  { label: '终端 · 英文', app: 'windowsterminal.exe', mode: 'force_english' },
  { label: '微信 · 中文', app: 'wechat.exe', mode: 'force_chinese' },
  { label: 'Chrome · 记住上次', app: 'chrome.exe', mode: 'remember_last' },
];

const TABS = [
  { title: '输入设置', subtitle: '按 Shift 键，在中文和英文之间切换。' },
  { title: '模糊音', subtitle: '选出你容易混淆的读音，准确匹配的词仍然优先。' },
  { title: '候选外观', subtitle: '调整候选栏，预览会随设置实时变化。' },
  { title: '词库管理', subtitle: '从本机添加词库，按文件查看导入结果。' },
];

const HELP = [
  {
    title: '按应用记住中英文',
    body: '在浏览器用中文，在代码编辑器用英文。切回应用时，自动沿用上次的输入状态。',
  },
  {
    title: '中文标点',
    body: '中文模式下，逗号和句号键输入「，」「。」。关闭后输入半角标点。',
  },
  {
    title: '模糊音',
    body: '开启平翘舌后，输入 zi 也能找到「知」。准确读音优先。只开启容易混淆的组，可以减少无关候选。',
  },
  {
    title: '本地词频学习',
    body: '常选的词会逐渐排到前面。记录保存在本机，关闭后暂停学习，已有记录保留。',
  },
  {
    title: '导入词库',
    body: 'UTF-8 文本，每个文件最多 16 MB。每行一个词，自动生成拼音。多音字可按「词条 + Tab + 拼音」指定读音。支持 Rime 导出文件。按完整拼音匹配，不恢复历史词频。合并导出仅包含已导入词条，学习记录单独导出。',
  },
  {
    title: 'Emoji 快捷面板',
    body: '中文模式下输入冒号 : 弹出表情面板，支持英文短码（如 :smile）和拼音关键词（如 :xiao）检索；输入 :: 可直接打出冒号。',
  },
  {
    title: '应用语言规则',
    body: '按进程名（如 code.exe）或完整路径指定进入应用时的语言模式：跟随全局、记住上次、进入时中文、进入时英文。显式规则优先于全局设置；手动按 Shift 在当前焦点期间有效，应用内切换控件不会重复重置。',
  },
  {
    title: '开发原文保护',
    body: '中文模式下自动保护明确的 URL、Windows 盘符路径、IP 与端口，保留原文与半角符号且不自动执行命令；对 npm、git、变量名等歧义内容提供原文候选，同时保留中文选择、回车原文、数字标点与冒号表情入口。关闭即可恢复旧版行为。',
  },
  {
    title: '混输组合与大小写学习',
    body: '仅记录你主动确认过的混输组合和含大写字母的术语/标识符（绝不记录 URL、盘符路径、密码框或按 Esc 取消的输入），独立保存在本机 mixed_learning.json 中。支持随时查看、删除单条、清空、导出或关闭，升级保留原有短语与个人词库。',
  },
  {
    title: '专业领域词包',
    body: '按领域独立启停：AI 与大模型、前端开发、后端与云原生、数据库与存储、命令行与运维。默认全部关闭以保持既有排序基线；短词和易与拼音冲突的缩写仅作为备选候选，绝不抢占中文首选。停用后立即恢复原排序基线。',
  },
  {
    title: '斜杠模板触发',
    body: '中文模式下输入 / 仅匹配你配置过的 /模板简码，并在候选栏显示单行预览。按空格、数字或点击才会确认展开；按回车保留原样 /文本，按 Esc 取消。终端应用（如 Windows Terminal、PowerShell、cmd）和路径上下文自动停用斜杠展开；含 {{clipboard}} 的模板仅在确认插入时读取剪贴板。',
  },
];

const FUZZY_GROUPS = [
  {
    key: 'fuzzy_retroflex',
    title: '平翘舌',
    sub: 'z ↔ zh　 c ↔ ch　 s ↔ sh',
    example: '输入 zi 也能选「知」zhī',
  },
  {
    key: 'fuzzy_nasals',
    title: '前后鼻音',
    sub: 'an ↔ ang　 en ↔ eng　 in ↔ ing',
    example: '输入 jin 也能选「京」jīng',
  },
  {
    key: 'fuzzy_n_l',
    title: '鼻音和边音',
    sub: 'n ↔ l',
    example: '输入 nan 也能选「蓝」lán',
  },
];

const PREVIEW_WORDS = [...'是时事市十使试式师'];

const SVG = {
  chevronRight:
    '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="M9 6l6 6-6 6"/></svg>',
  chevronDown:
    '<svg class="dropdown-chevron" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="M6 9l6 6 6-6"/></svg>',
  check:
    '<svg class="dropdown-check" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.1" stroke-linecap="round" stroke-linejoin="round"><path d="M5 12.5l4.5 4.5L19 7.5"/></svg>',
  upload:
    '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M12 15V4M7.5 8.5 12 4l4.5 4.5M4 14.5v3.5a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2v-3.5"/></svg>',
  book:
    '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round"><path d="M5 18.5V6a2.5 2.5 0 0 1 2.5-2.5H19v13H7.5A2.5 2.5 0 0 0 5 18.5Zm0 0A2.5 2.5 0 0 0 7.5 21H19v-4.5M9 7.5h6.5"/></svg>',
  trash:
    '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M4 7h16M10 11v6M14 11v6M6 7l1 12a2 2 0 0 0 2 2h6a2 2 0 0 0 2-2l1-12M9 7V4.5A1.5 1.5 0 0 1 10.5 3h3A1.5 1.5 0 0 1 15 4.5V7"/></svg>',
  toast: {
    info: '<svg class="toast-icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="9"/><path d="M12 10.5v5.5M12 7.5h.01"/></svg>',
    success:
      '<svg class="toast-icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="9"/><path d="M8.5 12.5l2.5 2.5 4.5-5"/></svg>',
    warn: '<svg class="toast-icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 4 3 19.5h18L12 4Z"/><path d="M12 10v4.5M12 17.2h.01"/></svg>',
    error:
      '<svg class="toast-icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="9"/><path d="M9.5 9.5l5 5M14.5 9.5l-5 5"/></svg>',
  },
};

const appState = {
  version: '',
  settings: { ...DEFAULT_SETTINGS },
  systemDark: window.matchMedia?.('(prefers-color-scheme: dark)').matches ?? false,
  phrasesCount: 0,
  mixedLearningCount: 0,
  packStats: DEFAULT_PACK_STATS,
  learningLocation: '',
  learningExists: false,
  records: [],
  activePage: 0,
  previewSelected: 0,
  maximized: false,
  dragActive: false,
  busy: false,
  busyMessage: '',
  openDropdown: null,
  modal: null, // { kind, ... }
};

const $ = (id) => document.getElementById(id);
const els = {
  titlebar: $('titlebar'),
  logo: $('titlebar-logo'),
  winMin: $('win-min'),
  winMax: $('win-max'),
  winClose: $('win-close'),
  nav: $('nav'),
  navIndicator: $('nav-indicator'),
  btnCheckUpdate: $('btn-check-update'),
  appVersion: $('app-version'),
  main: $('main'),
  pageViewport: $('page-viewport'),
  busyPill: $('busy-pill'),
  busyText: $('busy-text'),
  toastHost: $('toast-host'),
  modalBackdrop: $('modal-backdrop'),
  modalDialog: $('modal-dialog'),
};

function esc(value) {
  return String(value ?? '')
    .replaceAll('&', '&amp;')
    .replaceAll('<', '&lt;')
    .replaceAll('>', '&gt;')
    .replaceAll('"', '&quot;')
    .replaceAll("'", '&#39;');
}

function formatPathBreaks(path) {
  return esc(path).replaceAll('\\', '\\<wbr>');
}

function utf8Bytes(str) {
  return encoder.encode(str).length;
}

// Browser-only standalone mock when running outside WebView2 host
const mockStore = {
  settings: { ...DEFAULT_SETTINGS },
  phrases: [{ code: 'dz', text: '我的常用地址' }],
  mixedLearning: [
    { key: 'jiancharedisdehuancunpeizhi', text: '检查Redis的缓存配置', count: 4, updatedAt: 1734750000 },
    { key: 'mycustomvar', text: 'MyCustomVar', count: 2, updatedAt: 1734749000 },
  ],
  records: [
    {
      id: 'demo-1.json',
      name: '计算机专业词汇.tsv',
      date: '2026-12-15 10:32',
      count: 1286,
      skipped: 12,
      error: '',
    },
    {
      id: 'demo-2.json',
      name: '常用地名.txt',
      date: '2026-12-15 09:15',
      count: 356,
      skipped: 0,
      error: '',
    },
  ],
};

function handleMockIpc(msg) {
  const send = (type, payload) =>
    queueMicrotask(() => window.__SUYAN_RECEIVE__?.({ type, payload }));
  const emitState = () =>
    send('state', {
      settings: { ...mockStore.settings },
      systemDark: appState.systemDark,
      phrasesCount: mockStore.phrases.length,
      mixedLearningCount: mockStore.mixedLearning.length,
      packStats: DEFAULT_PACK_STATS,
      learningLocation: 'C:\\Users\\Demo\\AppData\\Local\\SuyanIME\\rime\\rime_ice.userdb',
      learningExists: true,
      records: [...mockStore.records],
    });

  switch (msg.type) {
    case 'ready':
      send('init', {
        version: '0.1.0-mock',
        settings: { ...mockStore.settings },
        systemDark: appState.systemDark,
        phrasesCount: mockStore.phrases.length,
        mixedLearningCount: mockStore.mixedLearning.length,
        packStats: DEFAULT_PACK_STATS,
        learningLocation: 'C:\\Users\\Demo\\AppData\\Local\\SuyanIME\\rime\\rime_ice.userdb',
        learningExists: true,
        records: [...mockStore.records],
      });
      break;
    case 'window':
      if (msg.cmd === 'toggleMaximize') {
        send('windowState', { maximized: !appState.maximized });
      }
      break;
    case 'saveSettings':
      mockStore.settings = { ...mockStore.settings, ...msg.settings };
      emitState();
      break;
    case 'resetSettings':
      mockStore.settings = { ...DEFAULT_SETTINGS };
      emitState();
      send('toast', { text: '已恢复默认设置', kind: 'success' });
      break;
    case 'reloadEngine':
      emitState();
      send('toast', { text: '已重新加载', kind: 'success' });
      break;
    case 'clearEmojiHistory':
      send('toast', { text: '已清空 Emoji 记录，重新打开面板后生效', kind: 'success' });
      break;
    case 'copyLearningLocation':
      navigator.clipboard?.writeText?.(appState.learningLocation).catch(() => {});
      send('toast', { text: '路径已复制', kind: 'success' });
      break;
    case 'openLearningLocation':
      send('toast', { text: '浏览器预览模式无法调用系统资源管理器', kind: 'info' });
      break;
    case 'checkUpdate':
      send('toast', { text: '浏览器预览模式仅模拟界面交互', kind: 'info' });
      break;
    case 'loadPhrases':
      send('phrases', {
        items: mockStore.phrases.map((x) => ({ ...x })),
        tooLarge: false,
        path: 'C:\\Users\\Demo\\AppData\\Local\\SuyanIME\\phrases.tsv',
        error: '',
      });
      break;
    case 'savePhrases': {
      const items = (msg.items || [])
        .map((x) => ({ code: x.code.trim(), text: x.text.trim() }))
        .filter((x) => x.code || x.text);
      mockStore.phrases = items;
      send('phrasesSaved', { ok: true, error: '', conflictRows: [], phrasesCount: items.length });
      emitState();
      send('toast', { text: '短语已保存并应用', kind: 'success' });
      break;
    }
    case 'openPhrasesExternal':
      send('toast', { text: '已请求系统编辑器打开 phrases.tsv', kind: 'info' });
      break;
    case 'loadBooks':
      emitState();
      break;
    case 'deleteBook':
      mockStore.records = mockStore.records.filter((r) => r.id !== msg.id);
      emitState();
      send('toast', { text: '已删除词库记录', kind: 'success' });
      break;
    case 'importBooks':
    case 'exportBooks':
      send('toast', { text: '文件对话框仅在桌面端 WebView2 中可用', kind: 'info' });
      break;
    case 'loadMixedLearning':
      send('mixedLearning', {
        items: mockStore.mixedLearning.map((x) => ({ ...x })),
        path: 'C:\\Users\\Demo\\AppData\\Local\\SuyanIME\\mixed_learning.json',
      });
      break;
    case 'deleteMixedLearning':
      mockStore.mixedLearning = mockStore.mixedLearning.filter(
        (x) => !(x.key === msg.key && x.text === msg.text),
      );
      emitState();
      send('mixedLearning', {
        items: mockStore.mixedLearning.map((x) => ({ ...x })),
        path: 'C:\\Users\\Demo\\AppData\\Local\\SuyanIME\\mixed_learning.json',
      });
      send('toast', { text: '已删除该条混输学习记录', kind: 'success' });
      break;
    case 'clearMixedLearning':
      mockStore.mixedLearning = [];
      emitState();
      send('mixedLearning', {
        items: [],
        path: 'C:\\Users\\Demo\\AppData\\Local\\SuyanIME\\mixed_learning.json',
      });
      send('toast', { text: '已清空混输学习记录', kind: 'success' });
      break;
    case 'exportMixedLearning':
      send('toast', { text: '文件对话框仅在桌面端 WebView2 中可用', kind: 'info' });
      break;
  }
}

function post(msg) {
  if (window.ipc && typeof window.ipc.postMessage === 'function') {
    window.ipc.postMessage(JSON.stringify(msg));
  } else {
    handleMockIpc(msg);
  }
}

// Theme Sync
function resolveTheme() {
  const pref = appState.settings.theme;
  if (pref === 'Dark') return 'dark';
  if (pref === 'Light') return 'light';
  const mediaDark = window.matchMedia?.('(prefers-color-scheme: dark)').matches;
  return appState.systemDark || mediaDark ? 'dark' : 'light';
}

function applyTheme() {
  document.documentElement.dataset.theme = resolveTheme();
}

// Toast System
let toastTimer = null;
let toastHideTimer = null;
let toastHovered = false;
let toastRemaining = 2600;
let toastStartedAt = 0;

function clearToastTimers() {
  if (toastTimer) {
    clearTimeout(toastTimer);
    toastTimer = null;
  }
  if (toastHideTimer) {
    clearTimeout(toastHideTimer);
    toastHideTimer = null;
  }
}

function dismissToast() {
  clearToastTimers();
  const cur = els.toastHost.querySelector('.toast');
  if (!cur) return;
  cur.classList.remove('is-visible');
  toastHideTimer = setTimeout(() => {
    els.toastHost.innerHTML = '';
  }, 200);
}

function scheduleToastDismiss(delay) {
  clearTimeout(toastTimer);
  toastStartedAt = Date.now();
  toastRemaining = delay;
  toastTimer = setTimeout(dismissToast, delay);
}

function showToast(text, kind = 'info') {
  if (!text) return;
  clearToastTimers();
  const safeKind = SVG.toast[kind] ? kind : 'info';
  els.toastHost.innerHTML = `<div class="toast" data-kind="${safeKind}">${SVG.toast[safeKind]}<span>${esc(text)}</span></div>`;
  const toastEl = els.toastHost.firstElementChild;
  toastHovered = false;
  toastEl.addEventListener('mouseenter', () => {
    toastHovered = true;
    clearTimeout(toastTimer);
    toastRemaining = Math.max(400, toastRemaining - (Date.now() - toastStartedAt));
  });
  toastEl.addEventListener('mouseleave', () => {
    toastHovered = false;
    scheduleToastDismiss(toastRemaining);
  });
  requestAnimationFrame(() => {
    toastEl.classList.add('is-visible');
  });
  scheduleToastDismiss(2600);
}

// Busy Indicator
function updateBusyUI() {
  els.busyPill.hidden = !appState.busy;
  if (appState.busy) {
    els.busyText.textContent = appState.busyMessage || '处理中…';
  }
  document.querySelectorAll('[data-busy-lock]').forEach((btn) => {
    btn.disabled = appState.busy;
  });
}

// Sidebar Sliding Pill Indicator
function updateNavIndicator() {
  const buttons = els.nav.querySelectorAll('.nav-item');
  const activeBtn = buttons[appState.activePage];
  buttons.forEach((btn, idx) => {
    const active = idx === appState.activePage;
    btn.classList.toggle('is-active', active);
    btn.setAttribute('aria-selected', String(active));
  });
  if (activeBtn) {
    els.navIndicator.style.height = `${activeBtn.offsetHeight}px`;
    els.navIndicator.style.transform = `translateY(${activeBtn.offsetTop}px)`;
  }
}

function updateVersionLabel() {
  const v = appState.version
    ? (appState.version.startsWith('v') ? appState.version : `v${appState.version}`)
    : '';
  els.appVersion.textContent = v;
}

// Settings Mutation Helper
function commitSettings(patch) {
  appState.settings = { ...appState.settings, ...patch };
  applyTheme();
  syncActivePageInPlace();
  post({ type: 'saveSettings', settings: appState.settings });
}

// Reusable UI Snippets
function switchHtml(id, checked, label, disabled = false) {
  return `<button class="switch${checked ? ' is-on' : ''}" id="${id}" type="button" role="switch" aria-checked="${checked}" aria-label="${esc(label)}"${disabled ? ' disabled' : ''}><span class="switch-thumb"></span></button>`;
}

function helpBtnHtml(helpIndex, label) {
  return `<button class="help-btn" type="button" data-help="${helpIndex}" aria-label="查看${esc(label)}说明" title="查看说明">?</button>`;
}

function fuzzyEnabledCount(cfg) {
  if (!cfg.fuzzy) return 0;
  return Number(Boolean(cfg.fuzzy_retroflex)) + Number(Boolean(cfg.fuzzy_nasals)) + Number(Boolean(cfg.fuzzy_n_l));
}

function renderDropdownHtml(key, label, value, options) {
  const current = options.find((o) => String(o.value) === String(value)) || options[0];
  return `
    <div class="dropdown" data-dropdown="${key}">
      <button class="dropdown-trigger" type="button" aria-haspopup="listbox" aria-expanded="false" aria-label="${esc(label)}">
        <span class="dropdown-label">${esc(current.label)}</span>
        ${SVG.chevronDown}
      </button>
      <div class="dropdown-menu" role="listbox" tabindex="-1">
        ${options
          .map((opt) => {
            const selected = String(opt.value) === String(value);
            return `<button class="dropdown-option${selected ? ' is-selected' : ''}" type="button" role="option" aria-selected="${selected}" data-value="${esc(opt.value)}">
              <span>${esc(opt.label)}</span>
              ${selected ? SVG.check : ''}
            </button>`;
          })
          .join('')}
      </div>
    </div>
  `;
}

const DROPDOWN_CONFIGS = {
  page: {
    label: '每页候选',
    options: [5, 6, 7, 8, 9].map((n) => ({ value: n, label: `${n} 个` })),
    parse: (v) => Number(v),
  },
  font: {
    label: '文字大小',
    options: [14, 16, 18, 20, 22].map((n) => ({ value: n, label: `${n} px` })),
    parse: (v) => Number(v),
  },
  theme: {
    label: '颜色',
    options: [
      { value: 'System', label: '跟随系统' },
      { value: 'Light', label: '浅色' },
      { value: 'Dark', label: '深色' },
    ],
    parse: (v) => v,
  },
};

function renderPreviewCandidatesHtml() {
  const cfg = appState.settings;
  const count = Math.min(9, Math.max(5, Number(cfg.page) || 5));
  const sel = Math.min(appState.previewSelected, count - 1);
  return PREVIEW_WORDS.slice(0, count)
    .map(
      (word, idx) =>
        `<div class="cand-item${idx === sel ? ' is-selected' : ''}" data-cand-idx="${idx}" role="button" tabindex="0" aria-label="候选 ${idx + 1} ${word}">
          <span class="cand-num">${idx + 1}</span>
          <span class="cand-word">${word}</span>
        </div>`,
    )
    .join('');
}

function buildPageHtml(pageIndex) {
  const cfg = appState.settings;
  const tab = TABS[pageIndex];
  const header = `<div class="page-header"><h1 class="page-title">${tab.title}</h1><p class="page-subtitle">${tab.subtitle}</p></div>`;

  if (pageIndex === 0) {
    const fCount = fuzzyEnabledCount(cfg);
    const fuzzySummary = cfg.fuzzy ? `已开启 ${fCount} 组` : '关闭';
    return `${header}
      <h2 class="section-heading">输入习惯</h2>
      <div class="card card-clipped">
        <div class="row row-interactive has-sub" data-toggle="remember">
          <div class="row-main">
            <div class="row-title-line"><span class="row-title">按应用记住中英文</span>${helpBtnHtml(0, '按应用记住中英文')}</div>
            <div class="row-sub">未单独配置规则的应用，切回时沿用上次状态；关闭后跟随全局</div>
          </div>
          <div class="row-end">${switchHtml('sw-remember', cfg.remember, '按应用记住中英文')}</div>
        </div>
        <div class="row row-interactive has-sub" id="row-app-rules">
          <div class="row-main">
            <div class="row-title-line"><span class="row-title">应用语言规则</span>${helpBtnHtml(6, '应用语言规则')}</div>
            <div class="row-sub">为编辑器、终端或聊天软件分别指定进入时的中英文状态</div>
          </div>
          <div class="row-end">
            <span class="nav-value"><span id="home-app-rules-count">${Array.isArray(cfg.app_rules) && cfg.app_rules.length ? `${cfg.app_rules.length} 条` : '未配置'}</span>${SVG.chevronRight}</span>
          </div>
        </div>
        <div class="row row-interactive has-sub" data-toggle="literal_protection">
          <div class="row-main">
            <div class="row-title-line"><span class="row-title">开发原文保护</span>${helpBtnHtml(7, '开发原文保护')}</div>
            <div class="row-sub">中文模式下保护 URL、盘符路径、IP:端口，并为命令与变量名提供原文候选</div>
          </div>
          <div class="row-end">${switchHtml('sw-literal-protection', cfg.literal_protection, '开发原文保护')}</div>
        </div>
        <div class="row row-interactive has-sub" data-toggle="chinese_punctuation">
          <div class="row-main">
            <div class="row-title-line"><span class="row-title">中文标点</span>${helpBtnHtml(1, '中文标点')}</div>
            <div class="row-sub">中文模式下使用「，」「。」等标点</div>
          </div>
          <div class="row-end">${switchHtml('sw-punct', cfg.chinese_punctuation, '中文标点')}</div>
        </div>
        <div class="row row-interactive has-sub" data-toggle="emoji_picker">
          <div class="row-main">
            <div class="row-title-line"><span class="row-title">Emoji 快捷面板</span>${helpBtnHtml(5, 'Emoji 快捷面板')}</div>
            <div class="row-sub">中文模式下输入 : 弹出表情面板，支持英文短码与拼音检索</div>
          </div>
          <div class="row-end">${switchHtml('sw-emoji-picker', cfg.emoji_picker, 'Emoji 快捷面板')}</div>
        </div>
        <div class="row row-interactive has-sub" data-toggle="emoji_history">
          <div class="row-main">
            <div class="row-title-line"><span class="row-title">记住常用 Emoji</span></div>
            <div class="row-sub">仅保存在本机，关闭后暂停记录和排序，不清空历史</div>
          </div>
          <div class="row-end">
            <button class="btn btn-danger-text" id="btn-clear-emoji" type="button" data-busy-lock>清空记录</button>
            ${switchHtml('sw-emoji-history', cfg.emoji_history, '记住常用 Emoji')}
          </div>
        </div>
        <div class="row row-interactive has-sub" data-goto-page="1">
          <div class="row-main">
            <div class="row-title-line"><span class="row-title">模糊音</span>${helpBtnHtml(2, '模糊音')}</div>
            <div class="row-sub">拼音不完全准确时，也能找到读音相近的字</div>
          </div>
          <div class="row-end">
            <span class="nav-value"><span id="home-fuzzy-summary">${fuzzySummary}</span>${SVG.chevronRight}</span>
          </div>
        </div>
      </div>
      <h2 class="section-heading">用词习惯</h2>
      <div class="card card-clipped">
        <div class="row row-interactive has-sub" data-toggle="learning">
          <div class="row-main">
            <div class="row-title-line"><span class="row-title">本地词频学习</span>${helpBtnHtml(3, '本地词频学习')}</div>
            <div class="row-sub">让常选的词排在前面</div>
          </div>
          <div class="row-end">${switchHtml('sw-learning', cfg.learning, '本地词频学习')}</div>
        </div>
        <div class="row row-interactive has-sub" data-toggle="mixed_learning">
          <div class="row-main">
            <div class="row-title-line"><span class="row-title">混输组合与大小写学习</span>${helpBtnHtml(8, '混输组合与大小写学习')}</div>
            <div class="row-sub">仅记录已确认的混输组合与大写术语，关闭后暂停新增和加权</div>
          </div>
          <div class="row-end">
            <button class="btn btn-soft btn-compact" id="btn-manage-mixed-learning" type="button" data-busy-lock>管理（${appState.mixedLearningCount} 条）</button>
            ${switchHtml('sw-mixed-learning', cfg.mixed_learning, '混输组合与大小写学习')}
          </div>
        </div>
        <div class="row row-interactive has-sub" data-toggle="slash_templates">
          <div class="row-main">
            <div class="row-title-line"><span class="row-title">斜杠模板触发</span>${helpBtnHtml(10, '斜杠模板触发')}</div>
            <div class="row-sub">输入 / 仅匹配自定义模板并预览，空格或点击确认展开；终端与路径中自动停用</div>
          </div>
          <div class="row-end">${switchHtml('sw-slash-templates', cfg.slash_templates, '斜杠模板触发')}</div>
        </div>
        <div class="row row-interactive has-sub" id="row-phrases">
          <div class="row-main">
            <div class="row-title-line"><span class="row-title">自定义短语与模板</span></div>
            <div class="row-sub">输入简码或 /模板，支持多行内容、日期/光标/剪贴板变量与候选预览</div>
          </div>
          <div class="row-end">
            <span class="nav-value"><span id="home-phrases-count">${appState.phrasesCount} 条</span>${SVG.chevronRight}</span>
          </div>
        </div>
      </div>
      <div class="page-footer">
        <button class="btn btn-link" id="btn-reload-engine" type="button" data-busy-lock>重新加载</button>
        <button class="btn btn-link" id="btn-reset-settings" type="button" data-busy-lock>恢复默认设置</button>
      </div>`;
  }

  if (pageIndex === 1) {
    const fCount = fuzzyEnabledCount(cfg);
    const masterSub = cfg.fuzzy
      ? fCount === 0
        ? '请选择下方需要启用的读音组'
        : `已开启 ${fCount} 组，关闭后保留选择`
      : '请先打开总开关，再选择下方读音组';
    return `${header}
      <h2 class="section-heading">总开关</h2>
      <div class="card card-clipped">
        <div class="row row-interactive has-sub" data-toggle="fuzzy">
          <div class="row-main">
            <div class="row-title-line"><span class="row-title">启用模糊音</span>${helpBtnHtml(2, '模糊音')}</div>
            <div class="row-sub" id="fuzzy-master-sub">${masterSub}</div>
          </div>
          <div class="row-end">${switchHtml('sw-fuzzy', cfg.fuzzy, '启用模糊音')}</div>
        </div>
      </div>
      <h2 class="section-heading">容易混淆的读音</h2>
      <div class="card card-clipped">
        ${FUZZY_GROUPS.map(
          (g) => `<div class="row has-sub${cfg.fuzzy ? ' row-interactive' : ' is-disabled'}" data-fuzzy-row="${g.key}" data-toggle="${g.key}">
            <div class="row-main">
              <div class="row-title-line"><span class="row-title">${g.title}</span></div>
              <div class="row-sub">${g.sub}</div>
            </div>
            <div class="row-end">
              <span class="example-pill">${g.example}</span>
              ${switchHtml(`sw-${g.key}`, cfg[g.key], g.title, !cfg.fuzzy)}
            </div>
          </div>`,
        ).join('')}
      </div>
      <p class="page-note">建议只开启常混淆的组，以减少无关候选。</p>`;
  }

  if (pageIndex === 2) {
    const font = Math.min(22, Math.max(14, Number(cfg.font) || 16));
    return `${header}
      <h2 class="section-heading">候选栏</h2>
      <div class="card">
        <div class="row">
          <div class="row-main"><div class="row-title-line"><span class="row-title">每页候选</span></div></div>
          <div class="row-end">${renderDropdownHtml('page', '每页候选', cfg.page, DROPDOWN_CONFIGS.page.options)}</div>
        </div>
        <div class="row">
          <div class="row-main"><div class="row-title-line"><span class="row-title">文字大小</span></div></div>
          <div class="row-end">${renderDropdownHtml('font', '文字大小', font, DROPDOWN_CONFIGS.font.options)}</div>
        </div>
        <div class="row">
          <div class="row-main"><div class="row-title-line"><span class="row-title">颜色</span></div></div>
          <div class="row-end">${renderDropdownHtml('theme', '颜色', cfg.theme, DROPDOWN_CONFIGS.theme.options)}</div>
        </div>
      </div>
      <h2 class="section-heading">效果预览</h2>
      <div class="card preview-card">
        <div class="preview-stage" id="preview-stage" style="font-size: ${font}px;">
          <div class="preview-preedit">shi</div>
          <div class="preview-candidates" id="preview-candidates">${renderPreviewCandidatesHtml()}</div>
        </div>
      </div>`;
  }

  const packs = appState.packStats?.length ? appState.packStats : DEFAULT_PACK_STATS;
  const enabledPacks = cfg.domain_packs || {};
  const enabledPackCount = packs.filter((p) => Boolean(enabledPacks[p.id])).length;
  return `${header}
    <div class="dropzone${appState.dragActive ? ' is-drag-over' : ''}" id="books-dropzone">
      <div class="icon-tile">${SVG.upload}</div>
      <div class="row-main">
        <div class="row-title-line"><span class="row-title">拖放词库文件到这里</span>${helpBtnHtml(4, '导入词库')}</div>
        <div class="row-sub">支持 TXT、TSV，可一次选择多个文件</div>
      </div>
      <button class="btn btn-primary" id="btn-import-books" type="button" data-busy-lock>选择文件</button>
    </div>
    <div class="books-toolbar">
      <span class="books-toolbar-title" id="packs-count-title">专业领域词包 · 已启用 ${enabledPackCount}/${packs.length}</span>
      ${helpBtnHtml(9, '专业领域词包')}
    </div>
    <div class="card card-clipped" id="domain-packs-card">
      ${packs
        .map((p) => {
          const on = Boolean(enabledPacks[p.id]);
          return `<div class="row row-interactive has-sub" data-pack-toggle="${esc(p.id)}">
            <div class="row-main">
              <div class="row-title-line"><span class="row-title">${esc(p.name)}</span><span class="pack-count-pill">${Number(p.count || 0)} 词</span></div>
              <div class="row-sub">${esc(p.summary)}</div>
            </div>
            <div class="row-end">
              <span class="example-pill">${esc(p.examples)}</span>
              ${switchHtml(`sw-pack-${esc(p.id)}`, on, p.name)}
            </div>
          </div>`;
        })
        .join('')}
    </div>
    <div class="books-toolbar">
      <span class="books-toolbar-title" id="books-count-title">导入记录 · ${appState.records.length}</span>
      <button class="btn btn-link" id="btn-export-learning" type="button" data-busy-lock>导出学习记录</button>
      <button class="btn btn-link" id="btn-export-merged" type="button" data-busy-lock>导出合并词库</button>
    </div>
    <div class="card card-clipped" id="books-records-card">${renderBooksRowsHtml()}</div>`;
}

function renderBooksRowsHtml() {
  if (!appState.records.length) {
    return '<div class="empty-row">暂无记录，选择文件后可在这里查看导入情况。</div>';
  }
  return appState.records
    .map((r, idx) => {
      const ok = r.count > 0 && !r.error;
      const badge = ok
        ? '<span class="status-badge is-ok">已导入</span>'
        : '<span class="status-badge is-warn">未导入</span>';
      return `<div class="row has-sub">
        <div class="icon-tile">${SVG.book}</div>
        <div class="row-main">
          <div class="row-title-line"><span class="row-title" title="${esc(r.name)}">${esc(r.name)}</span></div>
          <div class="row-sub">${esc(r.date)} · ${Number(r.count || 0).toLocaleString('zh-CN')} 条</div>
        </div>
        <div class="row-end">
          ${badge}
          <button class="btn btn-link" type="button" data-book-detail="${idx}">详情</button>
          <button class="btn btn-danger-text" type="button" data-book-delete="${idx}" data-busy-lock>删除</button>
        </div>
      </div>`;
    })
    .join('');
}

function setSwitchVisual(id, on, disabled) {
  const el = document.getElementById(id);
  if (!el) return;
  el.classList.toggle('is-on', Boolean(on));
  el.setAttribute('aria-checked', String(Boolean(on)));
  if (disabled !== undefined) {
    el.disabled = Boolean(disabled);
  }
}

function syncActivePageInPlace() {
  const cfg = appState.settings;
  if (appState.activePage === 0) {
    setSwitchVisual('sw-remember', cfg.remember);
    setSwitchVisual('sw-literal-protection', cfg.literal_protection);
    setSwitchVisual('sw-punct', cfg.chinese_punctuation);
    setSwitchVisual('sw-emoji-picker', cfg.emoji_picker);
    setSwitchVisual('sw-emoji-history', cfg.emoji_history);
    setSwitchVisual('sw-learning', cfg.learning);
    setSwitchVisual('sw-mixed-learning', cfg.mixed_learning);
    setSwitchVisual('sw-slash-templates', cfg.slash_templates);
    const mlBtn = $('btn-manage-mixed-learning');
    if (mlBtn) mlBtn.textContent = `管理（${appState.mixedLearningCount} 条）`;
    const rulesEl = $('home-app-rules-count');
    if (rulesEl) {
      const n = Array.isArray(cfg.app_rules) ? cfg.app_rules.length : 0;
      rulesEl.textContent = n ? `${n} 条` : '未配置';
    }
    const fuzzyEl = $('home-fuzzy-summary');
    if (fuzzyEl) fuzzyEl.textContent = cfg.fuzzy ? `已开启 ${fuzzyEnabledCount(cfg)} 组` : '关闭';
    const phrEl = $('home-phrases-count');
    if (phrEl) phrEl.textContent = `${appState.phrasesCount} 条`;
  } else if (appState.activePage === 1) {
    setSwitchVisual('sw-fuzzy', cfg.fuzzy);
    const fCount = fuzzyEnabledCount(cfg);
    const subEl = $('fuzzy-master-sub');
    if (subEl) {
      subEl.textContent = cfg.fuzzy
        ? fCount === 0
          ? '请选择下方需要启用的读音组'
          : `已开启 ${fCount} 组，关闭后保留选择`
        : '请先打开总开关，再选择下方读音组';
    }
    for (const g of FUZZY_GROUPS) {
      setSwitchVisual(`sw-${g.key}`, cfg[g.key], !cfg.fuzzy);
      const row = els.pageViewport.querySelector(`[data-fuzzy-row="${g.key}"]`);
      if (row) {
        row.classList.toggle('row-interactive', Boolean(cfg.fuzzy));
        row.classList.toggle('is-disabled', !cfg.fuzzy);
      }
    }
  } else if (appState.activePage === 2) {
    const font = Math.min(22, Math.max(14, Number(cfg.font) || 16));
    const stage = $('preview-stage');
    if (stage) stage.style.fontSize = `${font}px`;
    const candBox = $('preview-candidates');
    if (candBox) candBox.innerHTML = renderPreviewCandidatesHtml();
    syncDropdownUI('page', cfg.page);
    syncDropdownUI('font', font);
    syncDropdownUI('theme', cfg.theme);
  } else if (appState.activePage === 3) {
    const dz = $('books-dropzone');
    if (dz) dz.classList.toggle('is-drag-over', appState.dragActive);
    const packs = appState.packStats?.length ? appState.packStats : DEFAULT_PACK_STATS;
    const enabledPacks = cfg.domain_packs || {};
    const enabledPackCount = packs.filter((p) => Boolean(enabledPacks[p.id])).length;
    const packsTitle = $('packs-count-title');
    if (packsTitle) packsTitle.textContent = `专业领域词包 · 已启用 ${enabledPackCount}/${packs.length}`;
    for (const p of packs) {
      setSwitchVisual(`sw-pack-${p.id}`, Boolean(enabledPacks[p.id]));
    }
    const title = $('books-count-title');
    if (title) title.textContent = `导入记录 · ${appState.records.length}`;
    const card = $('books-records-card');
    if (card) card.innerHTML = renderBooksRowsHtml();
  }
  updateBusyUI();
}

function renderPage(animate = true) {
  closeAllDropdowns();
  els.pageViewport.classList.remove('is-entering');
  els.pageViewport.innerHTML = buildPageHtml(appState.activePage);
  if (animate) {
    void els.pageViewport.offsetWidth;
    els.pageViewport.classList.add('is-entering');
  }
  updateNavIndicator();
  updateBusyUI();
}

function navigateTo(pageIndex) {
  const next = Number(pageIndex);
  if (Number.isNaN(next) || next < 0 || next > 3) return;
  if (next === appState.activePage) return;
  appState.activePage = next;
  els.main.scrollTop = 0;
  renderPage(true);
  if (next === 3) {
    post({ type: 'loadBooks' });
  }
}

// Custom Dropdown Interaction
function closeAllDropdowns(returnFocus = false) {
  if (!appState.openDropdown) return;
  const openEl = els.pageViewport.querySelector(`.dropdown[data-dropdown="${appState.openDropdown}"]`);
  if (openEl) {
    openEl.classList.remove('is-open');
    const trigger = openEl.querySelector('.dropdown-trigger');
    if (trigger) {
      trigger.setAttribute('aria-expanded', 'false');
      if (returnFocus) trigger.focus();
    }
  }
  appState.openDropdown = null;
}

function syncDropdownUI(key, value) {
  const box = els.pageViewport.querySelector(`.dropdown[data-dropdown="${key}"]`);
  if (!box) return;
  const cfg = DROPDOWN_CONFIGS[key];
  const opt = cfg.options.find((o) => String(o.value) === String(value)) || cfg.options[0];
  const labelEl = box.querySelector('.dropdown-label');
  if (labelEl) labelEl.textContent = opt.label;
  box.querySelectorAll('.dropdown-option').forEach((btn, idx) => {
    const label = cfg.options[idx]?.label ?? btn.textContent.trim();
    const selected = btn.dataset.value === String(value);
    btn.classList.toggle('is-selected', selected);
    btn.setAttribute('aria-selected', String(selected));
    btn.innerHTML = `<span>${esc(label)}</span>${selected ? SVG.check : ''}`;
  });
}

function openDropdownMenu(key) {
  if (appState.openDropdown === key) {
    closeAllDropdowns();
    return;
  }
  closeAllDropdowns();
  const box = els.pageViewport.querySelector(`.dropdown[data-dropdown="${key}"]`);
  if (!box) return;
  appState.openDropdown = key;
  box.classList.add('is-open');
  const trigger = box.querySelector('.dropdown-trigger');
  trigger?.setAttribute('aria-expanded', 'true');
  const options = [...box.querySelectorAll('.dropdown-option')];
  options.forEach((o) => o.classList.remove('is-focused'));
  const selected = options.find((o) => o.classList.contains('is-selected')) || options[0];
  if (selected) {
    selected.classList.add('is-focused');
    selected.focus();
  }
}

function selectDropdownValue(key, rawValue) {
  const cfg = DROPDOWN_CONFIGS[key];
  if (!cfg) return;
  const parsed = cfg.parse(rawValue);
  closeAllDropdowns(true);
  if (appState.settings[key] === parsed) return;
  if (key === 'page') {
    appState.previewSelected = Math.min(appState.previewSelected, parsed - 1);
  }
  commitSettings({ [key]: parsed });
}

// Modal System (Frosted glass + animated open/close)
let modalCloseTimer = null;

function closeModal(immediate = false) {
  if (!appState.modal && els.modalBackdrop.hidden) return;
  appState.modal = null;
  if (modalCloseTimer) {
    clearTimeout(modalCloseTimer);
    modalCloseTimer = null;
  }
  if (immediate) {
    els.modalBackdrop.classList.remove('is-open');
    els.modalBackdrop.hidden = true;
    els.modalDialog.innerHTML = '';
    return;
  }
  els.modalBackdrop.classList.remove('is-open');
  modalCloseTimer = setTimeout(() => {
    els.modalBackdrop.hidden = true;
    els.modalDialog.innerHTML = '';
    modalCloseTimer = null;
  }, 170);
}

function presentModal(modalState, html, sizeClass = '') {
  if (modalCloseTimer) {
    clearTimeout(modalCloseTimer);
    modalCloseTimer = null;
  }
  appState.modal = modalState;
  els.modalDialog.className = `modal-dialog${sizeClass ? ` ${sizeClass}` : ''}`;
  els.modalDialog.innerHTML = html;
  els.modalBackdrop.hidden = false;
  void els.modalBackdrop.offsetWidth;
  els.modalBackdrop.classList.add('is-open');
  requestAnimationFrame(() => {
    const autoFocus = els.modalDialog.querySelector('[data-autofocus]');
    (autoFocus || els.modalDialog).focus();
  });
}

function openHelpModal(helpIndex) {
  const item = HELP[helpIndex];
  if (!item) return;
  const isLearning = helpIndex === 3;
  const pathSection = isLearning
    ? `<div class="path-box">
        <div class="path-label">${appState.learningExists ? '词频保存位置' : '词频保存位置 · 尚未生成'}</div>
        <div class="selectable-path">${formatPathBreaks(appState.learningLocation || '未获取')}</div>
      </div>`
    : '';
  const actionsHtml = isLearning
    ? `<button class="btn btn-soft" type="button" data-modal-action="open-learning">打开文件夹</button>
       <button class="btn btn-soft" type="button" data-modal-action="copy-learning">复制路径</button>
       <span class="modal-actions-spacer"></span>
       <button class="btn btn-primary" type="button" data-modal-close data-autofocus>知道了</button>`
    : `<span class="modal-actions-spacer"></span>
       <button class="btn btn-primary" type="button" data-modal-close data-autofocus>知道了</button>`;

  presentModal(
    { kind: 'help', helpIndex },
    `<h3 class="modal-title">${esc(item.title)}</h3>
     <p class="modal-body">${esc(item.body)}</p>
     ${pathSection}
     <div class="modal-actions">${actionsHtml}</div>`,
    isLearning ? 'modal-wide' : '',
  );
}

function openConfirmModal({ kind, title, body, confirmLabel, danger = false, onConfirm }) {
  presentModal(
    { kind, onConfirm },
    `<h3 class="modal-title">${esc(title)}</h3>
     <p class="modal-body">${esc(body)}</p>
     <div class="modal-actions">
       <span class="modal-actions-spacer"></span>
       <button class="btn btn-soft" type="button" data-modal-close>取消</button>
       <button class="btn ${danger ? 'btn-danger-solid' : 'btn-primary'}" type="button" data-modal-confirm data-busy-lock data-autofocus>${esc(confirmLabel)}</button>
     </div>`,
  );
}

function openBookDetailsModal(index) {
  const r = appState.records[index];
  if (!r) return;
  const detailText = r.error ? r.error : '文件内重复或格式无效的行会跳过。';
  presentModal(
    { kind: 'book-details' },
    `<h3 class="modal-title">导入详情</h3>
     <p class="modal-body">${esc(r.name)}\n${esc(r.date)}\n已导入 ${r.count} 条，跳过 ${r.skipped} 行。\n${esc(detailText)}</p>
     <div class="modal-actions">
       <span class="modal-actions-spacer"></span>
       <button class="btn btn-primary" type="button" data-modal-close data-autofocus>知道了</button>
     </div>`,
  );
}

// Custom Phrases & Templates Modal Editor
const MAX_PHRASE_BYTES = 4096;
const TEMPLATE_VARS = [
  { token: '{{date}}', label: '日期' },
  { token: '{{datetime}}', label: '日期时间' },
  { token: '{{cursor}}', label: '光标位置' },
  { token: '{{clipboard}}', label: '剪贴板' },
];

function isValidPhraseCode(code) {
  if (/^[A-Za-z]+$/.test(code) && utf8Bytes(code) <= 180) return true;
  if (/^\/[A-Za-z][A-Za-z0-9_-]*$/.test(code) && utf8Bytes(code) <= 64) return true;
  return false;
}

function normalizeTemplateText(raw) {
  return String(raw ?? '').replaceAll('\r\n', '\n').replaceAll('\r', '\n');
}

function normalizePhraseItem(item) {
  const norm = normalizeTemplateText(item.text);
  const text = norm.includes('\n') ? norm.replace(/\n+$/, '') : norm.trim();
  return { code: String(item.code ?? '').trim(), text };
}

function formatLocalNow() {
  const d = new Date();
  const pad = (n) => String(n).padStart(2, '0');
  const year = String(d.getFullYear());
  const date = `${year}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
  const time = `${pad(d.getHours())}:${pad(d.getMinutes())}`;
  return { year, date, time, datetime: `${date} ${time}` };
}

// Never reads OS clipboard; uses a static [剪贴板] placeholder in preview.
function expandTemplatePreview(raw) {
  const now = formatLocalNow();
  return normalizeTemplateText(raw)
    .replaceAll('{{date}}', now.date)
    .replaceAll('{{time}}', now.time)
    .replaceAll('{{datetime}}', now.datetime)
    .replaceAll('{{year}}', now.year)
    .replaceAll('{{clipboard}}', '[剪贴板]')
    .replace('{{cursor}}', '│')
    .replaceAll('{{cursor}}', '');
}

function singleLineTemplatePreview(code, raw, maxChars = 28) {
  const expanded = expandTemplatePreview(raw);
  const single = expanded
    .split('\n')
    .map((line) => line.trim())
    .join(' ↵ ')
    .trim();
  const clipped = single.length > maxChars ? `${single.slice(0, maxChars - 1)}…` : single;
  const c = (code || '').trim();
  return c ? `${c} · ${clipped}` : clipped;
}

function validatePhraseRows(items) {
  const conflictSet = new Set();
  const invalidCodeSet = new Set();
  const invalidTextSet = new Set();
  const seen = new Map();
  let firstError = '';

  for (let i = 0; i < items.length; i++) {
    const { code, text } = normalizePhraseItem(items[i]);
    if (!code && !text.trim()) continue;

    if (!code) {
      invalidCodeSet.add(i);
      if (!firstError) firstError = `第 ${i + 1} 行：请填写字母简码或 /模板简码。`;
      continue;
    }
    if (!isValidPhraseCode(code)) {
      invalidCodeSet.add(i);
      if (!firstError) {
        firstError = `第 ${i + 1} 行：简码仅支持英文字母（≤180 字节）或 /开头的模板码（如 /bug，≤64 字节）。`;
      }
    }
    if (!text.trim()) {
      invalidTextSet.add(i);
      if (!firstError) firstError = `第 ${i + 1} 行：请填写短语或模板内容。`;
    } else if (utf8Bytes(text) >= MAX_PHRASE_BYTES || text.includes('\0')) {
      invalidTextSet.add(i);
      if (!firstError) firstError = `第 ${i + 1} 行：内容须小于 ${MAX_PHRASE_BYTES} 字节且不含空字符。`;
    }
    if (isValidPhraseCode(code)) {
      if (seen.has(code)) {
        const firstIdx = seen.get(code);
        conflictSet.add(firstIdx);
        conflictSet.add(i);
        if (!firstError) {
          firstError = `第 ${firstIdx + 1} 行与第 ${i + 1} 行的简码「${code}」重复，请修改后再保存。`;
        }
      } else {
        seen.set(code, i);
      }
    }
  }
  return { conflictSet, invalidCodeSet, invalidTextSet, error: firstError };
}

function isPhrasesDirty() {
  const m = appState.modal;
  if (!m || m.kind !== 'phrases' || m.loading || m.tooLarge || m.loadError) return false;
  const current = JSON.stringify(
    m.items.map(normalizePhraseItem).filter((x) => x.code || x.text.trim()),
  );
  return current !== m.initialItemsJson;
}

function normalizeAppKey(raw) {
  return String(raw ?? '').trim().replaceAll('/', '\\').toLowerCase();
}

function validateAppRuleRows(items) {
  const conflictSet = new Set();
  const invalidAppSet = new Set();
  const seen = new Map();
  let firstError = '';
  for (let i = 0; i < items.length; i++) {
    const app = normalizeAppKey(items[i].app);
    if (!app) {
      invalidAppSet.add(i);
      if (!firstError) firstError = `第 ${i + 1} 行：请填写进程名（如 code.exe）或程序路径。`;
      continue;
    }
    if (/[\r\n\0]/.test(app)) {
      invalidAppSet.add(i);
      if (!firstError) firstError = `第 ${i + 1} 行：应用名称不能包含换行。`;
      continue;
    }
    if (seen.has(app)) {
      const firstIdx = seen.get(app);
      conflictSet.add(firstIdx);
      conflictSet.add(i);
      if (!firstError) {
        firstError = `第 ${firstIdx + 1} 行与第 ${i + 1} 行的应用「${app}」重复，请合并后再保存。`;
      }
    } else {
      seen.set(app, i);
    }
  }
  return { conflictSet, invalidAppSet, error: firstError };
}

function isAppRulesDirty() {
  const m = appState.modal;
  if (!m || m.kind !== 'app-rules') return false;
  const current = JSON.stringify(
    m.items
      .map((x) => ({ app: normalizeAppKey(x.app), mode: x.mode }))
      .filter((x) => x.app),
  );
  return current !== m.initialJson;
}

function openMixedLearningModal() {
  presentModal(
    { kind: 'mixed-learning', loading: true, items: [], path: '', filter: '' },
    `<h3 class="modal-title">混输学习记录</h3>
     <div class="phrases-loading"><span class="spinner"></span><span>正在读取学习记录…</span></div>
     <div class="modal-actions">
       <span class="modal-actions-spacer"></span>
       <button class="btn btn-soft" type="button" data-modal-close>关闭</button>
     </div>`,
    'modal-phrases',
  );
  post({ type: 'loadMixedLearning' });
}

function renderMixedLearningModalBody() {
  const m = appState.modal;
  if (!m || m.kind !== 'mixed-learning') return;
  const q = (m.filter || '').trim().toLowerCase();
  const filtered = q
    ? m.items.filter(
        (it) =>
          String(it.key || '').toLowerCase().includes(q) ||
          String(it.text || '').toLowerCase().includes(q),
      )
    : m.items;

  const listHtml = filtered.length
    ? `<div class="mixed-learning-head"><span class="phrase-col-num">次数</span><span>编码</span><span>已确认词条</span><span></span></div>
       <div class="phrases-scroll" id="mixed-learning-scroll">
         ${filtered
           .map(
             (item, idx) => `<div class="mixed-learning-row" data-ml-idx="${idx}">
               <span class="phrase-line-num">${Number(item.count || 0)}</span>
               <span class="ml-code" title="${esc(item.key)}">${esc(item.key)}</span>
               <span class="ml-text" title="${esc(item.text)}">${esc(item.text)}</span>
               <button class="phrase-del-btn" type="button" title="删除此条" aria-label="删除 ${esc(item.text)}" data-ml-delete-key="${esc(item.key)}" data-ml-delete-text="${esc(item.text)}" data-busy-lock>${SVG.trash}</button>
             </div>`,
           )
           .join('')}
       </div>`
    : `<div class="phrases-empty">
         <div class="phrases-empty-title">${m.items.length ? '未找到匹配记录' : '还没有混输学习记录'}</div>
         <div class="phrases-empty-sub">${m.items.length ? '尝试更换筛选关键词。' : '在中文模式下确认混输组合或含大写字母的术语后，会自动保存在这里。'}</div>
       </div>`;

  els.modalDialog.innerHTML = `
    <h3 class="modal-title">混输学习记录</h3>
    <p class="modal-body">仅学习主动确认过的混输组合与大写术语，删除后不再加权；不会影响自定义短语与个人词库。</p>
    <div class="phrases-toolbar">
      <input class="field-input ml-search-input" id="ml-filter-input" type="search" placeholder="筛选编码或词条…" value="${esc(m.filter || '')}" autocomplete="off">
      <span class="phrases-count">共 ${m.items.length} 条</span>
    </div>
    ${listHtml}
    ${
      m.path
        ? `<div class="path-box"><div class="path-label">保存位置</div><div class="selectable-path">${formatPathBreaks(m.path)}</div></div>`
        : ''
    }
    <div class="modal-actions">
      <button class="btn btn-danger-text" type="button" data-ml-action="clear" data-busy-lock${m.items.length ? '' : ' disabled'}>清空全部</button>
      <button class="btn btn-soft" type="button" data-ml-action="export" data-busy-lock${m.items.length ? '' : ' disabled'}>导出 TSV</button>
      <span class="modal-actions-spacer"></span>
      <button class="btn btn-primary" type="button" data-modal-close>关闭</button>
    </div>`;
}

function openAppRulesModal() {
  const source = Array.isArray(appState.settings.app_rules) ? appState.settings.app_rules : [];
  const items = source.map((r) => ({
    app: String(r.app || ''),
    mode: APP_RULE_MODES.some((m) => m.value === r.mode) ? r.mode : 'remember_last',
  }));
  const initialJson = JSON.stringify(
    items.map((x) => ({ app: normalizeAppKey(x.app), mode: x.mode })).filter((x) => x.app),
  );
  presentModal(
    { kind: 'app-rules', items, initialJson, discardConfirm: false },
    '',
    'modal-phrases',
  );
  renderAppRulesModalBody();
}

function renderAppRulesModalBody() {
  const m = appState.modal;
  if (!m || m.kind !== 'app-rules') return;
  const check = validateAppRuleRows(m.items);
  const validCount = m.items.filter((x) => normalizeAppKey(x.app)).length;

  const listHtml = m.items.length
    ? `<div class="app-rules-table-head"><span class="phrase-col-num">序号</span><span>应用进程名或完整路径</span><span>进入规则</span><span></span></div>
       <div class="phrases-scroll" id="app-rules-scroll">
         ${m.items
           .map((item, idx) => {
             const isConflict = check.conflictSet.has(idx);
             const badApp = isConflict || check.invalidAppSet.has(idx);
             return `<div class="app-rule-row${isConflict ? ' is-conflict' : ''}" data-rule-idx="${idx}">
               <span class="phrase-line-num">${idx + 1}</span>
               <input class="field-input is-code${badApp ? ' is-invalid' : ''}" type="text" maxlength="260" spellcheck="false" autocomplete="off" placeholder="如 code.exe" value="${esc(item.app)}" data-rule-field="app" data-idx="${idx}">
               <select class="field-select" aria-label="第 ${idx + 1} 行进入规则" data-rule-field="mode" data-idx="${idx}">
                 ${APP_RULE_MODES.map(
                   (opt) => `<option value="${opt.value}"${opt.value === item.mode ? ' selected' : ''}>${opt.label}</option>`,
                 ).join('')}
               </select>
               <button class="phrase-del-btn" type="button" title="删除此规则" aria-label="删除第 ${idx + 1} 行规则" data-rule-delete="${idx}">${SVG.trash}</button>
             </div>`;
           })
           .join('')}
       </div>`
    : `<div class="phrases-empty">
         <div class="phrases-empty-title">还没有配置应用语言规则</div>
         <div class="phrases-empty-sub">未配置的应用沿用“按应用记住中英文”设置。可点击下方快捷模板或新增规则。</div>
       </div>`;

  els.modalDialog.innerHTML = `
    <h3 class="modal-title">应用语言规则</h3>
    <p class="modal-body">显式规则优先于全局设置；完整路径优先于进程名。手动按 Shift 在当前焦点期间有效，应用内切控件不重置。</p>
    <div class="app-rule-presets">
      ${APP_RULE_PRESETS.map(
        (p, idx) => `<button class="btn btn-soft btn-preset" type="button" data-rule-preset="${idx}">+ ${esc(p.label)}</button>`,
      ).join('')}
    </div>
    <div class="phrases-toolbar">
      <span class="phrases-count" id="app-rules-count-text">共 ${validCount} 条规则</span>
      <button class="btn btn-soft" type="button" data-rule-action="add">+ 新增规则</button>
    </div>
    ${listHtml}
    <div class="phrases-error-banner" id="app-rules-error-banner" ${check.error || m.discardConfirm ? '' : 'hidden'}>
      ${
        m.discardConfirm
          ? '<span>有未保存的规则更改，是否放弃修改？</span> <button class="btn btn-link" type="button" data-rule-action="keep">继续编辑</button> <button class="btn btn-danger-text" type="button" data-modal-close>放弃更改</button>'
          : esc(check.error)
      }
    </div>
    <div class="modal-actions">
      <span class="modal-actions-spacer"></span>
      <button class="btn btn-soft" type="button" data-modal-close>取消</button>
      <button class="btn btn-primary" type="button" data-rule-action="save">保存</button>
    </div>`;
}

function updateAppRulesValidationLive() {
  const m = appState.modal;
  if (!m || m.kind !== 'app-rules') return;
  m.discardConfirm = false;
  const check = validateAppRuleRows(m.items);
  const validCount = m.items.filter((x) => normalizeAppKey(x.app)).length;
  const countEl = $('app-rules-count-text');
  if (countEl) countEl.textContent = `共 ${validCount} 条规则`;
  els.modalDialog.querySelectorAll('.app-rule-row').forEach((row) => {
    const idx = Number(row.dataset.ruleIdx);
    const isConflict = check.conflictSet.has(idx);
    row.classList.toggle('is-conflict', isConflict);
    const appInput = row.querySelector('[data-rule-field="app"]');
    appInput?.classList.toggle('is-invalid', isConflict || check.invalidAppSet.has(idx));
  });
  const banner = $('app-rules-error-banner');
  if (banner) {
    banner.hidden = !check.error;
    banner.textContent = check.error;
  }
}

function appendAppRuleRow(app = '', mode = 'force_english') {
  const m = appState.modal;
  if (!m || m.kind !== 'app-rules') return;
  const norm = normalizeAppKey(app);
  if (norm) {
    const existing = m.items.find((x) => normalizeAppKey(x.app) === norm);
    if (existing) {
      existing.mode = mode;
      renderAppRulesModalBody();
      return;
    }
  }
  m.discardConfirm = false;
  m.items.push({ app, mode });
  renderAppRulesModalBody();
  const scrollBox = $('app-rules-scroll');
  if (scrollBox) scrollBox.scrollTop = scrollBox.scrollHeight;
  if (!app) {
    const lastIdx = m.items.length - 1;
    els.modalDialog.querySelector(`[data-rule-field="app"][data-idx="${lastIdx}"]`)?.focus();
  }
}

function submitAppRules() {
  const m = appState.modal;
  if (!m || m.kind !== 'app-rules') return;
  const nonEmpty = m.items.filter((x) => x.app.trim());
  const check = validateAppRuleRows(nonEmpty);
  if (check.error) {
    m.items = nonEmpty;
    renderAppRulesModalBody();
    return;
  }
  const normalized = nonEmpty.map((x) => ({ app: normalizeAppKey(x.app), mode: x.mode }));
  closeModal();
  commitSettings({ app_rules: normalized });
  showToast('应用语言规则已保存', 'success');
}

function requestCloseModal(explicitCancel = false) {
  const m = appState.modal;
  if (!explicitCancel && m?.kind === 'phrases' && isPhrasesDirty()) {
    if (!m.discardConfirm) {
      m.discardConfirm = true;
      renderPhrasesModalBody();
      return;
    }
  }
  if (!explicitCancel && m?.kind === 'app-rules' && isAppRulesDirty()) {
    if (!m.discardConfirm) {
      m.discardConfirm = true;
      renderAppRulesModalBody();
      return;
    }
  }
  closeModal();
}

function openPhrasesModal() {
  presentModal(
    {
      kind: 'phrases',
      loading: true,
      saving: false,
      tooLarge: false,
      loadError: '',
      path: '',
      items: [],
      activeIdx: 0,
      initialItemsJson: '[]',
      discardConfirm: false,
      serverError: '',
      serverConflicts: [],
    },
    `<h3 class="modal-title">自定义短语与模板</h3>
     <div class="phrases-loading"><span class="spinner"></span><span>正在读取短语配置…</span></div>
     <div class="modal-actions">
       <span class="modal-actions-spacer"></span>
       <button class="btn btn-soft" type="button" data-modal-close>取消</button>
     </div>`,
    'modal-phrases',
  );
  post({ type: 'loadPhrases' });
}

function renderPhrasePreviewHtml() {
  const m = appState.modal;
  if (!m || m.kind !== 'phrases' || !m.items.length) return '';
  const idx = Math.min(Math.max(0, Number(m.activeIdx) || 0), m.items.length - 1);
  const item = m.items[idx];
  const raw = normalizeTemplateText(item?.text || '');
  if (!raw.trim()) {
    return '<div class="phrases-preview-empty">选中并输入内容后，此处将实时显示候选栏预览与确认展开效果。</div>';
  }
  const cand = singleLineTemplatePreview(item.code, raw, 36);
  const expanded = expandTemplatePreview(raw);
  const hasClip = raw.includes('{{clipboard}}');
  return `
    <div class="phrases-preview-head">
      <span>第 ${idx + 1} 行实时预览</span>
      ${hasClip ? '<span class="phrases-preview-badge">含剪贴板变量 · 仅确认时读取</span>' : ''}
    </div>
    <div class="phrases-preview-line">
      <span class="phrases-preview-label">候选栏</span>
      <span class="phrases-preview-pill">${esc(cand)}</span>
    </div>
    <div class="phrases-preview-block">
      <span class="phrases-preview-label">展开后</span>
      <pre class="phrases-preview-code">${esc(expanded)}</pre>
    </div>`;
}

function updatePhrasesPreviewLive() {
  const box = $('phrases-preview');
  if (box) box.innerHTML = renderPhrasePreviewHtml();
}

function insertTemplateVar(token) {
  const m = appState.modal;
  if (!m || m.kind !== 'phrases') return;
  if (!m.items.length) {
    appendPhraseRow(false);
  }
  const idx = Math.min(Math.max(0, Number(m.activeIdx) || 0), m.items.length - 1);
  const textarea = els.modalDialog.querySelector(`[data-phrase-field="text"][data-idx="${idx}"]`);
  const cur = String(m.items[idx].text ?? '');
  const start = textarea ? (textarea.selectionStart ?? cur.length) : cur.length;
  const end = textarea ? (textarea.selectionEnd ?? cur.length) : cur.length;
  const next = cur.slice(0, start) + token + cur.slice(end);
  m.items[idx].text = next;
  if (textarea) {
    textarea.value = next;
    textarea.focus();
    const pos = start + token.length;
    textarea.setSelectionRange(pos, pos);
  }
  updatePhrasesValidationLive();
  updatePhrasesPreviewLive();
}

function renderPhrasesModalBody() {
  const m = appState.modal;
  if (!m || m.kind !== 'phrases') return;

  if (m.tooLarge) {
    els.modalDialog.innerHTML = `
      <h3 class="modal-title">自定义短语与模板</h3>
      <div class="phrases-notice-card">
        当前短语文件体积较大（超过内置表格编辑器 30,000 字符安全上限）或包含特殊字节，建议使用系统默认文本编辑器打开编辑。
      </div>
      ${
        m.path
          ? `<div class="path-box"><div class="path-label">短语文件位置</div><div class="selectable-path">${formatPathBreaks(m.path)}</div></div>`
          : ''
      }
      <div class="modal-actions">
        <span class="modal-actions-spacer"></span>
        <button class="btn btn-soft" type="button" data-modal-close>关闭</button>
        <button class="btn btn-primary" type="button" data-phrase-action="external" data-autofocus>用系统编辑器打开</button>
      </div>`;
    return;
  }

  if (m.loadError) {
    els.modalDialog.innerHTML = `
      <h3 class="modal-title">自定义短语与模板</h3>
      <div class="phrases-error-banner">${esc(m.loadError)}</div>
      <div class="modal-actions">
        <button class="btn btn-link" type="button" data-phrase-action="external">用系统编辑器打开</button>
        <span class="modal-actions-spacer"></span>
        <button class="btn btn-soft" type="button" data-modal-close>关闭</button>
      </div>`;
    return;
  }

  const nonEmptyCount = m.items.filter((x) => x.code.trim() || x.text.trim()).length;
  const check = validatePhraseRows(m.items);
  const conflictSet = new Set([...check.conflictSet, ...(m.serverConflicts || [])]);
  const errorMsg = m.serverError || check.error;

  const varButtonsHtml = TEMPLATE_VARS.map(
    (v) =>
      `<button class="var-chip" type="button" title="插入 ${esc(v.token)}" data-phrase-var="${esc(v.token)}">${esc(v.label)} <code>${esc(v.token)}</code></button>`,
  ).join('');

  const listHtml = m.items.length
    ? `<div class="phrases-table-head"><span class="phrase-col-num">序号</span><span>简码或 /模板码</span><span>短语 / 多行模板（Enter 换行）</span><span></span></div>
       <div class="phrases-scroll" id="phrases-scroll">
         ${m.items
           .map((item, idx) => {
             const isConflict = conflictSet.has(idx);
             const badCode = isConflict || check.invalidCodeSet.has(idx);
             const badText = check.invalidTextSet.has(idx);
             const isActive = idx === Math.min(Math.max(0, Number(m.activeIdx) || 0), m.items.length - 1);
             const rows = Math.min(4, Math.max(1, String(item.text || '').split('\n').length));
             return `<div class="phrase-row${isConflict ? ' is-conflict' : ''}${isActive ? ' is-active' : ''}" data-phrase-idx="${idx}">
               <span class="phrase-line-num">${idx + 1}</span>
               <input class="field-input is-code${badCode ? ' is-invalid' : ''}" type="text" maxlength="180" spellcheck="false" autocomplete="off" placeholder="dz 或 /bug" value="${esc(item.code)}" data-phrase-field="code" data-idx="${idx}">
               <textarea class="field-input field-textarea${badText ? ' is-invalid' : ''}" rows="${rows}" maxlength="4095" spellcheck="false" placeholder="支持多行与 {{date}} {{cursor}} {{clipboard}}" data-phrase-field="text" data-idx="${idx}">${esc(item.text)}</textarea>
               <button class="phrase-del-btn" type="button" title="删除此行" aria-label="删除第 ${idx + 1} 行" data-phrase-delete="${idx}">${SVG.trash}</button>
             </div>`;
           })
           .join('')}
       </div>
       <div class="phrases-preview" id="phrases-preview">${renderPhrasePreviewHtml()}</div>`
    : `<div class="phrases-empty">
         <div class="phrases-empty-title">还没有自定义短语或模板</div>
         <div class="phrases-empty-sub">添加简码（如 dz）或斜杠模板（如 /bug），支持多行内容、日期、光标与显式剪贴板变量。</div>
         <div class="phrases-empty-actions">
           <button class="btn btn-soft" type="button" data-phrase-action="add-sample">添加示例短语（dz）</button>
           <button class="btn btn-soft" type="button" data-phrase-action="add-template">添加示例模板（/bug）</button>
         </div>
       </div>`;

  els.modalDialog.innerHTML = `
    <h3 class="modal-title">自定义短语与模板</h3>
    <p class="modal-body">简码支持英文字母或 /模板码（不可重复），保存时自动保留原文件中的 # 注释行。斜杠模板仅在空格/数字/点击时确认展开，回车保留原文。</p>
    <div class="phrases-toolbar">
      <span class="phrases-count" id="phrases-count-text">共 ${nonEmptyCount} 条有效条目</span>
      <div class="phrases-toolbar-actions">
        <button class="btn btn-soft btn-compact" type="button" data-phrase-action="add-template">+ 示例模板</button>
        <button class="btn btn-soft btn-compact" type="button" data-phrase-action="add">+ 新增条目</button>
      </div>
    </div>
    <div class="phrases-vars-bar">
      <span class="phrases-vars-label">插入变量：</span>
      ${varButtonsHtml}
    </div>
    ${listHtml}
    <div class="phrases-error-banner" id="phrases-error-banner" ${errorMsg || m.discardConfirm ? '' : 'hidden'}>
      ${
        m.discardConfirm
          ? '<span>有未保存的更改，是否放弃修改？</span> <button class="btn btn-link" type="button" data-phrase-action="keep">继续编辑</button> <button class="btn btn-danger-text" type="button" data-modal-close>放弃更改</button>'
          : esc(errorMsg)
      }
    </div>
    <div class="modal-actions">
      <button class="btn btn-link" type="button" data-phrase-action="external">用系统编辑器打开</button>
      <span class="modal-actions-spacer"></span>
      <button class="btn btn-soft" type="button" data-modal-close>取消</button>
      <button class="btn btn-primary" id="btn-save-phrases" type="button" data-phrase-action="save"${m.saving ? ' disabled' : ''}>${m.saving ? '保存中…' : '保存'}</button>
    </div>`;
}

function updatePhrasesValidationLive() {
  const m = appState.modal;
  if (!m || m.kind !== 'phrases') return;
  m.serverError = '';
  m.serverConflicts = [];
  m.discardConfirm = false;
  const check = validatePhraseRows(m.items);
  const nonEmptyCount = m.items.filter((x) => x.code.trim() || x.text.trim()).length;
  const countEl = $('phrases-count-text');
  if (countEl) countEl.textContent = `共 ${nonEmptyCount} 条有效条目`;

  els.modalDialog.querySelectorAll('.phrase-row').forEach((row) => {
    const idx = Number(row.dataset.phraseIdx);
    const isConflict = check.conflictSet.has(idx);
    row.classList.toggle('is-conflict', isConflict);
    const codeInput = row.querySelector('[data-phrase-field="code"]');
    const textInput = row.querySelector('[data-phrase-field="text"]');
    codeInput?.classList.toggle('is-invalid', isConflict || check.invalidCodeSet.has(idx));
    textInput?.classList.toggle('is-invalid', check.invalidTextSet.has(idx));
  });

  const banner = $('phrases-error-banner');
  if (banner) {
    banner.hidden = !check.error;
    banner.textContent = check.error;
  }
}

function appendPhraseRow(mode = false) {
  const m = appState.modal;
  if (!m || m.kind !== 'phrases') return;
  m.serverError = '';
  m.serverConflicts = [];
  m.discardConfirm = false;
  if (mode === 'template') {
    m.items.push({
      code: '/bug',
      text: '问题：{{cursor}}\n日期：{{date}}\n复现：',
    });
  } else if (mode === true) {
    m.items.push({ code: 'dz', text: '我的常用地址' });
  } else {
    m.items.push({ code: '', text: '' });
  }
  const lastIdx = m.items.length - 1;
  m.activeIdx = lastIdx;
  renderPhrasesModalBody();
  const scrollBox = $('phrases-scroll');
  if (scrollBox) scrollBox.scrollTop = scrollBox.scrollHeight;
  const focusField = mode === true || mode === 'template' ? 'text' : 'code';
  const target = els.modalDialog.querySelector(
    `[data-phrase-field="${focusField}"][data-idx="${lastIdx}"]`,
  );
  target?.focus();
}

function submitPhrases() {
  const m = appState.modal;
  if (!m || m.kind !== 'phrases' || m.saving) return;
  const check = validatePhraseRows(m.items);
  if (check.error) {
    updatePhrasesValidationLive();
    return;
  }
  m.saving = true;
  m.discardConfirm = false;
  renderPhrasesModalBody();
  post({ type: 'savePhrases', items: m.items.map((x) => ({ code: x.code, text: x.text })) });
}

// Event Listeners: Titlebar & Sidebar
els.logo.addEventListener('error', () => {
  els.logo.style.display = 'none';
});

els.titlebar.addEventListener('mousedown', (e) => {
  if (e.button !== 0) return;
  if (e.target.closest('[data-no-drag], button')) return;
  if (e.detail === 2) {
    post({ type: 'window', cmd: 'toggleMaximize' });
  } else if (e.detail === 1) {
    post({ type: 'window', cmd: 'drag' });
  }
});

els.winMin.addEventListener('click', () => post({ type: 'window', cmd: 'minimize' }));
els.winMax.addEventListener('click', () => post({ type: 'window', cmd: 'toggleMaximize' }));
els.winClose.addEventListener('click', () => post({ type: 'window', cmd: 'close' }));

els.nav.addEventListener('click', (e) => {
  const btn = e.target.closest('.nav-item');
  if (btn) navigateTo(btn.dataset.page);
});

els.btnCheckUpdate.addEventListener('click', () => post({ type: 'checkUpdate' }));

// Page Delegated Interactions
els.pageViewport.addEventListener('click', (e) => {
  const helpBtn = e.target.closest('[data-help]');
  if (helpBtn) {
    e.stopPropagation();
    openHelpModal(Number(helpBtn.dataset.help));
    return;
  }

  if (e.target.closest('#btn-clear-emoji')) {
    e.stopPropagation();
    openConfirmModal({
      kind: 'confirm-clear-emoji',
      title: '清空常用 Emoji 记录？',
      body: '清空后无法恢复。不会影响本地词频学习或导入的词库。',
      confirmLabel: '清空记录',
      danger: true,
      onConfirm: () => post({ type: 'clearEmojiHistory' }),
    });
    return;
  }

  if (e.target.closest('#btn-reload-engine')) {
    post({ type: 'reloadEngine' });
    return;
  }

  if (e.target.closest('#btn-manage-mixed-learning')) {
    e.stopPropagation();
    openMixedLearningModal();
    return;
  }

  if (e.target.closest('#btn-reset-settings')) {
    openConfirmModal({
      kind: 'confirm-reset',
      title: '恢复默认设置？',
      body: '输入习惯、模糊音、领域词包和候选外观将恢复默认值。词库、混输学习记录和自定义短语会保留。',
      confirmLabel: '恢复默认',
      danger: false,
      onConfirm: () => post({ type: 'resetSettings' }),
    });
    return;
  }

  if (e.target.closest('#row-app-rules')) {
    openAppRulesModal();
    return;
  }

  if (e.target.closest('#row-phrases')) {
    openPhrasesModal();
    return;
  }

  const gotoBtn = e.target.closest('[data-goto-page]');
  if (gotoBtn) {
    navigateTo(gotoBtn.dataset.gotoPage);
    return;
  }

  const ddOption = e.target.closest('.dropdown-option');
  if (ddOption) {
    const box = ddOption.closest('.dropdown');
    if (box) selectDropdownValue(box.dataset.dropdown, ddOption.dataset.value);
    return;
  }

  const ddTrigger = e.target.closest('.dropdown-trigger');
  if (ddTrigger) {
    e.stopPropagation();
    const box = ddTrigger.closest('.dropdown');
    if (box) openDropdownMenu(box.dataset.dropdown);
    return;
  }

  const candItem = e.target.closest('.cand-item');
  if (candItem) {
    appState.previewSelected = Number(candItem.dataset.candIdx) || 0;
    syncActivePageInPlace();
    return;
  }

  if (e.target.closest('#btn-import-books')) {
    post({ type: 'importBooks' });
    return;
  }
  if (e.target.closest('#btn-export-learning')) {
    post({ type: 'exportBooks', learning: true });
    return;
  }
  if (e.target.closest('#btn-export-merged')) {
    post({ type: 'exportBooks', learning: false });
    return;
  }

  const detailBtn = e.target.closest('[data-book-detail]');
  if (detailBtn) {
    openBookDetailsModal(Number(detailBtn.dataset.bookDetail));
    return;
  }

  const deleteBtn = e.target.closest('[data-book-delete]');
  if (deleteBtn) {
    const rec = appState.records[Number(deleteBtn.dataset.bookDelete)];
    if (!rec) return;
    openConfirmModal({
      kind: 'confirm-delete-book',
      title: '删除这条导入记录？',
      body: `${rec.name}\n将移除此来源的 ${rec.count} 条词条，其他词库和原文件不受影响。`,
      confirmLabel: '删除',
      danger: true,
      onConfirm: () => post({ type: 'deleteBook', id: rec.id }),
    });
    return;
  }

  const packRow = e.target.closest('[data-pack-toggle]');
  if (packRow) {
    const id = packRow.dataset.packToggle;
    const prev = appState.settings.domain_packs || {};
    commitSettings({ domain_packs: { ...DEFAULT_SETTINGS.domain_packs, ...prev, [id]: !prev[id] } });
    return;
  }

  const toggleRow = e.target.closest('[data-toggle]');
  if (toggleRow) {
    const key = toggleRow.dataset.toggle;
    if (toggleRow.classList.contains('is-disabled')) return;
    commitSettings({ [key]: !appState.settings[key] });
  }
});

// Dropdown Keyboard Navigation
els.pageViewport.addEventListener('keydown', (e) => {
  const trigger = e.target.closest('.dropdown-trigger');
  if (trigger && ['ArrowDown', 'ArrowUp', 'Enter', ' '].includes(e.key)) {
    e.preventDefault();
    const box = trigger.closest('.dropdown');
    if (box) openDropdownMenu(box.dataset.dropdown);
    return;
  }

  const cand = e.target.closest('.cand-item');
  if (cand && (e.key === 'Enter' || e.key === ' ')) {
    e.preventDefault();
    appState.previewSelected = Number(cand.dataset.candIdx) || 0;
    syncActivePageInPlace();
    return;
  }

  if (!appState.openDropdown) return;
  const box = els.pageViewport.querySelector(`.dropdown[data-dropdown="${appState.openDropdown}"]`);
  if (!box) return;
  const options = [...box.querySelectorAll('.dropdown-option')];
  const curIdx = Math.max(
    0,
    options.findIndex((o) => o.classList.contains('is-focused')),
  );

  if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
    e.preventDefault();
    const nextIdx = (curIdx + (e.key === 'ArrowDown' ? 1 : -1) + options.length) % options.length;
    options.forEach((o, i) => o.classList.toggle('is-focused', i === nextIdx));
    options[nextIdx]?.focus();
  } else if (e.key === 'Enter' || e.key === ' ') {
    e.preventDefault();
    const target = options[curIdx];
    if (target) selectDropdownValue(box.dataset.dropdown, target.dataset.value);
  } else if (e.key === 'Escape' || e.key === 'Tab') {
    e.preventDefault();
    closeAllDropdowns(true);
  }
});

// Modal Delegated Events
els.modalBackdrop.addEventListener('click', (e) => {
  if (e.target === els.modalBackdrop) {
    requestCloseModal(false);
  }
});

els.modalDialog.addEventListener('click', (e) => {
  if (e.target.closest('[data-modal-close]')) {
    closeModal();
    return;
  }
  if (e.target.closest('[data-modal-confirm]')) {
    const fn = appState.modal?.onConfirm;
    closeModal();
    fn?.();
    return;
  }
  const modalAction = e.target.closest('[data-modal-action]');
  if (modalAction) {
    const act = modalAction.dataset.modalAction;
    if (act === 'copy-learning') post({ type: 'copyLearningLocation' });
    if (act === 'open-learning') post({ type: 'openLearningLocation' });
    return;
  }
  const varChip = e.target.closest('[data-phrase-var]');
  if (varChip && appState.modal?.kind === 'phrases') {
    insertTemplateVar(varChip.dataset.phraseVar);
    return;
  }
  const phraseAction = e.target.closest('[data-phrase-action]');
  if (phraseAction) {
    const act = phraseAction.dataset.phraseAction;
    if (act === 'add') appendPhraseRow(false);
    else if (act === 'add-sample') appendPhraseRow(true);
    else if (act === 'add-template') appendPhraseRow('template');
    else if (act === 'save') submitPhrases();
    else if (act === 'external') post({ type: 'openPhrasesExternal' });
    else if (act === 'keep' && appState.modal?.kind === 'phrases') {
      appState.modal.discardConfirm = false;
      renderPhrasesModalBody();
    }
    return;
  }
  const delBtn = e.target.closest('[data-phrase-delete]');
  if (delBtn && appState.modal?.kind === 'phrases') {
    const idx = Number(delBtn.dataset.phraseDelete);
    appState.modal.items.splice(idx, 1);
    appState.modal.activeIdx = Math.max(0, Math.min(appState.modal.activeIdx || 0, appState.modal.items.length - 1));
    appState.modal.serverError = '';
    appState.modal.serverConflicts = [];
    renderPhrasesModalBody();
    return;
  }
  const rulePreset = e.target.closest('[data-rule-preset]');
  if (rulePreset && appState.modal?.kind === 'app-rules') {
    const p = APP_RULE_PRESETS[Number(rulePreset.dataset.rulePreset)];
    if (p) appendAppRuleRow(p.app, p.mode);
    return;
  }
  const ruleAction = e.target.closest('[data-rule-action]');
  if (ruleAction && appState.modal?.kind === 'app-rules') {
    const act = ruleAction.dataset.ruleAction;
    if (act === 'add') appendAppRuleRow('', 'force_english');
    else if (act === 'save') submitAppRules();
    else if (act === 'keep') {
      appState.modal.discardConfirm = false;
      renderAppRulesModalBody();
    }
    return;
  }
  const delRule = e.target.closest('[data-rule-delete]');
  if (delRule && appState.modal?.kind === 'app-rules') {
    const idx = Number(delRule.dataset.ruleDelete);
    appState.modal.items.splice(idx, 1);
    renderAppRulesModalBody();
    return;
  }
  const mlDel = e.target.closest('[data-ml-delete-key]');
  if (mlDel && appState.modal?.kind === 'mixed-learning') {
    post({
      type: 'deleteMixedLearning',
      key: mlDel.dataset.mlDeleteKey,
      text: mlDel.dataset.mlDeleteText,
    });
    return;
  }
  const mlAction = e.target.closest('[data-ml-action]');
  if (mlAction && appState.modal?.kind === 'mixed-learning') {
    const act = mlAction.dataset.mlAction;
    if (act === 'export') post({ type: 'exportMixedLearning' });
    else if (act === 'clear') {
      openConfirmModal({
        kind: 'confirm-clear-mixed-learning',
        title: '清空全部混输学习记录？',
        body: '清空后无法恢复，将不再对历史混输组合与大小写术语加权。不会影响自定义短语与个人词库。',
        confirmLabel: '清空记录',
        danger: true,
        onConfirm: () => post({ type: 'clearMixedLearning' }),
      });
    }
  }
});

els.modalDialog.addEventListener('input', (e) => {
  if (e.target.id === 'ml-filter-input' && appState.modal?.kind === 'mixed-learning') {
    const caret = e.target.selectionStart ?? e.target.value.length;
    appState.modal.filter = e.target.value;
    renderMixedLearningModalBody();
    const next = $('ml-filter-input');
    if (next) {
      next.focus();
      next.setSelectionRange(caret, caret);
    }
    return;
  }
  const ruleInput = e.target.closest('[data-rule-field="app"]');
  if (ruleInput && appState.modal?.kind === 'app-rules') {
    const idx = Number(ruleInput.dataset.idx);
    if (appState.modal.items[idx]) {
      appState.modal.items[idx].app = ruleInput.value;
      updateAppRulesValidationLive();
    }
    return;
  }
  const input = e.target.closest('[data-phrase-field]');
  if (!input || appState.modal?.kind !== 'phrases') return;
  const idx = Number(input.dataset.idx);
  const field = input.dataset.phraseField;
  if (appState.modal.items[idx]) {
    appState.modal.items[idx][field] = input.value;
    appState.modal.activeIdx = idx;
    if (field === 'text' && input.tagName === 'TEXTAREA') {
      const lineCount = Math.min(4, Math.max(1, input.value.split('\n').length));
      input.rows = lineCount;
    }
    updatePhrasesValidationLive();
    updatePhrasesPreviewLive();
  }
});

els.modalDialog.addEventListener('focusin', (e) => {
  const input = e.target.closest('[data-phrase-field]');
  if (!input || appState.modal?.kind !== 'phrases') return;
  const idx = Number(input.dataset.idx);
  if (Number.isInteger(idx) && appState.modal.activeIdx !== idx) {
    appState.modal.activeIdx = idx;
    els.modalDialog.querySelectorAll('.phrase-row').forEach((row) => {
      row.classList.toggle('is-active', Number(row.dataset.phraseIdx) === idx);
    });
    updatePhrasesPreviewLive();
  }
});

els.modalDialog.addEventListener('change', (e) => {
  const ruleSelect = e.target.closest('[data-rule-field="mode"]');
  if (ruleSelect && appState.modal?.kind === 'app-rules') {
    const idx = Number(ruleSelect.dataset.idx);
    if (appState.modal.items[idx]) {
      appState.modal.items[idx].mode = ruleSelect.value;
      appState.modal.discardConfirm = false;
    }
  }
});

els.modalDialog.addEventListener('keydown', (e) => {
  const input = e.target.closest('[data-phrase-field]');
  if (!input || appState.modal?.kind !== 'phrases' || e.key !== 'Enter') return;
  const idx = Number(input.dataset.idx);
  const field = input.dataset.phraseField;
  if (field === 'code') {
    e.preventDefault();
    els.modalDialog.querySelector(`[data-phrase-field="text"][data-idx="${idx}"]`)?.focus();
  } else if (e.ctrlKey || e.metaKey) {
    e.preventDefault();
    if (idx === appState.modal.items.length - 1) {
      appendPhraseRow(false);
    } else {
      els.modalDialog.querySelector(`[data-phrase-field="code"][data-idx="${idx + 1}"]`)?.focus();
    }
  }
});

// Global Dismissal, Drag-Drop & Resize Sync
document.addEventListener('click', (e) => {
  if (appState.openDropdown && !e.target.closest('.dropdown')) {
    closeAllDropdowns();
  }
});

window.addEventListener('keydown', (e) => {
  if (e.key === 'Escape') {
    if (!els.modalBackdrop.hidden) {
      e.preventDefault();
      requestCloseModal(false);
    } else if (appState.openDropdown) {
      e.preventDefault();
      closeAllDropdowns(true);
    }
  }
});

window.addEventListener('dragover', (e) => {
  e.preventDefault();
  if (appState.activePage === 3 && !appState.dragActive) {
    appState.dragActive = true;
    syncActivePageInPlace();
  }
});

window.addEventListener('dragleave', (e) => {
  if (e.relatedTarget === null && appState.dragActive) {
    appState.dragActive = false;
    syncActivePageInPlace();
  }
});

window.addEventListener('drop', (e) => {
  e.preventDefault();
  if (appState.dragActive) {
    appState.dragActive = false;
    syncActivePageInPlace();
  }
});

window.addEventListener('resize', updateNavIndicator);

const colorMedia = window.matchMedia?.('(prefers-color-scheme: dark)');
colorMedia?.addEventListener?.('change', (e) => {
  appState.systemDark = e.matches;
  applyTheme();
});

// Rust -> Frontend IPC Receiver
window.__SUYAN_RECEIVE__ = function receive(ev) {
  if (!ev || typeof ev !== 'object') return;
  const { type, payload } = ev;

  switch (type) {
    case 'init':
    case 'state': {
      if (!payload) break;
      if (typeof payload.version === 'string') appState.version = payload.version;
      if (payload.settings) {
        appState.settings = {
          ...DEFAULT_SETTINGS,
          ...payload.settings,
          domain_packs: {
            ...DEFAULT_SETTINGS.domain_packs,
            ...(payload.settings.domain_packs || {}),
          },
        };
      }
      if (typeof payload.systemDark === 'boolean') appState.systemDark = payload.systemDark;
      if (typeof payload.phrasesCount === 'number') appState.phrasesCount = payload.phrasesCount;
      if (typeof payload.mixedLearningCount === 'number') appState.mixedLearningCount = payload.mixedLearningCount;
      if (Array.isArray(payload.packStats) && payload.packStats.length) appState.packStats = payload.packStats;
      if (typeof payload.learningLocation === 'string') appState.learningLocation = payload.learningLocation;
      if (typeof payload.learningExists === 'boolean') appState.learningExists = payload.learningExists;
      if (Array.isArray(payload.records)) appState.records = payload.records;

      applyTheme();
      updateVersionLabel();
      syncActivePageInPlace();

      if (appState.modal?.kind === 'help' && appState.modal.helpIndex === 3) {
        const labelEl = els.modalDialog.querySelector('.path-label');
        const pathEl = els.modalDialog.querySelector('.selectable-path');
        if (labelEl) {
          labelEl.textContent = appState.learningExists ? '词频保存位置' : '词频保存位置 · 尚未生成';
        }
        if (pathEl) {
          pathEl.innerHTML = formatPathBreaks(appState.learningLocation || '未获取');
        }
      }
      break;
    }
    case 'windowState': {
      appState.maximized = Boolean(payload?.maximized);
      document.documentElement.classList.toggle('is-maximized', appState.maximized);
      els.winMax.classList.toggle('is-maximized', appState.maximized);
      els.winMax.setAttribute('aria-label', appState.maximized ? '还原' : '最大化');
      els.winMax.setAttribute('title', appState.maximized ? '还原' : '最大化');
      break;
    }
    case 'dragState': {
      appState.dragActive = Boolean(payload?.active);
      if (appState.activePage === 3) {
        syncActivePageInPlace();
      }
      break;
    }
    case 'busy': {
      appState.busy = Boolean(payload?.busy);
      appState.busyMessage = payload?.message || '';
      updateBusyUI();
      break;
    }
    case 'toast': {
      showToast(payload?.text || '', payload?.kind || 'info');
      break;
    }
    case 'phrases': {
      if (appState.modal?.kind !== 'phrases') break;
      appState.modal.loading = false;
      appState.modal.tooLarge = Boolean(payload?.tooLarge);
      appState.modal.loadError = payload?.error || '';
      appState.modal.path = payload?.path || '';
      appState.modal.discardConfirm = false;
      appState.modal.items = Array.isArray(payload?.items)
        ? payload.items.map((x) => ({ code: String(x.code || ''), text: String(x.text || '') }))
        : [];
      appState.modal.activeIdx = 0;
      appState.modal.initialItemsJson = JSON.stringify(
        appState.modal.items
          .map(normalizePhraseItem)
          .filter((x) => x.code || x.text.trim()),
      );
      renderPhrasesModalBody();
      break;
    }
    case 'phrasesSaved': {
      if (typeof payload?.phrasesCount === 'number') {
        appState.phrasesCount = payload.phrasesCount;
        syncActivePageInPlace();
      }
      if (appState.modal?.kind !== 'phrases') break;
      appState.modal.saving = false;
      if (payload?.ok) {
        closeModal();
      } else {
        appState.modal.serverError = payload?.error || '保存失败，请检查短语内容。';
        appState.modal.serverConflicts = Array.isArray(payload?.conflictRows) ? payload.conflictRows : [];
        renderPhrasesModalBody();
      }
      break;
    }
    case 'mixedLearning': {
      if (Array.isArray(payload?.items)) {
        appState.mixedLearningCount = payload.items.length;
        syncActivePageInPlace();
      }
      if (appState.modal?.kind !== 'mixed-learning') break;
      appState.modal.loading = false;
      appState.modal.items = Array.isArray(payload?.items) ? payload.items : [];
      appState.modal.path = payload?.path || '';
      renderMixedLearningModalBody();
      break;
    }
  }
};

// Initial Paint & Ready Handshake
applyTheme();
renderPage(false);
updateVersionLabel();
requestAnimationFrame(() => {
  updateNavIndicator();
  post({ type: 'ready' });
});
