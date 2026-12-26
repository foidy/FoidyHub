import {
  escapeHtml,
  formatBackendError,
  getAppCategory,
  getAppIconSrc,
  getCurrentLanguage,
  getUpdatableApps,
  invoke,
  state,
  t,
} from './state.js';
import { prepareSearchQuery, scoreAppMatch, scoreTextMatch } from './search.js';
import { showToast } from './toast.js';
import { showCustomConfirm } from './modals.js';
import { hasActiveFilters, resetAllFilters, setViewMode } from './filters.js';
import {
  applyHighContrast,
  applyLanguage,
  applyReduceMotion,
  applyThemeMode,
  applyThemePreset,
  openSettingsModal,
  updateAutostartBadge,
} from './settings.js';
import {
  checkHubUpdates,
  fetchAppsCatalog,
  launchTargetApp,
  renderCards,
  startInstall,
  stopTargetApp,
  syncTrayMenu,
  updateAllApps,
} from './catalog.js';

const RECENT_STORAGE_KEY = 'foidy_palette_recent';
const MAX_RECENT_ITEMS = 4;

const REFRESH_SVG =
  '<svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M3 12a9 9 0 0 1 9-9 9.75 9.75 0 0 1 6.74 2.74L21 8"/><path d="M21 3v5h-5"/><path d="M21 12a9 9 0 0 1-9 9 9.75 9.75 0 0 1-6.74-2.74L3 16"/><path d="M8 16H3v5"/></svg>';

let activeIndex = 0;
let renderedItems = [];
let scopedAppId = null;

export function isCommandPaletteOpen() {
  const modal = document.getElementById('modal-command-palette');
  return Boolean(
    modal &&
      !modal.classList.contains('hidden') &&
      !modal.classList.contains('overlay-closing')
  );
}

export function handleCommandPaletteEscape() {
  if (!isCommandPaletteOpen()) return false;
  if (scopedAppId) {
    scopedAppId = null;
    activeIndex = 0;
    const input = document.getElementById('command-palette-input');
    if (input) input.value = '';
    renderPaletteResults('');
    return true;
  }
  closeCommandPalette();
  return true;
}

function loadRecentIds() {
  try {
    if (typeof localStorage === 'undefined') return [];
    const raw = localStorage.getItem(RECENT_STORAGE_KEY);
    const parsed = raw ? JSON.parse(raw) : [];
    return Array.isArray(parsed) ? parsed.filter((x) => typeof x === 'string') : [];
  } catch (_) {
    return [];
  }
}

function recordRecentId(itemId) {
  if (!itemId) return;
  try {
    if (typeof localStorage === 'undefined') return;
    const prev = loadRecentIds().filter((id) => id !== itemId);
    prev.unshift(itemId);
    localStorage.setItem(RECENT_STORAGE_KEY, JSON.stringify(prev.slice(0, MAX_RECENT_ITEMS)));
  } catch (_) {}
}

function clearRecentIds() {
  try {
    if (typeof localStorage !== 'undefined') {
      localStorage.removeItem(RECENT_STORAGE_KEY);
    }
  } catch (_) {}
}

function parseQueryMode(raw) {
  const trimmed = (raw || '').trimStart();
  if (trimmed.startsWith('>')) {
    return { mode: 'commands', query: trimmed.slice(1).trim() };
  }
  if (trimmed.startsWith('@')) {
    return { mode: 'apps', query: trimmed.slice(1).trim() };
  }
  if (trimmed.startsWith(':')) {
    return { mode: 'settings', query: trimmed.slice(1).trim() };
  }
  return { mode: 'all', query: trimmed.trim() };
}

