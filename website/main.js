// LanToss website · progressive enhancement only (site works without JS)

// Mobile menu
const toggle = document.getElementById('navToggle');
const mobileNav = document.getElementById('mobileNav');
if (toggle && mobileNav) {
  toggle.addEventListener('click', () => {
    const open = mobileNav.classList.toggle('open');
    toggle.setAttribute('aria-expanded', String(open));
    toggle.setAttribute('aria-label', open ? 'Close menu' : 'Open menu');
  });
  mobileNav.addEventListener('click', (e) => {
    if (e.target.tagName === 'A') {
      mobileNav.classList.remove('open');
      toggle.setAttribute('aria-expanded', 'false');
    }
  });
}

// Hero transfer progress: loops 0 → 100% to suggest an active stream
const fill = document.getElementById('tcFill');
const pct = document.getElementById('tcPct');
if (fill && pct && !window.matchMedia('(prefers-reduced-motion: reduce)').matches) {
  let value = 0;
  let timer;
  const tick = () => {
    value = Math.min(100, value + Math.random() * 4);
    fill.style.width = value + '%';
    pct.textContent = Math.round(value) + '%';
    if (value >= 100) {
      pct.textContent = 'Done ✓';
      timer = setTimeout(() => { value = 0; pct.textContent = '0%'; tick(); }, 1600);
    } else {
      timer = setTimeout(tick, 120 + Math.random() * 120);
    }
  };
  tick();
}

// Reveal-on-scroll for cards and sections
const revealables = document.querySelectorAll(
  '.feature-card, .security-item, .security-panel, .step, .dl-card, .shot, .table-wrap, .code-card'
);
if ('IntersectionObserver' in window) {
  const observer = new IntersectionObserver((entries) => {
    for (const entry of entries) {
      if (entry.isIntersecting) {
        entry.target.classList.add('visible');
        observer.unobserve(entry.target);
      }
    }
  }, { threshold: 0.12 });
  revealables.forEach((el) => {
    el.classList.add('reveal');
    observer.observe(el);
  });
}
