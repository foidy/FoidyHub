import { formatNumber, formatSpeed, invoke, state, t } from './state.js';

let confirmResolve = null;
let confirmCloseTimer = null;
let hubUpdateCloseTimer = null;

export function showCustomConfirm({
  title = t('confirm.uninstall_title'),
  message = t('confirm.uninstall_message'),
  submessage = '',
  okText = t('confirm.uninstall_ok'),
  cancelText = t('confirm.cancel'),
  icon = 'trash',
  variant = 'danger',
} = {}) {
  const modalConfirm = document.getElementById('modal-confirm');
  const confirmTitle = document.getElementById('confirm-title');
  const confirmMessage = document.getElementById('confirm-message');
  const confirmSubmessage = document.getElementById('confirm-submessage');
  const confirmIconBox = document.getElementById('confirm-icon-box');
  const btnConfirmCancel = document.getElementById('btn-confirm-cancel');
  const btnConfirmOk = document.getElementById('btn-confirm-ok');

  return new Promise((resolve) => {
    if (confirmCloseTimer !== null) {
      clearTimeout(confirmCloseTimer);
      confirmCloseTimer = null;
    }
    if (confirmResolve) {
      const prevResolve = confirmResolve;
      confirmResolve = null;
      prevResolve(false);
    }
    confirmResolve = resolve;
    if (confirmTitle) confirmTitle.textContent = title;
    if (confirmMessage) confirmMessage.textContent = message;
    if (confirmSubmessage) {
      if (submessage) {
        confirmSubmessage.textContent = submessage;
        confirmSubmessage.classList.remove('hidden');
      } else {
        confirmSubmessage.textContent = '';
        confirmSubmessage.classList.add('hidden');
      }
    }
    if (btnConfirmOk) {
      btnConfirmOk.textContent = okText;
      btnConfirmOk.classList.toggle('primary', variant === 'primary');
    }
    if (btnConfirmCancel) btnConfirmCancel.textContent = cancelText;

    if (confirmIconBox) {
      confirmIconBox.classList.toggle('primary', variant === 'primary');
      if (icon === 'reset') {
        confirmIconBox.innerHTML = `
          <svg width="22" height="22" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"
            stroke-linecap="round" stroke-linejoin="round">
            <path d="M3 12a9 9 0 1 0 9-9 9.75 9.75 0 0 0-6.74 2.74L3 8" />
            <path d="M3 3v5h5" />
          </svg>
        `;
      } else if (icon === 'launch') {
        confirmIconBox.innerHTML = `
          <svg width="22" height="22" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"
            stroke-linecap="round" stroke-linejoin="round">
            <polygon points="5 3 19 12 5 21 5 3" />
          </svg>
        `;
      } else if (icon === 'install') {
        confirmIconBox.innerHTML = `
          <svg width="22" height="22" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"
            stroke-linecap="round" stroke-linejoin="round">
            <path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4" />
            <polyline points="7 10 12 15 17 10" />
            <line x1="12" y1="15" x2="12" y2="3" />
          </svg>
        `;
      } else {
        confirmIconBox.innerHTML = `
          <svg width="22" height="22" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"
            stroke-linecap="round" stroke-linejoin="round">
            <polyline points="3 6 5 6 21 6" />
            <path d="M19 6v14a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2V6m3 0V4a2 2 0 0 1 2-2h4a2 2 0 0 1 2 2v2" />
            <line x1="10" y1="11" x2="10" y2="17" />
            <line x1="14" y1="11" x2="14" y2="17" />
          </svg>
        `;
      }
    }

    if (modalConfirm) {
      modalConfirm.classList.remove('overlay-closing');
      modalConfirm.classList.remove('hidden');
    }
  });
}

export function closeConfirmModal(result) {
  const modalConfirm = document.getElementById('modal-confirm');
  const btnConfirmOk = document.getElementById('btn-confirm-ok');
  const confirmIconBox = document.getElementById('confirm-icon-box');

  if (
    !modalConfirm ||
    modalConfirm.classList.contains('hidden') ||
    modalConfirm.classList.contains('overlay-closing')
  ) {
    return;
  }
  if (confirmCloseTimer !== null) {
    clearTimeout(confirmCloseTimer);
    confirmCloseTimer = null;
  }
  if (typeof window !== 'undefined' && window.ThemeManager?.isReducedMotion?.()) {
    modalConfirm.classList.add('hidden');
    modalConfirm.classList.remove('overlay-closing');
    if (confirmResolve) {
      confirmResolve(result);
      confirmResolve = null;
    }
    return;
  }
  modalConfirm.classList.add('overlay-closing');
  confirmCloseTimer = setTimeout(() => {
    confirmCloseTimer = null;
    modalConfirm.classList.add('hidden');
    modalConfirm.classList.remove('overlay-closing');
    if (confirmResolve) {
      confirmResolve(result);
      confirmResolve = null;
    }
    if (btnConfirmOk) btnConfirmOk.classList.remove('primary');
    if (confirmIconBox) confirmIconBox.classList.remove('primary');
  }, 140);
}

