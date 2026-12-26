import {
  escapeHtml,
  formatBackendError,
  formatNumber,
  formatSpeed,
  getAppCategory,
  getAppDescription,
  getAppIconSrc,
  getCurrentLanguage,
  getUpdatableApps,
  invoke,
  isAccessDeniedError,
  isCancelledError,
  state,
  t,
} from './state.js';
import { prepareSearchQuery, scoreAppMatch, warmSearchIndex } from './search.js';
import { showToast } from './toast.js';
import {
  openHubUpdateModal,
  setHubUpdateDownloadingState,
  setHubUpdateErrorUI,
  showCustomConfirm,
} from './modals.js';
import { populateCategoryDropdown } from './filters.js';

let hideContextMenuCb = () => {};
let openContextMenuCb = () => {};
let hasExecutedAutostart = false;
let isGridDelegationBound = false;
let isPollInFlight = false;

const activeFlipAnimations = new Set();
const activeExitGhosts = new Set();
const FLIP_EASE = 'cubic-bezier(0.22, 1, 0.36, 1)';
const FLIP_DURATION = 265;
const COLLAPSED_SECTIONS_KEY = 'foidy_collapsed_catalog_sections';
const collapsedCatalogSections = new Set(
  (() => {
    try {
      const saved = JSON.parse(localStorage.getItem(COLLAPSED_SECTIONS_KEY) || '[]');
      return Array.isArray(saved) ? saved : [];
    } catch (_) {
      return [];
    }
  })()
);

function saveCollapsedCatalogSections() {
  try {
    localStorage.setItem(
      COLLAPSED_SECTIONS_KEY,
      JSON.stringify(Array.from(collapsedCatalogSections))
    );
  } catch (_) {}
}
const STAR_ICON_SVG = `
  <svg class="star-icon" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
    <polygon class="star-fill" points="12 2 15.09 8.26 22 9.27 17 14.14 18.18 21.02 12 17.77 5.82 21.02 7 14.14 2 9.27 8.91 8.26 12 2" fill="currentColor" stroke="none" />
    <polygon class="star-outline" points="12 2 15.09 8.26 22 9.27 17 14.14 18.18 21.02 12 17.77 5.82 21.02 7 14.14 2 9.27 8.91 8.26 12 2" fill="none" />
  </svg>
`.trim();
const STANDALONE_ICON_SVG = `
  <svg width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.1" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
    <rect x="3" y="4" width="18" height="16" rx="2.5" />
    <line x1="3" y1="9" x2="21" y2="9" />
  </svg>
`.trim();
const ADMIN_ICON_SVG = `
  <svg width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.1" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
    <path d="M12 22s8-4 8-10V5l-8-3-8 3v7c0 6 8 10 8 10z" />
    <path d="M12 3v18.5" />
    <path d="M4.5 11h15" />
  </svg>
`.trim();
const AUTOSTART_ICON_SVG = `
  <svg width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
    <polygon points="13 2 3 14 12 14 11 22 21 10 12 10 13 2" />
  </svg>
`.trim();

function prefersReducedMotion() {
  if (typeof window !== 'undefined' && window.ThemeManager?.isReducedMotion?.()) {
    return true;
  }
  return Boolean(
    typeof window !== 'undefined' &&
      window.matchMedia &&
      window.matchMedia('(prefers-reduced-motion: reduce)').matches
  );
}

function trackFlipAnimation(anim) {
  if (!anim) return;
  activeFlipAnimations.add(anim);
  const cleanup = () => activeFlipAnimations.delete(anim);
  anim.onfinish = cleanup;
  anim.oncancel = cleanup;
}

function cancelActiveFlipAnimations() {
  for (const anim of activeFlipAnimations) {
    try {
      anim.cancel();
    } catch (_) {}
  }
  activeFlipAnimations.clear();
}

function clearExitGhosts() {
  for (const ghost of activeExitGhosts) {
    ghost.remove();
  }
  activeExitGhosts.clear();
}

export function setCatalogContextMenuHooks({ hide, show }) {
  if (hide) hideContextMenuCb = hide;
  if (show) openContextMenuCb = show;
}

export async function syncTrayMenu() {
  try {
    const entries = state.allApps.map((a) => ({
      id: a.id,
      name: a.name,
      is_installed: Boolean(a.is_installed),
      is_favorite: Boolean(a.is_favorite),
      is_running: Boolean(a.is_running),
      is_corrupted: Boolean(a.is_corrupted),
      requires_admin: Boolean(a.requires_admin),
      has_update: Boolean(a.has_update),
      hub_compatible: Boolean(a.hub_compatible),
    }));
    await invoke('sync_tray_menu', {
      apps: entries,
      language: getCurrentLanguage(),
    });
  } catch (_) {
  }
}

export function updateUpdateAllBanner() {
  const banner = document.getElementById('apps-update-all-banner');
  const titleEl = document.getElementById('apps-update-all-title');
  const subtitleEl = document.getElementById('apps-update-all-subtitle');
  const btnAction = document.getElementById('btn-apps-update-all');
  const btnCancel = document.getElementById('btn-apps-update-all-cancel');
  if (!banner) return;

  const updatable = getUpdatableApps();

  if (state.batchUpdating) {
    banner.classList.remove('hidden');
    if (btnAction) btnAction.disabled = true;
    btnCancel?.classList.remove('hidden');
    return;
  }

  if (btnAction) {
    btnAction.disabled = false;
    btnAction.textContent = t('banner.update_all_btn');
  }
  btnCancel?.classList.add('hidden');

  if (updatable.length >= 2) {
    const names = updatable.slice(0, 3).map((a) => a.name).join(', ');
    const more = updatable.length > 3 ? ` +${formatNumber(updatable.length - 3)}` : '';
    if (titleEl) {
      titleEl.textContent = t('banner.update_all_title', { count: updatable.length });
    }
    if (subtitleEl) {
      subtitleEl.textContent = `${names}${more}`;
    }
    banner.classList.remove('hidden');
  } else {
    banner.classList.add('hidden');
  }
}

export async function loadCachedCatalogFirst() {
  try {
    const cached = (await invoke('get_cached_apps')) || [];
    if (cached.length > 0) {
      state.allApps = cached;
      warmSearchIndex(state.allApps);
      populateCategoryDropdown();
      renderCards();
      syncTrayMenu();
      return true;
    }
  } catch (_) {
  }
  return false;
}

export async function fetchAppsCatalog({ silent = false } = {}) {
  const appsGrid = document.getElementById('apps-grid');
  try {
    const fresh = (await invoke('get_apps')) || [];
    state.allApps = fresh;
    warmSearchIndex(state.allApps);
    populateCategoryDropdown();
    renderCards();
    syncTrayMenu();
  } catch (e) {
    if (!silent && state.allApps.length === 0 && appsGrid) {
      appsGrid.innerHTML = `
        <div class="empty-loading">
          <div class="empty-error-title">
            <svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
              <path d="m21.73 18-8-14a2 2 0 0 0-3.48 0l-8 14A2 2 0 0 0 4 21h16a2 2 0 0 0 1.73-3Z" />
              <line x1="12" y1="9" x2="12" y2="13" />
              <line x1="12" y1="17" x2="12.01" y2="17" />
            </svg>
            <p>${escapeHtml(t('catalog.load_error_title'))}</p>
          </div>
          <span class="empty-error-details">${escapeHtml(formatBackendError(e))}</span>
          <button id="btn-retry-catalog" class="btn-secondary-purple" type="button">${escapeHtml(t('catalog.retry'))}</button>
        </div>
      `;
      document.getElementById('btn-retry-catalog')?.addEventListener('click', () => {
        appsGrid.innerHTML = `
          <div class="empty-loading">
            <div class="spinner"></div>
            <span>${escapeHtml(t('catalog.loading'))}</span>
          </div>
        `;
        fetchAppsCatalog();
      });
    }
  }
}

