import { invoke, state, t } from './state.js';
import { showToast } from './toast.js';
import { showCustomConfirm } from './modals.js';
import { populateCategoryDropdown, updateDropdownLabels, updateFilterBadge } from './filters.js';
import { openSettingsModal } from './settings.js';
import { fetchAppsCatalog, launchTargetApp, renderCards, startInstall } from './catalog.js';

let lastHandledDeepLink = '';
let lastHandledDeepLinkAt = 0;

function safeDecodeSegment(segment) {
  try {
    return decodeURIComponent(segment);
  } catch (_) {
    return segment;
  }
}

function parseFoidyHubUrl(rawUrl) {
  if (!rawUrl || typeof rawUrl !== 'string') return null;
  let url = rawUrl.trim();
  if ((url.startsWith('"') && url.endsWith('"')) || (url.startsWith("'") && url.endsWith("'"))) {
    url = url.slice(1, -1).trim();
  }
  const prefix = 'foidyhub://';
  if (!url.toLowerCase().startsWith(prefix)) return null;

  let path = url.slice(prefix.length).trim();
  path = path.replace(/\\/g, '/');
  path = path.split('?')[0].split('#')[0].replace(/\/+$/, '');

  const parts = path.split('/').filter(Boolean);
  if (parts.length === 0) {
    return { action: 'home' };
  }

  const first = parts[0].toLowerCase();
  if (first === 'settings') {
    return { action: 'settings' };
  }

  if (first === 'run' && parts[1]) {
    return {
      action: 'run',
      appId: safeDecodeSegment(parts[1]).trim().toLowerCase(),
    };
  }

  if (first === 'install' && parts[1]) {
    return {
      action: 'install',
      appId: safeDecodeSegment(parts[1]).trim().toLowerCase(),
    };
  }

  if (first === 'app' && parts[1]) {
    const appId = safeDecodeSegment(parts[1]).trim().toLowerCase();
    const sub = parts[2] ? parts[2].toLowerCase() : 'view';
    if (sub === 'install') return { action: 'install', appId };
    if (sub === 'run') return { action: 'run', appId };
    return { action: 'view', appId };
  }

  return null;
}

export async function checkPendingDeepLink() {
  try {
    const link = await invoke('get_pending_deep_link');
    if (link) {
      await handleDeepLink(link);
    }
  } catch (err) {
    console.warn('[DeepLink] Error fetching pending link:', err);
  }
}

