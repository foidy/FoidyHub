import { escapeHtml, getAppCategory, state, t } from './state.js';

let renderCallback = () => {};
let themeSelectedCallback = () => {};

export function setFiltersCallbacks({ onRender, onThemeSelect }) {
  if (onRender) renderCallback = onRender;
  if (onThemeSelect) themeSelectedCallback = onThemeSelect;
}

function clearMenuHighlight(menuEl) {
  menuEl?.querySelectorAll('.dropdown-item.kb-active').forEach((el) => el.classList.remove('kb-active'));
}

function getMenuItems(menuEl) {
  if (!menuEl) return [];
  return Array.from(menuEl.querySelectorAll('.dropdown-item:not(.disabled):not([disabled])'));
}

function setMenuHighlight(menuEl, index) {
  const items = getMenuItems(menuEl);
  if (!items.length) return null;
  const wrapped = ((index % items.length) + items.length) % items.length;
  items.forEach((item, i) => item.classList.toggle('kb-active', i === wrapped));
  items[wrapped].scrollIntoView({ block: 'nearest' });
  return items[wrapped];
}

function highlightInitialMenuItem(menuEl, fallbackToLast = false) {
  const items = getMenuItems(menuEl);
  if (!items.length) return null;
  const selectedIdx = items.findIndex((item) => item.classList.contains('selected'));
  const targetIdx = selectedIdx >= 0 ? selectedIdx : fallbackToLast ? items.length - 1 : 0;
  return setMenuHighlight(menuEl, targetIdx);
}

function moveMenuHighlight(menuEl, delta) {
  const items = getMenuItems(menuEl);
  if (!items.length) return null;
  let currentIdx = items.findIndex((item) => item.classList.contains('kb-active'));
  if (currentIdx < 0) {
    currentIdx = items.findIndex((item) => item.classList.contains('selected'));
  }
  if (currentIdx < 0) {
    return setMenuHighlight(menuEl, delta > 0 ? 0 : items.length - 1);
  }
  return setMenuHighlight(menuEl, currentIdx + delta);
}

function closeAllSubDropdowns() {
  const catMenu = document.getElementById('dropdown-cat-menu');
  const sortMenu = document.getElementById('dropdown-sort-menu');
  document.getElementById('dropdown-category')?.classList.remove('open');
  catMenu?.classList.add('hidden');
  clearMenuHighlight(catMenu);
  document.getElementById('dropdown-sort')?.classList.remove('open');
  sortMenu?.classList.add('hidden');
  clearMenuHighlight(sortMenu);
}

export function closeTopOpenDropdown() {
  const dropdownTheme = document.getElementById('dropdown-theme');
  const dropdownThemeMenu = document.getElementById('dropdown-theme-menu');
  if (dropdownTheme?.classList.contains('open')) {
    dropdownTheme.classList.remove('open');
    dropdownThemeMenu?.classList.add('hidden');
    clearMenuHighlight(dropdownThemeMenu);
    document.getElementById('dropdown-theme-btn')?.focus();
    return true;
  }

  const dropdownCat = document.getElementById('dropdown-category');
  const dropdownCatMenu = document.getElementById('dropdown-cat-menu');
  if (dropdownCat?.classList.contains('open')) {
    dropdownCat.classList.remove('open');
    dropdownCatMenu?.classList.add('hidden');
    clearMenuHighlight(dropdownCatMenu);
    document.getElementById('dropdown-cat-btn')?.focus();
    return true;
  }

  const dropdownSort = document.getElementById('dropdown-sort');
  const dropdownSortMenu = document.getElementById('dropdown-sort-menu');
  if (dropdownSort?.classList.contains('open')) {
    dropdownSort.classList.remove('open');
    dropdownSortMenu?.classList.add('hidden');
    clearMenuHighlight(dropdownSortMenu);
    document.getElementById('dropdown-sort-btn')?.focus();
    return true;
  }

  const dropdownFilters = document.getElementById('dropdown-filters');
  const dropdownFiltersMenu = document.getElementById('dropdown-filters-menu');
  if (dropdownFilters?.classList.contains('open')) {
    dropdownFilters.classList.remove('open');
    dropdownFiltersMenu?.classList.add('hidden');
    document.getElementById('btn-filters-trigger')?.focus();
    return true;
  }

  return false;
}

