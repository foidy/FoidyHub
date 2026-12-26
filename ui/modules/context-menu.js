import { escapeHtml, formatBackendError, getAppIconSrc, invoke, state, t } from './state.js';
import { showToast } from './toast.js';
import { showCustomConfirm } from './modals.js';
import { updateAutostartBadge } from './settings.js';
import {
  fetchAppsCatalog,
  launchTargetApp,
  renderCards,
  requestCancelInstall,
  startInstall,
  stopTargetApp,
  syncTrayMenu,
} from './catalog.js';

let activeContextMenuApp = null;

export function hideContextMenu() {
  const contextMenuEl = document.getElementById('app-context-menu');
  if (!contextMenuEl) return;
  contextMenuEl.classList.add('hidden');
  contextMenuEl.setAttribute('aria-hidden', 'true');
  contextMenuEl.style.visibility = '';
  contextMenuEl.style.animation = '';
  contextMenuEl.innerHTML = '';
  activeContextMenuApp = null;
  document.querySelectorAll('.card-more-btn.active').forEach((b) => b.classList.remove('active'));
}

export function showContextMenu(app, x, y, alignRight = false, triggerBtn = null) {
  const contextMenuEl = document.getElementById('app-context-menu');
  if (!contextMenuEl || !app) return;

  if (
    triggerBtn &&
    activeContextMenuApp &&
    activeContextMenuApp.id === app.id &&
    !contextMenuEl.classList.contains('hidden')
  ) {
    hideContextMenu();
    return;
  }

  hideContextMenu();
  if (triggerBtn) triggerBtn.classList.add('active');
  activeContextMenuApp = app;

  const isInstalling = state.installingProgress[app.id] !== undefined;
  const isCancelling = isInstalling && state.cancellingApps.has(app.id);
  const isInstalled = Boolean(app.is_installed);
  const isCorrupted = Boolean(app.is_corrupted);
  const isRunning = Boolean(app.is_running);
  const hasUpdate = Boolean(isInstalled && app.has_update && !isCorrupted);
  const isCompatible = Boolean(app.hub_compatible);
  const isAutostart = Boolean(app.is_autostart);
  const isFavorite = Boolean(app.is_favorite);
  const iconSrc = getAppIconSrc(app);

  const statusBadgeText = isRunning
    ? t('card.status_running')
    : isInstalling
      ? isCancelling
        ? t('card.status_cancelling')
        : t('card.status_installing')
      : isCorrupted
        ? t('card.status_corrupted')
        : isInstalled
          ? hasUpdate
            ? t('card.status_update')
            : t('card.status_installed')
          : t('card.status_available');

  let html = `
    <div class="context-menu-header">
      <img src="${escapeHtml(iconSrc)}" class="context-menu-header-icon" alt="">
      <div class="context-menu-header-info">
        <span class="context-menu-header-name">${escapeHtml(app.name)}</span>
        <div class="context-menu-header-meta">
          <span>v${escapeHtml((app.installed_version || app.version || '').replace(/^v/, ''))}</span>
          <span class="context-menu-header-badge">${escapeHtml(statusBadgeText)}</span>
        </div>
      </div>
    </div>
  `;

  if (!isCompatible) {
    html += `
      <button class="context-menu-item disabled" type="button">
        <div class="context-menu-item-left">
          <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round">
            <circle cx="12" cy="12" r="10" />
            <line x1="12" y1="8" x2="12" y2="12" />
            <line x1="12" y1="16" x2="12.01" y2="16" />
          </svg>
          <span>${escapeHtml(t('card.action_incompatible'))}</span>
        </div>
      </button>
    `;
  } else if (isInstalling) {
    html += `
      <button class="context-menu-item ${isCancelling ? 'disabled' : 'danger'}" type="button" ${isCancelling ? 'disabled' : 'data-action="cancel_install"'}>
        <div class="context-menu-item-left">
          <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round">
            <circle cx="12" cy="12" r="10" />
            <line x1="15" y1="9" x2="9" y2="15" />
            <line x1="9" y1="9" x2="15" y2="15" />
          </svg>
          <span>${escapeHtml(isCancelling ? t('card.action_cancelling') : t('context_menu.cancel_install'))}</span>
        </div>
      </button>
    `;
  } else if (isRunning) {
    html += `
      <button class="context-menu-item danger" type="button" data-action="stop">
        <div class="context-menu-item-left">
          <svg width="14" height="14" viewBox="0 0 24 24" fill="currentColor">
            <rect x="5" y="5" width="14" height="14" rx="2.5" />
          </svg>
          <span>${escapeHtml(t('context_menu.stop'))}</span>
        </div>
      </button>
    `;
  } else if (isCorrupted) {
    html += `
      <button class="context-menu-item warning" type="button" data-action="repair">
        <div class="context-menu-item-left">
          <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round">
            <path d="M14.7 6.3a1 1 0 0 0 0 1.4l1.6 1.6a1 1 0 0 0 1.4 0l3.77-3.77a6 6 0 0 1-7.94 7.94l-6.91 6.91a2.12 2.12 0 0 1-3-3l6.91-6.91a6 6 0 0 1 7.94-7.94l-3.76 3.76z"/>
          </svg>
          <span>${escapeHtml(t('context_menu.repair'))}</span>
        </div>
      </button>
    `;
  } else if (isInstalled) {
    if (hasUpdate) {
      html += `
        <button class="context-menu-item primary" type="button" data-action="update">
          <div class="context-menu-item-left">
            <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round">
              <path d="M21.5 2v6h-6" />
              <path d="M21.34 15.57a10 10 0 1 1-.57-8.38l5.67-5.67" />
            </svg>
            <span>${escapeHtml(t('context_menu.update'))}</span>
          </div>
        </button>
      `;
    }
    html += `
      <button class="context-menu-item primary" type="button" data-action="run">
        <div class="context-menu-item-left">
          <svg width="14" height="14" viewBox="0 0 24 24" fill="currentColor">
            <polygon points="5 3 19 12 5 21 5 3" />
          </svg>
          <span>${escapeHtml(t('context_menu.run'))}</span>
        </div>
      </button>
    `;
  } else {
    html += `
      <button class="context-menu-item primary" type="button" data-action="install">
        <div class="context-menu-item-left">
          <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round">
            <path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4" />
            <path d="M7 10l5 5 5-5" />
            <path d="M12 15V3" />
          </svg>
          <span>${escapeHtml(t('context_menu.install'))}</span>
        </div>
      </button>
    `;
  }

  html += '<div class="context-menu-divider"></div>';

  if (isInstalled) {
    html += `
      <button class="context-menu-item" type="button" data-action="open_folder">
        <div class="context-menu-item-left">
          <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
            <path d="M22 19a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h5l2 3h9a2 2 0 0 1 2 2z" />
          </svg>
          <span>${escapeHtml(t('context_menu.open_folder'))}</span>
        </div>
      </button>
    `;

    const checkmarkSVG = isAutostart
      ? `<svg class="context-menu-check" width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5" stroke-linecap="round" stroke-linejoin="round"><polyline points="20 6 9 17 4 12" /></svg>`
      : '';
    const autostartLabel = isAutostart
      ? t('context_menu.autostart_disable')
      : t('context_menu.autostart_enable');

    html += `
      <button class="context-menu-item" type="button" data-action="toggle_autostart">
        <div class="context-menu-item-left">
          <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round">
            <polygon points="13 2 3 14 12 14 11 22 21 10 12 10 13 2" />
          </svg>
          <span>${escapeHtml(autostartLabel)}</span>
        </div>
        ${checkmarkSVG}
      </button>
    `;
  }

  const favLabel = isFavorite ? t('context_menu.favorite_remove') : t('context_menu.favorite_add');
  const favCheck = isFavorite
    ? `<svg class="context-menu-check" width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5" stroke-linecap="round" stroke-linejoin="round"><polyline points="20 6 9 17 4 12" /></svg>`
    : '';
  html += `
    <button class="context-menu-item" type="button" data-action="toggle_favorite">
      <div class="context-menu-item-left">
        <svg width="14" height="14" viewBox="0 0 24 24" fill="${isFavorite ? 'currentColor' : 'none'}" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
          <polygon points="12 2 15.09 8.26 22 9.27 17 14.14 18.18 21.02 12 17.77 5.82 21.02 7 14.14 2 9.27 8.91 8.26 12 2" />
        </svg>
        <span>${escapeHtml(favLabel)}</span>
      </div>
      ${favCheck}
    </button>
  `;

  if (app.url) {
    html += `
      <button class="context-menu-item" type="button" data-action="open_url">
        <div class="context-menu-item-left">
          <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round">
            <path d="M15 3h6v6" />
            <path d="M10 14 21 3" />
            <path d="M18 13v6a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h6" />
          </svg>
          <span>${escapeHtml(t('context_menu.open_url'))}</span>
        </div>
      </button>
    `;
  }

  if (app.changelog_url) {
    html += `
      <button class="context-menu-item" type="button" data-action="open_changelog">
        <div class="context-menu-item-left">
          <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
            <path d="M3 12a9 9 0 1 0 9-9 9.75 9.75 0 0 0-6.74 2.74L3 8" />
            <path d="M3 3v5h5" />
            <path d="M12 7v5l4 2" />
          </svg>
          <span>${escapeHtml(t('context_menu.open_changelog'))}</span>
        </div>
      </button>
    `;
  }

  if (app.license_url) {
    html += `
      <button class="context-menu-item" type="button" data-action="open_license">
        <div class="context-menu-item-left">
          <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
            <path d="M14 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8z" />
            <polyline points="14 2 14 8 20 8" />
            <line x1="16" y1="13" x2="8" y2="13" />
            <line x1="16" y1="17" x2="8" y2="17" />
          </svg>
          <span>${escapeHtml(t('context_menu.open_license'))}</span>
        </div>
      </button>
    `;
  }

  if (app.notice_url) {
    html += `
      <button class="context-menu-item" type="button" data-action="open_notice">
        <div class="context-menu-item-left">
          <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
            <circle cx="12" cy="12" r="10" />
            <line x1="12" y1="16" x2="12" y2="12" />
            <line x1="12" y1="8" x2="12.01" y2="8" />
          </svg>
          <span>${escapeHtml(t('context_menu.open_notice'))}</span>
        </div>
      </button>
    `;
  }

  if (isInstalled && !isInstalling && !isRunning) {
    html += '<div class="context-menu-divider"></div>';
    html += `
      <button class="context-menu-item danger" type="button" data-action="uninstall">
        <div class="context-menu-item-left">
          <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round">
            <path d="M3 6h18" />
            <path d="M19 6v14a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2V6" />
            <path d="M8 6V4a2 2 0 0 1 2-2h4a2 2 0 0 1 2 2v2" />
            <line x1="10" y1="11" x2="10" y2="17" />
            <line x1="14" y1="11" x2="14" y2="17" />
          </svg>
          <span>${escapeHtml(t('context_menu.uninstall'))}</span>
        </div>
      </button>
    `;
  }

  contextMenuEl.style.visibility = 'hidden';
  contextMenuEl.style.animation = 'none';
  contextMenuEl.innerHTML = html;
  contextMenuEl.classList.remove('hidden');
  contextMenuEl.setAttribute('aria-hidden', 'false');

  const headerIcon = contextMenuEl.querySelector('.context-menu-header-icon');
  if (headerIcon) {
    headerIcon.addEventListener(
      'error',
      () => {
        if (!headerIcon.src.endsWith('assets/foidyhub.ico')) {
          headerIcon.src = 'assets/foidyhub.ico';
        }
      },
      { once: true }
    );
  }

  const menuWidth = contextMenuEl.offsetWidth || 230;
  const menuHeight = contextMenuEl.offsetHeight || 250;

  let posX = alignRight ? x - menuWidth : x;
  let posY = y;

  if (posX + menuWidth > window.innerWidth - 8) {
    posX = window.innerWidth - menuWidth - 8;
  }
  if (posX < 8) posX = 8;

  if (posY + menuHeight > window.innerHeight - 8) {
    posY = Math.max(8, alignRight ? y - menuHeight - 30 : posY - menuHeight);
  }

  contextMenuEl.style.left = `${Math.round(posX)}px`;
  contextMenuEl.style.top = `${Math.round(posY)}px`;
  contextMenuEl.style.visibility = '';
  void contextMenuEl.offsetWidth;
  contextMenuEl.style.animation = '';

  contextMenuEl.querySelectorAll('.context-menu-item').forEach((item) => {
    item.addEventListener('click', (e) => {
      e.stopPropagation();
      const action = item.dataset.action;
      hideContextMenu();
      if (action) handleContextMenuAction(action, app);
    });
  });
}