function getCardRenderSignature(app, viewMode) {
  const isInstalling = state.installingProgress[app.id] !== undefined;
  const isCancelling = state.cancellingApps.has(app.id);
  const progress = isInstalling ? state.installingProgress[app.id] || 0 : '';
  const speed = isInstalling ? state.installingSpeed[app.id] || '' : '';
  return JSON.stringify([
    viewMode,
    getCurrentLanguage(),
    app.id,
    app.name,
    app.version,
    app.installed_version,
    Boolean(app.is_installed),
    Boolean(app.is_running),
    Boolean(app.is_corrupted),
    Boolean(app.has_update),
    Boolean(app.hub_compatible),
    app.required_hub_version || '',
    Boolean(app.is_favorite),
    Boolean(app.is_autostart),
    Boolean(app.is_standalone),
    Boolean(app.requires_admin),
    app.url || '',
    app.changelog_url || '',
    app.license_url || '',
    app.notice_url || '',
    getAppCategory(app),
    getAppDescription(app),
    getAppIconSrc(app),
    isInstalling,
    isCancelling,
    progress,
    speed,
  ]);
}

function createElementFromHTML(html) {
  const tpl = document.createElement('template');
  tpl.innerHTML = html.trim();
  return tpl.content.firstElementChild;
}

function createOrPatchCardElement(existingCard, app, viewMode) {
  const signature = getCardRenderSignature(app, viewMode);
  if (existingCard && existingCard.dataset.renderKey === signature) {
    return existingCard;
  }

  const freshEl = createElementFromHTML(createCardHTML(app));
  freshEl.dataset.renderKey = signature;
  freshEl.dataset.viewMode = viewMode;

  if (!existingCard) {
    return freshEl;
  }

  const keepHighlight = existingCard.classList.contains('card-deeplink-highlight');
  const prevImg = existingCard.querySelector('.card-icon, .list-icon');
  const nextImg = freshEl.querySelector('.card-icon, .list-icon');

  existingCard.className = freshEl.className;
  if (keepHighlight) {
    existingCard.classList.add('card-deeplink-highlight');
  }
  const nextTooltip = freshEl.getAttribute('data-tooltip');
  if (nextTooltip) {
    existingCard.setAttribute('data-tooltip', nextTooltip);
  } else {
    existingCard.removeAttribute('data-tooltip');
  }
  existingCard.dataset.renderKey = signature;
  existingCard.dataset.viewMode = viewMode;

  if (
    prevImg &&
    nextImg &&
    prevImg.getAttribute('src') === nextImg.getAttribute('src') &&
    prevImg.complete &&
    prevImg.naturalWidth > 0
  ) {
    prevImg.className = nextImg.className;
    prevImg.alt = nextImg.alt;
    nextImg.replaceWith(prevImg);
  }

  existingCard.replaceChildren(...freshEl.childNodes);
  return existingCard;
}

function createOrUpdateSectionHeader(existingHeader, sectionKey, titleText, count, isCollapsed) {
  const countStr = formatNumber(count);
  if (existingHeader) {
    existingHeader.classList.toggle('is-collapsed', Boolean(isCollapsed));
    const btnEl = existingHeader.querySelector('.catalog-section-toggle');
    if (btnEl) {
      btnEl.setAttribute('aria-expanded', String(!isCollapsed));
    }
    const titleEl = existingHeader.querySelector('.section-title');
    const badgeEl = existingHeader.querySelector('.section-badge');
    if (titleEl && titleEl.textContent !== titleText) {
      titleEl.textContent = titleText;
    }
    if (badgeEl && badgeEl.textContent !== countStr) {
      badgeEl.textContent = countStr;
    }
    return existingHeader;
  }

  const header = document.createElement('div');
  header.className = `catalog-section-header${isCollapsed ? ' is-collapsed' : ''}`;
  header.dataset.section = sectionKey;
  header.innerHTML = `
    <button
      class="catalog-section-toggle"
      type="button"
      data-toggle-catalog-section="${escapeHtml(sectionKey)}"
      aria-expanded="${String(!isCollapsed)}"
    >
      <span class="section-title-wrap">
        <span class="section-title">${escapeHtml(titleText)}</span>
        <span class="section-badge">${escapeHtml(countStr)}</span>
      </span>
      <svg class="catalog-section-chevron" viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
        <polyline points="6 9 12 15 18 9"></polyline>
      </svg>
    </button>
  `;
  return header;
}