function buildQuickCommands() {
  const updatable = getUpdatableApps();
  const nextLang = getCurrentLanguage() === 'ru' ? 'en' : 'ru';
  const cmds = [];

  if (updatable.length > 0 && !state.batchUpdating) {
    cmds.push({
      id: 'cmd-update-all',
      category: 'command',
      priority: 100,
      title: t('palette.cmd_update_all', { count: updatable.length }),
      subtitle: updatable.map((a) => a.name).slice(0, 3).join(', '),
      keywords: ['обновить всё', 'update all', 'обновления', 'updates'],
      badge: t('card.action_update'),
      badgeVariant: 'primary',
      iconSvg: REFRESH_SVG,
      run: () => updateAllApps(),
    });
  }

  cmds.push(
    {
      id: 'cmd-refresh',
      category: 'command',
      priority: 80,
      title: t('palette.cmd_refresh'),
      subtitle: t('palette.cmd_refresh_desc'),
      keywords: ['обновить каталог', 'refresh', 'sync', 'reload', 'f5'],
      hotkey: 'F5',
      iconSvg: REFRESH_SVG,
      run: async () => {
        await fetchAppsCatalog();
        showToast(t('toasts.catalog_refreshed'));
      },
    },
    {
      id: 'cmd-settings',
      category: 'setting',
      priority: 75,
      title: t('palette.cmd_settings'),
      subtitle: t('palette.cmd_settings_desc'),
      keywords: ['настройки', 'settings', 'preferences', 'параметры', 'хоткей', 'hotkey'],
      iconSvg:
        '<svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="3"/><path d="M19.4 15a1.65 1.65 0 0 0 .33 1.82l.06.06a2 2 0 1 1-2.83 2.83l-.06-.06a1.65 1.65 0 0 0-1.82-.33 1.65 1.65 0 0 0-1 1.51V21a2 2 0 0 1-4 0v-.09A1.65 1.65 0 0 0 9 19.4a1.65 1.65 0 0 0-1.82.33l-.06.06a2 2 0 1 1-2.83-2.83l.06-.06a1.65 1.65 0 0 0 .33-1.82 1.65 1.65 0 0 0-1.51-1H3a2 2 0 0 1 0-4h.09A1.65 1.65 0 0 0 4.6 9a1.65 1.65 0 0 0-.33-1.82l-.06-.06a2 2 0 1 1 2.83-2.83l.06.06a1.65 1.65 0 0 0 1.82.33H9a1.65 1.65 0 0 0 1-1.51V3a2 2 0 0 1 4 0v.09a1.65 1.65 0 0 0 1 1.51 1.65 1.65 0 0 0 1.82-.33l.06-.06a2 2 0 1 1 2.83 2.83l-.06.06a1.65 1.65 0 0 0-.33 1.82V9c.26.604.852.997 1.51 1H21a2 2 0 0 1 0 4h-.09a1.65 1.65 0 0 0-1.51 1z"/></svg>',
      run: () => openSettingsModal(),
    },
    {
      id: 'cmd-check-hub-update',
      category: 'command',
      priority: 70,
      title: t('palette.cmd_check_hub_update'),
      subtitle: t('palette.cmd_check_hub_update_desc'),
      keywords: ['проверить обновления', 'check updates', 'hub update', 'версия'],
      iconSvg:
        '<svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4"/><polyline points="7 10 12 15 17 10"/><line x1="12" y1="15" x2="12" y2="3"/></svg>',
      run: async () => {
        showToast(t('toasts.checking_updates'));
        await checkHubUpdates(true);
      },
    },
    {
      id: 'cmd-open-folder',
      category: 'command',
      priority: 65,
      title: t('palette.cmd_open_folder'),
      subtitle: t('palette.cmd_open_folder_desc'),
      keywords: ['папка', 'folder', 'directory', 'apps', 'explorer'],
      iconSvg:
        '<svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M22 19a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h5l2 3h9a2 2 0 0 1 2 2z"/></svg>',
      run: () => invoke('open_apps_directory'),
    },
    {
      id: 'cmd-view-grid',
      category: 'setting',
      priority: 60,
      title: t('toolbar.view_grid'),
      subtitle: t('palette.cmd_view_desc'),
      keywords: ['плитка', 'grid', 'вид', 'cards'],
      hotkey: 'Alt + 1',
      iconSvg:
        '<svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="3" width="7" height="7" rx="1.5"/><rect x="14" y="3" width="7" height="7" rx="1.5"/><rect x="3" y="14" width="7" height="7" rx="1.5"/><rect x="14" y="14" width="7" height="7" rx="1.5"/></svg>',
      run: () => setViewMode('grid'),
    },
    {
      id: 'cmd-view-list',
      category: 'setting',
      priority: 59,
      title: t('toolbar.view_list'),
      subtitle: t('palette.cmd_view_desc'),
      keywords: ['список', 'list', 'компактный', 'compact'],
      hotkey: 'Alt + 2',
      iconSvg:
        '<svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><line x1="8" y1="6" x2="21" y2="6"/><line x1="8" y1="12" x2="21" y2="12"/><line x1="8" y1="18" x2="21" y2="18"/><circle cx="4" cy="6" r="1.5" fill="currentColor"/><circle cx="4" cy="12" r="1.5" fill="currentColor"/><circle cx="4" cy="18" r="1.5" fill="currentColor"/></svg>',
      run: () => setViewMode('list'),
    },
    {
      id: 'cmd-toggle-lang',
      category: 'setting',
      priority: 55,
      title: t('palette.cmd_switch_lang', { lang: nextLang === 'en' ? 'English' : 'Русский' }),
      subtitle: t('settings.language_label'),
      keywords: ['язык', 'language', 'english', 'русский', 'ru', 'en'],
      iconSvg:
        '<svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="10"/><line x1="2" y1="12" x2="22" y2="12"/><path d="M12 2a15.3 15.3 0 0 1 4 10 15.3 15.3 0 0 1-4 10 15.3 15.3 0 0 1-4-10 15.3 15.3 0 0 1 4-10z"/></svg>',
      run: () => applyLanguage(nextLang),
    },
    {
      id: 'cmd-theme-monochrome',
      category: 'setting',
      priority: 50,
      title: `${t('settings.theme_label')}: ${t('settings.theme_monochrome')}`,
      subtitle: t('settings.theme_subtext'),
      keywords: ['тема', 'theme', 'монохром', 'monochrome'],
      iconSvg:
        '<svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="9"/><path d="M12 3v18"/></svg>',
      run: () => applyThemePreset('monochrome'),
    },
    {
      id: 'cmd-theme-purple',
      category: 'setting',
      priority: 49,
      title: `${t('settings.theme_label')}: ${t('settings.theme_purple')}`,
      subtitle: t('settings.theme_subtext'),
      keywords: ['тема', 'theme', 'фиолетовая', 'purple', 'foidy'],
      iconSvg:
        '<svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="9"/><path d="M12 3v18"/></svg>',
      run: () => applyThemePreset('purple'),
    },
    {
      id: 'cmd-theme-oled',
      category: 'setting',
      priority: 48,
      title: `${t('settings.theme_label')}: ${t('settings.theme_oled')}`,
      subtitle: t('settings.theme_subtext'),
      keywords: ['тема', 'theme', 'oled', 'контрастная', 'midnight', 'черная'],
      iconSvg:
        '<svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="9"/><path d="M12 3v18"/></svg>',
      run: () => applyThemePreset('oled'),
    },
    {
      id: 'cmd-mode-dark',
      category: 'setting',
      priority: 45,
      title: `${t('settings.mode_label')}: ${t('settings.mode_dark')}`,
      subtitle: t('settings.mode_dark_tooltip'),
      keywords: ['темная', 'dark', 'режим', 'mode'],
      iconSvg:
        '<svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M21 12.79A9 9 0 1 1 11.21 3 7 7 0 0 0 21 12.79z"/></svg>',
      run: () => applyThemeMode('dark'),
    },
    {
      id: 'cmd-mode-light',
      category: 'setting',
      priority: 44,
      title: `${t('settings.mode_label')}: ${t('settings.mode_light')}`,
      subtitle: t('settings.mode_light_tooltip'),
      keywords: ['светлая', 'light', 'режим', 'mode'],
      iconSvg:
        '<svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="4"/><path d="M12 2v2M12 20v2M4.93 4.93l1.41 1.41M17.66 17.66l1.41 1.41M2 12h2M20 12h2M6.34 17.66l-1.41 1.41M19.07 4.93l-1.41 1.41"/></svg>',
      run: () => applyThemeMode('light'),
    },
    {
      id: 'cmd-toggle-high-contrast',
      category: 'setting',
      priority: 43,
      title: state.pendingHighContrast
        ? t('palette.cmd_high_contrast_off')
        : t('palette.cmd_high_contrast_on'),
      subtitle: t('settings.high_contrast_subtext'),
      keywords: ['высокий контраст', 'контраст', 'high contrast', 'contrast', 'a11y', 'доступность'],
      iconSvg:
        '<svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="9"/><path d="M12 3a9 9 0 0 1 0 18z" fill="currentColor"/></svg>',
      run: () => applyHighContrast(!state.pendingHighContrast),
    },
    {
      id: 'cmd-toggle-reduce-motion',
      category: 'setting',
      priority: 42,
      title: state.pendingReduceMotion
        ? t('palette.cmd_reduce_motion_off')
        : t('palette.cmd_reduce_motion_on'),
      subtitle: t('settings.reduce_motion_subtext'),
      keywords: ['уменьшить анимации', 'анимации', 'reduce motion', 'motion', 'animations', 'cpu', 'цп', 'a11y'],
      iconSvg:
        '<svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="9"/><line x1="8" y1="12" x2="16" y2="12"/></svg>',
      run: () => applyReduceMotion(!state.pendingReduceMotion),
    }
  );

  if (hasActiveFilters()) {
    cmds.push({
      id: 'cmd-reset-filters',
      category: 'command',
      priority: 72,
      title: t('filters.reset_tooltip'),
      subtitle: t('filters.title'),
      keywords: ['сбросить фильтры', 'reset filters', 'clear'],
      iconSvg: REFRESH_SVG,
      run: () => resetAllFilters(),
    });
  }

  return cmds;
}

