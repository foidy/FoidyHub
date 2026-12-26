import {
  invoke,
  listen,
  setHubVersion,
  state,
  syncHubVersionUI,
  t,
  getAppCategory,
} from './modules/state.js';
import { showToast } from './modules/toast.js';
import { setupRichTooltips } from './modules/tooltips.js';
import {
  closeConfirmModal,
  closeHubUpdateModal,
  setHubUpdateProgressUI,
  setupModalBaseListeners,
} from './modules/modals.js';
import {
  closeAllDropdowns,
  closeTopOpenDropdown,
  populateCategoryDropdown,
  setFiltersCallbacks,
  setViewMode,
  setupCustomDropdowns,
  setupViewSwitcher,
  updateDropdownLabels,
} from './modules/filters.js';
import {
  applyThemePreset,
  checkFirstLaunchWelcome,
  closeSettingsModal,
  closeWelcomeModal,
  handleHotkeyRecordKeydown,
  isRecordingHotkey,
  loadConfigData,
  setupSettingsControllers,
  updateHotkeyUIState,
  updateThemeUIState,
} from './modules/settings.js';
import {
  cancelUpdateAll,
  checkHubUpdates,
  fetchAppsCatalog,
  loadCachedCatalogFirst,
  openHubUpdateDetails,
  patchAppCardInPlace,
  pollRunningProcesses,
  renderCards,
  runAutostartAppsOnHubStart,
  setCatalogContextMenuHooks,
  syncTrayMenu,
  triggerHubUpdate,
  updateAllApps,
  updateCardProgressBar,
  updateUpdateAllBanner,
} from './modules/catalog.js';
import { warmSearchIndex } from './modules/search.js';
import { hideContextMenu, setupContextMenu, showContextMenu } from './modules/context-menu.js';
import {
  closeCommandPalette,
  handleCommandPaletteEscape,
  isCommandPaletteOpen,
  openCommandPalette,
  setupCommandPalette,
} from './modules/command-palette.js';
import { checkPendingDeepLink, handleDeepLink } from './modules/deep-link.js';
import { setupScrollEdgeFades } from './modules/scroll-fade.js';

const SEARCH_DEBOUNCE_MS = 65;
const ACTIVE_POLL_INTERVAL_MS = 2500;
const UNFOCUSED_POLL_INTERVAL_MS = 6000;
const POLL_COALESCE_MS = 400;
const LAZY_STARTUP_SYNC_DELAY_MS = 20_000;

let searchDebounceTimer = null;
let suppressStaleHover = false;
let staleHoverArmedAt = 0;

function armStaleHoverReset() {
  suppressStaleHover = true;
  staleHoverArmedAt = performance.now();
  document.body?.classList.add('suppress-stale-hover');
  if (document.activeElement instanceof HTMLElement) {
    document.activeElement.blur();
  }
}

function clearStaleHoverResetIfReady(isHidden) {
  if (!suppressStaleHover || isHidden) return;
  if (performance.now() - staleHoverArmedAt < 120) return;
  suppressStaleHover = false;
  document.body?.classList.remove('suppress-stale-hover');
}

function cancelPendingSearchRender() {
  if (searchDebounceTimer !== null) {
    clearTimeout(searchDebounceTimer);
    searchDebounceTimer = null;
  }
}

function isModalOpen(id) {
  const el = document.getElementById(id);
  return Boolean(
    el &&
      !el.classList.contains('hidden') &&
      !el.classList.contains('overlay-closing') &&
      !el.classList.contains('welcome-closing')
  );
}

function hasBlockingModal() {
  return (
    isModalOpen('modal-confirm') ||
    isModalOpen('modal-welcome') ||
    isModalOpen('modal-hub-update')
  );
}

function hasAnyOpenModal() {
  return hasBlockingModal() || isModalOpen('modal-settings') || isCommandPaletteOpen();
}

const MODAL_FOCUSABLE_SELECTOR = [
  'a[href]',
  'button:not([disabled])',
  'input:not([disabled]):not([type="hidden"])',
  'select:not([disabled])',
  'textarea:not([disabled])',
  'summary',
  '[tabindex]:not([tabindex="-1"])',
].join(', ');

