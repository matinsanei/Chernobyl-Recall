const DEFAULT_API_BASE = 'http://127.0.0.1:8088';

const KEYS = {
  API_BASE: 'cr_api_base',
  SESSION_TOKEN: 'cr_session_token',
  SETTINGS: 'cr_settings',
  CREDITS: 'cr_credits',
  OWNED_WEAPONS: 'cr_owned_weapons',
  EQUIPPED_BLUEPRINT: 'cr_equipped_blueprint',
};

const DEFAULT_SETTINGS = {
  gameDir: '',
  dx12: true,
  windowed: false,
  skipIntro: true,
  highPriority: true,
  snowEffect: true,
  bgSlideshow: true,
  masterVolume: 75,
  launchArgs: '',
};

export function getApiBase() {
  try {
    const saved = localStorage.getItem(KEYS.API_BASE);
    return (saved && saved.trim()) ? saved.trim().replace(/\/+$/, '') : DEFAULT_API_BASE;
  } catch {
    return DEFAULT_API_BASE;
  }
}

export function setApiBase(url) {
  try {
    const clean = (url || '').trim().replace(/\/+$/, '');
    if (clean) {
      localStorage.setItem(KEYS.API_BASE, clean);
    } else {
      localStorage.removeItem(KEYS.API_BASE);
    }
  } catch {
    // ignore storage errors in restricted environments
  }
}

export function getSessionToken() {
  try {
    return localStorage.getItem(KEYS.SESSION_TOKEN) || '';
  } catch {
    return '';
  }
}

export function setSessionToken(tok) {
  try {
    if (tok) {
      localStorage.setItem(KEYS.SESSION_TOKEN, tok);
    } else {
      localStorage.removeItem(KEYS.SESSION_TOKEN);
    }
  } catch {
    // ignore
  }
}

export async function apiFetch(path, options = {}) {
  const base = getApiBase();
  const url = path.startsWith('http://') || path.startsWith('https://')
    ? path
    : `${base}${path.startsWith('/') ? path : `/${path}`}`;

  const headers = new Headers(options.headers || {});
  if (!headers.has('Content-Type') && options.body && !(options.body instanceof FormData)) {
    headers.set('Content-Type', 'application/json');
  }

  const token = getSessionToken();
  if (token && !headers.has('Authorization')) {
    headers.set('Authorization', `Bearer ${token}`);
  }

  const res = await fetch(url, {
    ...options,
    headers,
  });

  const text = await res.text();
  let data = null;
  if (text) {
    try {
      data = JSON.parse(text);
    } catch {
      data = { detail: text };
    }
  }

  if (!res.ok) {
    const message = data?.detail || data?.error || data?.message || `HTTP ${res.status}`;
    const err = new Error(message);
    err.status = res.status;
    err.data = data;
    throw err;
  }

  return data;
}

export function getWsUrl(path = '/ws') {
  const base = getApiBase();
  const wsBase = base.replace(/^https:\/\//i, 'wss://').replace(/^http:\/\//i, 'ws://');
  const normalizedPath = path.startsWith('/') ? path : `/${path}`;
  return `${wsBase}${normalizedPath}`;
}

export function loadSettings() {
  try {
    const raw = localStorage.getItem(KEYS.SETTINGS);
    if (!raw) return { ...DEFAULT_SETTINGS };
    return { ...DEFAULT_SETTINGS, ...JSON.parse(raw) };
  } catch {
    return { ...DEFAULT_SETTINGS };
  }
}

export function saveSettings(partial) {
  const next = { ...loadSettings(), ...(partial || {}) };
  try {
    localStorage.setItem(KEYS.SETTINGS, JSON.stringify(next));
  } catch {
    // ignore
  }
  return next;
}

export function getCredits() {
  try {
    const raw = localStorage.getItem(KEYS.CREDITS);
    const parsed = raw !== null ? Number(raw) : 12500;
    return Number.isFinite(parsed) ? parsed : 12500;
  } catch {
    return 12500;
  }
}

export function setCredits(n) {
  const val = Math.max(0, Math.floor(Number(n) || 0));
  try {
    localStorage.setItem(KEYS.CREDITS, String(val));
  } catch {
    // ignore
  }
  return val;
}

export function getOwnedWeapons() {
  try {
    const raw = localStorage.getItem(KEYS.OWNED_WEAPONS);
    if (!raw) return ['ak74m', 'pm_makarov'];
    const parsed = JSON.parse(raw);
    return Array.isArray(parsed) ? parsed : ['ak74m', 'pm_makarov'];
  } catch {
    return ['ak74m', 'pm_makarov'];
  }
}

export function setOwnedWeapons(arr) {
  const list = Array.isArray(arr) ? arr : [];
  try {
    localStorage.setItem(KEYS.OWNED_WEAPONS, JSON.stringify(list));
  } catch {
    // ignore
  }
  return list;
}

export function getEquippedBlueprint() {
  try {
    return localStorage.getItem(KEYS.EQUIPPED_BLUEPRINT) || 'ak74m';
  } catch {
    return 'ak74m';
  }
}

export function setEquippedBlueprint(id) {
  const val = id || 'ak74m';
  try {
    localStorage.setItem(KEYS.EQUIPPED_BLUEPRINT, val);
  } catch {
    // ignore
  }
  return val;
}

export function sendWinAction(action) {
  if (!['minimize', 'maximize', 'close'].includes(action)) return;
  if (window.electronAPI?.windowControl) {
    window.electronAPI.windowControl(action);
    return;
  }
  if (window.electronWindow?.control) {
    window.electronWindow.control(action);
    return;
  }
  if (window.chrome?.webview?.postMessage) {
    window.chrome.webview.postMessage(JSON.stringify({ command: `window_${action}` }));
  }
}

export function launchGameClient(payload) {
  if (window.electronAPI?.launchGame) {
    window.electronAPI.launchGame(payload);
    return true;
  }
  if (window.mockBridge?.send) {
    window.mockBridge.send({ command: 'launch_game', ...payload });
    return true;
  }
  return false;
}