function buildAppItems(query) {
  const prepared = query ? prepareSearchQuery(query) : null;
  const results = [];
  for (const app of state.allApps) {
    const score = prepared
      ? scoreAppMatch(prepared, app)
      : (app.is_installed ? 60 : 30) + (app.is_favorite ? 20 : 0) + (app.is_running ? 15 : 0);
    if (score <= 0) continue;

    let actionLabel = t('card.action_install');
    let badgeVariant = '';
    let run = () => startInstall(app.id);

    if (!app.hub_compatible) {
      actionLabel = t('card.action_incompatible');
      badgeVariant = 'muted';
      run = () => showToast(t('card.tooltip_incompatible'), true);
    } else if (app.is_running) {
      actionLabel = t('card.action_stop');
      badgeVariant = 'danger';
      run = () => stopTargetApp(app.id);
    } else if (app.is_corrupted) {
      actionLabel = t('card.action_repair');
      badgeVariant = 'warning';
      run = () => startInstall(app.id);
    } else if (app.is_installed && app.has_update) {
      actionLabel = t('card.action_update');
      badgeVariant = 'primary';
      run = () => startInstall(app.id);
    } else if (app.is_installed) {
      actionLabel = t('card.action_run');
      badgeVariant = 'primary';
      run = () => launchTargetApp(app);
    }

    const version = (app.installed_version || app.version || '').replace(/^v/, '');
    results.push({
      id: `app:${app.id}`,
      appId: app.id,
      score,
      title: app.name,
      subtitle: `${getAppCategory(app)} • v${version}`,
      iconUrl: getAppIconSrc(app),
      badge: actionLabel,
      badgeVariant,
      run,
    });
  }

  results.sort((a, b) => b.score - a.score || a.title.localeCompare(b.title));
  return results;
}