function getTopOpenModal() {
  const candidates = Array.from(
    document.querySelectorAll('.overlay-backdrop, .welcome-screen, [role="dialog"][aria-modal="true"]')
  ).filter((el) => {
    if (
      el.classList.contains('hidden') ||
      el.classList.contains('overlay-closing') ||
      el.classList.contains('welcome-closing')
    ) {
      return false;
    }
    const style = window.getComputedStyle(el);
    return style.display !== 'none' && style.visibility !== 'hidden';
  });
  if (!candidates.length) return null;
  let top = candidates[0];
  let topZ = parseInt(window.getComputedStyle(top).zIndex, 10) || 0;
  for (let i = 1; i < candidates.length; i++) {
    const z = parseInt(window.getComputedStyle(candidates[i]).zIndex, 10) || 0;
    if (z >= topZ) {
      top = candidates[i];
      topZ = z;
    }
  }
  return top;
}

function isModalElementFocusable(el) {
  if (!(el instanceof HTMLElement)) return false;
  if (el.hasAttribute('disabled') || el.tabIndex < 0) return false;
  if (el.closest('.hidden, [hidden], [aria-hidden="true"]')) return false;
  const style = window.getComputedStyle(el);
  if (style.display === 'none' || style.visibility === 'hidden') return false;
  const boxEl = el.closest('.toggle-switch') || el;
  const rect = boxEl.getBoundingClientRect();
  return rect.width > 0 && rect.height > 0;
}