export async function handleDeepLink(rawUrl) {
  const parsed = parseFoidyHubUrl(rawUrl);
  if (!parsed) return;

  const normalizedKey = `${parsed.action}:${parsed.appId || ''}`;
  const now = Date.now();
  if (normalizedKey === lastHandledDeepLink && now - lastHandledDeepLinkAt < 1500) {
    return;
  }
  lastHandledDeepLink = normalizedKey;
  lastHandledDeepLinkAt = now;

  const searchInput = document.getElementById('search-input');
  const btnClearSearch = document.getElementById('btn-search-clear');
  const checkboxFavorites = document.getElementById('filter-favorites');
  const checkboxHideIncompatible = document.getElementById('filter-hide-incompatible');

  if (parsed.action === 'settings') {
    openSettingsModal();
    return;
  }

  if (parsed.action === 'home') {
    if (searchInput) searchInput.value = '';
    btnClearSearch?.classList.add('hidden');
    state.selectedCategory = 'all';
    state.filterFavoritesOnly = false;
    if (checkboxFavorites) checkboxFavorites.checked = false;
    populateCategoryDropdown();
    updateDropdownLabels();
    updateFilterBadge();
    renderCards();
    return;
  }

  if (!state.allApps || state.allApps.length === 0) {
    await fetchAppsCatalog();
  }

  const targetApp = state.allApps.find((a) => (a.id || '').toLowerCase() === parsed.appId);
  if (!targetApp) {
    showToast(t('toasts.app_not_found', { id: parsed.appId }), true);
    return;
  }

  let needsRerender = false;
  if (searchInput && searchInput.value) {
    searchInput.value = '';
    btnClearSearch?.classList.add('hidden');
    needsRerender = true;
  }
  if (state.selectedCategory !== 'all') {
    state.selectedCategory = 'all';
    populateCategoryDropdown();
    updateDropdownLabels();
    needsRerender = true;
  }
  if (state.filterFavoritesOnly) {
    state.filterFavoritesOnly = false;
    if (checkboxFavorites) checkboxFavorites.checked = false;
    updateFilterBadge();
    needsRerender = true;
  }
  if (state.filterHideIncompatible) {
    state.filterHideIncompatible = false;
    if (checkboxHideIncompatible) checkboxHideIncompatible.checked = false;
    updateFilterBadge();
    needsRerender = true;
  }
  if (needsRerender) {
    renderCards();
  }

  setTimeout(() => {
    const safeId =
      typeof CSS !== 'undefined' && typeof CSS.escape === 'function'
        ? CSS.escape(targetApp.id)
        : String(targetApp.id).replace(/["\\]/g, '\\$&');
    const el = document.querySelector(`[data-id="${safeId}"]`);
    if (el) {
      const reduceMotion = Boolean(
        typeof window !== 'undefined' &&
          (window.ThemeManager?.isReducedMotion?.() ||
            (window.matchMedia &&
              window.matchMedia('(prefers-reduced-motion: reduce)').matches))
      );
      el.scrollIntoView({ behavior: reduceMotion ? 'auto' : 'smooth', block: 'center' });
      el.classList.add('card-deeplink-highlight');
      setTimeout(() => el.classList.remove('card-deeplink-highlight'), 1900);
    }
  }, 100);

  if (parsed.action === 'run' || parsed.action === 'install') {
    if (!targetApp.hub_compatible) {
      showToast(
        t('card.status_incompatible', { version: targetApp.required_hub_version || '1.0.0' }),
        true
      );
      return;
    }
  }

  if (parsed.action === 'run') {
    if (targetApp.is_installed && !targetApp.is_corrupted) {
      const confirmed = await showCustomConfirm({
        title: t('confirm.deep_link_run_title'),
        message: t('confirm.deep_link_run_message', { name: targetApp.name }),
        submessage: t('confirm.deep_link_run_submessage'),
        okText: t('confirm.deep_link_run_ok'),
        cancelText: t('confirm.cancel'),
        icon: 'launch',
        variant: 'primary',
      });
      if (confirmed) await launchTargetApp(targetApp);
    } else if (targetApp.is_corrupted) {
      const confirmed = await showCustomConfirm({
        title: t('card.status_corrupted'),
        message: t('card.tooltip_repair'),
        submessage: `${targetApp.name} (${t('card.action_repair')})`,
        okText: t('card.action_repair'),
        cancelText: t('confirm.cancel'),
        icon: 'install',
        variant: 'primary',
      });
      if (confirmed) await startInstall(targetApp.id);
    } else {
      const confirmed = await showCustomConfirm({
        title: t('confirm.deep_link_install_title'),
        message: t('confirm.deep_link_install_message', { name: targetApp.name }),
        submessage: t('confirm.deep_link_install_submessage'),
        okText: t('confirm.deep_link_install_ok'),
        cancelText: t('confirm.cancel'),
        icon: 'install',
        variant: 'primary',
      });
      if (confirmed) await startInstall(targetApp.id);
    }
  } else if (parsed.action === 'install') {
    if (targetApp.is_corrupted) {
      const confirmed = await showCustomConfirm({
        title: t('card.status_corrupted'),
        message: t('card.tooltip_repair'),
        submessage: `${targetApp.name} (${t('card.action_repair')})`,
        okText: t('card.action_repair'),
        cancelText: t('confirm.cancel'),
        icon: 'install',
        variant: 'primary',
      });
      if (confirmed) await startInstall(targetApp.id);
    } else if (targetApp.is_installed) {
      showToast(t('toasts.app_already_installed', { name: targetApp.name }));
    } else {
      const confirmed = await showCustomConfirm({
        title: t('confirm.deep_link_install_title'),
        message: t('confirm.deep_link_install_message', { name: targetApp.name }),
        submessage: t('confirm.deep_link_install_submessage'),
        okText: t('confirm.deep_link_install_ok'),
        cancelText: t('confirm.cancel'),
        icon: 'install',
        variant: 'primary',
      });
      if (confirmed) await startInstall(targetApp.id);
    }
  }
}