export function renderCards({ animate = true, reason = 'default' } = {}) {
  const appsGrid = document.getElementById('apps-grid');
  const searchInput = document.getElementById('search-input');
  if (!appsGrid) return;

  ensureGridDelegation(appsGrid);
  updateUpdateAllBanner();

  const viewMode = state.currentViewMode;
  const nextViewIsList = viewMode === 'list';
  const prevViewIsList = appsGrid.classList.contains('view-list');
  const isViewSwitch = prevViewIsList !== nextViewIsList || reason === 'view-switch';

  clearExitGhosts();

  const scrollContainer = appsGrid.closest('.cards-scroll-container');
  const containerRectBefore = scrollContainer
    ? scrollContainer.getBoundingClientRect()
    : { top: 0, bottom: window.innerHeight };
  const vpTopBefore = containerRectBefore.top - 120;
  const vpBottomBefore = containerRectBefore.bottom + 120;
  const gridRectBefore = appsGrid.getBoundingClientRect();

  const existingCardsById = new Map();
  const firstCardRects = new Map();
  appsGrid.querySelectorAll(':scope > .app-card[data-id]').forEach((card) => {
    const id = card.dataset.id;
    if (!id) return;
    existingCardsById.set(id, card);
    const rect = card.getBoundingClientRect();
    firstCardRects.set(id, {
      left: rect.left,
      top: rect.top,
      width: rect.width,
      height: rect.height,
      relLeft: rect.left - gridRectBefore.left,
      relTop: rect.top - gridRectBefore.top,
      wasVisible: rect.bottom >= vpTopBefore && rect.top <= vpBottomBefore,
    });
  });

  const existingHeadersByKey = new Map();
  const firstHeaderRects = new Map();
  appsGrid.querySelectorAll(':scope > .catalog-section-header[data-section]').forEach((hdr) => {
    const key = hdr.dataset.section;
    if (!key) return;
    existingHeadersByKey.set(key, hdr);
    const rect = hdr.getBoundingClientRect();
    firstHeaderRects.set(key, {
      top: rect.top,
      wasVisible: rect.bottom >= vpTopBefore && rect.top <= vpBottomBefore,
    });
  });

  const hadCardsBefore = existingCardsById.size > 0;
  const hadItemsBefore = hadCardsBefore || existingHeadersByKey.size > 0;
  const reduceMotion = prefersReducedMotion();
  const shouldFlip = animate && !reduceMotion && hadItemsBefore;

  cancelActiveFlipAnimations();
  appsGrid.classList.toggle('view-list', nextViewIsList);

  const query = searchInput ? searchInput.value.trim() : '';
  const preparedQuery = query ? prepareSearchQuery(query) : null;

  const scored = [];
  for (const app of state.allApps) {
    if (state.filterFavoritesOnly && !app.is_favorite) continue;
    if (state.filterHideIncompatible && !app.hub_compatible) continue;
    if (state.selectedCategory !== 'all') {
      const catCurrent = getAppCategory(app);
      const matchesCat =
        catCurrent === state.selectedCategory ||
        app.category === state.selectedCategory ||
        app.category_en === state.selectedCategory ||
        app.category_ru === state.selectedCategory;
      if (!matchesCat) continue;
    }
    const score = preparedQuery ? scoreAppMatch(preparedQuery, app) : 1;
    if (score <= 0) continue;
    scored.push({ app, score });
  }

  if (query && state.selectedSort === 'default') {
    scored.sort((a, b) => b.score - a.score || a.app.name.localeCompare(b.app.name));
  } else if (state.selectedSort === 'name') {
    scored.sort((a, b) => a.app.name.localeCompare(b.app.name));
  } else if (state.selectedSort === 'category') {
    scored.sort((a, b) =>
      (getAppCategory(a.app) || '').localeCompare(getAppCategory(b.app) || '')
    );
  }

  const filtered = scored.map((entry) => entry.app);
  const installedCollapsed = !query && collapsedCatalogSections.has('installed');
  const availableCollapsed = !query && collapsedCatalogSections.has('available');
  const nextIds = new Set(
    filtered
      .filter((a) => (a.is_installed ? !installedCollapsed : !availableCollapsed))
      .map((a) => a.id)
  );

  const leavingGhosts = [];
  if (shouldFlip && !isViewSwitch) {
    existingCardsById.forEach((oldCard, id) => {
      if (nextIds.has(id)) return;
      const first = firstCardRects.get(id);
      if (!first || !first.wasVisible) return;

      const ghost = oldCard.cloneNode(true);
      ghost.removeAttribute('id');
      ghost.removeAttribute('data-id');
      ghost.setAttribute('aria-hidden', 'true');
      ghost.classList.add('app-card-flip-ghost');
      ghost.style.left = `${first.relLeft}px`;
      ghost.style.top = `${first.relTop}px`;
      ghost.style.width = `${first.width}px`;
      ghost.style.height = `${first.height}px`;
      leavingGhosts.push(ghost);
    });
  }

  if (filtered.length === 0) {
    const emptyEl = document.createElement('div');
    emptyEl.className = 'empty-loading';
    emptyEl.innerHTML = `<p>${escapeHtml(t('catalog.empty_search'))}</p>`;
    appsGrid.replaceChildren(emptyEl);

    if (shouldFlip && typeof emptyEl.animate === 'function') {
      trackFlipAnimation(
        emptyEl.animate(
          [
            { opacity: 0, transform: 'translate3d(0, 6px, 0)' },
            { opacity: 1, transform: 'translate3d(0, 0, 0)' },
          ],
          { duration: 170, easing: FLIP_EASE }
        )
      );
    }

    for (const ghost of leavingGhosts) {
      appsGrid.appendChild(ghost);
      activeExitGhosts.add(ghost);
      const exitAnim = ghost.animate(
        [
          { opacity: 1, transform: 'translate3d(0, 0, 0) scale(1)' },
          { opacity: 0, transform: 'translate3d(0, 0, 0) scale(0.95)' },
        ],
        { duration: 150, easing: FLIP_EASE, fill: 'forwards' }
      );
      exitAnim.onfinish = () => {
        ghost.remove();
        activeExitGhosts.delete(ghost);
      };
    }
    return;
  }

  const installedApps = filtered.filter((a) => a.is_installed);
  const availableApps = filtered.filter((a) => !a.is_installed);

  const desiredNodes = [];
  const nextHeaders = [];
  const nextCards = [];

  if (installedApps.length > 0) {
    const hdr = createOrUpdateSectionHeader(
      existingHeadersByKey.get('installed'),
      'installed',
      t('catalog.installed_section'),
      installedApps.length,
      installedCollapsed
    );
    desiredNodes.push(hdr);
    nextHeaders.push({ key: 'installed', el: hdr });
    if (!installedCollapsed) {
      for (const app of installedApps) {
        const cardEl = createOrPatchCardElement(existingCardsById.get(app.id), app, viewMode);
        desiredNodes.push(cardEl);
        nextCards.push({ id: app.id, el: cardEl });
      }
    }
  }

  if (availableApps.length > 0) {
    const hdr = createOrUpdateSectionHeader(
      existingHeadersByKey.get('available'),
      'available',
      t('catalog.available_section'),
      availableApps.length,
      availableCollapsed
    );
    desiredNodes.push(hdr);
    nextHeaders.push({ key: 'available', el: hdr });
    if (!availableCollapsed) {
      for (const app of availableApps) {
        const cardEl = createOrPatchCardElement(existingCardsById.get(app.id), app, viewMode);
        desiredNodes.push(cardEl);
        nextCards.push({ id: app.id, el: cardEl });
      }
    }
  }

  const desiredSet = new Set(desiredNodes);
  Array.from(appsGrid.children).forEach((child) => {
    if (!desiredSet.has(child)) {
      child.remove();
    }
  });

  for (let i = 0; i < desiredNodes.length; i++) {
    const node = desiredNodes[i];
    const currentAtIndex = appsGrid.children[i];
    if (currentAtIndex !== node) {
      appsGrid.insertBefore(node, currentAtIndex || null);
    }
  }

  for (const ghost of leavingGhosts) {
    appsGrid.appendChild(ghost);
    activeExitGhosts.add(ghost);
    const exitAnim = ghost.animate(
      [
        { opacity: 1, transform: 'translate3d(0, 0, 0) scale(1)' },
        { opacity: 0, transform: 'translate3d(0, 0, 0) scale(0.96)' },
      ],
      { duration: 170, easing: FLIP_EASE, fill: 'forwards' }
    );
    exitAnim.onfinish = () => {
      ghost.remove();
      activeExitGhosts.delete(ghost);
    };
  }

  if (reduceMotion || !animate) return;

  const containerRectAfter = scrollContainer
    ? scrollContainer.getBoundingClientRect()
    : { top: 0, bottom: window.innerHeight };
  const vpTopAfter = containerRectAfter.top - 120;
  const vpBottomAfter = containerRectAfter.bottom + 120;

  if (!hadCardsBefore) {
    for (const { el } of nextCards) {
      const rect = el.getBoundingClientRect();
      if (rect.bottom < vpTopAfter || rect.top > vpBottomAfter) continue;
      if (typeof el.animate !== 'function') break;
      trackFlipAnimation(
        el.animate(
          [
            { opacity: 0, transform: 'translate3d(0, 6px, 0) scale(0.985)' },
            { opacity: 1, transform: 'translate3d(0, 0, 0) scale(1)' },
          ],
          {
            duration: 200,
            easing: FLIP_EASE,
            fill: 'backwards',
          }
        )
      );
    }
    return;
  }

  const moveDuration = reason === 'search' ? 200 : FLIP_DURATION;

  for (const { key, el } of nextHeaders) {
    if (typeof el.animate !== 'function') continue;
    const lastRect = el.getBoundingClientRect();
    if (lastRect.bottom < vpTopAfter || lastRect.top > vpBottomAfter) continue;
    const first = firstHeaderRects.get(key);
    if (first && first.wasVisible) {
      const dy = first.top - lastRect.top;
      if (Math.abs(dy) >= 1) {
        trackFlipAnimation(
          el.animate(
            [
              { transform: `translate3d(0, ${dy}px, 0)` },
              { transform: 'translate3d(0, 0, 0)' },
            ],
            { duration: moveDuration, easing: FLIP_EASE }
          )
        );
      }
    } else if (!first) {
      trackFlipAnimation(
        el.animate(
          [
            { opacity: 0, transform: 'translate3d(0, -4px, 0)' },
            { opacity: 1, transform: 'translate3d(0, 0, 0)' },
          ],
          { duration: 190, easing: FLIP_EASE, fill: 'backwards' }
        )
      );
    }
  }

  for (const { id, el } of nextCards) {
    if (typeof el.animate !== 'function') continue;
    const lastRect = el.getBoundingClientRect();
    if (lastRect.bottom < vpTopAfter || lastRect.top > vpBottomAfter) continue;

    const first = firstCardRects.get(id);
    if (first && first.wasVisible) {
      const dx = first.left - lastRect.left;
      const dy = first.top - lastRect.top;
      if (isViewSwitch) {
        trackFlipAnimation(
          el.animate(
            [
              {
                transform: `translate3d(${dx}px, ${dy}px, 0) scale(0.985)`,
                opacity: 0.78,
              },
              {
                transform: 'translate3d(0, 0, 0) scale(1)',
                opacity: 1,
              },
            ],
            { duration: moveDuration, easing: FLIP_EASE }
          )
        );
      } else if (Math.abs(dx) >= 0.5 || Math.abs(dy) >= 0.5) {
        trackFlipAnimation(
          el.animate(
            [
              { transform: `translate3d(${dx}px, ${dy}px, 0)` },
              { transform: 'translate3d(0, 0, 0)' },
            ],
            { duration: moveDuration, easing: FLIP_EASE }
          )
        );
      }
    } else {
      trackFlipAnimation(
        el.animate(
          [
            { opacity: 0, transform: 'translate3d(0, 6px, 0) scale(0.985)' },
            { opacity: 1, transform: 'translate3d(0, 0, 0) scale(1)' },
          ],
          {
            duration: 200,
            easing: FLIP_EASE,
            fill: 'backwards',
          }
        )
      );
    }
  }
}