function setupKeyboardShortcuts() {
  window.addEventListener(
    'keydown',
    (e) => {
      if (isRecordingHotkey() && handleHotkeyRecordKeydown(e)) {
        return false;
      }

      if (e.key === 'Tab') {
        const modal = getTopOpenModal();
        if (modal) {
          const active = document.activeElement;
          if (modal.id === 'modal-command-palette' && active instanceof Node && modal.contains(active)) {
            return;
          }
          const focusables = Array.from(modal.querySelectorAll(MODAL_FOCUSABLE_SELECTOR)).filter(
            isModalElementFocusable
          );
          if (!focusables.length) {
            e.preventDefault();
            return;
          }
          const currentIndex = focusables.indexOf(active);
          if (currentIndex === -1) {
            e.preventDefault();
            focusables[e.shiftKey ? focusables.length - 1 : 0].focus();
            return;
          }
          if (e.shiftKey && currentIndex === 0) {
            e.preventDefault();
            focusables[focusables.length - 1].focus();
            return;
          }
          if (!e.shiftKey && currentIndex === focusables.length - 1) {
            e.preventDefault();
            focusables[0].focus();
            return;
          }
        }
      }

      if (e.key === 'Enter' && !e.ctrlKey && !e.altKey && !e.metaKey) {
        const target = e.target;
        if (target instanceof HTMLInputElement && target.type === 'checkbox' && !target.disabled) {
          e.preventDefault();
          e.stopPropagation();
          e.stopImmediatePropagation();
          target.click();
          return;
        }
      }

      if (e.ctrlKey && !e.altKey && !e.metaKey && !e.shiftKey && e.code === 'KeyK') {
        e.preventDefault();
        e.stopPropagation();
        if (hasBlockingModal()) {
          return false;
        }
        if (isCommandPaletteOpen()) {
          closeCommandPalette();
        } else {
          if (isModalOpen('modal-settings')) {
            closeSettingsModal();
          }
          openCommandPalette();
        }
        return false;
      }

      if (
        !e.ctrlKey &&
        !e.altKey &&
        !e.shiftKey &&
        !e.metaKey &&
        (e.code === 'F5' || e.key === 'F5')
      ) {
        e.preventDefault();
        e.stopPropagation();
        if (!hasBlockingModal() && !isCommandPaletteOpen()) {
          fetchAppsCatalog().then(() => showToast(t('toasts.catalog_refreshed')));
        }
        return false;
      }

      if (e.code === 'Escape' || e.key === 'Escape') {
        const contextMenu = document.getElementById('app-context-menu');
        if (contextMenu && !contextMenu.classList.contains('hidden')) {
          e.preventDefault();
          e.stopPropagation();
          hideContextMenu();
          return;
        }
        const modalConfirm = document.getElementById('modal-confirm');
        if (modalConfirm && !modalConfirm.classList.contains('hidden')) {
          e.preventDefault();
          e.stopPropagation();
          closeConfirmModal(false);
          return;
        }
        const modalHubUpdate = document.getElementById('modal-hub-update');
        if (modalHubUpdate && !modalHubUpdate.classList.contains('hidden')) {
          e.preventDefault();
          e.stopPropagation();
          closeHubUpdateModal();
          return;
        }
        const modalWelcome = document.getElementById('modal-welcome');
        if (modalWelcome && !modalWelcome.classList.contains('hidden')) {
          e.preventDefault();
          e.stopPropagation();
          closeWelcomeModal({ save: true, showToastMsg: false });
          return;
        }
        if (handleCommandPaletteEscape()) {
          e.preventDefault();
          e.stopPropagation();
          return;
        }
        if (closeTopOpenDropdown()) {
          e.preventDefault();
          e.stopPropagation();
          return;
        }
        const modalSettings = document.getElementById('modal-settings');
        if (modalSettings && !modalSettings.classList.contains('hidden')) {
          e.preventDefault();
          e.stopPropagation();
          closeSettingsModal();
          return;
        }
        const searchInput = document.getElementById('search-input');
        const btnClearSearch = document.getElementById('btn-search-clear');
        if (searchInput && (document.activeElement === searchInput || searchInput.value)) {
          e.preventDefault();
          e.stopPropagation();
          cancelPendingSearchRender();
          searchInput.value = '';
          btnClearSearch?.classList.add('hidden');
          searchInput.blur();
          renderCards({ reason: 'search' });
          return;
        }
        closeAllDropdowns();
        return;
      }

      if (
        e.altKey &&
        !e.ctrlKey &&
        !e.metaKey &&
        !e.shiftKey &&
        (e.code === 'Digit1' || e.key === '1')
      ) {
        e.preventDefault();
        if (!hasAnyOpenModal()) {
          setViewMode('grid');
        }
        return false;
      }
      if (
        e.altKey &&
        !e.ctrlKey &&
        !e.metaKey &&
        !e.shiftKey &&
        (e.code === 'Digit2' || e.key === '2')
      ) {
        e.preventDefault();
        if (!hasAnyOpenModal()) {
          setViewMode('list');
        }
        return false;
      }

      if (e.ctrlKey && !e.altKey && !e.metaKey && !e.shiftKey && e.code === 'KeyF') {
        e.preventDefault();
        e.stopPropagation();
        if (!hasAnyOpenModal()) {
          const searchInput = document.getElementById('search-input');
          searchInput?.focus();
          searchInput?.select();
        }
        return false;
      }

      if (/^F([1-4]|[6-9]|1[0-2])$/.test(e.code) || /^F([1-4]|[6-9]|1[0-2])$/.test(e.key)) {
        e.preventDefault();
        e.stopPropagation();
        return false;
      }

      if (e.ctrlKey && !e.altKey) {
        const active = document.activeElement;
        const isEditable =
          active instanceof HTMLInputElement ||
          active instanceof HTMLTextAreaElement ||
          Boolean(active?.isContentEditable);
        const allowedEditingCodes = isEditable
          ? [
              'KeyC',
              'KeyV',
              'KeyX',
              'KeyA',
              'KeyZ',
              'KeyY',
              'Backspace',
              'Delete',
              'ArrowLeft',
              'ArrowRight',
              'Home',
              'End',
            ]
          : ['KeyC', 'KeyV', 'KeyX', 'KeyA', 'KeyZ', 'KeyY'];
        if (!allowedEditingCodes.includes(e.code)) {
          e.preventDefault();
          e.stopPropagation();
          e.stopImmediatePropagation();
          return false;
        }
      }

      if (e.altKey && (e.code === 'ArrowLeft' || e.code === 'ArrowRight')) {
        e.preventDefault();
        e.stopPropagation();
        return false;
      }
    },
    true
  );

  window.addEventListener(
    'wheel',
    (e) => {
      if (e.ctrlKey) e.preventDefault();
    },
    { passive: false }
  );
}