function classifyReleaseNotesSection(title) {
  const lower = String(title || '').toLowerCase();
  if (lower.includes('добав') || lower.includes('нов') || lower.includes('add') || lower.includes('new') || lower.includes('feat')) {
    return 'is-added';
  }
  if (
    lower.includes('улучш') ||
    lower.includes('измен') ||
    lower.includes('оптим') ||
    lower.includes('improv') ||
    lower.includes('chang') ||
    lower.includes('optim')
  ) {
    return 'is-improved';
  }
  if (lower.includes('исправ') || lower.includes('фикс') || lower.includes('fix') || lower.includes('bug')) {
    return 'is-fixed';
  }
  return 'is-default';
}

function appendReleaseNotesInline(parent, text) {
  const tokenRe = /(\*\*[^*]+\*\*|`[^`]+`|\[([^\]]+)\]\((https?:\/\/[^)\s]+)\))/g;
  let lastIndex = 0;
  let match;
  while ((match = tokenRe.exec(text)) !== null) {
    if (match.index > lastIndex) {
      parent.appendChild(document.createTextNode(text.slice(lastIndex, match.index)));
    }
    const tok = match[0];
    if (tok.startsWith('**') && tok.endsWith('**')) {
      const strong = document.createElement('strong');
      strong.textContent = tok.slice(2, -2);
      parent.appendChild(strong);
    } else if (tok.startsWith('`') && tok.endsWith('`')) {
      const code = document.createElement('code');
      code.className = 'update-notes-code';
      code.textContent = tok.slice(1, -1);
      parent.appendChild(code);
    } else if (match[2]) {
      parent.appendChild(document.createTextNode(match[2]));
    }
    lastIndex = tokenRe.lastIndex;
  }
  if (lastIndex < text.length) {
    parent.appendChild(document.createTextNode(text.slice(lastIndex)));
  }
}

function parseReleaseNotes(markdown, latestVersion) {
  const raw = String(markdown || '').replace(/\r\n?/g, '\n').trim();
  if (!raw) return [];

  const normVer = String(latestVersion || '').replace(/^v/i, '').trim().toLowerCase();
  const sections = [];
  let current = null;

  const ensureSection = (title) => {
    current = { title, items: [], paragraphs: [] };
    sections.push(current);
  };

  for (const rawLine of raw.split('\n')) {
    const line = rawLine.trim();
    if (!line || /^(-{3,}|\*{3,}|_{3,})$/.test(line)) continue;

    const headingMatch = line.match(/^(#{1,4})\s+(.+)$/);
    if (headingMatch) {
      const level = headingMatch[1].length;
      const headingText = headingMatch[2].trim();
      const lowerHeading = headingText.toLowerCase();
      const strippedVer = lowerHeading.replace(/^v/i, '');
      const isDuplicateVersionHeading =
        level <= 2 &&
        normVer &&
        (strippedVer === normVer ||
          lowerHeading.endsWith(`v${normVer}`) ||
          lowerHeading.endsWith(` ${normVer}`));
      if (isDuplicateVersionHeading) {
        continue;
      }
      ensureSection(headingText);
      continue;
    }

    const bulletMatch = line.match(/^[-*•]\s+(.+)$/);
    if (bulletMatch) {
      if (!current) ensureSection('');
      current.items.push(bulletMatch[1].trim());
      continue;
    }

    if (!current) ensureSection('');
    current.paragraphs.push(line);
  }

  return sections.filter((s) => s.items.length > 0 || s.paragraphs.length > 0);
}

function syncHubUpdateNotesScrollFade() {
  const contentEl = document.getElementById('hub-update-notes-content');
  if (!contentEl) return;
  const hasOverflow = contentEl.scrollHeight > contentEl.clientHeight + 2;
  const atBottom = contentEl.scrollTop + contentEl.clientHeight >= contentEl.scrollHeight - 4;
  contentEl.classList.toggle('has-scroll-fade', hasOverflow && !atBottom);
}

function renderHubUpdateNotes(markdown, latestVersion) {
  const wrapEl = document.getElementById('hub-update-notes-wrap');
  const contentEl = document.getElementById('hub-update-notes-content');
  if (!wrapEl || !contentEl) return;

  contentEl.replaceChildren();
  contentEl.scrollTop = 0;

  const sections = parseReleaseNotes(markdown, latestVersion);
  if (sections.length === 0) {
    wrapEl.classList.add('hidden');
    contentEl.classList.remove('has-scroll-fade');
    return;
  }

  for (const sec of sections) {
    const secEl = document.createElement('div');
    secEl.className = 'update-notes-section';

    if (sec.title) {
      const badge = document.createElement('span');
      badge.className = `update-notes-cat ${classifyReleaseNotesSection(sec.title)}`;
      const dot = document.createElement('span');
      dot.className = 'update-notes-cat-dot';
      badge.appendChild(dot);
      badge.appendChild(document.createTextNode(sec.title));
      secEl.appendChild(badge);
    }

    for (const paraText of sec.paragraphs) {
      const p = document.createElement('p');
      p.className = 'update-notes-para';
      appendReleaseNotesInline(p, paraText);
      secEl.appendChild(p);
    }

    if (sec.items.length > 0) {
      const ul = document.createElement('ul');
      ul.className = 'update-notes-list';
      for (const itemText of sec.items) {
        const li = document.createElement('li');
        li.className = 'update-notes-item';

        const bullet = document.createElement('span');
        bullet.className = 'update-notes-bullet';
        bullet.setAttribute('aria-hidden', 'true');

        const textSpan = document.createElement('span');
        textSpan.className = 'update-notes-item-text';
        appendReleaseNotesInline(textSpan, itemText);

        li.appendChild(bullet);
        li.appendChild(textSpan);
        ul.appendChild(li);
      }
      secEl.appendChild(ul);
    }

    contentEl.appendChild(secEl);
  }

  wrapEl.classList.remove('hidden');
}

export function openHubUpdateModal() {
  const info = state.hubUpdateInfo;
  if (!info || !info.has_update) return;

  const modalEl = document.getElementById('modal-hub-update');
  const curEl = document.getElementById('hub-update-cur-ver');
  const newEl = document.getElementById('hub-update-new-ver');
  const ghLink = document.getElementById('hub-update-github-link');
  const errBox = document.getElementById('hub-update-error-box');
  const progWrap = document.getElementById('hub-update-progress-wrap');
  const startBtn = document.getElementById('btn-start-hub-update');
  const startText = document.getElementById('btn-start-hub-update-text');
  const laterBtn = document.getElementById('btn-hub-update-later');
  const closeBtn = document.getElementById('btn-close-hub-update');

  if (hubUpdateCloseTimer !== null) {
    clearTimeout(hubUpdateCloseTimer);
    hubUpdateCloseTimer = null;
  }

  if (curEl) curEl.textContent = `v${info.current_version || state.hubVersion}`;
  if (newEl) newEl.textContent = `v${info.latest_version}`;
  if (ghLink) {
    ghLink.dataset.externalUrl =
      info.release_page_url || 'https://github.com/foidy/FoidyHub/releases/latest';
  }

  renderHubUpdateNotes(info.release_notes, info.latest_version);

  if (!state.hubUpdateInstalling) {
    errBox?.classList.add('hidden');
    progWrap?.classList.add('hidden');
    modalEl?.classList.remove('has-progress', 'has-error');
    if (startBtn) startBtn.disabled = !info.download_url;
    if (laterBtn) laterBtn.disabled = false;
    if (closeBtn) closeBtn.disabled = false;
    if (startText) startText.textContent = t('download.update_btn');
  }

  if (modalEl) {
    modalEl.classList.remove('overlay-closing');
    modalEl.classList.remove('hidden');
    modalEl.setAttribute('aria-hidden', 'false');
    requestAnimationFrame(syncHubUpdateNotesScrollFade);
  }
}

export function closeHubUpdateModal() {
  if (state.hubUpdateInstalling) return;
  const modalEl = document.getElementById('modal-hub-update');
  if (
    !modalEl ||
    modalEl.classList.contains('hidden') ||
    modalEl.classList.contains('overlay-closing')
  ) {
    return;
  }
  if (hubUpdateCloseTimer !== null) {
    clearTimeout(hubUpdateCloseTimer);
    hubUpdateCloseTimer = null;
  }
  if (typeof window !== 'undefined' && window.ThemeManager?.isReducedMotion?.()) {
    modalEl.classList.add('hidden');
    modalEl.classList.remove('overlay-closing');
    modalEl.setAttribute('aria-hidden', 'true');
    return;
  }
  modalEl.classList.add('overlay-closing');
  hubUpdateCloseTimer = setTimeout(() => {
    hubUpdateCloseTimer = null;
    modalEl.classList.add('hidden');
    modalEl.classList.remove('overlay-closing');
    modalEl.setAttribute('aria-hidden', 'true');
  }, 140);
}

export function setHubUpdateDownloadingState() {
  const modalEl = document.getElementById('modal-hub-update');
  const startBtn = document.getElementById('btn-start-hub-update');
  const startText = document.getElementById('btn-start-hub-update-text');
  const laterBtn = document.getElementById('btn-hub-update-later');
  const closeBtn = document.getElementById('btn-close-hub-update');
  const progWrap = document.getElementById('hub-update-progress-wrap');
  const stageEl = document.getElementById('hub-update-progress-stage');
  const statsEl = document.getElementById('hub-update-progress-stats');
  const fillEl = document.getElementById('hub-update-progress-fill');
  const errBox = document.getElementById('hub-update-error-box');

  if (startBtn) startBtn.disabled = true;
  if (laterBtn) laterBtn.disabled = true;
  if (closeBtn) closeBtn.disabled = true;
  if (startText) startText.textContent = t('download.downloading_btn');
  errBox?.classList.add('hidden');
  progWrap?.classList.remove('hidden');
  modalEl?.classList.add('has-progress');
  modalEl?.classList.remove('has-error');
  if (stageEl) stageEl.textContent = t('download.stage_downloading');
  if (statsEl) statsEl.textContent = `${formatNumber(0)}%`;
  if (fillEl) fillEl.style.width = '2%';
  requestAnimationFrame(syncHubUpdateNotesScrollFade);
}

export function setHubUpdateProgressUI(payload) {
  const stageEl = document.getElementById('hub-update-progress-stage');
  const statsEl = document.getElementById('hub-update-progress-stats');
  const fillEl = document.getElementById('hub-update-progress-fill');

  let stage = 'downloading';
  let pct = 0;
  let speedBps = null;

  if (typeof payload === 'number') {
    pct = payload;
    if (pct >= 100) stage = 'installing';
  } else if (payload && typeof payload === 'object') {
    stage = payload.stage || 'downloading';
    pct = Number(payload.percent) || 0;
    speedBps = typeof payload.speed_bps === 'number' ? payload.speed_bps : null;
  }

  const clampedPct = Math.max(0, Math.min(100, Math.round(pct)));
  if (fillEl) fillEl.style.width = `${clampedPct}%`;
  if (stageEl) {
    stageEl.textContent =
      stage === 'installing' ? t('download.stage_installing') : t('download.stage_downloading');
  }
  if (statsEl) {
    const speedLabel = speedBps && speedBps > 0 ? formatSpeed(speedBps) : '';
    statsEl.textContent =
      stage !== 'installing' && speedLabel
        ? `${formatNumber(clampedPct)}% • ${speedLabel}`
        : `${formatNumber(clampedPct)}%`;
  }
}

export function setHubUpdateErrorUI(message) {
  const modalEl = document.getElementById('modal-hub-update');
  const startBtn = document.getElementById('btn-start-hub-update');
  const startText = document.getElementById('btn-start-hub-update-text');
  const laterBtn = document.getElementById('btn-hub-update-later');
  const closeBtn = document.getElementById('btn-close-hub-update');
  const progWrap = document.getElementById('hub-update-progress-wrap');
  const errBox = document.getElementById('hub-update-error-box');

  if (startBtn) startBtn.disabled = false;
  if (laterBtn) laterBtn.disabled = false;
  if (closeBtn) closeBtn.disabled = false;
  if (startText) startText.textContent = t('download.retry_btn');
  progWrap?.classList.add('hidden');
  modalEl?.classList.remove('has-progress');
  modalEl?.classList.add('has-error');
  if (errBox) {
    errBox.textContent = message;
    errBox.classList.remove('hidden');
  }
  requestAnimationFrame(syncHubUpdateNotesScrollFade);
}

export function setupModalBaseListeners() {
  const modalConfirm = document.getElementById('modal-confirm');
  document.getElementById('btn-close-confirm')?.addEventListener('click', () => closeConfirmModal(false));
  document.getElementById('btn-confirm-cancel')?.addEventListener('click', () => closeConfirmModal(false));
  document.getElementById('btn-confirm-ok')?.addEventListener('click', () => closeConfirmModal(true));
  modalConfirm?.addEventListener('mousedown', (e) => {
    if (e.target === modalConfirm) closeConfirmModal(false);
  });

  const modalHubUpdate = document.getElementById('modal-hub-update');
  document.getElementById('btn-close-hub-update')?.addEventListener('click', closeHubUpdateModal);
  document.getElementById('btn-hub-update-later')?.addEventListener('click', closeHubUpdateModal);
  modalHubUpdate?.addEventListener('mousedown', (e) => {
    if (e.target === modalHubUpdate) closeHubUpdateModal();
  });

  document.getElementById('hub-update-github-link')?.addEventListener('click', (e) => {
    e.preventDefault();
    const targetUrl =
      e.currentTarget?.dataset?.externalUrl ||
      state.hubUpdateInfo?.release_page_url ||
      'https://github.com/foidy/FoidyHub/releases/latest';
    invoke('open_external_url', { url: targetUrl }).catch(() => {});
  });

  document
    .getElementById('hub-update-notes-content')
    ?.addEventListener('scroll', syncHubUpdateNotesScrollFade, { passive: true });
}
