const FALLBACK_HUB_VERSION = '1.0.0';

const isTauri = typeof window !== 'undefined' && window.__TAURI__ && window.__TAURI__.core;

export const invoke = isTauri
  ? window.__TAURI__.core.invoke
  : async () => null;

export const listen =
  isTauri && window.__TAURI__.event ? window.__TAURI__.event.listen : async () => {};

export const state = {
  hubVersion: FALLBACK_HUB_VERSION,
  allApps: [],
  selectedCategory: 'all',
  selectedSort: 'default',
  filterFavoritesOnly: false,
  filterHideIncompatible: false,
  appConfig: null,
  hubUpdateInfo: null,
  hubUpdateInstalling: false,
  hubUpdateModalShown: false,
  currentViewMode:
    (typeof localStorage !== 'undefined' && localStorage.getItem('foidy_view_mode')) || 'grid',
  pendingThemePreset: 'monochrome',
  pendingThemeMode: 'dark',
  pendingHighContrast: false,
  pendingReduceMotion: false,
  pendingLanguage: 'ru',
  pendingGlobalHotkey: 'Ctrl+Alt+H',
  installingProgress: {},
  installingSpeed: {},
  cancellingApps: new Set(),
  stoppingApps: new Set(),
  batchUpdating: false,
  batchUpdateCancelled: false,
  batchCurrentAppId: null,
};

export function t(key, params) {
  return window.I18nManager ? window.I18nManager.t(key, params) : key;
}

export function formatNumber(value, options) {
  if (window.I18nManager && typeof window.I18nManager.formatNumber === 'function') {
    return window.I18nManager.formatNumber(value, options);
  }
  return value !== undefined && value !== null ? String(value) : '';
}

function formatBytes(bytes, options) {
  if (window.I18nManager && typeof window.I18nManager.formatBytes === 'function') {
    return window.I18nManager.formatBytes(bytes, options);
  }
  return bytes !== undefined && bytes !== null ? `${bytes} B` : '';
}

export function formatSpeed(bytesPerSec) {
  if (window.I18nManager && typeof window.I18nManager.formatSpeed === 'function') {
    return window.I18nManager.formatSpeed(bytesPerSec);
  }
  return typeof bytesPerSec === 'string' ? bytesPerSec : '';
}

function getHubVersion() {
  return state.hubVersion || FALLBACK_HUB_VERSION;
}

export function setHubVersion(version) {
  if (typeof version === 'string' && version.trim()) {
    state.hubVersion = version.trim().replace(/^v/i, '');
  }
  syncHubVersionUI();
}

export function syncHubVersionUI() {
  if (typeof document === 'undefined') return;
  const version = getHubVersion();
  const titlebarTag = document.getElementById('titlebar-version');
  if (titlebarTag) {
    titlebarTag.textContent = `v${version}`;
  }
  const aboutVer = document.getElementById('about-version');
  if (aboutVer) {
    aboutVer.textContent = t('about.version', { version });
  }
}

const CANCEL_ERROR_CODES = new Set([
  'download_cancelled',
  'install_cancelled',
  'install_cancelled_uac',
  'launch_cancelled_uac',
  'stop_cancelled_uac',
  'hub_installer_cancelled',
]);

const FILE_ACCESS_ERROR_CODES = new Set([
  'file_create_failed',
  'file_write_failed',
  'file_replace_failed',
  'file_move_failed',
  'exe_corrupted_or_blocked',
]);

export function parseBackendError(err) {
  if (!err) return null;
  if (typeof err === 'object' && typeof err.code === 'string') {
    return {
      code: err.code,
      params: err.params && typeof err.params === 'object' ? err.params : {},
      message: typeof err.message === 'string' ? err.message : '',
    };
  }
  if (typeof err === 'string') {
    const trimmed = err.trim();
    if (trimmed.startsWith('{') && trimmed.endsWith('}')) {
      try {
        const parsed = JSON.parse(trimmed);
        if (parsed && typeof parsed.code === 'string') {
          return {
            code: parsed.code,
            params: parsed.params && typeof parsed.params === 'object' ? parsed.params : {},
            message: typeof parsed.message === 'string' ? parsed.message : '',
          };
        }
      } catch (_) {}
    }
  }
  return null;
}