function buildAppScopedActions(app, query) {
  const actions = [];
  const addAction = (item) => {
    const score = query
      ? scoreTextMatch(query, [item.title, item.subtitle, ...(item.keywords || [])])
      : 100 - actions.length;
    if (score > 0) actions.push({ ...item, score });
  };

  if (app.hub_compatible) {
    if (app.is_running) {
      addAction({
        id: `scoped:${app.id}:stop`,
        title: t('context_menu.stop'),
        subtitle: app.name,
        keywords: ['stop', 'остановить', 'kill'],
        badge: t('card.action_stop'),
        badgeVariant: 'danger',
        iconSvg:
          '<svg width="14" height="14" viewBox="0 0 24 24" fill="currentColor"><rect x="5" y="5" width="14" height="14" rx="2.5"/></svg>',
        run: () => stopTargetApp(app.id),
      });
    } else if (app.is_corrupted) {
      addAction({
        id: `scoped:${app.id}:repair`,
        title: t('context_menu.repair'),
        subtitle: app.name,
        keywords: ['repair', 'восстановить'],
        badge: t('card.action_repair'),
        badgeVariant: 'warning',
        iconSvg:
          '<svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M14.7 6.3a1 1 0 0 0 0 1.4l1.6 1.6a1 1 0 0 0 1.4 0l3.77-3.77a6 6 0 0 1-7.94 7.94l-6.91 6.91a2.12 2.12 0 0 1-3-3l6.91-6.91a6 6 0 0 1 7.94-7.94l-3.76 3.76z"/></svg>',
        run: () => startInstall(app.id),
      });
    } else if (app.is_installed) {
      if (app.has_update) {
        addAction({
          id: `scoped:${app.id}:update`,
          title: t('context_menu.update'),
          subtitle: `v${(app.installed_version || '').replace(/^v/, '')} → v${(app.version || '').replace(/^v/, '')}`,
          keywords: ['update', 'обновить'],
          badge: t('card.action_update'),
          badgeVariant: 'primary',
          iconSvg: REFRESH_SVG,
          run: () => startInstall(app.id),
        });
      }
      addAction({
        id: `scoped:${app.id}:run`,
        title: t('context_menu.run'),
        subtitle: app.name,
        keywords: ['run', 'launch', 'запустить'],
        badge: t('card.action_run'),
        badgeVariant: 'primary',
        iconSvg:
          '<svg width="14" height="14" viewBox="0 0 24 24" fill="currentColor"><polygon points="5 3 19 12 5 21 5 3"/></svg>',
        run: () => launchTargetApp(app),
      });
    } else {
      addAction({
        id: `scoped:${app.id}:install`,
        title: t('context_menu.install'),
        subtitle: app.name,
        keywords: ['install', 'установить'],
        badge: t('card.action_install'),
        badgeVariant: 'primary',
        iconSvg:
          '<svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4"/><path d="M7 10l5 5 5-5"/><path d="M12 15V3"/></svg>',
        run: () => startInstall(app.id),
      });
    }
  }

  if (app.is_installed) {
    addAction({
      id: `scoped:${app.id}:folder`,
      title: t('context_menu.open_folder'),
      subtitle: app.name,
      keywords: ['folder', 'папка', 'explorer'],
      iconSvg:
        '<svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M22 19a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h5l2 3h9a2 2 0 0 1 2 2z"/></svg>',
      run: () => invoke('open_app_folder', { appId: app.id }),
    });

    addAction({
      id: `scoped:${app.id}:autostart`,
      title: app.is_autostart
        ? t('context_menu.autostart_disable')
        : t('context_menu.autostart_enable'),
      subtitle: app.name,
      keywords: ['autostart', 'автозапуск'],
      iconSvg:
        '<svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><polygon points="13 2 3 14 12 14 11 22 21 10 12 10 13 2"/></svg>',
      run: async () => {
        try {
          const enabled = await invoke('toggle_app_autostart', { appId: app.id });
          app.is_autostart = enabled;
          if (state.appConfig) {
            if (!Array.isArray(state.appConfig.autostart_apps)) state.appConfig.autostart_apps = [];
            if (enabled) {
              if (!state.appConfig.autostart_apps.includes(app.id)) {
                state.appConfig.autostart_apps.push(app.id);
              }
            } else {
              state.appConfig.autostart_apps = state.appConfig.autostart_apps.filter(
                (x) => x !== app.id
              );
            }
          }
          updateAutostartBadge();
          renderCards();
          showToast(
            enabled
              ? t('toasts.autostart_on', { name: app.name })
              : t('toasts.autostart_off', { name: app.name })
          );
        } catch (err) {
          showToast(t('toasts.autostart_error', { err: formatBackendError(err) }), true);
        }
      },
    });
  }

  addAction({
    id: `scoped:${app.id}:favorite`,
    title: app.is_favorite ? t('context_menu.favorite_remove') : t('context_menu.favorite_add'),
    subtitle: app.name,
    keywords: ['favorite', 'избранное', 'star'],
    iconSvg: `<svg width="14" height="14" viewBox="0 0 24 24" fill="${app.is_favorite ? 'currentColor' : 'none'}" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><polygon points="12 2 15.09 8.26 22 9.27 17 14.14 18.18 21.02 12 17.77 5.82 21.02 7 14.14 2 9.27 8.91 8.26 12 2"/></svg>`,
    run: async () => {
      try {
        const isFav = await invoke('toggle_favorite', { appId: app.id });
        app.is_favorite = isFav;
        if (state.appConfig) {
          if (!Array.isArray(state.appConfig.favorites)) state.appConfig.favorites = [];
          if (isFav) {
            if (!state.appConfig.favorites.includes(app.id)) state.appConfig.favorites.push(app.id);
          } else {
            state.appConfig.favorites = state.appConfig.favorites.filter((x) => x !== app.id);
          }
        }
        syncTrayMenu();
        renderCards();
        showToast(
          isFav
            ? t('toasts.fav_added', { name: app.name })
            : t('toasts.fav_removed', { name: app.name })
        );
      } catch (err) {
        showToast(t('toasts.fav_error', { err: formatBackendError(err) }), true);
      }
    },
  });

  if (app.url) {
    addAction({
      id: `scoped:${app.id}:url`,
      title: t('context_menu.open_url'),
      subtitle: app.url,
      keywords: ['site', 'сайт', 'web', 'url'],
      iconSvg:
        '<svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M15 3h6v6"/><path d="M10 14 21 3"/><path d="M18 13v6a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h6"/></svg>',
      run: () => invoke('open_external_url', { url: app.url }),
    });
  }

  if (app.license_url) {
    addAction({
      id: `scoped:${app.id}:license`,
      title: t('context_menu.open_license'),
      subtitle: app.name,
      keywords: ['license', 'лицензия', 'agpl', 'legal'],
      iconSvg:
        '<svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M14 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8z"/><polyline points="14 2 14 8 20 8"/><line x1="16" y1="13" x2="8" y2="13"/><line x1="16" y1="17" x2="8" y2="17"/></svg>',
      run: () => invoke('open_external_url', { url: app.license_url }),
    });
  }

  if (app.notice_url) {
    addAction({
      id: `scoped:${app.id}:notice`,
      title: t('context_menu.open_notice'),
      subtitle: app.name,
      keywords: ['notice', 'уведомления', 'copyright', 'legal'],
      iconSvg:
        '<svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="10"/><line x1="12" y1="16" x2="12" y2="12"/><line x1="12" y1="8" x2="12.01" y2="8"/></svg>',
      run: () => invoke('open_external_url', { url: app.notice_url }),
    });
  }

  if (app.is_installed && !app.is_running) {
    addAction({
      id: `scoped:${app.id}:uninstall`,
      title: t('context_menu.uninstall'),
      subtitle: app.name,
      keywords: ['uninstall', 'delete', 'удалить'],
      badgeVariant: 'danger',
      iconSvg:
        '<svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M3 6h18"/><path d="M19 6v14a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2V6"/><path d="M8 6V4a2 2 0 0 1 2-2h4a2 2 0 0 1 2 2v2"/></svg>',
      run: async () => {
        const confirmed = await showCustomConfirm({
          title: t('confirm.uninstall_title'),
          message: `${t('confirm.uninstall_message')} (${app.name})`,
          submessage: t('confirm.uninstall_submessage'),
          okText: t('confirm.uninstall_ok'),
          cancelText: t('confirm.cancel'),
        });
        if (!confirmed) return;
        try {
          await invoke('uninstall_app', { appId: app.id });
          showToast(t('toasts.app_uninstalled', { name: app.name }));
          fetchAppsCatalog();
        } catch (err) {
          showToast(t('toasts.uninstall_error', { err: formatBackendError(err) }), true);
        }
      },
    });
  }

  return actions;
}