function createCardHTML(app) {
  const isInstalling = state.installingProgress[app.id] !== undefined;
  const isCancelling = isInstalling && state.cancellingApps.has(app.id);
  const progress = state.installingProgress[app.id] || 0;

  let cardStatusClass = '';
  let dotClass = '';
  let lblClass = '';
  let statusText = t('card.status_available');

  if (!app.hub_compatible) {
    cardStatusClass = 'status-incompatible';
    dotClass = 'dot-incompatible';
    lblClass = 'lbl-incompatible';
    statusText = t('card.status_incompatible', { version: app.required_hub_version || '1.0.0' });
  } else if (app.is_running) {
    cardStatusClass = 'status-running';
    dotClass = 'dot-running';
    lblClass = 'lbl-running';
    statusText = t('card.status_running');
  } else if (isInstalling) {
    cardStatusClass = 'status-installing';
    dotClass = 'dot-installing';
    lblClass = 'lbl-installing';
    statusText = isCancelling ? t('card.status_cancelling') : t('card.status_installing');
  } else if (app.is_corrupted) {
    cardStatusClass = 'status-corrupted';
    dotClass = 'dot-corrupted';
    lblClass = 'lbl-corrupted';
    statusText = t('card.status_corrupted');
  } else if (app.is_installed) {
    if (app.has_update) {
      cardStatusClass = 'status-update';
      dotClass = 'dot-update';
      lblClass = 'lbl-update';
      statusText = t('card.status_update');
    } else {
      cardStatusClass = '';
      dotClass = 'dot-installed';
      lblClass = 'lbl-installed';
      statusText = t('card.status_installed');
    }
  }

  let versionStr = `v${(app.version || '').replace(/^v/, '')}`;
  let versionHasUpdateClass = '';
  if (app.is_installed && app.has_update && !app.is_corrupted) {
    const cleanInst = (app.installed_version || '').replace(/^v/, '');
    const cleanTarget = (app.version || '').replace(/^v/, '');
    versionStr = `v${cleanInst} → v${cleanTarget}`;
    versionHasUpdateClass = 'has-update';
  } else if (app.is_installed) {
    versionStr = `v${(app.installed_version || app.version || '').replace(/^v/, '')}`;
  }

  const safeId = escapeHtml(app.id);
  const safeName = escapeHtml(app.name);
  const safeVersionStr = escapeHtml(versionStr);
  const safeStatusText = escapeHtml(statusText);

  let actionBtnHTML = '';
  if (!app.hub_compatible) {
    actionBtnHTML = `<button class="btn-card-action btn-blocked" disabled data-tooltip="${escapeHtml(t('card.tooltip_incompatible'))}">${escapeHtml(t('card.action_incompatible'))}</button>`;
  } else if (isInstalling) {
    const spdFormatted = formatSpeed(state.installingSpeed[app.id]);
    const spdSuffix = spdFormatted ? ` • ${spdFormatted}` : '';
    const installingLabel = isCancelling
      ? t('card.action_cancelling')
      : t('card.action_installing', { pct: formatNumber(progress), speed: spdSuffix });
    actionBtnHTML = `
      <button class="btn-card-action btn-installing" disabled data-tooltip="${escapeHtml(t('card.tooltip_downloading'))}">${escapeHtml(installingLabel)}</button>
      <button class="btn-icon-square btn-cancel-download btn-action-cancel" data-id="${safeId}" ${isCancelling ? 'disabled' : ''} data-tooltip="${escapeHtml(t('card.tooltip_cancel'))}">
        <svg width="11" height="11" viewBox="0 0 24 24" fill="currentColor">
          <rect x="5" y="5" width="14" height="14" rx="2.5" />
        </svg>
      </button>
    `;
  } else if (app.is_running) {
    actionBtnHTML = `<button class="btn-card-action btn-stop btn-action-kill" data-id="${safeId}" data-tooltip="${escapeHtml(t('card.tooltip_stop'))}">${escapeHtml(t('card.action_stop'))}</button>`;
  } else if (app.is_corrupted) {
    actionBtnHTML = `
      <button class="btn-card-action btn-repair btn-action-repair" data-id="${safeId}" data-tooltip="${escapeHtml(t('card.tooltip_repair'))}">
        <svg width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round" style="flex-shrink: 0;">
          <path d="M14.7 6.3a1 1 0 0 0 0 1.4l1.6 1.6a1 1 0 0 0 1.4 0l3.77-3.77a6 6 0 0 1-7.94 7.94l-6.91 6.91a2.12 2.12 0 0 1-3-3l6.91-6.91a6 6 0 0 1 7.94-7.94l-3.76 3.76z"/>
        </svg>
        <span>${escapeHtml(t('card.action_repair'))}</span>
      </button>
      <button class="btn-icon-square btn-trash btn-action-uninstall" data-id="${safeId}" data-tooltip="${escapeHtml(t('card.tooltip_uninstall'))}">
        <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M3 6h18"/><path d="M19 6v14c0 1-1 2-2 2H7c-1 0-2-1-2-2V6"/><path d="M8 6V4c0-1 1-2 2-2h4c1 0 2 1 2 2v2"/><line x1="10" x2="10" y1="11" y2="17"/><line x1="14" x2="14" y1="11" y2="17"/></svg>
      </button>
    `;
  } else if (app.is_installed) {
    if (app.has_update) {
      actionBtnHTML = `
        <button class="btn-card-action btn-update btn-action-update" data-id="${safeId}" data-tooltip="${escapeHtml(t('card.tooltip_update'))}">${escapeHtml(t('card.action_update'))}</button>
        <button class="btn-icon-square btn-trash btn-action-uninstall" data-id="${safeId}" data-tooltip="${escapeHtml(t('card.tooltip_uninstall'))}">
          <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M3 6h18"/><path d="M19 6v14c0 1-1 2-2 2H7c-1 0-2-1-2-2V6"/><path d="M8 6V4c0-1 1-2 2-2h4c1 0 2 1 2 2v2"/><line x1="10" x2="10" y1="11" y2="17"/><line x1="14" x2="14" y1="11" y2="17"/></svg>
        </button>
      `;
    } else {
      actionBtnHTML = `
        <button class="btn-card-action btn-run btn-action-run" data-id="${safeId}" data-tooltip="${escapeHtml(t('card.tooltip_run'))}">${escapeHtml(t('card.action_run'))}</button>
        <button class="btn-icon-square btn-trash btn-action-uninstall" data-id="${safeId}" data-tooltip="${escapeHtml(t('card.tooltip_uninstall'))}">
          <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M3 6h18"/><path d="M19 6v14c0 1-1 2-2 2H7c-1 0-2-1-2-2V6"/><path d="M8 6V4c0-1 1-2 2-2h4c1 0 2 1 2 2v2"/><line x1="10" x2="10" y1="11" y2="17"/><line x1="14" x2="14" y1="11" y2="17"/></svg>
        </button>
      `;
    }
  } else {
    actionBtnHTML = `<button class="btn-card-action btn-install btn-action-install" data-id="${safeId}" data-tooltip="${escapeHtml(t('card.tooltip_install'))}">${escapeHtml(t('card.action_install'))}</button>`;
  }

  const safeIconSrc = escapeHtml(getAppIconSrc(app));

  const linkBtnHTML = app.url
    ? `<button type="button" class="card-link-btn btn-action-url" data-url="${escapeHtml(app.url)}" data-tooltip="${escapeHtml(t('card.tooltip_open_page'))}" aria-label="${escapeHtml(t('card.tooltip_open_page'))}">
         <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" class="svg-icon">
           <path d="M15 3h6v6"/>
           <path d="M10 14 21 3"/>
           <path d="M18 13v6a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h6"/>
         </svg>
       </button>`
    : '';

  const starTooltip = escapeHtml(
    app.is_favorite ? t('card.tooltip_unfavorite') : t('card.tooltip_favorite')
  );
  const starPressed = app.is_favorite ? 'true' : 'false';
  const categoryBadge = escapeHtml((getAppCategory(app) || t('card.no_category')).toUpperCase());
  const appDesc = escapeHtml(getAppDescription(app) || t('card.no_description'));

  const moreBtnHTML = `
    <button class="card-more-btn btn-action-more" data-id="${safeId}" data-tooltip="${escapeHtml(t('card.tooltip_more'))}" aria-label="${escapeHtml(t('card.tooltip_more'))}">
      <svg width="14" height="14" viewBox="0 0 14 14" fill="currentColor" aria-hidden="true">
        <circle cx="7" cy="2.75" r="1.3" />
        <circle cx="7" cy="7" r="1.3" />
        <circle cx="7" cy="11.25" r="1.3" />
      </svg>
    </button>
  `;

  const metaPills = [];
  if (app.requires_admin) {
    const tip = escapeHtml(t('card.admin_pill_tooltip'));
    metaPills.push(
      `<span class="card-meta-pill card-meta-pill--admin" data-tooltip="${tip}" aria-label="${tip}">${ADMIN_ICON_SVG}</span>`
    );
  }
  if (app.is_standalone) {
    const tip = escapeHtml(t('card.standalone_pill_tooltip'));
    metaPills.push(
      `<span class="card-meta-pill card-meta-pill--standalone" data-tooltip="${tip}" aria-label="${tip}">${STANDALONE_ICON_SVG}</span>`
    );
  }
  if (app.is_installed && app.is_autostart) {
    const tip = escapeHtml(t('card.autostart_pill_tooltip'));
    metaPills.push(
      `<span class="card-meta-pill card-meta-pill--autostart" data-tooltip="${tip}" aria-label="${tip}">${AUTOSTART_ICON_SVG}</span>`
    );
  }
  const metaPillsHTML = metaPills.length
    ? `<div class="card-badges-group">${metaPills.join('')}</div>`
    : '';

  if (state.currentViewMode === 'list') {
    return `
      <div class="app-card view-list-card ${cardStatusClass}" id="card-${safeId}" data-id="${safeId}">
        <div class="list-left">
          <div class="list-icon-wrap">
            <img src="${safeIconSrc}" class="list-icon" alt="${safeName}">
          </div>
          <div class="list-info">
            <div class="list-header-row">
              <span class="list-name ${app.is_installed ? 'installed' : ''}">${safeName}</span>
              <span class="card-version ${versionHasUpdateClass}">${safeVersionStr}</span>
              <span class="card-category-badge">${categoryBadge}</span>
              ${metaPillsHTML}
            </div>
            <div class="list-desc">${appDesc}</div>
          </div>
        </div>

        <div class="list-middle">
          <div class="status-dot ${dotClass}"></div>
          <span class="status-label ${lblClass}">${safeStatusText}</span>
        </div>

        <div class="list-right">
          <div class="list-actions">
            ${actionBtnHTML}
          </div>
          ${linkBtnHTML}
          <button type="button" class="card-star-btn btn-action-star ${app.is_favorite ? 'active' : ''}" data-id="${safeId}" data-tooltip="${starTooltip}" aria-label="${starTooltip}" aria-pressed="${starPressed}">
            ${STAR_ICON_SVG}
          </button>
          ${moreBtnHTML}
        </div>

        ${
          isInstalling
            ? `<div class="card-progress-track"><div class="card-progress-fill" style="width: ${Number(progress) || 0}%;"></div></div>`
            : ''
        }
      </div>
    `;
  }

  return `
    <div class="app-card ${cardStatusClass}" id="card-${safeId}" data-id="${safeId}">
      <div class="card-top">
        <div class="card-icon-wrap">
          <img src="${safeIconSrc}" class="card-icon" alt="${safeName}">
        </div>
        <div class="card-top-info">
          <div class="card-header-row">
            <span class="card-name ${app.is_installed ? 'installed' : ''}">${safeName}</span>
            <div class="card-icons-right">
              ${linkBtnHTML}
              <button type="button" class="card-star-btn btn-action-star ${app.is_favorite ? 'active' : ''}" data-id="${safeId}" data-tooltip="${starTooltip}" aria-label="${starTooltip}" aria-pressed="${starPressed}">
                ${STAR_ICON_SVG}
              </button>
              ${moreBtnHTML}
            </div>
          </div>
          <div class="card-meta-row">
            <span class="card-version ${versionHasUpdateClass}">${safeVersionStr}</span>
            <span class="card-category-badge">${categoryBadge}</span>
          </div>
        </div>
      </div>

      <div class="card-desc">
        ${appDesc}
      </div>

      <div class="card-status-row">
        <div class="card-status-main">
          <div class="status-dot ${dotClass}"></div>
          <span class="status-label ${lblClass}">${safeStatusText}</span>
        </div>
        ${metaPillsHTML}
      </div>

      <div class="card-actions-row">
        ${actionBtnHTML}
      </div>

      ${
        isInstalling
          ? `<div class="card-progress-track"><div class="card-progress-fill" style="width: ${Number(progress) || 0}%;"></div></div>`
          : ''
      }
    </div>
  `;
}