async function handleContextMenuAction(action, app) {
  if (!app) return;
  switch (action) {
    case 'run':
      launchTargetApp(app);
      break;
    case 'stop':
      stopTargetApp(app.id);
      break;
    case 'repair':
    case 'update':
    case 'install':
      startInstall(app.id);
      break;
    case 'cancel_install':
      await requestCancelInstall(app.id);
      break;
    case 'open_folder':
      try {
        await invoke('open_app_folder', { appId: app.id });
      } catch (err) {
        console.error('Ошибка открытия папки:', err);
      }
      break;
    case 'toggle_autostart':
      try {
        const isAutostart = await invoke('toggle_app_autostart', { appId: app.id });
        app.is_autostart = isAutostart;
        if (state.appConfig) {
          if (!Array.isArray(state.appConfig.autostart_apps)) state.appConfig.autostart_apps = [];
          if (isAutostart) {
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
          isAutostart
            ? t('toasts.autostart_on', { name: app.name })
            : t('toasts.autostart_off', { name: app.name })
        );
      } catch (err) {
        showToast(t('toasts.autostart_error', { err: formatBackendError(err) }), true);
      }
      break;
    case 'toggle_favorite':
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
        showToast(
          isFav
            ? t('toasts.fav_added', { name: app.name })
            : t('toasts.fav_removed', { name: app.name })
        );
        syncTrayMenu();
        renderCards();
      } catch (err) {
        showToast(t('toasts.fav_error', { err: formatBackendError(err) }), true);
      }
      break;
    case 'open_url':
      if (app.url) {
        invoke('open_external_url', { url: app.url }).catch(() => {});
      }
      break;
    case 'open_changelog':
      if (app.changelog_url) {
        invoke('open_external_url', { url: app.changelog_url }).catch(() => {});
      }
      break;
    case 'open_license':
      if (app.license_url) {
        invoke('open_external_url', { url: app.license_url }).catch(() => {});
      }
      break;
    case 'open_notice':
      if (app.notice_url) {
        invoke('open_external_url', { url: app.notice_url }).catch(() => {});
      }
      break;
    case 'uninstall': {
      if (!app || app.is_running) {
        showToast(t('errors.cannot_uninstall_running'), true);
        return;
      }
      const appName = app.name || t('confirm.this_app');
      const confirmed = await showCustomConfirm({
        title: t('confirm.uninstall_title'),
        message: `${t('confirm.uninstall_message')} (${appName})`,
        submessage: t('confirm.uninstall_submessage'),
        okText: t('confirm.uninstall_ok'),
        cancelText: t('confirm.cancel'),
      });
      if (!confirmed) return;
      try {
        await invoke('uninstall_app', { appId: app.id });
        showToast(t('toasts.app_uninstalled', { name: appName }));
        await fetchAppsCatalog({ silent: true });
      } catch (err) {
        showToast(t('toasts.uninstall_error', { err: formatBackendError(err) }), true);
      }
      break;
    }
    default:
      break;
  }
}

