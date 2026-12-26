import {
  escapeHtml,
  formatBackendError,
  formatNumber,
  getAppIconSrc,
  invoke,
  parseBackendError,
  state,
  t,
} from './state.js';
import { showToast } from './toast.js';
import { showCustomConfirm } from './modals.js';
import { syncScrollEdgeFade } from './scroll-fade.js';

let recordingHotkey = false;
let autostartPopoverHideTimer = null;
let autostartPopoverToken = 0;
let welcomeOpenTimer = null;
let welcomeCloseTimer = null;
let activeSettingsTab = 'appearance';

const SETTINGS_TAB_HEADING_KEYS = {
  appearance: 'settings.nav_appearance',
  startup: 'settings.nav_startup',
  system: 'settings.nav_system',
  about: 'settings.tab_about',
};

function syncSettingsPaneHeading() {
  const tab = activeSettingsTab || 'appearance';
  const headerEl = document.getElementById('settings-main-header');
  const titleEl = document.getElementById('settings-pane-heading');
  const isAbout = tab === 'about';
  if (headerEl) headerEl.classList.toggle('is-about', isAbout);
  if (titleEl) {
    titleEl.classList.toggle('hidden', isAbout);
    const key = SETTINGS_TAB_HEADING_KEYS[tab] || 'settings.nav_appearance';
    titleEl.setAttribute('data-i18n', key);
    titleEl.textContent = t(key);
  }
}

export function switchSettingsTab(tab) {
  const target = SETTINGS_TAB_HEADING_KEYS[tab] ? tab : 'appearance';
  activeSettingsTab = target;
  cancelHotkeyRecording();
  hideAutostartPopover();

  const dropdownTheme = document.getElementById('dropdown-theme');
  const dropdownThemeMenu = document.getElementById('dropdown-theme-menu');
  if (dropdownTheme) {
    dropdownTheme.classList.remove('open');
    dropdownThemeMenu?.classList.add('hidden');
  }

  document.querySelectorAll('.settings-nav-btn').forEach((btn) => {
    const isActive = btn.dataset.settingsTab === target;
    btn.classList.toggle('active', isActive);
    btn.setAttribute('aria-selected', String(isActive));
  });
  document.querySelectorAll('#modal-settings .settings-pane').forEach((pane) => {
    pane.classList.toggle('active', pane.id === `settings-pane-${target}`);
  });
  syncSettingsPaneHeading();

  const contentEl = document.getElementById('settings-content');
  if (contentEl) {
    contentEl.scrollTop = 0;
    requestAnimationFrame(() => syncScrollEdgeFade(contentEl));
  }
}

export function isRecordingHotkey() {
  return recordingHotkey;
}

function formatHotkeyDisplay(combo) {
  if (!combo || !combo.trim()) {
    return t('settings.hotkey_disabled');
  }
  return combo
    .split('+')
    .map((p) => p.trim())
    .filter(Boolean)
    .join(' + ');
}

function keyEventToCombo(e) {
  const mods = [];
  if (e.ctrlKey) mods.push('Ctrl');
  if (e.altKey) mods.push('Alt');
  if (e.shiftKey) mods.push('Shift');
  if (e.metaKey) mods.push('Win');

  if (mods.length === 0) return null;

  const code = e.code || '';
  if (
    code === 'ControlLeft' ||
    code === 'ControlRight' ||
    code === 'AltLeft' ||
    code === 'AltRight' ||
    code === 'ShiftLeft' ||
    code === 'ShiftRight' ||
    code === 'MetaLeft' ||
    code === 'MetaRight'
  ) {
    return null;
  }

  let keyName = null;
  if (/^Key[A-Z]$/.test(code)) {
    keyName = code.slice(3);
  } else if (/^Digit[0-9]$/.test(code)) {
    keyName = code.slice(5);
  } else if (/^F([1-9]|1[0-2])$/.test(code)) {
    keyName = code;
  } else if (code === 'Space') {
    keyName = 'Space';
  } else if (code === 'Tab') {
    keyName = 'Tab';
  } else if (code === 'Insert') {
    keyName = 'Insert';
  } else if (code === 'Home') {
    keyName = 'Home';
  } else if (code === 'End') {
    keyName = 'End';
  } else if (code === 'PageUp') {
    keyName = 'PageUp';
  } else if (code === 'PageDown') {
    keyName = 'PageDown';
  } else if (code === 'Backquote') {
    keyName = '`';
  }

  if (!keyName) return null;
  return `${mods.join('+')}+${keyName}`;
}

export function updateHotkeyUIState(combo) {
  state.pendingGlobalHotkey = combo || '';
  const btnRecorder = document.getElementById('btn-global-hotkey-record');
  const btnClear = document.getElementById('btn-global-hotkey-clear');
  if (btnRecorder) {
    btnRecorder.classList.toggle('recording', recordingHotkey);
    btnRecorder.textContent = recordingHotkey
      ? t('settings.hotkey_recording')
      : formatHotkeyDisplay(state.pendingGlobalHotkey);
    const tooltipKey = state.pendingGlobalHotkey
      ? 'settings.hotkey_record_tooltip'
      : 'settings.hotkey_enable_tooltip';
    btnRecorder.setAttribute('data-i18n-tooltip', tooltipKey);
    btnRecorder.setAttribute('data-tooltip', t(tooltipKey));
  }
  if (btnClear) {
    btnClear.classList.toggle('hidden', !state.pendingGlobalHotkey || recordingHotkey);
  }
}