function ensureGridDelegation(appsGrid) {
  if (isGridDelegationBound || !appsGrid) return;
  isGridDelegationBound = true;

  appsGrid.addEventListener(
    'error',
    (e) => {
      const img = e.target;
      if (
        img instanceof HTMLImageElement &&
        (img.classList.contains('card-icon') || img.classList.contains('list-icon')) &&
        !img.src.endsWith('assets/foidyhub.ico')
      ) {
        img.src = 'assets/foidyhub.ico';
      }
    },
    true
  );

  appsGrid.addEventListener('dblclick', (e) => {
    if (e.target.closest('button')) return;
    const card = e.target.closest('.app-card');
    if (!card) return;
    const id = card.dataset.id;
    const app = state.allApps.find((a) => a.id === id);
    if (app && app.is_installed && !app.is_running) {
      if (app.is_corrupted) {
        startInstall(app.id);
      } else {
        launchTargetApp(app);
      }
    }
  });

  appsGrid.addEventListener('click', async (e) => {
    const sectionToggle = e.target.closest('[data-toggle-catalog-section]');
    if (sectionToggle) {
      const key = sectionToggle.dataset.toggleCatalogSection;
      if (key) {
        if (collapsedCatalogSections.has(key)) {
          collapsedCatalogSections.delete(key);
        } else {
          collapsedCatalogSections.add(key);
        }
        saveCollapsedCatalogSections();
        renderCards({ animate: true });
      }
      return;
    }

    const moreBtn = e.target.closest('.btn-action-more');
    if (moreBtn) {
      e.preventDefault();
      e.stopPropagation();
      const id = moreBtn.dataset.id;
      const app = state.allApps.find((a) => a.id === id);
      if (app) {
        const rect = moreBtn.getBoundingClientRect();
        openContextMenuCb(app, rect.right, rect.bottom + 4, true, moreBtn);
      }
      return;
    }

    const starBtn = e.target.closest('.btn-action-star');
    if (starBtn) {
      e.stopPropagation();
      const id = starBtn.dataset.id;
      const app = state.allApps.find((a) => a.id === id);
      try {
        const isFav = await invoke('toggle_favorite', { appId: id });
        if (app) app.is_favorite = isFav;
        if (state.appConfig) {
          if (!Array.isArray(state.appConfig.favorites)) state.appConfig.favorites = [];
          if (isFav) {
            if (!state.appConfig.favorites.includes(id)) state.appConfig.favorites.push(id);
          } else {
            state.appConfig.favorites = state.appConfig.favorites.filter((f) => f !== id);
          }
        }
        const nextStarTooltip = isFav ? t('card.tooltip_unfavorite') : t('card.tooltip_favorite');
        starBtn.classList.toggle('active', isFav);
        starBtn.setAttribute('aria-pressed', isFav ? 'true' : 'false');
        starBtn.setAttribute('aria-label', nextStarTooltip);
        starBtn.setAttribute('data-tooltip', nextStarTooltip);
        const parentCard = starBtn.closest('.app-card');
        if (parentCard) parentCard.dataset.renderKey = '';
        showToast(
          isFav
            ? t('toasts.fav_added', { name: app ? app.name : id })
            : t('toasts.fav_removed', { name: app ? app.name : id })
        );
        syncTrayMenu();
        if (state.filterFavoritesOnly) {
          renderCards({ reason: 'filter' });
        }
      } catch (err) {
        showToast(t('toasts.fav_error', { err: formatBackendError(err) }), true);
      }
      return;
    }

    const urlBtn = e.target.closest('.btn-action-url');
    if (urlBtn) {
      e.stopPropagation();
      const url = urlBtn.dataset.url;
      if (url) invoke('open_external_url', { url });
      return;
    }

    const installBtn = e.target.closest('.btn-action-install, .btn-action-update, .btn-action-repair');
    if (installBtn) {
      e.stopPropagation();
      startInstall(installBtn.dataset.id);
      return;
    }

    const cancelBtn = e.target.closest('.btn-action-cancel');
    if (cancelBtn) {
      e.stopPropagation();
      await requestCancelInstall(cancelBtn.dataset.id);
      return;
    }

    const runBtn = e.target.closest('.btn-action-run');
    if (runBtn) {
      e.stopPropagation();
      const id = runBtn.dataset.id;
      const app = state.allApps.find((a) => a.id === id);
      if (app && !app.is_running) launchTargetApp(app);
      return;
    }

    const killBtn = e.target.closest('.btn-action-kill');
    if (killBtn) {
      e.stopPropagation();
      stopTargetApp(killBtn.dataset.id, killBtn);
      return;
    }

    const uninstallBtn = e.target.closest('.btn-action-uninstall');
    if (uninstallBtn) {
      e.stopPropagation();
      const id = uninstallBtn.dataset.id;
      const app = state.allApps.find((a) => a.id === id);
      const appName = app ? app.name : t('confirm.this_app');
      const confirmed = await showCustomConfirm({
        title: t('confirm.uninstall_title'),
        message: `${t('confirm.uninstall_message')} (${appName})`,
        submessage: t('confirm.uninstall_submessage'),
        okText: t('confirm.uninstall_ok'),
        cancelText: t('confirm.cancel'),
      });
      if (!confirmed) return;
      try {
        await invoke('uninstall_app', { appId: id });
        showToast(t('toasts.app_uninstalled', { name: appName }));
        await fetchAppsCatalog({ silent: true });
      } catch (err) {
        showToast(t('toasts.uninstall_error', { err: formatBackendError(err) }), true);
      }
    }
  });
}