function updateScopeUI(mode) {
  const scopeEl = document.getElementById('command-palette-scope');
  const inputEl = document.getElementById('command-palette-input');
  if (!scopeEl) return;

  if (scopedAppId) {
    const app = state.allApps.find((a) => a.id === scopedAppId);
    scopeEl.textContent = app ? `${app.name} ›` : '';
    scopeEl.classList.toggle('hidden', !app);
    if (inputEl && app) {
      inputEl.placeholder = t('palette.app_actions_placeholder', { name: app.name });
    }
    return;
  }

  if (mode === 'commands') {
    scopeEl.textContent = `${t('palette.mode_commands')} ›`;
    scopeEl.classList.remove('hidden');
  } else if (mode === 'apps') {
    scopeEl.textContent = `${t('palette.mode_apps')} ›`;
    scopeEl.classList.remove('hidden');
  } else if (mode === 'settings') {
    scopeEl.textContent = `${t('palette.mode_settings')} ›`;
    scopeEl.classList.remove('hidden');
  } else {
    scopeEl.textContent = '';
    scopeEl.classList.add('hidden');
  }

  if (inputEl) {
    inputEl.placeholder = t('palette.placeholder');
  }
}

function renderPaletteResults(rawInput) {
  const listEl = document.getElementById('command-palette-list');
  if (!listEl) return;

  if (scopedAppId) {
    const targetApp = state.allApps.find((a) => a.id === scopedAppId);
    if (!targetApp) {
      scopedAppId = null;
    } else {
      updateScopeUI('scoped');
      const query = (rawInput || '').trim();
      renderedItems = buildAppScopedActions(targetApp, query);
      if (activeIndex >= renderedItems.length) activeIndex = 0;
      paintSections(listEl, [{ label: targetApp.name, items: renderedItems }]);
      return;
    }
  }

  const { mode, query } = parseQueryMode(rawInput);
  updateScopeUI(mode);

  const allAppsItems = mode === 'all' || mode === 'apps' ? buildAppItems(query) : [];
  const rawQuick = buildQuickCommands().filter((c) => {
    if (mode === 'commands') return c.category === 'command';
    if (mode === 'settings') return c.category === 'setting';
    return mode === 'all';
  });

  const preparedCmdQuery = query ? prepareSearchQuery(query) : null;
  const cmdEntries = [];
  for (const cmd of rawQuick) {
    const score = preparedCmdQuery
      ? scoreTextMatch(preparedCmdQuery, [cmd.title, cmd.subtitle, ...(cmd.keywords || [])])
      : cmd.priority;
    if (score > 0) cmdEntries.push({ ...cmd, score });
  }
  cmdEntries.sort((a, b) => b.score - a.score);

  const sections = [];
  const recentIds = mode === 'all' && !query ? loadRecentIds() : [];
  const usedIds = new Set();

  if (recentIds.length > 0) {
    const lookup = new Map();
    for (const item of [...allAppsItems, ...cmdEntries]) {
      lookup.set(item.id, item);
    }
    const recentItems = [];
    for (const rid of recentIds) {
      const found = lookup.get(rid);
      if (found) {
        recentItems.push(found);
        usedIds.add(rid);
      }
    }
    if (recentItems.length > 0) {
      sections.push({
        label: t('palette.group_recent'),
        isRecent: true,
        items: recentItems,
      });
    }
  }

  const limitedApps = allAppsItems
    .filter((i) => !usedIds.has(i.id))
    .slice(0, query || mode === 'apps' ? 12 : 6);
  if (limitedApps.length > 0) {
    sections.push({ label: t('palette.group_apps'), items: limitedApps });
  }

  const limitedCmds = cmdEntries
    .filter((i) => !usedIds.has(i.id))
    .slice(0, query || mode !== 'all' ? 10 : 7);
  if (limitedCmds.length > 0) {
    sections.push({
      label: mode === 'settings' ? t('palette.mode_settings') : t('palette.group_commands'),
      items: limitedCmds,
    });
  }

  renderedItems = sections.flatMap((s) => s.items);
  if (activeIndex >= renderedItems.length) {
    activeIndex = 0;
  }

  paintSections(listEl, sections);
}