export function closeAllDropdowns() {
  const dropdownFilters = document.getElementById('dropdown-filters');
  const dropdownFiltersMenu = document.getElementById('dropdown-filters-menu');
  const dropdownTheme = document.getElementById('dropdown-theme');
  const dropdownThemeMenu = document.getElementById('dropdown-theme-menu');

  if (dropdownFilters) {
    dropdownFilters.classList.remove('open');
    dropdownFiltersMenu?.classList.add('hidden');
  }
  closeAllSubDropdowns();
  if (dropdownTheme) {
    dropdownTheme.classList.remove('open');
    dropdownThemeMenu?.classList.add('hidden');
    clearMenuHighlight(dropdownThemeMenu);
  }
}

export function hasActiveFilters() {
  return Boolean(
    (state.selectedCategory && state.selectedCategory !== 'all') ||
      (state.selectedSort && state.selectedSort !== 'default') ||
      state.filterFavoritesOnly ||
      state.filterHideIncompatible
  );
}

export function updateFilterBadge() {
  const filtersBadge = document.getElementById('filters-badge');
  const btnFiltersTrigger = document.getElementById('btn-filters-trigger');
  const btnFiltersReset = document.getElementById('btn-filters-reset');

  let count = 0;
  if (state.selectedCategory && state.selectedCategory !== 'all') count++;
  if (state.selectedSort && state.selectedSort !== 'default') count++;
  if (state.filterFavoritesOnly) count++;
  if (state.filterHideIncompatible) count++;

  if (count > 0) {
    if (filtersBadge) {
      filtersBadge.textContent = String(count);
      filtersBadge.classList.remove('hidden');
      filtersBadge.style.display = 'inline-flex';
    }
    btnFiltersTrigger?.classList.add('has-active-filters');
    btnFiltersReset?.classList.remove('hidden');
  } else {
    if (filtersBadge) {
      filtersBadge.textContent = '';
      filtersBadge.classList.add('hidden');
      filtersBadge.style.display = 'none';
    }
    btnFiltersTrigger?.classList.remove('has-active-filters');
    btnFiltersReset?.classList.add('hidden');
  }
}

export function updateDropdownLabels() {
  const dropdownCatLabel = document.getElementById('dropdown-cat-label');
  const dropdownSortLabel = document.getElementById('dropdown-sort-label');
  if (dropdownCatLabel && state.selectedCategory === 'all') {
    dropdownCatLabel.textContent = t('filters.all_categories');
  }
  if (dropdownSortLabel) {
    if (state.selectedSort === 'default') dropdownSortLabel.textContent = t('filters.sort_default');
    else if (state.selectedSort === 'name') dropdownSortLabel.textContent = t('filters.sort_name');
    else if (state.selectedSort === 'category') dropdownSortLabel.textContent = t('filters.sort_category');
  }
}

export function populateCategoryDropdown() {
  const dropdownCatMenu = document.getElementById('dropdown-cat-menu');
  const dropdownCatLabel = document.getElementById('dropdown-cat-label');
  if (!dropdownCatMenu) return;

  const categories = new Set();
  state.allApps.forEach((a) => {
    const cat = getAppCategory(a);
    if (cat && cat.trim()) categories.add(cat.trim());
  });

  const allCatText = t('filters.all_categories');
  let html = `
    <div class="dropdown-item ${state.selectedCategory === 'all' ? 'selected' : ''}" data-value="all">
      <span>${escapeHtml(allCatText)}</span>
      <svg class="check-icon ${state.selectedCategory === 'all' ? '' : 'hidden'}" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5" stroke-linecap="round" stroke-linejoin="round"><polyline points="20 6 9 17 4 12"/></svg>
    </div>
  `;

  categories.forEach((cat) => {
    const isSel = state.selectedCategory === cat;
    const safeCat = escapeHtml(cat);
    html += `
      <div class="dropdown-item ${isSel ? 'selected' : ''}" data-value="${safeCat}">
        <span>${safeCat}</span>
        <svg class="check-icon ${isSel ? '' : 'hidden'}" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5" stroke-linecap="round" stroke-linejoin="round"><polyline points="20 6 9 17 4 12"/></svg>
      </div>
    `;
  });

  dropdownCatMenu.innerHTML = html;
  if (dropdownCatLabel) {
    dropdownCatLabel.textContent =
      state.selectedCategory === 'all' ? allCatText : state.selectedCategory;
  }
  updateFilterBadge();
}