export async function runAutostartAppsOnHubStart() {
  if (hasExecutedAutostart) return;
  const autostartIds = state.appConfig?.autostart_apps;
  if (!Array.isArray(autostartIds) || autostartIds.length === 0) return;
  if (!state.allApps.length) return;
  hasExecutedAutostart = true;
  try {
    const shouldRun = await invoke('claim_autostart_apps_run');
    if (!shouldRun) return;
  } catch (_) {
  }

  const targets = state.allApps.filter(
    (a) =>
      autostartIds.includes(a.id) &&
      a.is_installed &&
      !a.is_corrupted &&
      a.hub_compatible &&
      !a.is_running
  );

  if (targets.length === 0) return;

  for (const app of targets) {
    try {
      await invoke('launch_app', {
        appId: app.id,
        requiresAdmin: app.requires_admin,
      });
    } catch (err) {
      console.error(`[Autostart] Ошибка автозапуска ${app.name}:`, err);
    }
    await new Promise((resolve) => setTimeout(resolve, 350));
  }
  setTimeout(pollRunningProcesses, 1500);
}

export function patchAppCardInPlace(app) {
  if (!app) return false;
  const existingCard = document.getElementById(`card-${app.id}`);
  if (!existingCard) return false;
  createOrPatchCardElement(existingCard, app, state.currentViewMode);
  return true;
}