async function setupCustomTitlebar() {
  try {
    const isWin11 = await invoke('check_is_windows_11');
    document.documentElement.classList.add(isWin11 ? 'win11' : 'win10');
    document.body.classList.add(isWin11 ? 'win11' : 'win10');
  } catch (_) {
    document.documentElement.classList.add('win11');
  }

  const btnWinMin = document.getElementById('btn-win-minimize');
  const btnWinMax = document.getElementById('btn-win-maximize');
  const btnWinClose = document.getElementById('btn-win-close');
  const titlebar = document.getElementById('app-titlebar');

  async function syncMaximizeState() {
    try {
      const isMax = await invoke('is_window_maximized');
      if (!btnWinMax) return;
      const iconMax = btnWinMax.querySelector('.icon-maximize');
      const iconRestore = btnWinMax.querySelector('.icon-restore');
      const i18nKey = isMax ? 'titlebar.restore' : 'titlebar.maximize';
      const labelText = t(i18nKey);
      if (isMax) {
        iconMax?.classList.add('hidden');
        iconRestore?.classList.remove('hidden');
        document.body.classList.add('is-maximized');
      } else {
        iconMax?.classList.remove('hidden');
        iconRestore?.classList.add('hidden');
        document.body.classList.remove('is-maximized');
      }
      btnWinMax.setAttribute('data-i18n-tooltip', i18nKey);
      btnWinMax.setAttribute('data-i18n-aria', i18nKey);
      btnWinMax.setAttribute('data-tooltip', labelText);
      btnWinMax.setAttribute('aria-label', labelText);
    } catch (_) {}
  }

  btnWinMin?.addEventListener('click', (e) => {
    e.stopPropagation();
    armStaleHoverReset();
    invoke('window_minimize').catch(() => {});
  });

  btnWinMax?.addEventListener('click', async (e) => {
    e.stopPropagation();
    try {
      await invoke('window_maximize');
      await syncMaximizeState();
    } catch (_) {}
  });

  btnWinClose?.addEventListener('click', (e) => {
    e.stopPropagation();
    armStaleHoverReset();
    invoke('window_close').catch(() => {});
  });

  titlebar?.addEventListener('dblclick', async (e) => {
    if (e.target.closest('button, input, a, .no-drag')) return;
    try {
      await invoke('window_maximize');
      await syncMaximizeState();
    } catch (_) {}
  });

  window.addEventListener('resize', () => {
    syncMaximizeState();
  });

  if (window.ThemeManager) {
    window.ThemeManager.subscribe(({ resolvedMode, highContrast, theme }) => {
      invoke('update_window_theme', {
        isDark: resolvedMode === 'dark',
        highContrast: Boolean(highContrast),
        theme: theme || null,
      }).catch(() => {});
    });
  }

  if (window.I18nManager) {
    window.I18nManager.subscribe(() => {
      if (state.selectedCategory && state.selectedCategory !== 'all') {
        for (const app of state.allApps) {
          if (
            app.category === state.selectedCategory ||
            app.category_en === state.selectedCategory ||
            app.category_ru === state.selectedCategory
          ) {
            state.selectedCategory = getAppCategory(app);
            break;
          }
        }
      }
      warmSearchIndex(state.allApps);
      populateCategoryDropdown();
      updateDropdownLabels();
      updateThemeUIState(
        state.pendingThemePreset,
        state.pendingThemeMode,
        state.pendingHighContrast,
        state.pendingReduceMotion
      );
      updateHotkeyUIState(state.pendingGlobalHotkey);
      syncHubVersionUI();
      syncMaximizeState();
      updateUpdateAllBanner();
      renderCards({ animate: false });
      syncTrayMenu();
    });
  }

  await syncMaximizeState();
}