export function resetAllFilters() {
  state.selectedCategory = 'all';
  state.selectedSort = 'default';
  state.filterFavoritesOnly = false;
  state.filterHideIncompatible = false;

  const checkboxFavorites = document.getElementById('filter-favorites');
  const checkboxHideIncompatible = document.getElementById('filter-hide-incompatible');
  const dropdownCatLabel = document.getElementById('dropdown-cat-label');
  const dropdownSortLabel = document.getElementById('dropdown-sort-label');
  const dropdownSortMenu = document.getElementById('dropdown-sort-menu');

  if (checkboxFavorites) checkboxFavorites.checked = false;
  if (checkboxHideIncompatible) checkboxHideIncompatible.checked = false;

  if (dropdownCatLabel) dropdownCatLabel.textContent = t('filters.all_categories');
  if (dropdownSortLabel) dropdownSortLabel.textContent = t('filters.sort_default');

  dropdownSortMenu?.querySelectorAll('.dropdown-item').forEach((i) => {
    const isDef = i.dataset.value === 'default';
    i.classList.toggle('selected', isDef);
    i.querySelector('.check-icon')?.classList.toggle('hidden', !isDef);
  });

  closeAllSubDropdowns();
  populateCategoryDropdown();
  updateFilterBadge();
  renderCallback({ reason: 'filter' });
}

export function setViewMode(mode) {
  if (state.currentViewMode === mode) return;
  state.currentViewMode = mode;
  localStorage.setItem('foidy_view_mode', mode);
  const btnViewGrid = document.getElementById('btn-view-grid');
  const btnViewList = document.getElementById('btn-view-list');

  if (btnViewGrid && btnViewList) {
    btnViewGrid.classList.toggle('active', mode === 'grid');
    btnViewList.classList.toggle('active', mode === 'list');
  }
  renderCallback({ reason: 'view-switch' });
}

export function setupViewSwitcher() {
  const appsGrid = document.getElementById('apps-grid');
  const btnViewGrid = document.getElementById('btn-view-grid');
  const btnViewList = document.getElementById('btn-view-list');

  if (appsGrid) {
    appsGrid.classList.toggle('view-list', state.currentViewMode === 'list');
  }
  if (btnViewGrid && btnViewList) {
    btnViewGrid.classList.toggle('active', state.currentViewMode === 'grid');
    btnViewList.classList.toggle('active', state.currentViewMode === 'list');
    btnViewGrid.addEventListener('click', () => setViewMode('grid'));
    btnViewList.addEventListener('click', () => setViewMode('list'));
  }
}

