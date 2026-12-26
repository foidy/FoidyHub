const MAX_TOASTS = 5;
const NORMAL_TOAST_DURATION_MS = 3200;
const ERROR_TOAST_DURATION_MS = 4200;
const TOAST_EXIT_MS = 280;

const toastTimers = new WeakMap();

function dismissToast(toast) {
  if (!toast || toast.dataset.dismissing === 'true') return;
  toast.dataset.dismissing = 'true';
  const prevTimer = toastTimers.get(toast);
  if (prevTimer) {
    clearTimeout(prevTimer);
    toastTimers.delete(toast);
  }
  toast.style.transition =
    'opacity 0.28s var(--ease-smooth), transform 0.28s var(--ease-smooth)';
  toast.style.opacity = '0';
  toast.style.transform = 'translateX(20px) scale(0.96)';
  setTimeout(() => {
    if (toast.parentElement) toast.remove();
  }, TOAST_EXIT_MS);
}

function scheduleToastDismiss(toast, durationMs) {
  const prevTimer = toastTimers.get(toast);
  if (prevTimer) clearTimeout(prevTimer);
  const timer = setTimeout(() => {
    toastTimers.delete(toast);
    dismissToast(toast);
  }, durationMs);
  toastTimers.set(toast, timer);
}

export function showToast(text, isError = false) {
  const toastShelf = document.getElementById('toast-shelf');
  if (!toastShelf) return;

  const message = String(text ?? '');
  const durationMs = isError ? ERROR_TOAST_DURATION_MS : NORMAL_TOAST_DURATION_MS;
  const kind = isError ? 'error' : 'info';

  const existing = Array.from(toastShelf.children).find(
    (el) =>
      el.dataset.dismissing !== 'true' &&
      el.dataset.toastKind === kind &&
      el.textContent === message
  );
  if (existing) {
    scheduleToastDismiss(existing, durationMs);
    return;
  }

  while (toastShelf.children.length >= MAX_TOASTS) {
    const oldest = toastShelf.firstElementChild;
    const prevTimer = toastTimers.get(oldest);
    if (prevTimer) {
      clearTimeout(prevTimer);
      toastTimers.delete(oldest);
    }
    oldest.remove();
  }

  const toast = document.createElement('div');
  toast.className = isError ? 'toast-msg error' : 'toast-msg';
  toast.dataset.toastKind = kind;
  toast.textContent = message;
  toast.addEventListener('click', () => dismissToast(toast));
  toastShelf.appendChild(toast);

  scheduleToastDismiss(toast, durationMs);
}