function paintSections(listEl, sections) {
  if (renderedItems.length === 0) {
    listEl.innerHTML = `
      <div class="palette-empty">
        <span>${escapeHtml(t('palette.empty'))}</span>
      </div>
    `;
    return;
  }

  let html = '';
  let idx = 0;

  for (const section of sections) {
    if (!section.items.length) continue;
    if (section.isRecent) {
      html += `
        <div class="palette-group-header">
          <span class="palette-group-label">${escapeHtml(section.label)}</span>
          <button type="button" class="palette-clear-recent-btn" id="btn-palette-clear-recent">${escapeHtml(t('palette.clear_recent'))}</button>
        </div>
      `;
    } else {
      html += `<div class="palette-group-label">${escapeHtml(section.label)}</div>`;
    }

    for (const item of section.items) {
      const rowIdx = idx++;
      const isActive = rowIdx === activeIndex;
      const iconHTML = item.iconUrl
        ? `<img src="${escapeHtml(item.iconUrl)}" class="palette-item-img" alt="">`
        : `<div class="palette-item-svg">${item.iconSvg || ''}</div>`;
      const rightHTML = item.hotkey
        ? `<kbd class="palette-kbd">${escapeHtml(item.hotkey)}</kbd>`
        : item.badge
          ? `<span class="palette-action-pill ${escapeHtml(item.badgeVariant || '')}">${escapeHtml(item.badge)}</span>`
          : '';

      html += `
        <button type="button" class="palette-item ${isActive ? 'active' : ''}" data-index="${rowIdx}">
          <div class="palette-item-left">
            ${iconHTML}
            <div class="palette-item-text">
              <span class="palette-item-title">${escapeHtml(item.title)}</span>
              <span class="palette-item-sub">${escapeHtml(item.subtitle || '')}</span>
            </div>
          </div>
          <div class="palette-item-right">
            ${rightHTML}
          </div>
        </button>
      `;
    }
  }

  listEl.innerHTML = html;

  document.getElementById('btn-palette-clear-recent')?.addEventListener('click', (e) => {
    e.stopPropagation();
    clearRecentIds();
    activeIndex = 0;
    const input = document.getElementById('command-palette-input');
    renderPaletteResults(input ? input.value : '');
    input?.focus();
  });

  listEl.querySelectorAll('.palette-item-img').forEach((img) => {
    img.addEventListener(
      'error',
      () => {
        if (!img.src.endsWith('assets/foidyhub.ico')) {
          img.src = 'assets/foidyhub.ico';
        }
      },
      { once: true }
    );
  });

  listEl.querySelectorAll('.palette-item').forEach((row) => {
    row.addEventListener('mouseenter', () => {
      const i = Number(row.dataset.index);
      if (!Number.isNaN(i) && i !== activeIndex) {
        activeIndex = i;
        syncActiveHighlight();
      }
    });
    row.addEventListener('click', () => {
      const i = Number(row.dataset.index);
      executeItemAt(i);
    });
  });
}