function setGlobalHotkeySuspended(suspended) {
  invoke('set_global_hotkey_suspended', { suspended: Boolean(suspended) }).catch(() => {});
}

function startHotkeyRecording() {
  if (recordingHotkey) return;
  recordingHotkey = true;
  setGlobalHotkeySuspended(true);
  updateHotkeyUIState(state.pendingGlobalHotkey);
}

function cancelHotkeyRecording() {
  if (!recordingHotkey) return;
  recordingHotkey = false;
  setGlobalHotkeySuspended(false);
  updateHotkeyUIState(state.pendingGlobalHotkey);
  document.getElementById('btn-global-hotkey-record')?.blur();
}

export function handleHotkeyRecordKeydown(e) {
  if (!recordingHotkey) return false;
  e.preventDefault();
  e.stopPropagation();
  e.stopImmediatePropagation();

  if (e.code === 'Escape' || e.key === 'Escape') {
    cancelHotkeyRecording();
    return true;
  }

  const combo = keyEventToCombo(e);
  if (!combo) return true;

  recordingHotkey = false;
  document.getElementById('btn-global-hotkey-record')?.blur();
  invoke('set_global_hotkey', { hotkey: combo })
    .then((normalized) => {
      state.pendingGlobalHotkey = normalized || '';
      if (state.appConfig) {
        state.appConfig.global_hotkey = state.pendingGlobalHotkey;
      }
      updateHotkeyUIState(state.pendingGlobalHotkey);
      showToast(
        state.pendingGlobalHotkey
          ? t('toasts.hotkey_saved', { hotkey: formatHotkeyDisplay(state.pendingGlobalHotkey) })
          : t('toasts.hotkey_cleared')
      );
    })
    .catch((err) => {
      setGlobalHotkeySuspended(false);
      updateHotkeyUIState(state.pendingGlobalHotkey);
      showToast(t('toasts.hotkey_error', { err: formatBackendError(err) }), true);
    });

  return true;
}

function getAutostartAppItems() {
  const ids = Array.isArray(state.appConfig?.autostart_apps)
    ? state.appConfig.autostart_apps
    : [];
  if (!ids.length) return [];

  return ids.map((id) => {
    const found = state.allApps.find((a) => a.id === id);
    if (found) {
      return {
        id: found.id,
        name: found.name,
        icon: getAppIconSrc(found),
        isRunning: Boolean(found.is_running),
        isCorrupted: Boolean(found.is_corrupted),
        isInstalled: Boolean(found.is_installed),
      };
    }
    return {
      id,
      name: id,
      icon: 'assets/foidyhub.ico',
      isRunning: false,
      isCorrupted: false,
      isInstalled: false,
    };
  });
}

function hideAutostartPopover() {
  autostartPopoverToken++;
  if (autostartPopoverHideTimer) {
    clearTimeout(autostartPopoverHideTimer);
    autostartPopoverHideTimer = null;
  }
  const pop = document.getElementById('autostart-apps-popover');
  if (!pop) return;
  pop.classList.remove('visible');
  pop.classList.add('hidden');
  pop.setAttribute('aria-hidden', 'true');
}