export async function launchTargetApp(app) {
  if (!app || app.is_running) return;

  hideContextMenuCb();
  app.is_running = true;
  if (!patchAppCardInPlace(app)) {
    renderCards();
  }
  updateUpdateAllBanner();
  syncTrayMenu();

  try {
    await invoke('launch_app', {
      appId: app.id,
      requiresAdmin: app.requires_admin,
    });
    showToast(t('toasts.launching', { name: app.name }));
    if (state.appConfig?.minimize_on_launch) {
      invoke('window_minimize');
    }
  } catch (err) {
    app.is_running = false;
    if (!patchAppCardInPlace(app)) {
      renderCards();
    }
    updateUpdateAllBanner();
    syncTrayMenu();
    showToast(t('toasts.launch_error', { err: formatBackendError(err) }), true);
  }
}

export async function stopTargetApp(appId, triggerBtn = null) {
  if (!appId || state.stoppingApps.has(appId)) return;
  state.stoppingApps.add(appId);
  if (triggerBtn) triggerBtn.disabled = true;

  try {
    await invoke('kill_app', { appId });
    showToast(t('toasts.app_stopped'));
    pollRunningProcesses();
  } catch (err) {
    showToast(t('toasts.stop_error', { err: formatBackendError(err) }), true);
  } finally {
    state.stoppingApps.delete(appId);
    if (triggerBtn) triggerBtn.disabled = false;
  }
}

export async function requestCancelInstall(appId) {
  if (!appId || state.cancellingApps.has(appId)) return;
  if (state.installingProgress[appId] === undefined) return;
  state.cancellingApps.add(appId);
  const app = state.allApps.find((a) => a.id === appId);
  if (!app || !patchAppCardInPlace(app)) {
    renderCards();
  }
  try {
    await invoke('cancel_install', { appId });
  } catch (err) {
    state.cancellingApps.delete(appId);
    if (!app || !patchAppCardInPlace(app)) {
      renderCards();
    }
    showToast(t('toasts.install_cancel_error', { err: formatBackendError(err) }), true);
  }
}

export async function startInstall(appId, { suppressPostNotice = false, skipRefresh = false } = {}) {
  const app = state.allApps.find((a) => a.id === appId);
  if (!app) return false;
  if (state.installingProgress[appId] !== undefined) return false;
  const wasUpdate = Boolean(app.is_installed && app.has_update && !app.is_corrupted);
  const wasCorrupted = Boolean(app.is_corrupted);
  state.cancellingApps.delete(appId);
  state.installingProgress[appId] = 0;
  delete state.installingSpeed[appId];
  renderCards();

  try {
    await invoke('install_app', {
      appId: app.id,
      folderName: app.folder_name,
      exeName: app.exe,
      iconName: app.icon,
      version: app.version,
    });
    state.cancellingApps.delete(appId);
    delete state.installingProgress[appId];
    delete state.installingSpeed[appId];
    if (!skipRefresh) {
      await fetchAppsCatalog({ silent: true });
    }
    if (!suppressPostNotice) {
      if (wasUpdate) {
        showToast(t('toasts.app_updated_success', { name: app.name }));
      } else if (wasCorrupted) {
        showToast(t('toasts.app_repaired_success', { name: app.name }));
      } else {
        showToast(t('toasts.app_installed_success', { name: app.name }));
      }
    }
    return true;
  } catch (err) {
    state.cancellingApps.delete(appId);
    delete state.installingProgress[appId];
    delete state.installingSpeed[appId];
    renderCards();
    pollRunningProcesses();
    if (isCancelledError(err)) {
      showToast(t('toasts.install_cancelled'));
    } else if (wasCorrupted && isAccessDeniedError(err)) {
      showToast(t('toasts.repair_error_antivirus', { name: app.name }), true);
    } else {
      showToast(t('toasts.install_error', { err: formatBackendError(err) }), true);
    }
    return false;
  }
}

export async function updateAllApps() {
  if (state.batchUpdating) return;
  const targets = getUpdatableApps();
  if (targets.length === 0) {
    showToast(t('toasts.no_app_updates'));
    return;
  }

  state.batchUpdating = true;
  state.batchUpdateCancelled = false;
  updateUpdateAllBanner();

  const titleEl = document.getElementById('apps-update-all-title');
  const subtitleEl = document.getElementById('apps-update-all-subtitle');
  const btnAction = document.getElementById('btn-apps-update-all');

  let updatedCount = 0;
  for (let i = 0; i < targets.length; i++) {
    if (state.batchUpdateCancelled) break;
    const app = targets[i];
    state.batchCurrentAppId = app.id;
    if (titleEl) {
      titleEl.textContent = t('banner.update_all_progress', {
        current: i + 1,
        total: targets.length,
        name: app.name,
      });
    }
    if (subtitleEl) {
      subtitleEl.textContent = `v${(app.installed_version || '').replace(/^v/, '')} → v${(app.version || '').replace(/^v/, '')}`;
    }
    if (btnAction) {
      btnAction.textContent = `${i + 1}/${targets.length}`;
    }

    const ok = await startInstall(app.id, { suppressPostNotice: true, skipRefresh: true });
    if (ok) updatedCount++;
  }

  state.batchCurrentAppId = null;
  state.batchUpdating = false;
  const wasCancelled = state.batchUpdateCancelled;
  state.batchUpdateCancelled = false;

  await fetchAppsCatalog({ silent: true });
  updateUpdateAllBanner();

  if (wasCancelled) {
    showToast(t('toasts.update_all_cancelled', { count: updatedCount }));
  } else if (updatedCount > 0) {
    showToast(t('toasts.update_all_done', { count: updatedCount }));
  }
}