async function setupMainEventListeners() {
  const searchInput = document.getElementById('search-input');
  const btnClearSearch = document.getElementById('btn-search-clear');
  const btnRefresh = document.getElementById('btn-refresh');

  searchInput?.addEventListener('input', (e) => {
    const val = e.target.value.trim();
    btnClearSearch?.classList.toggle('hidden', val.length === 0);
    cancelPendingSearchRender();
    if (val.length === 0) {
      renderCards({ reason: 'search' });
      return;
    }
    searchDebounceTimer = setTimeout(() => {
      searchDebounceTimer = null;
      renderCards({ reason: 'search' });
    }, SEARCH_DEBOUNCE_MS);
  });

  btnClearSearch?.addEventListener('click', () => {
    cancelPendingSearchRender();
    if (searchInput) searchInput.value = '';
    btnClearSearch.classList.add('hidden');
    renderCards({ reason: 'search' });
  });

  btnRefresh?.addEventListener('click', async () => {
    const icon = btnRefresh.querySelector('svg, img');
    if (icon) {
      icon.style.transition = 'transform 0.5s cubic-bezier(0.16, 1, 0.3, 1)';
      icon.style.transform = 'rotate(360deg)';
      setTimeout(() => {
        icon.style.transition = 'none';
        icon.style.transform = 'rotate(0deg)';
      }, 500);
    }
    await fetchAppsCatalog();
    showToast(t('toasts.catalog_refreshed'));
  });

  document.getElementById('btn-banner-update')?.addEventListener('click', openHubUpdateDetails);
  document.getElementById('btn-start-hub-update')?.addEventListener('click', triggerHubUpdate);
  document.getElementById('btn-apps-update-all')?.addEventListener('click', updateAllApps);
  document.getElementById('btn-apps-update-all-cancel')?.addEventListener('click', cancelUpdateAll);

  document.getElementById('btn-open-apps-folder')?.addEventListener('click', () => {
    invoke('open_apps_directory');
  });

  document.getElementById('btn-check-hub-update-manual')?.addEventListener('click', async () => {
    showToast(t('toasts.checking_updates'));
    await checkHubUpdates(true);
  });

  document.getElementById('link-github')?.addEventListener('click', (e) => {
    e.preventDefault();
    invoke('open_external_url', { url: 'https://github.com/foidy/FoidyHub' });
  });
  document.getElementById('link-website')?.addEventListener('click', (e) => {
    e.preventDefault();
    invoke('open_external_url', { url: 'https://foidytech.github.io' });
  });
  document.getElementById('link-telegram')?.addEventListener('click', (e) => {
    e.preventDefault();
    invoke('open_external_url', { url: 'https://telegram.me/+9cPwSK-KIUIyODky' });
  });
  document.getElementById('link-changelog')?.addEventListener('click', (e) => {
    e.preventDefault();
    invoke('open_external_url', { url: 'https://foidytech.github.io/foidyhub/#changelog' });
  });

  await Promise.all([
    listen('install_progress', (event) => {
      const { app_id, progress, speed_bps, speed } = event.payload || {};
      state.installingProgress[app_id] = progress;
      if (typeof speed_bps === 'number' && Number.isFinite(speed_bps)) {
        state.installingSpeed[app_id] = speed_bps;
      } else if (speed !== undefined && speed !== null) {
        state.installingSpeed[app_id] = speed;
      }
      updateCardProgressBar(app_id, progress, state.installingSpeed[app_id]);
    }),

    listen('hub_update_progress', (event) => {
      setHubUpdateProgressUI(event.payload);
    }),

    listen('app_stopped', (event) => {
      const stoppedId = event?.payload;
      if (stoppedId) {
        const target = state.allApps.find((a) => a.id === stoppedId);
        if (target && target.is_running) {
          target.is_running = false;
          if (!patchAppCardInPlace(target)) {
            renderCards();
          }
          updateUpdateAllBanner();
          syncTrayMenu();
        }
      }
    }),

    listen('deep-link', (event) => {
      if (event.payload) handleDeepLink(event.payload);
    }),

    listen('tray_update_all', () => {
      updateAllApps();
    }),

    listen('tray_apps_changed', () => {
      pollRunningProcesses();
    }),
  ]);
}