function syncActiveHighlight() {
  const listEl = document.getElementById('command-palette-list');
  if (!listEl) return;
  const rows = listEl.querySelectorAll('.palette-item');
  rows.forEach((row, i) => {
    const isAct = i === activeIndex;
    row.classList.toggle('active', isAct);
    if (isAct) row.scrollIntoView({ block: 'nearest' });
  });
}

function executeItemAt(index) {
  const item = renderedItems[index];
  if (!item) return;
  if (!item.id.startsWith('scoped:')) {
    recordRecentId(item.id);
  }
  closeCommandPalette();
  Promise.resolve(item.run()).catch((err) => {
    console.error('[CommandPalette] Action error:', err);
  });
}

export function openCommandPalette() {
  const modal = document.getElementById('modal-command-palette');
  const input = document.getElementById('command-palette-input');
  if (!modal) return;

  activeIndex = 0;
  scopedAppId = null;
  modal.classList.remove('overlay-closing');
  modal.classList.remove('hidden');
  if (input) {
    input.value = '';
    renderPaletteResults('');
    requestAnimationFrame(() => input.focus());
  } else {
    renderPaletteResults('');
  }
}

export function closeCommandPalette() {
  const modal = document.getElementById('modal-command-palette');
  scopedAppId = null;
  if (
    !modal ||
    modal.classList.contains('hidden') ||
    modal.classList.contains('overlay-closing')
  ) {
    return;
  }
  if (typeof window !== 'undefined' && window.ThemeManager?.isReducedMotion?.()) {
    modal.classList.add('hidden');
    modal.classList.remove('overlay-closing');
    return;
  }
  modal.classList.add('overlay-closing');
  setTimeout(() => {
    modal.classList.add('hidden');
    modal.classList.remove('overlay-closing');
  }, 140);
}