export async function cancelUpdateAll() {
  if (!state.batchUpdating) return;
  state.batchUpdateCancelled = true;
  if (state.batchCurrentAppId) {
    await requestCancelInstall(state.batchCurrentAppId);
  }
}

export function updateCardProgressBar(appId, pct, speed) {
  const card = document.getElementById(`card-${appId}`);
  if (!card) return;
  const isCancelling = state.cancellingApps.has(appId);
  let track = card.querySelector('.card-progress-track');
  if (!track) {
    track = document.createElement('div');
    track.className = 'card-progress-track';
    track.innerHTML = `<div class="card-progress-fill" style="width: ${pct}%;"></div>`;
    card.appendChild(track);
  } else {
    const fill = track.querySelector('.card-progress-fill');
    if (fill) fill.style.width = `${pct}%`;
  }
  const btn = card.querySelector('.btn-card-action');
  const spdFormatted = formatSpeed(speed);
  const spdSuffix = spdFormatted ? ` • ${spdFormatted}` : '';
  if (btn) {
    btn.textContent = isCancelling
      ? t('card.action_cancelling')
      : t('card.action_installing', { pct: formatNumber(pct), speed: spdSuffix });
    btn.className = 'btn-card-action btn-installing';
  }

  const actionsRow = card.querySelector('.card-actions-row') || card.querySelector('.list-actions');
  if (actionsRow && !actionsRow.querySelector('.btn-cancel-download')) {
    const cancelBtn = document.createElement('button');
    cancelBtn.className = 'btn-icon-square btn-cancel-download btn-action-cancel';
    cancelBtn.dataset.id = appId;
    cancelBtn.disabled = isCancelling;
    cancelBtn.setAttribute('data-tooltip', t('card.tooltip_cancel'));
    cancelBtn.innerHTML = `
      <svg width="11" height="11" viewBox="0 0 24 24" fill="currentColor">
        <rect x="5" y="5" width="14" height="14" rx="2.5" />
      </svg>
    `;
    actionsRow.appendChild(cancelBtn);
  }

  const lbl = card.querySelector('.status-label');
  if (lbl) {
    lbl.textContent = isCancelling ? t('card.status_cancelling') : t('card.status_installing');
    lbl.className = 'status-label lbl-installing';
  }
  const dot = card.querySelector('.status-dot');
  if (dot) {
    dot.className = 'status-dot dot-installing';
  }
  card.classList.add('status-installing');
  card.dataset.renderKey = '';
}

export async function pollRunningProcesses() {
  if (!state.allApps.length || isPollInFlight) return;
  isPollInFlight = true;
  try {
    const queryApps = state.allApps.map((a) => [a.id, a.exe || '', a.version || '']);
    if (!queryApps.length) return;

    const statuses = await invoke('check_apps_live_status', { apps: queryApps });
    const changedApps = [];
    let needsLayoutReconcile = false;

    for (const app of state.allApps) {
      if (state.installingProgress[app.id] !== undefined) continue;
      const live = statuses?.[app.id];
      if (!live) continue;

      const isNowRunning = Boolean(live.is_running);
      if (app.is_running && !isNowRunning) {
        if (state.appConfig?.restore_on_close) {
          invoke('window_show_if_hidden').catch(() => {});
        }
      }

      const nextInstalled = Boolean(live.is_installed);
      const nextCorrupted = Boolean(live.is_corrupted);
      const nextInstalledVer = live.installed_version ?? null;
      const nextHasUpdate = Boolean(live.has_update);
      const nextStandalone = Boolean(app.is_standalone || live.is_external);

      if (
        app.is_running !== isNowRunning ||
        app.is_installed !== nextInstalled ||
        app.is_corrupted !== nextCorrupted ||
        (app.installed_version ?? null) !== nextInstalledVer ||
        app.has_update !== nextHasUpdate ||
        Boolean(app.is_standalone) !== nextStandalone
      ) {
        if (app.is_installed !== nextInstalled) {
          needsLayoutReconcile = true;
        }
        app.is_running = isNowRunning;
        app.is_installed = nextInstalled;
        app.is_corrupted = nextCorrupted;
        app.installed_version = nextInstalledVer;
        app.has_update = nextHasUpdate;
        app.is_standalone = nextStandalone;
        changedApps.push(app);
      }
    }

    if (changedApps.length > 0) {
      if (needsLayoutReconcile) {
        renderCards();
      } else {
        for (const changed of changedApps) {
          patchAppCardInPlace(changed);
        }
      }
      updateUpdateAllBanner();
      syncTrayMenu();
    }
  } catch (_) {
  } finally {
    isPollInFlight = false;
  }
}

export async function checkHubUpdates(manual = false) {
  const hubBanner = document.getElementById('hub-update-banner');
  const hubBannerVersion = document.getElementById('hub-banner-version');
  try {
    const update = await invoke('check_hub_update');
    if (update && update.has_update && !update.is_downgrade) {
      state.hubUpdateInfo = update;
      if (hubBannerVersion) hubBannerVersion.textContent = `v${update.latest_version}`;
      hubBanner?.classList.remove('hidden');

      const welcomeEl = document.getElementById('modal-welcome');
      const welcomeOpen = Boolean(welcomeEl && !welcomeEl.classList.contains('hidden'));
      if (manual) {
        const settingsEl = document.getElementById('modal-settings');
        if (settingsEl && !settingsEl.classList.contains('hidden')) {
          document.getElementById('btn-close-settings')?.click();
        }
        state.hubUpdateModalShown = true;
        openHubUpdateModal();
      } else if (!welcomeOpen && !state.hubUpdateModalShown) {
        state.hubUpdateModalShown = true;
        openHubUpdateModal();
      }
    } else {
      state.hubUpdateInfo = null;
      hubBanner?.classList.add('hidden');
      if (manual) {
        showToast(t('toasts.latest_version'));
      }
    }
  } catch (e) {
    if (manual) showToast(t('toasts.check_error', { err: formatBackendError(e) }), true);
  }
}

export function openHubUpdateDetails() {
  if (state.hubUpdateInfo?.has_update) {
    openHubUpdateModal();
    return;
  }
  invoke('open_external_url', { url: 'https://github.com/foidy/FoidyHub/releases/latest' }).catch(
    () => {}
  );
}

export async function triggerHubUpdate() {
  if (state.hubUpdateInstalling) return;
  if (!state.hubUpdateInfo?.download_url) {
    invoke('open_external_url', {
      url: state.hubUpdateInfo?.release_page_url || 'https://github.com/foidy/FoidyHub/releases/latest',
    }).catch(() => {});
    return;
  }

  state.hubUpdateInstalling = true;
  openHubUpdateModal();
  setHubUpdateDownloadingState();

  try {
    await invoke('download_hub_update', {
      downloadUrl: state.hubUpdateInfo.download_url,
      isInstaller: Boolean(state.hubUpdateInfo.is_installer),
    });
  } catch (err) {
    state.hubUpdateInstalling = false;
    setHubUpdateErrorUI(formatBackendError(err));
  }
}