async function init() {
  if (window.ThemeManager) {
    window.ThemeManager.init({
      defaultTheme: 'monochrome',
      defaultMode: 'dark',
      defaultHighContrast: false,
    });
  }
  if (window.I18nManager && window.FOIDY_LOCALES) {
    window.I18nManager.init({
      locales: window.FOIDY_LOCALES,
    });
  }

  setupKeyboardShortcuts();
  setFiltersCallbacks({
    onRender: renderCards,
    onThemeSelect: applyThemePreset,
  });
  setCatalogContextMenuHooks({
    hide: hideContextMenu,
    show: showContextMenu,
  });

  await setupCustomTitlebar();
  setupCustomDropdowns();
  setupViewSwitcher();
  setupRichTooltips();
  setupScrollEdgeFades();
  setupModalBaseListeners();
  setupSettingsControllers();
  setupContextMenu();
  setupCommandPalette();
  await setupMainEventListeners();

  await loadConfigData();
  try {
    const hubVer = await invoke('get_hub_version');
    setHubVersion(hubVer);
  } catch (_) {
    syncHubVersionUI();
  }

  try {
    const justUpdated = await invoke('consume_just_updated');
    if (justUpdated) {
      setTimeout(() => {
        showToast(t('toasts.hub_updated_success', { version: state.hubVersion }));
      }, 450);
    }
  } catch (_) {}

  const renderedFromCache = await loadCachedCatalogFirst();
  if (renderedFromCache) {
    runAutostartAppsOnHubStart();
  }

  let isStartMinimized = false;
  try {
    isStartMinimized = await invoke('check_is_start_minimized');
    if (!isStartMinimized) {
      requestAnimationFrame(() => {
        invoke('window_show').catch(() => {});
      });
    }
  } catch (_) {
    requestAnimationFrame(() => {
      invoke('window_show').catch(() => {});
    });
  }

  checkFirstLaunchWelcome();
  checkPendingDeepLink();

  let lastRemoteCatalogSyncAt = 0;
  let initialRemoteSyncStarted = false;
  let lazyStartupTimer = null;

  async function runInitialRemoteSyncNow(silentMode = renderedFromCache) {
    if (initialRemoteSyncStarted) return;
    initialRemoteSyncStarted = true;
    if (lazyStartupTimer !== null) {
      clearTimeout(lazyStartupTimer);
      lazyStartupTimer = null;
    }
    invoke('set_startup_sync_busy', { busy: true }).catch(() => {});
    try {
      lastRemoteCatalogSyncAt = Date.now();
      await fetchAppsCatalog({ silent: silentMode });
      lastRemoteCatalogSyncAt = Date.now();
      await runAutostartAppsOnHubStart();
      await checkHubUpdates();
    } finally {
      invoke('set_startup_sync_busy', { busy: false }).catch(() => {});
    }
  }

  let isWindowHidden = isStartMinimized || document.hidden;
  let isWindowFocused = !isWindowHidden && document.hasFocus();
  let pollTimer = null;
  let currentPollIntervalMs = 0;
  let lastImmediatePollAt = 0;

  function triggerCoalescedPoll() {
    const now = Date.now();
    if (now - lastImmediatePollAt < POLL_COALESCE_MS) return;
    lastImmediatePollAt = now;
    pollRunningProcesses();
  }

  function reconcilePollingCadence() {
    const desiredMs = isWindowHidden
      ? 0
      : isWindowFocused
        ? ACTIVE_POLL_INTERVAL_MS
        : UNFOCUSED_POLL_INTERVAL_MS;

    if (desiredMs === currentPollIntervalMs) return;
    if (pollTimer !== null) {
      clearInterval(pollTimer);
      pollTimer = null;
    }
    currentPollIntervalMs = desiredMs;
    if (desiredMs > 0) {
      pollTimer = setInterval(pollRunningProcesses, desiredMs);
    }
  }

  reconcilePollingCadence();

  window.addEventListener(
    'pointermove',
    () => {
      clearStaleHoverResetIfReady(isWindowHidden);
    },
    { passive: true }
  );

  document.addEventListener('visibilitychange', () => {
    const wasHidden = isWindowHidden;
    isWindowHidden = document.hidden;
    if (isWindowHidden) {
      isWindowFocused = false;
      armStaleHoverReset();
    }
    reconcilePollingCadence();
    if (wasHidden && !isWindowHidden) {
      triggerCoalescedPoll();
      if (!initialRemoteSyncStarted) {
        runInitialRemoteSyncNow(renderedFromCache);
      }
    }
  });

  listen('window-visibility-changed', (event) => {
    const visible = Boolean(event?.payload);
    const wasHidden = isWindowHidden;
    isWindowHidden = !visible;
    if (!visible) {
      isWindowFocused = false;
      armStaleHoverReset();
    } else {
      isWindowFocused = true;
    }
    reconcilePollingCadence();
    if (wasHidden && visible) {
      triggerCoalescedPoll();
      if (!initialRemoteSyncStarted) {
        runInitialRemoteSyncNow(renderedFromCache);
      } else if (Date.now() - lastRemoteCatalogSyncAt > 45_000) {
        lastRemoteCatalogSyncAt = Date.now();
        fetchAppsCatalog({ silent: true });
      }
    }
  });

  window.addEventListener('focus', () => {
    isWindowHidden = false;
    isWindowFocused = true;
    reconcilePollingCadence();
    triggerCoalescedPoll();
    if (!initialRemoteSyncStarted) {
      runInitialRemoteSyncNow(renderedFromCache);
    } else if (Date.now() - lastRemoteCatalogSyncAt > 45_000) {
      lastRemoteCatalogSyncAt = Date.now();
      fetchAppsCatalog({ silent: true });
    }
  });

  window.addEventListener('blur', () => {
    isWindowFocused = false;
    reconcilePollingCadence();
  });

  if (isStartMinimized) {
    lazyStartupTimer = setTimeout(() => {
      lazyStartupTimer = null;
      runInitialRemoteSyncNow(true);
    }, LAZY_STARTUP_SYNC_DELAY_MS);
  } else {
    await runInitialRemoteSyncNow(renderedFromCache);
    try {
      const pendingUpdateAll = await invoke('consume_pending_tray_update_all');
      if (pendingUpdateAll) {
        updateAllApps();
      }
    } catch (_) {
    }
  }
}

document.addEventListener('DOMContentLoaded', init);