function showAutostartPopover(anchorEl) {
  const pop = document.getElementById('autostart-apps-popover');
  if (!pop || !anchorEl) return;

  const items = getAutostartAppItems();
  if (items.length === 0) {
    hideAutostartPopover();
    return;
  }

  if (autostartPopoverHideTimer) {
    clearTimeout(autostartPopoverHideTimer);
    autostartPopoverHideTimer = null;
  }

  const rowsHtml = items
    .map((item) => {
      const dotClass = item.isCorrupted
        ? 'dot-corrupted'
        : item.isRunning
          ? 'dot-running'
          : item.isInstalled
            ? 'dot-installed'
            : '';
      return `
        <div class="autostart-popover-item">
          <img src="${escapeHtml(item.icon)}" class="autostart-popover-icon" alt="" />
          <span class="autostart-popover-name">${escapeHtml(item.name)}</span>
          <span class="autostart-popover-dot ${dotClass}"></span>
        </div>
      `;
    })
    .join('');

  pop.innerHTML = `
    <div class="autostart-popover-header">
      <span>${escapeHtml(t('settings.autostart_popover_title'))}</span>
      <span class="autostart-popover-count">${escapeHtml(formatNumber(items.length))}</span>
    </div>
    <div class="autostart-popover-list">${rowsHtml}</div>
  `;

  pop.querySelectorAll('.autostart-popover-icon').forEach((img) => {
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

  pop.classList.remove('hidden');
  pop.setAttribute('aria-hidden', 'false');

  const rect = anchorEl.getBoundingClientRect();
  const popRect = pop.getBoundingClientRect();

  let top = Math.round(rect.top - popRect.height - 8);
  let left = Math.round(rect.right - popRect.width);

  if (top < 12) {
    top = Math.round(rect.bottom + 8);
  }
  if (left < 12) {
    left = 12;
  }
  if (left + popRect.width > window.innerWidth - 12) {
    left = Math.round(window.innerWidth - popRect.width - 12);
  }

  pop.style.top = `${top}px`;
  pop.style.left = `${left}px`;

  const showToken = ++autostartPopoverToken;
  requestAnimationFrame(() => {
    if (showToken !== autostartPopoverToken || pop.classList.contains('hidden')) return;
    pop.classList.add('visible');
  });
}

function scheduleHideAutostartPopover() {
  if (autostartPopoverHideTimer) clearTimeout(autostartPopoverHideTimer);
  autostartPopoverHideTimer = setTimeout(() => {
    hideAutostartPopover();
  }, 120);
}

export function updateAutostartBadge() {
  const badge = document.getElementById('set-autostart-apps-badge');
  if (badge) {
    const count = Array.isArray(state.appConfig?.autostart_apps)
      ? state.appConfig.autostart_apps.length
      : 0;
    badge.textContent = formatNumber(count);
    badge.classList.toggle('has-items', count > 0);
    if (count === 0) {
      hideAutostartPopover();
    }
  }
}

function resolveThemeTransitionOptions(source) {
  if (source === false) return null;
  if (!source) {
    return { animate: true, type: 'crossfade' };
  }
  if (
    typeof source.clientX === 'number' &&
    typeof source.clientY === 'number' &&
    (source.clientX !== 0 || source.clientY !== 0)
  ) {
    return { animate: true, type: 'radial', x: source.clientX, y: source.clientY };
  }
  const el =
    source.currentTarget instanceof Element
      ? source.currentTarget
      : source instanceof Element
        ? source
        : null;
  if (el) {
    const rect = el.getBoundingClientRect();
    if (rect.width > 0 && rect.height > 0) {
      return {
        animate: true,
        type: 'radial',
        x: rect.left + rect.width / 2,
        y: rect.top + rect.height / 2,
      };
    }
  }
  return { animate: true, type: 'crossfade' };
}

export function updateThemeUIState(
  theme,
  mode,
  highContrast = undefined,
  reduceMotion = undefined
) {
  state.pendingThemePreset = theme || 'monochrome';
  state.pendingThemeMode = mode || 'dark';
  if (typeof highContrast === 'boolean') {
    state.pendingHighContrast = highContrast;
  }
  if (typeof reduceMotion === 'boolean') {
    state.pendingReduceMotion = reduceMotion;
  }

  const dropdownThemeMenu = document.getElementById('dropdown-theme-menu');
  const dropdownThemeLabel = document.getElementById('dropdown-theme-label');
  const themeModeSwitcher = document.getElementById('theme-mode-switcher');
  const setHighContrast = document.getElementById('set-high-contrast');
  const setReduceMotion = document.getElementById('set-reduce-motion');
  const welcomeThemePicker = document.getElementById('welcome-theme-picker');
  const welcomeModePicker = document.getElementById('welcome-mode-picker');

  if (setHighContrast) {
    setHighContrast.checked = Boolean(state.pendingHighContrast);
  }
  if (setReduceMotion) {
    setReduceMotion.checked = Boolean(state.pendingReduceMotion);
  }

  if (dropdownThemeMenu) {
    dropdownThemeMenu.querySelectorAll('.dropdown-item').forEach((item) => {
      const isMatch = item.dataset.value === state.pendingThemePreset;
      item.classList.toggle('selected', isMatch);
      item.querySelector('.check-icon')?.classList.toggle('hidden', !isMatch);
      if (isMatch && dropdownThemeLabel) {
        dropdownThemeLabel.textContent = item.querySelector('span').textContent;
      }
    });
  }

  if (themeModeSwitcher) {
    themeModeSwitcher.querySelectorAll('.mode-seg-btn').forEach((btn) => {
      const btnVal = btn.dataset.modeVal || btn.dataset.mode;
      btn.classList.toggle('active', btnVal === state.pendingThemeMode);
    });
  }

  if (welcomeThemePicker) {
    welcomeThemePicker.querySelectorAll('[data-welcome-theme]').forEach((card) => {
      const isMatch = card.dataset.welcomeTheme === state.pendingThemePreset;
      card.classList.toggle('active', isMatch);
      card.setAttribute('aria-checked', String(isMatch));
      card.tabIndex = isMatch ? 0 : -1;
    });
  }

  if (welcomeModePicker) {
    welcomeModePicker.querySelectorAll('[data-welcome-mode]').forEach((btn) => {
      btn.classList.toggle('active', btn.dataset.welcomeMode === state.pendingThemeMode);
    });
  }
}

function updateLangUIState(lang) {
  state.pendingLanguage = lang || 'ru';
  const langSwitcher = document.getElementById('lang-switcher');
  const welcomeLangPicker = document.getElementById('welcome-lang-picker');

  if (langSwitcher) {
    langSwitcher.querySelectorAll('.mode-seg-btn').forEach((btn) => {
      btn.classList.toggle('active', btn.dataset.langVal === state.pendingLanguage);
    });
  }

  if (welcomeLangPicker) {
    welcomeLangPicker.querySelectorAll('[data-welcome-lang]').forEach((card) => {
      card.classList.toggle('active', card.dataset.welcomeLang === state.pendingLanguage);
    });
  }
}

export async function applyThemePreset(preset, transitionSource = null) {
  const nextPreset = preset || 'monochrome';
  state.pendingThemePreset = nextPreset;
  if (window.ThemeManager) {
    window.ThemeManager.setTheme(
      nextPreset,
      true,
      resolveThemeTransitionOptions(transitionSource)
    );
  } else {
    updateThemeUIState(state.pendingThemePreset, state.pendingThemeMode);
  }
  await persistCurrentSettings();
}

export async function applyThemeMode(mode, transitionSource = null) {
  const nextMode = mode || 'dark';
  state.pendingThemeMode = nextMode;
  if (window.ThemeManager) {
    window.ThemeManager.setMode(
      nextMode,
      true,
      resolveThemeTransitionOptions(transitionSource)
    );
  } else {
    updateThemeUIState(state.pendingThemePreset, state.pendingThemeMode, state.pendingHighContrast);
  }
  await persistCurrentSettings();
}

export async function applyHighContrast(enabled, transitionSource = false) {
  const nextHighContrast = Boolean(enabled);
  state.pendingHighContrast = nextHighContrast;
  if (window.ThemeManager && typeof window.ThemeManager.setHighContrast === 'function') {
    window.ThemeManager.setHighContrast(
      nextHighContrast,
      true,
      resolveThemeTransitionOptions(transitionSource)
    );
  } else {
    updateThemeUIState(
      state.pendingThemePreset,
      state.pendingThemeMode,
      nextHighContrast,
      state.pendingReduceMotion
    );
  }
  await persistCurrentSettings();
}

export async function applyReduceMotion(enabled) {
  const nextReduceMotion = Boolean(enabled);
  state.pendingReduceMotion = nextReduceMotion;
  if (window.ThemeManager && typeof window.ThemeManager.setReduceMotion === 'function') {
    window.ThemeManager.setReduceMotion(nextReduceMotion, true);
  }
  updateThemeUIState(
    state.pendingThemePreset,
    state.pendingThemeMode,
    state.pendingHighContrast,
    nextReduceMotion
  );
  await persistCurrentSettings();
}

export async function applyLanguage(lang) {
  state.pendingLanguage = lang || 'ru';
  updateLangUIState(state.pendingLanguage);
  if (window.I18nManager) {
    window.I18nManager.setLanguage(state.pendingLanguage, true);
  }
  syncSettingsPaneHeading();
  updateHotkeyUIState(state.pendingGlobalHotkey);
  await persistCurrentSettings();
}

export async function loadConfigData() {
  const setAutostart = document.getElementById('set-autostart');
  const setTray = document.getElementById('set-tray');
  const setMinLaunch = document.getElementById('set-min-launch');
  const setRestoreClose = document.getElementById('set-restore-close');

  try {
    state.appConfig = await invoke('get_config');
    if (state.appConfig) {
      if (setAutostart) setAutostart.checked = state.appConfig.autostart !== false;
      if (setTray) setTray.checked = state.appConfig.minimize_to_tray;
      if (setMinLaunch) setMinLaunch.checked = state.appConfig.minimize_on_launch;
      if (setRestoreClose) setRestoreClose.checked = state.appConfig.restore_on_close;

      const currentTheme =
        state.appConfig.theme || (window.ThemeManager ? window.ThemeManager.getTheme() : 'monochrome');
      const currentMode =
        state.appConfig.theme_mode || (window.ThemeManager ? window.ThemeManager.getMode() : 'dark');
      const currentHighContrast = Boolean(state.appConfig.high_contrast);
      const currentReduceMotion = Boolean(state.appConfig.reduce_motion);
      const currentLang =
        state.appConfig.language || (window.I18nManager ? window.I18nManager.getLanguage() : 'ru');
      const currentHotkey =
        typeof state.appConfig.global_hotkey === 'string'
          ? state.appConfig.global_hotkey
          : 'Ctrl+Alt+H';

      if (window.ThemeManager) {
        if (typeof window.ThemeManager.setThemeAndMode === 'function') {
          window.ThemeManager.setThemeAndMode(
            currentTheme,
            currentMode,
            true,
            null,
            currentHighContrast,
            currentReduceMotion
          );
        } else {
          window.ThemeManager.setTheme(currentTheme, true);
          window.ThemeManager.setMode(currentMode, true);
          window.ThemeManager.setHighContrast?.(currentHighContrast, true);
          window.ThemeManager.setReduceMotion?.(currentReduceMotion, true);
        }
      }
      if (window.I18nManager) {
        window.I18nManager.setLanguage(currentLang, true);
      }
      syncSettingsPaneHeading();
      updateThemeUIState(currentTheme, currentMode, currentHighContrast, currentReduceMotion);
      updateLangUIState(currentLang);
      updateHotkeyUIState(currentHotkey);
      updateAutostartBadge();
    }
  } catch (e) {
    console.error('Ошибка загрузки config:', e);
  }
}

async function persistCurrentSettings() {
  if (!state.appConfig) return;
  const setAutostart = document.getElementById('set-autostart');
  const setTray = document.getElementById('set-tray');
  const setMinLaunch = document.getElementById('set-min-launch');
  const setRestoreClose = document.getElementById('set-restore-close');

  state.appConfig.autostart = setAutostart ? setAutostart.checked : true;
  state.appConfig.minimize_to_tray = setTray ? setTray.checked : true;
  state.appConfig.minimize_on_launch = setMinLaunch ? setMinLaunch.checked : false;
  state.appConfig.restore_on_close = setRestoreClose ? setRestoreClose.checked : false;

  state.appConfig.theme = state.pendingThemePreset;
  state.appConfig.theme_mode = state.pendingThemeMode;
  state.appConfig.high_contrast = Boolean(state.pendingHighContrast);
  state.appConfig.reduce_motion = Boolean(state.pendingReduceMotion);
  state.appConfig.language = state.pendingLanguage;
  state.appConfig.global_hotkey = state.pendingGlobalHotkey;

  try {
    await invoke('save_config', { newConfig: state.appConfig });
  } catch (err) {
    console.error('Ошибка сохранения настроек:', err);
    showToast(t('toasts.settings_save_error', { err: formatBackendError(err) }), true);
  }
}

async function handleResetSettings() {
  cancelHotkeyRecording();
  const confirmed = await showCustomConfirm({
    title: t('confirm.reset_title'),
    message: t('confirm.reset_message'),
    submessage: '',
    okText: t('confirm.reset_ok'),
    cancelText: t('confirm.cancel'),
    icon: 'reset',
  });

  if (!confirmed) return;

  const setAutostart = document.getElementById('set-autostart');
  const setTray = document.getElementById('set-tray');
  const setMinLaunch = document.getElementById('set-min-launch');
  const setRestoreClose = document.getElementById('set-restore-close');

  if (setAutostart) setAutostart.checked = true;
  if (setTray) setTray.checked = true;
  if (setMinLaunch) setMinLaunch.checked = false;
  if (setRestoreClose) setRestoreClose.checked = false;

  let systemLang = 'en';
  try {
    systemLang = await invoke('get_system_language');
  } catch (_) {
    const navLang = (typeof navigator !== 'undefined' && navigator.language) || '';
    systemLang = String(navLang).toLowerCase().startsWith('ru') ? 'ru' : 'en';
  }

  state.pendingThemePreset = 'monochrome';
  state.pendingThemeMode = 'dark';
  state.pendingHighContrast = false;
  state.pendingLanguage = systemLang;
  state.pendingGlobalHotkey = 'Ctrl+Alt+H';
  try {
    localStorage.removeItem('foidy_welcome_seen');
  } catch (_) {}

  if (window.ThemeManager) {
    if (typeof window.ThemeManager.setThemeAndMode === 'function') {
      window.ThemeManager.setThemeAndMode(
        'monochrome',
        'dark',
        true,
        {
          animate: true,
          type: 'crossfade',
        },
        false,
        false
      );
    } else {
      window.ThemeManager.setTheme('monochrome', true);
      window.ThemeManager.setMode('dark', true);
      window.ThemeManager.setHighContrast?.(false, true);
      window.ThemeManager.setReduceMotion?.(false, true);
    }
  } else {
    updateThemeUIState('monochrome', 'dark', false, false);
  }
  updateThemeUIState('monochrome', 'dark', false, false);
  if (window.I18nManager) {
    window.I18nManager.setLanguage(systemLang, true);
  }
  syncSettingsPaneHeading();
  updateLangUIState(systemLang);
  updateHotkeyUIState('Ctrl+Alt+H');

  const nextConfig = state.appConfig
    ? { ...state.appConfig }
    : {
        favorites: [],
        autostart_apps: [],
        update_check_interval: 24,
        last_update_check: null,
      };

  nextConfig.autostart = true;
  nextConfig.minimize_to_tray = true;
  nextConfig.minimize_on_launch = false;
  nextConfig.restore_on_close = false;
  nextConfig.theme = 'monochrome';
  nextConfig.theme_mode = 'dark';
  nextConfig.high_contrast = false;
  nextConfig.reduce_motion = false;
  nextConfig.language = systemLang;
  nextConfig.global_hotkey = 'Ctrl+Alt+H';

  try {
    await invoke('save_config', { newConfig: nextConfig });
    state.appConfig = nextConfig;
    showToast(t('toasts.settings_reset'));
  } catch (err) {
    const structured = parseBackendError(err);
    if (structured?.code === 'hotkey_already_in_use') {
      const busyCombo = structured.params?.combo || 'Ctrl+Alt+H';
      nextConfig.global_hotkey = '';
      state.pendingGlobalHotkey = '';
      updateHotkeyUIState('');
      try {
        await invoke('save_config', { newConfig: nextConfig });
        state.appConfig = nextConfig;
        showToast(t('toasts.settings_reset_hotkey_busy', { combo: busyCombo }), true);
        return;
      } catch (retryErr) {
        console.error('Ошибка сброса настроек:', retryErr);
        showToast(t('toasts.settings_reset_error', { err: formatBackendError(retryErr) }), true);
        return;
      }
    }
    console.error('Ошибка сброса настроек:', err);
    showToast(t('toasts.settings_reset_error', { err: formatBackendError(err) }), true);
  }
}

export function openSettingsModal(initialTab = 'appearance') {
  const modalSettings = document.getElementById('modal-settings');
  const setAutostart = document.getElementById('set-autostart');
  const setTray = document.getElementById('set-tray');
  const setMinLaunch = document.getElementById('set-min-launch');
  const setRestoreClose = document.getElementById('set-restore-close');

  cancelHotkeyRecording();
  if (document.activeElement instanceof HTMLElement) {
    document.activeElement.blur();
  }
  modalSettings?.classList.remove('overlay-closing');
  switchSettingsTab(typeof initialTab === 'string' ? initialTab : 'appearance');

  if (state.appConfig) {
    if (setAutostart) setAutostart.checked = state.appConfig.autostart !== false;
    if (setTray) setTray.checked = state.appConfig.minimize_to_tray;
    if (setMinLaunch) setMinLaunch.checked = state.appConfig.minimize_on_launch;
    if (setRestoreClose) setRestoreClose.checked = state.appConfig.restore_on_close;

    const currentTheme =
      state.appConfig.theme || (window.ThemeManager ? window.ThemeManager.getTheme() : 'monochrome');
    const currentMode =
      state.appConfig.theme_mode || (window.ThemeManager ? window.ThemeManager.getMode() : 'dark');
    const currentHighContrast = Boolean(state.appConfig.high_contrast);
    const currentReduceMotion = Boolean(state.appConfig.reduce_motion);
    const currentLang =
      state.appConfig.language || (window.I18nManager ? window.I18nManager.getLanguage() : 'ru');
    updateThemeUIState(currentTheme, currentMode, currentHighContrast, currentReduceMotion);
    updateLangUIState(currentLang);
    updateHotkeyUIState(state.appConfig.global_hotkey ?? 'Ctrl+Alt+H');
  }
  modalSettings?.classList.remove('hidden');
  modalSettings?.setAttribute('aria-hidden', 'false');
  const settingsBody = document.getElementById('settings-content');
  if (settingsBody) {
    requestAnimationFrame(() => syncScrollEdgeFade(settingsBody));
  }
}

export function closeSettingsModal() {
  const modalSettings = document.getElementById('modal-settings');
  const dropdownTheme = document.getElementById('dropdown-theme');
  const dropdownThemeMenu = document.getElementById('dropdown-theme-menu');

  cancelHotkeyRecording();
  hideAutostartPopover();
  if (document.activeElement instanceof HTMLElement) {
    document.activeElement.blur();
  }
  if (dropdownTheme) {
    dropdownTheme.classList.remove('open');
    dropdownThemeMenu?.classList.add('hidden');
  }
  if (
    !modalSettings ||
    modalSettings.classList.contains('hidden') ||
    modalSettings.classList.contains('overlay-closing')
  ) {
    return;
  }
  if (window.ThemeManager?.isReducedMotion?.()) {
    modalSettings.classList.add('hidden');
    modalSettings.classList.remove('overlay-closing');
    modalSettings.setAttribute('aria-hidden', 'true');
    return;
  }
  modalSettings.classList.add('overlay-closing');
  setTimeout(() => {
    modalSettings.classList.add('hidden');
    modalSettings.classList.remove('overlay-closing');
    modalSettings.setAttribute('aria-hidden', 'true');
  }, 140);
}

export function checkFirstLaunchWelcome() {
  try {
    const seen = localStorage.getItem('foidy_welcome_seen');
    if (!seen) {
      setTimeout(() => {
        openWelcomeModal();
      }, 180);
    }
  } catch (e) {
    console.error('Ошибка проверки первого запуска:', e);
  }
}

function openWelcomeModal() {
  const modalSettings = document.getElementById('modal-settings');
  const modalWelcome = document.getElementById('modal-welcome');
  const wasSettingsOpen = Boolean(
    modalSettings &&
      !modalSettings.classList.contains('hidden') &&
      !modalSettings.classList.contains('overlay-closing')
  );

  if (welcomeOpenTimer) {
    clearTimeout(welcomeOpenTimer);
    welcomeOpenTimer = null;
  }
  if (welcomeCloseTimer) {
    clearTimeout(welcomeCloseTimer);
    welcomeCloseTimer = null;
  }

  const prefersReducedMotion = Boolean(
    window.ThemeManager?.isReducedMotion?.() ||
      (typeof window !== 'undefined' &&
        window.matchMedia &&
        window.matchMedia('(prefers-reduced-motion: reduce)').matches)
  );

  const showWelcomeNow = () => {
    welcomeOpenTimer = null;
    const currentTheme =
      state.pendingThemePreset || (window.ThemeManager ? window.ThemeManager.getTheme() : 'monochrome');
    const currentMode =
      state.pendingThemeMode || (window.ThemeManager ? window.ThemeManager.getMode() : 'dark');
    const currentHighContrast = Boolean(state.pendingHighContrast);
    const currentLang =
      state.pendingLanguage || (window.I18nManager ? window.I18nManager.getLanguage() : 'ru');
    updateThemeUIState(currentTheme, currentMode, currentHighContrast);
    updateLangUIState(currentLang);

    if (modalWelcome) {
      modalWelcome.classList.remove('welcome-closing');
      modalWelcome.classList.add('hidden');
      void modalWelcome.offsetWidth;
      modalWelcome.classList.remove('hidden');
      const scrollArea = modalWelcome.querySelector('.welcome-stage');
      if (scrollArea) scrollArea.scrollTop = 0;
    }
  };

  if (wasSettingsOpen) {
    closeSettingsModal();
    if (prefersReducedMotion) {
      showWelcomeNow();
    } else {
      welcomeOpenTimer = setTimeout(showWelcomeNow, 145);
    }
  } else {
    showWelcomeNow();
  }
}

export function closeWelcomeModal({ save = true, showToastMsg = false } = {}) {
  if (welcomeOpenTimer) {
    clearTimeout(welcomeOpenTimer);
    welcomeOpenTimer = null;
  }
  const modalWelcome = document.getElementById('modal-welcome');
  if (
    !modalWelcome ||
    modalWelcome.classList.contains('hidden') ||
    modalWelcome.classList.contains('welcome-closing')
  ) {
    return;
  }

  if (save) {
    try {
      localStorage.setItem('foidy_welcome_seen', 'true');
    } catch (_) {}
    persistCurrentSettings();
  }

  if (window.ThemeManager?.isReducedMotion?.()) {
    modalWelcome.classList.add('hidden');
    modalWelcome.classList.remove('welcome-closing');
  } else {
    modalWelcome.classList.add('welcome-closing');
    if (welcomeCloseTimer) {
      clearTimeout(welcomeCloseTimer);
    }
    welcomeCloseTimer = setTimeout(() => {
      welcomeCloseTimer = null;
      modalWelcome.classList.add('hidden');
      modalWelcome.classList.remove('welcome-closing');
    }, 240);
  }

  if (showToastMsg) {
    showToast(t('welcome.toast_ready'));
  }
}

function bindThemeRadioGroup(container, attrName) {
  if (!container) return;
  const cards = Array.from(container.querySelectorAll(`[${attrName}]`));
  if (!cards.length) return;

  cards.forEach((card, index) => {
    card.addEventListener('click', (e) => {
      const theme = card.dataset.welcomeTheme;
      if (theme) applyThemePreset(theme, e);
    });

    card.addEventListener('keydown', (e) => {
      if (e.key !== 'ArrowRight' && e.key !== 'ArrowDown' && e.key !== 'ArrowLeft' && e.key !== 'ArrowUp') {
        return;
      }
      e.preventDefault();
      const delta = e.key === 'ArrowRight' || e.key === 'ArrowDown' ? 1 : -1;
      const nextCard = cards[(index + delta + cards.length) % cards.length];
      if (!nextCard) return;
      nextCard.focus();
      const theme = nextCard.dataset.welcomeTheme;
      if (theme) applyThemePreset(theme, nextCard);
    });
  });
}

export function setupSettingsControllers() {
  const modalSettings = document.getElementById('modal-settings');
  const modalWelcome = document.getElementById('modal-welcome');
  const themeModeSwitcher = document.getElementById('theme-mode-switcher');
  const langSwitcher = document.getElementById('lang-switcher');
  const welcomeLangPicker = document.getElementById('welcome-lang-picker');
  const welcomeThemePicker = document.getElementById('welcome-theme-picker');
  const welcomeModePicker = document.getElementById('welcome-mode-picker');

  if (window.ThemeManager) {
    window.ThemeManager.subscribe(({ theme, mode, highContrast }) => {
      updateThemeUIState(theme, mode, highContrast);
    });
  }

  document.getElementById('btn-settings')?.addEventListener('click', () => openSettingsModal());
  document.getElementById('btn-close-settings')?.addEventListener('click', closeSettingsModal);
  document.getElementById('btn-reset-settings')?.addEventListener('click', handleResetSettings);
  modalSettings?.addEventListener('mousedown', (e) => {
    if (e.target === modalSettings) {
      closeSettingsModal();
      return;
    }
    if (
      recordingHotkey &&
      !e.target.closest('#btn-global-hotkey-record') &&
      !e.target.closest('#btn-global-hotkey-clear')
    ) {
      cancelHotkeyRecording();
    }
  });

  const settingsNavBtns = Array.from(document.querySelectorAll('.settings-nav-btn'));
  settingsNavBtns.forEach((btn, idx) => {
    btn.addEventListener('click', () => {
      switchSettingsTab(btn.dataset.settingsTab);
    });
    btn.addEventListener('keydown', (e) => {
      if (e.key === 'ArrowDown' || e.key === 'ArrowUp' || e.key === 'Home' || e.key === 'End') {
        e.preventDefault();
        let nextIdx = idx;
        if (e.key === 'ArrowDown') nextIdx = (idx + 1) % settingsNavBtns.length;
        else if (e.key === 'ArrowUp') nextIdx = (idx - 1 + settingsNavBtns.length) % settingsNavBtns.length;
        else if (e.key === 'Home') nextIdx = 0;
        else if (e.key === 'End') nextIdx = settingsNavBtns.length - 1;
        const nextBtn = settingsNavBtns[nextIdx];
        if (nextBtn) {
          switchSettingsTab(nextBtn.dataset.settingsTab);
          nextBtn.focus();
        }
      }
    });
  });

  document.getElementById('set-high-contrast')?.addEventListener('change', (e) => {
    applyHighContrast(Boolean(e.target?.checked), false);
  });

  document.getElementById('set-reduce-motion')?.addEventListener('change', (e) => {
    applyReduceMotion(Boolean(e.target?.checked));
  });

  document.getElementById('set-autostart')?.addEventListener('change', persistCurrentSettings);
  document.getElementById('set-tray')?.addEventListener('change', persistCurrentSettings);
  document.getElementById('set-min-launch')?.addEventListener('change', persistCurrentSettings);
  document.getElementById('set-restore-close')?.addEventListener('change', persistCurrentSettings);

  const autostartBadge = document.getElementById('set-autostart-apps-badge');
  const autostartPopover = document.getElementById('autostart-apps-popover');
  autostartBadge?.addEventListener('mouseenter', () => {
    showAutostartPopover(autostartBadge);
  });
  autostartBadge?.addEventListener('mouseleave', scheduleHideAutostartPopover);
  autostartPopover?.addEventListener('mouseenter', () => {
    if (autostartPopoverHideTimer) {
      clearTimeout(autostartPopoverHideTimer);
      autostartPopoverHideTimer = null;
    }
  });
  autostartPopover?.addEventListener('mouseleave', scheduleHideAutostartPopover);
  modalSettings?.querySelector('.overlay-body')?.addEventListener('scroll', hideAutostartPopover, {
    passive: true,
  });

  document.getElementById('btn-global-hotkey-record')?.addEventListener('click', async (e) => {
    e.stopPropagation();
    const btn = e.currentTarget;

    if (!state.pendingGlobalHotkey && !recordingHotkey) {
      btn?.blur();
      try {
        const normalized = await invoke('set_global_hotkey', { hotkey: 'Ctrl+Alt+H' });
        state.pendingGlobalHotkey = normalized || 'Ctrl+Alt+H';
        if (state.appConfig) state.appConfig.global_hotkey = state.pendingGlobalHotkey;
        updateHotkeyUIState(state.pendingGlobalHotkey);
        showToast(
          t('toasts.hotkey_saved', { hotkey: formatHotkeyDisplay(state.pendingGlobalHotkey) })
        );
      } catch (err) {
        showToast(t('toasts.hotkey_error', { err: formatBackendError(err) }), true);
      }
      return;
    }

    if (recordingHotkey) {
      cancelHotkeyRecording();
    } else {
      startHotkeyRecording();
    }
  });

  window.addEventListener('blur', () => {
    if (recordingHotkey) {
      cancelHotkeyRecording();
    }
  });

  document.getElementById('btn-global-hotkey-clear')?.addEventListener('click', async (e) => {
    e.stopPropagation();
    recordingHotkey = false;
    e.currentTarget?.blur();
    try {
      const normalized = await invoke('set_global_hotkey', { hotkey: '' });
      state.pendingGlobalHotkey = normalized || '';
      if (state.appConfig) state.appConfig.global_hotkey = '';
      updateHotkeyUIState('');
      showToast(t('toasts.hotkey_cleared'));
    } catch (err) {
      setGlobalHotkeySuspended(false);
      showToast(t('toasts.hotkey_error', { err: formatBackendError(err) }), true);
    }
  });

  themeModeSwitcher?.querySelectorAll('.mode-seg-btn').forEach((btn) => {
    btn.addEventListener('click', (e) => {
      const mode = btn.dataset.modeVal || btn.dataset.mode;
      if (mode) applyThemeMode(mode, e);
    });
  });

  langSwitcher?.querySelectorAll('.mode-seg-btn').forEach((btn) => {
    btn.addEventListener('click', () => {
      const lang = btn.dataset.langVal;
      if (lang) applyLanguage(lang);
    });
  });

  document.getElementById('btn-about-welcome')?.addEventListener('click', () => {
    openWelcomeModal();
  });
  document.getElementById('btn-close-welcome')?.addEventListener('click', () => {
    closeWelcomeModal({ save: true, showToastMsg: false });
  });
  document.getElementById('btn-welcome-start')?.addEventListener('click', () => {
    closeWelcomeModal({ save: true, showToastMsg: true });
  });
  modalWelcome?.addEventListener('mousedown', (e) => {
    if (e.target === modalWelcome) closeWelcomeModal({ save: true, showToastMsg: false });
  });

  welcomeLangPicker?.querySelectorAll('[data-welcome-lang]').forEach((card) => {
    card.addEventListener('click', () => {
      const lang = card.dataset.welcomeLang;
      if (lang) applyLanguage(lang);
    });
  });

  bindThemeRadioGroup(welcomeThemePicker, 'data-welcome-theme');

  welcomeModePicker?.querySelectorAll('[data-welcome-mode]').forEach((btn) => {
    btn.addEventListener('click', (e) => {
      const mode = btn.dataset.welcomeMode;
      if (mode) applyThemeMode(mode, e);
    });
  });
}
