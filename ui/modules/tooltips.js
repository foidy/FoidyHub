let tooltipTimer = null;
let activeTooltipTarget = null;
let activeTooltipText = '';

const IGNORE_HOTKEYS = new Set([
  'клик', 'выбор', 'ссылка', 'звезда', 'полный', 'мини', 'стоп',
  'развернуть', 'сохранить', 'клавиша', 'двойной клик',
  'click', 'select', 'link', 'star', 'save', 'stop',
  'double click', 'mini', 'expand', 'maximize',
]);

const AUTO_TRUNCATE_SELECTOR = [
  '.card-name',
  '.card-desc',
  '.card-category-badge',
  '.status-label',
  '.list-name',
  '.list-desc',
  '.dropdown-label',
  '.dropdown-item > span',
  '.filter-switch-label',
  '.filters-popover-title',
  '.filters-btn-text',
  '.theme-card-name',
  '.context-menu-header-name',
  '.context-menu-header-badge',
  '.context-menu-item-left > span',
  '.palette-item-title',
  '.palette-item-sub',
  '.palette-scope-chip',
  '.palette-hint-right',
  '.banner-text > span',
  '.autostart-popover-name',
  '.titlebar-command-bar-text',
  '[data-auto-ellipsis-tooltip]',
].join(', ');

function isElementTextTruncated(el) {
  if (!el || typeof el.textContent !== 'string') return false;
  const text = el.textContent.trim();
  if (!text) return false;

  if (el.scrollWidth - el.clientWidth > 1) {
    return true;
  }

  if (el.scrollHeight - el.clientHeight > 1) {
    const style =
      typeof window !== 'undefined' && typeof window.getComputedStyle === 'function'
        ? window.getComputedStyle(el)
        : null;
    if (!style) return true;
    const overflowY = style.overflowY || style.overflow;
    const lineClamp = style.webkitLineClamp || style.getPropertyValue('-webkit-line-clamp');
    if (
      overflowY === 'hidden' ||
      overflowY === 'clip' ||
      (lineClamp && lineClamp !== 'none')
    ) {
      return true;
    }
  }

  return false;
}

function resolveTooltipTarget(rawTarget) {
  if (!rawTarget || typeof rawTarget.closest !== 'function') return null;

  const explicitEl = rawTarget.closest('[data-tooltip], [title]');
  const truncEl = rawTarget.closest(AUTO_TRUNCATE_SELECTOR);

  if (truncEl && isElementTextTruncated(truncEl)) {
    const isOwnExplicit =
      explicitEl === truncEl &&
      (truncEl.hasAttribute('data-tooltip') || truncEl.hasAttribute('title'));
    const isInsideExplicitContainer =
      !explicitEl || (explicitEl !== truncEl && explicitEl.contains(truncEl));

    if (!isOwnExplicit && isInsideExplicitContainer) {
      return {
        el: truncEl,
        text: truncEl.textContent.trim(),
        hotkey: '',
        isAutoTruncated: true,
      };
    }
  }

  if (!explicitEl) return null;

  if (explicitEl.hasAttribute('title') && !explicitEl.getAttribute('data-tooltip')) {
    const rawTitle = explicitEl.getAttribute('title').trim();
    explicitEl.removeAttribute('title');
    const match = rawTitle.match(/^(.*?)\s*\(([^)]+)\)$/);
    if (match) {
      explicitEl.setAttribute('data-tooltip', match[1]);
      if (!explicitEl.getAttribute('data-tooltip-hotkey')) {
        explicitEl.setAttribute('data-tooltip-hotkey', match[2]);
      }
    } else {
      explicitEl.setAttribute('data-tooltip', rawTitle);
    }
  } else if (explicitEl.hasAttribute('title')) {
    explicitEl.removeAttribute('title');
  }

  const text = explicitEl.getAttribute('data-tooltip');
  if (!text) return null;

  return {
    el: explicitEl,
    text,
    hotkey: explicitEl.getAttribute('data-tooltip-hotkey') || '',
    isAutoTruncated: false,
  };
}

export function setupRichTooltips() {
  const richTooltip = document.getElementById('rich-tooltip');
  if (!richTooltip) return;
  const tooltipText = richTooltip.querySelector('.tooltip-text');
  const tooltipKbd = richTooltip.querySelector('.tooltip-kbd');

  function hideTooltip() {
    if (tooltipTimer) {
      clearTimeout(tooltipTimer);
      tooltipTimer = null;
    }
    richTooltip.classList.remove('visible');
    activeTooltipTarget = null;
    activeTooltipText = '';
  }

  function showTooltipFor(target) {
    const resolved = resolveTooltipTarget(target);
    if (!resolved) {
      hideTooltip();
      return;
    }

    const { el, text, hotkey, isAutoTruncated } = resolved;

    if (
      activeTooltipTarget === el &&
      activeTooltipText === text &&
      richTooltip.classList.contains('visible')
    ) {
      return;
    }

    activeTooltipTarget = el;
    activeTooltipText = text;
    if (tooltipTimer) clearTimeout(tooltipTimer);

    const delay = richTooltip.classList.contains('visible') ? 80 : 400;
    tooltipTimer = setTimeout(() => {
      if (activeTooltipTarget !== el || !el.isConnected) return;
      tooltipText.textContent = text;

      const cleanHotkey = (hotkey || '').trim();
      const isValidHotkey = cleanHotkey && !IGNORE_HOTKEYS.has(cleanHotkey.toLowerCase());

      if (isValidHotkey) {
        tooltipKbd.textContent = cleanHotkey;
        tooltipKbd.classList.remove('hidden');
        tooltipKbd.style.display = '';
      } else {
        tooltipKbd.textContent = '';
        tooltipKbd.classList.add('hidden');
        tooltipKbd.style.display = 'none';
      }

      richTooltip.classList.toggle('multiline', isAutoTruncated || text.length > 64);
      richTooltip.classList.remove('hidden');
      const rect = el.getBoundingClientRect();
      const tipRect = richTooltip.getBoundingClientRect();

      let top = Math.round(rect.top - tipRect.height - 8);
      let left = Math.round(rect.left + rect.width / 2 - tipRect.width / 2);

      if (top < 8) {
        top = Math.round(rect.bottom + 8);
      }
      if (top + tipRect.height > window.innerHeight - 8) {
        top = Math.round(Math.max(8, window.innerHeight - tipRect.height - 8));
      }
      left = Math.round(Math.max(8, Math.min(window.innerWidth - tipRect.width - 8, left)));

      richTooltip.style.top = `${top}px`;
      richTooltip.style.left = `${left}px`;

      requestAnimationFrame(() => {
        if (activeTooltipTarget !== el || !el.isConnected) return;
        richTooltip.classList.add('visible');
      });
    }, delay);
  }

  document.addEventListener('mouseover', (e) => showTooltipFor(e.target));
  document.addEventListener('mouseout', (e) => {
    const related = e.relatedTarget;
    if (activeTooltipTarget && (!related || !activeTooltipTarget.contains(related))) {
      hideTooltip();
    }
  });
  document.addEventListener('mousedown', hideTooltip);
  document.addEventListener('click', hideTooltip);
  document.addEventListener('wheel', hideTooltip, { passive: true });
  window.addEventListener('blur', hideTooltip);
}