export function setupContextMenu() {
  const contextMenuEl = document.getElementById('app-context-menu');
  const scrollContainer = document.querySelector('.cards-scroll-container');
  const appsGrid = document.getElementById('apps-grid');

  document.addEventListener('contextmenu', (e) => {
    e.preventDefault();
    if (e.target.closest('#app-context-menu')) return;

    const card = e.target.closest('.app-card');
    if (card) {
      const id = card.dataset.id;
      const app = state.allApps.find((a) => a.id === id);
      if (app) {
        showContextMenu(app, e.clientX, e.clientY, false);
        return;
      }
    }
    hideContextMenu();
  });

  document.addEventListener('pointerdown', (e) => {
    if (!contextMenuEl || contextMenuEl.classList.contains('hidden')) return;
    if (e.button === 2) return;
    if (!e.target.closest('#app-context-menu') && !e.target.closest('.btn-action-more')) {
      hideContextMenu();
    }
  });

  const handleCatalogScroll = () => {
    if (contextMenuEl && !contextMenuEl.classList.contains('hidden')) {
      hideContextMenu();
    }
  };

  if (scrollContainer) {
    scrollContainer.addEventListener('scroll', handleCatalogScroll, { passive: true });
  }
  if (appsGrid && appsGrid !== scrollContainer) {
    appsGrid.addEventListener('scroll', handleCatalogScroll, { passive: true });
  }

  window.addEventListener('resize', () => {
    if (contextMenuEl && !contextMenuEl.classList.contains('hidden')) {
      hideContextMenu();
    }
  });
}
