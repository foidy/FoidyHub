(function () {
  try {
    var m = localStorage.getItem('foidy_theme_mode') || 'dark';
    var t = localStorage.getItem('foidy_theme_preset') || 'monochrome';
    var hc = localStorage.getItem('foidy_high_contrast') === 'true';
    var rm = localStorage.getItem('foidy_reduce_motion') === 'true';
    if (m !== 'dark' && m !== 'light' && m !== 'system') {
      m = 'dark';
    }
    if (t === 'foidy' || t === 'purple') {
      t = 'purple';
    } else if (t === 'midnight' || t === 'oled') {
      t = 'oled';
    } else {
      t = 'monochrome';
    }

    var resolved = m;
    if (m === 'system') {
      resolved = (window.matchMedia && window.matchMedia('(prefers-color-scheme: dark)').matches)
        ? 'dark'
        : 'light';
    }

    var isDark = resolved === 'dark';
    var root = document.documentElement;
    root.classList.toggle('dark', isDark);
    root.setAttribute('data-theme', t);
    root.setAttribute('data-mode', m);
    root.setAttribute('data-resolved-mode', resolved);
    root.setAttribute('data-contrast', hc ? 'high' : 'normal');
    root.classList.toggle('high-contrast', hc);
    root.setAttribute('data-reduce-motion', rm ? 'true' : 'false');
    root.classList.toggle('reduce-motion', rm);

    var bgMap = {
      'monochrome:dark': '#191919',
      'monochrome:light': '#ffffff',
      'purple:dark': '#17171c',
      'purple:light': '#f9f8fc',
      'oled:dark': '#000000',
      'oled:light': '#ffffff'
    };
    var fgMap = {
      'monochrome:dark': '#e6e6e6',
      'monochrome:light': '#333333',
      'purple:dark': '#e8e8ee',
      'purple:light': '#1f1d30',
      'oled:dark': '#f2f2f2',
      'oled:light': '#000000'
    };
    var paletteKey = t + ':' + resolved;
    root.style.backgroundColor = bgMap[paletteKey] || (isDark ? '#191919' : '#ffffff');
    root.style.color = fgMap[paletteKey] || (isDark ? '#e6e6e6' : '#333333');
    root.style.colorScheme = resolved;

    var csMeta = document.querySelector('meta[name="color-scheme"]');
    if (csMeta) {
      csMeta.setAttribute('content', resolved);
    }
  } catch (e) { }
})();