export function setupCustomDropdowns() {
  const dropdownFilters = document.getElementById('dropdown-filters');
  const btnFiltersTrigger = document.getElementById('btn-filters-trigger');
  const dropdownFiltersMenu = document.getElementById('dropdown-filters-menu');
  const btnFiltersReset = document.getElementById('btn-filters-reset');
  const checkboxFavorites = document.getElementById('filter-favorites');
  const checkboxHideIncompatible = document.getElementById('filter-hide-incompatible');

  const dropdownCat = document.getElementById('dropdown-category');
  const dropdownCatBtn = document.getElementById('dropdown-cat-btn');
  const dropdownCatLabel = document.getElementById('dropdown-cat-label');
  const dropdownCatMenu = document.getElementById('dropdown-cat-menu');

  const dropdownSort = document.getElementById('dropdown-sort');
  const dropdownSortBtn = document.getElementById('dropdown-sort-btn');
  const dropdownSortLabel = document.getElementById('dropdown-sort-label');
  const dropdownSortMenu = document.getElementById('dropdown-sort-menu');

  const dropdownTheme = document.getElementById('dropdown-theme');
  const dropdownThemeBtn = document.getElementById('dropdown-theme-btn');
  const dropdownThemeLabel = document.getElementById('dropdown-theme-label');
  const dropdownThemeMenu = document.getElementById('dropdown-theme-menu');

  btnFiltersTrigger?.addEventListener('click', (e) => {
    e.stopPropagation();
    closeAllSubDropdowns();
    if (dropdownTheme) {
      dropdownTheme.classList.remove('open');
      dropdownThemeMenu?.classList.add('hidden');
    }
    dropdownFilters?.classList.toggle('open');
    dropdownFiltersMenu?.classList.toggle('hidden');
  });

  dropdownFiltersMenu?.addEventListener('click', (e) => {
    e.stopPropagation();
    if (!e.target.closest('#dropdown-category') && !e.target.closest('#dropdown-sort')) {
      closeAllSubDropdowns();
    }
  });

  function bindListDropdownKeyboard(dropdownEl, triggerEl, menuEl, openSelf, closeSelf) {
    if (!dropdownEl || !triggerEl || !menuEl) return;

    menuEl.addEventListener('mouseover', (e) => {
      const item = e.target.closest('.dropdown-item');
      if (!item || !menuEl.contains(item)) return;
      clearMenuHighlight(menuEl);
    });

    dropdownEl.addEventListener('keydown', (e) => {
      const isOpen = dropdownEl.classList.contains('open');

      if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
        e.preventDefault();
        e.stopPropagation();
        if (!isOpen) {
          openSelf();
          highlightInitialMenuItem(menuEl, e.key === 'ArrowUp');
        } else {
          moveMenuHighlight(menuEl, e.key === 'ArrowDown' ? 1 : -1);
        }
        return;
      }

      if (!isOpen) return;

      if (e.key === 'Home') {
        e.preventDefault();
        e.stopPropagation();
        setMenuHighlight(menuEl, 0);
      } else if (e.key === 'End') {
        e.preventDefault();
        e.stopPropagation();
        const items = getMenuItems(menuEl);
        if (items.length) setMenuHighlight(menuEl, items.length - 1);
      } else if (e.key === 'Enter' || e.key === ' ') {
        e.preventDefault();
        e.stopPropagation();
        const activeItem =
          menuEl.querySelector('.dropdown-item.kb-active') ||
          menuEl.querySelector('.dropdown-item.selected') ||
          getMenuItems(menuEl)[0];
        if (activeItem) {
          activeItem.click();
          triggerEl.focus();
        }
      } else if (e.key === 'Escape') {
        e.preventDefault();
        e.stopPropagation();
        closeSelf();
        triggerEl.focus();
      } else if (e.key === 'Tab') {
        closeSelf();
      }
    });
  }

  const openCatDropdown = () => {
    dropdownSort?.classList.remove('open');
    dropdownSortMenu?.classList.add('hidden');
    clearMenuHighlight(dropdownSortMenu);
    dropdownCat?.classList.add('open');
    dropdownCatMenu?.classList.remove('hidden');
  };
  const closeCatDropdown = () => {
    dropdownCat?.classList.remove('open');
    dropdownCatMenu?.classList.add('hidden');
    clearMenuHighlight(dropdownCatMenu);
  };

  const openSortDropdown = () => {
    dropdownCat?.classList.remove('open');
    dropdownCatMenu?.classList.add('hidden');
    clearMenuHighlight(dropdownCatMenu);
    dropdownSort?.classList.add('open');
    dropdownSortMenu?.classList.remove('hidden');
  };
  const closeSortDropdown = () => {
    dropdownSort?.classList.remove('open');
    dropdownSortMenu?.classList.add('hidden');
    clearMenuHighlight(dropdownSortMenu);
  };

  const openThemeDropdown = () => {
    if (dropdownFilters) {
      dropdownFilters.classList.remove('open');
      dropdownFiltersMenu?.classList.add('hidden');
    }
    closeAllSubDropdowns();
    dropdownTheme?.classList.add('open');
    dropdownThemeMenu?.classList.remove('hidden');
  };
  const closeThemeDropdown = () => {
    dropdownTheme?.classList.remove('open');
    dropdownThemeMenu?.classList.add('hidden');
    clearMenuHighlight(dropdownThemeMenu);
  };

  dropdownCatBtn?.addEventListener('click', (e) => {
    e.stopPropagation();
    if (dropdownCat?.classList.contains('open')) {
      closeCatDropdown();
    } else {
      openCatDropdown();
      if (e.detail === 0) highlightInitialMenuItem(dropdownCatMenu);
    }
  });

  dropdownSortBtn?.addEventListener('click', (e) => {
    e.stopPropagation();
    if (dropdownSort?.classList.contains('open')) {
      closeSortDropdown();
    } else {
      openSortDropdown();
      if (e.detail === 0) highlightInitialMenuItem(dropdownSortMenu);
    }
  });

  dropdownThemeBtn?.addEventListener('click', (e) => {
    e.stopPropagation();
    if (dropdownTheme?.classList.contains('open')) {
      closeThemeDropdown();
    } else {
      openThemeDropdown();
      if (e.detail === 0) highlightInitialMenuItem(dropdownThemeMenu);
    }
  });

  bindListDropdownKeyboard(dropdownCat, dropdownCatBtn, dropdownCatMenu, openCatDropdown, closeCatDropdown);
  bindListDropdownKeyboard(dropdownSort, dropdownSortBtn, dropdownSortMenu, openSortDropdown, closeSortDropdown);
  bindListDropdownKeyboard(dropdownTheme, dropdownThemeBtn, dropdownThemeMenu, openThemeDropdown, closeThemeDropdown);

  dropdownSortMenu?.addEventListener('click', (e) => {
    const item = e.target.closest('.dropdown-item');
    if (!item) return;
    state.selectedSort = item.dataset.value;
    if (dropdownSortLabel) {
      dropdownSortLabel.textContent = item.querySelector('span').textContent;
    }

    dropdownSortMenu.querySelectorAll('.dropdown-item').forEach((i) => {
      i.classList.remove('selected');
      i.querySelector('.check-icon')?.classList.add('hidden');
    });
    item.classList.add('selected');
    item.querySelector('.check-icon')?.classList.remove('hidden');

    dropdownSort?.classList.remove('open');
    dropdownSortMenu?.classList.add('hidden');
    clearMenuHighlight(dropdownSortMenu);
    updateFilterBadge();
    renderCallback({ reason: 'filter' });
  });

  dropdownCatMenu?.addEventListener('click', (e) => {
    const item = e.target.closest('.dropdown-item');
    if (!item) return;
    state.selectedCategory = item.dataset.value;
    if (dropdownCatLabel) {
      dropdownCatLabel.textContent = item.querySelector('span').textContent;
    }

    dropdownCatMenu.querySelectorAll('.dropdown-item').forEach((i) => {
      i.classList.remove('selected');
      i.querySelector('.check-icon')?.classList.add('hidden');
    });
    item.classList.add('selected');
    item.querySelector('.check-icon')?.classList.remove('hidden');

    dropdownCat?.classList.remove('open');
    dropdownCatMenu?.classList.add('hidden');
    clearMenuHighlight(dropdownCatMenu);
    updateFilterBadge();
    renderCallback({ reason: 'filter' });
  });

  checkboxFavorites?.addEventListener('change', (e) => {
    state.filterFavoritesOnly = e.target.checked;
    updateFilterBadge();
    renderCallback({ reason: 'filter' });
  });

  checkboxHideIncompatible?.addEventListener('change', (e) => {
    state.filterHideIncompatible = e.target.checked;
    updateFilterBadge();
    renderCallback({ reason: 'filter' });
  });

  btnFiltersReset?.addEventListener('click', (e) => {
    e.stopPropagation();
    resetAllFilters();
  });

  dropdownThemeMenu?.addEventListener('click', (e) => {
    const item = e.target.closest('.dropdown-item');
    if (!item) return;
    const preset = item.dataset.value;
    if (dropdownThemeLabel) {
      dropdownThemeLabel.textContent = item.querySelector('span').textContent;
    }

    dropdownThemeMenu.querySelectorAll('.dropdown-item').forEach((i) => {
      i.classList.remove('selected');
      i.querySelector('.check-icon')?.classList.add('hidden');
    });
    item.classList.add('selected');
    item.querySelector('.check-icon')?.classList.remove('hidden');

    dropdownTheme?.classList.remove('open');
    dropdownThemeMenu?.classList.add('hidden');
    clearMenuHighlight(dropdownThemeMenu);

    themeSelectedCallback(preset, e);
  });

  document.addEventListener('click', (e) => {
    if (dropdownFilters && !dropdownFilters.contains(e.target)) {
      dropdownFilters.classList.remove('open');
      dropdownFiltersMenu?.classList.add('hidden');
    }
    closeAllSubDropdowns();
    if (dropdownTheme) {
      dropdownTheme.classList.remove('open');
      dropdownThemeMenu?.classList.add('hidden');
      clearMenuHighlight(dropdownThemeMenu);
    }
  });
}