export function formatBackendError(err) {
  const structured = parseBackendError(err);
  if (structured) {
    const key = `errors.${structured.code}`;
    const params = { ...structured.params };
    if (structured.code === 'download_incomplete') {
      if (params.downloaded !== undefined && Number.isFinite(Number(params.downloaded))) {
        params.downloaded = formatBytes(Number(params.downloaded));
      }
      if (params.total !== undefined && Number.isFinite(Number(params.total))) {
        params.total = formatBytes(Number(params.total));
      }
    }
    const translated = t(key, params);
    if (translated && translated !== key) {
      return translated;
    }
    if (structured.message) {
      return structured.message;
    }
    return structured.code;
  }
  if (err instanceof Error && err.message) {
    return err.message;
  }
  return err !== undefined && err !== null ? String(err) : '';
}

export function isCancelledError(err) {
  const structured = parseBackendError(err);
  if (structured) {
    return CANCEL_ERROR_CODES.has(structured.code);
  }
  const errStr = String(err || '');
  return (
    errStr.includes('отменена') ||
    errStr.includes('отменено') ||
    errStr.includes('отменён') ||
    errStr.toLowerCase().includes('cancel')
  );
}

export function isAccessDeniedError(err) {
  const structured = parseBackendError(err);
  if (structured) {
    if (structured.code === 'exe_corrupted_or_blocked') return true;
    const details = String(structured.params?.details || structured.message || '');
    if (
      FILE_ACCESS_ERROR_CODES.has(structured.code) &&
      (details.includes('отказано в доступе') ||
        details.includes('Access is denied') ||
        details.includes('PermissionDenied') ||
        details.includes('os error 5'))
    ) {
      return true;
    }
    return false;
  }
  const errStr = String(err || '');
  return (
    errStr.includes('отказано в доступе') ||
    errStr.includes('Access is denied') ||
    errStr.includes('PermissionDenied')
  );
}

export function escapeHtml(value) {
  if (value === null || value === undefined) return '';
  return String(value)
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;')
    .replace(/'/g, '&#39;');
}

export function getCurrentLanguage() {
  return (window.I18nManager && window.I18nManager.getLanguage()) || state.pendingLanguage || 'ru';
}

export function getAppCategory(app) {
  if (!app) return t('card.no_category');
  const lang = getCurrentLanguage();
  if (lang === 'en') {
    if (app.category_en) return app.category_en;
    const catMap = {
      'Инструменты': 'Tools',
      'Система': 'System',
      'Автоматизация': 'Automation',
      'Аудио': 'Audio',
      'Тестирование': 'Testing',
      'Установленные': 'Installed',
      'Разное': 'Other',
    };
    if (app.category && catMap[app.category]) return catMap[app.category];
    return app.category || t('card.no_category');
  }
  return app.category_ru || app.category || t('card.no_category');
}

export function getAppDescription(app) {
  if (!app) return t('card.no_description');
  const lang = getCurrentLanguage();
  if (lang === 'en') {
    return app.description_en || app.description || t('card.no_description');
  }
  return app.description_ru || app.description || t('card.no_description');
}

export function getAppIconSrc(app) {
  if (!app) return 'assets/foidyhub.ico';
  if (app.local_icon_path) {
    const convertFileSrc =
      (typeof window !== 'undefined' &&
        (window.__TAURI__?.core?.convertFileSrc ||
          window.__TAURI_INTERNALS__?.convertFileSrc)) ||
      null;
    if (convertFileSrc) {
      const assetUrl = convertFileSrc(app.local_icon_path);
      const ver = app.installed_version || app.version;
      if (ver) {
        const sep = assetUrl.includes('?') ? '&' : '?';
        return `${assetUrl}${sep}v=${encodeURIComponent(ver)}`;
      }
      return assetUrl;
    }
    return `file://${app.local_icon_path}`;
  }
  return app.icon_url || 'assets/foidyhub.ico';
}

export function getUpdatableApps() {
  return state.allApps.filter(
    (a) =>
      a.is_installed &&
      a.has_update &&
      !a.is_corrupted &&
      a.hub_compatible &&
      !a.is_running
  );
}
