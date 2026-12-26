const EDGE_THRESHOLD_PX = 2;
const managedContainers = new Set();
const scheduledFrames = new WeakMap();

export function syncScrollEdgeFade(el) {
  if (!el) return;

  const clientHeight = el.clientHeight;
  if (clientHeight <= 0) {
    el.classList.remove('has-scroll-top', 'has-scroll-bottom');
    return;
  }

  const maxScroll = el.scrollHeight - clientHeight;
  const hasOverflow = maxScroll > EDGE_THRESHOLD_PX;
  const hasTop = hasOverflow && el.scrollTop > EDGE_THRESHOLD_PX;
  const hasBottom = hasOverflow && maxScroll - el.scrollTop > EDGE_THRESHOLD_PX;

  el.classList.toggle('has-scroll-top', hasTop);
  el.classList.toggle('has-scroll-bottom', hasBottom);
}

function scheduleSync(el) {
  if (!el || scheduledFrames.has(el)) return;
  const rafId = requestAnimationFrame(() => {
    scheduledFrames.delete(el);
    syncScrollEdgeFade(el);
  });
  scheduledFrames.set(el, rafId);
}

function bindScrollEdgeFade(el) {
  if (!el || managedContainers.has(el)) return;
  managedContainers.add(el);
  el.classList.add('scroll-fade-edges');

  el.addEventListener('scroll', () => scheduleSync(el), { passive: true });

  if (typeof ResizeObserver === 'function') {
    const ro = new ResizeObserver(() => scheduleSync(el));
    ro.observe(el);
    Array.from(el.children).forEach((child) => ro.observe(child));
  }

  scheduleSync(el);
}

export function setupScrollEdgeFades() {
  const targets = [
    document.querySelector('.cards-scroll-container'),
    document.querySelector('#modal-settings .overlay-body'),
  ];

  targets.forEach((el) => {
    if (el) bindScrollEdgeFade(el);
  });

  window.addEventListener(
    'resize',
    () => {
      managedContainers.forEach((el) => scheduleSync(el));
    },
    { passive: true }
  );
}