export function setupCommandPalette() {
  const modal = document.getElementById('modal-command-palette');
  const input = document.getElementById('command-palette-input');
  const triggerBtn = document.getElementById('btn-command-palette');

  triggerBtn?.addEventListener('click', () => {
    if (isCommandPaletteOpen()) closeCommandPalette();
    else openCommandPalette();
  });

  modal?.addEventListener('mousedown', (e) => {
    if (e.target === modal) closeCommandPalette();
  });

  input?.addEventListener('input', (e) => {
    activeIndex = 0;
    renderPaletteResults(e.target.value);
  });

  input?.addEventListener('keydown', (e) => {
    if (e.key === 'ArrowDown') {
      e.preventDefault();
      if (renderedItems.length > 0) {
        activeIndex = (activeIndex + 1) % renderedItems.length;
        syncActiveHighlight();
      }
    } else if (e.key === 'ArrowUp') {
      e.preventDefault();
      if (renderedItems.length > 0) {
        activeIndex = (activeIndex - 1 + renderedItems.length) % renderedItems.length;
        syncActiveHighlight();
      }
    } else if (e.key === 'Tab') {
      e.preventDefault();
      if (!scopedAppId) {
        const current = renderedItems[activeIndex];
        if (current && current.appId) {
          scopedAppId = current.appId;
          activeIndex = 0;
          input.value = '';
          renderPaletteResults('');
        }
      }
    } else if (e.key === 'Backspace' && scopedAppId && input.value === '') {
      e.preventDefault();
      scopedAppId = null;
      activeIndex = 0;
      renderPaletteResults('');
    } else if (e.key === 'Enter') {
      e.preventDefault();
      executeItemAt(activeIndex);
    } else if (e.code === 'Escape' || e.key === 'Escape') {
      e.preventDefault();
      e.stopPropagation();
      handleCommandPaletteEscape();
    }
  });
}
