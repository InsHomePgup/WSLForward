import presetIcons from '@unocss/preset-icons'
import presetWind4 from '@unocss/preset-wind4'
import { defineConfig } from 'unocss'

export default defineConfig({
  presets: [
    presetWind4(),
    presetIcons({
      scale: 1.15,
      warn: true,
      extraProperties: {
        'display': 'inline-block',
        'vertical-align': 'middle',
      },
    }),
  ],
  theme: {
    colors: {
      'md-primary': 'var(--md-primary)',
      'md-on-primary': 'var(--md-on-primary)',
      'md-primary-container': 'var(--md-primary-container)',
      'md-on-primary-container': 'var(--md-on-primary-container)',
      'md-secondary-container': 'var(--md-secondary-container)',
      'md-on-secondary-container': 'var(--md-on-secondary-container)',
      'md-tertiary': 'var(--md-tertiary)',
      'md-tertiary-container': 'var(--md-tertiary-container)',
      'md-on-tertiary-container': 'var(--md-on-tertiary-container)',
      'md-surface': 'var(--md-surface)',
      'md-surface-lowest': 'var(--md-surface-lowest)',
      'md-surface-low': 'var(--md-surface-low)',
      'md-surface-container': 'var(--md-surface-container)',
      'md-surface-high': 'var(--md-surface-high)',
      'md-on-surface': 'var(--md-on-surface)',
      'md-on-surface-variant': 'var(--md-on-surface-variant)',
      'md-outline': 'var(--md-outline)',
      'md-outline-variant': 'var(--md-outline-variant)',
      'md-success': 'var(--md-success)',
      'md-success-container': 'var(--md-success-container)',
      'md-on-success-container': 'var(--md-on-success-container)',
      'md-warning': 'var(--md-warning)',
      'md-warning-container': 'var(--md-warning-container)',
      'md-on-warning-container': 'var(--md-on-warning-container)',
      'md-error': 'var(--md-error)',
      'md-error-container': 'var(--md-error-container)',
      'md-on-error-container': 'var(--md-on-error-container)',
    },
    font: {
      sans: `var(--app-font-sans, 'Google Sans Flex', 'Google Sans', 'Inter', 'Segoe UI Variable', 'Segoe UI', system-ui, sans-serif)`,
      mono: `'JetBrains Mono', 'Cascadia Mono', 'Consolas', ui-monospace, monospace`,
    },
  },
  shortcuts: {
    'm3-btn-filled': 'inline-flex items-center justify-center gap-1.5 h-9 px-4 rounded-full text-xs font-medium bg-md-primary text-md-on-primary hover:brightness-105 active:scale-98 disabled:opacity-40 disabled:pointer-events-none transition-all cursor-pointer select-none whitespace-nowrap shrink-0',
    'm3-btn-tonal': 'inline-flex items-center justify-center gap-1.5 h-9 px-4 rounded-full text-xs font-medium bg-md-secondary-container text-md-on-secondary-container hover:brightness-97 active:scale-98 disabled:opacity-40 disabled:pointer-events-none transition-all cursor-pointer select-none whitespace-nowrap shrink-0',
    'm3-btn-outlined': 'inline-flex items-center justify-center gap-1.5 h-9 px-4 rounded-full text-xs font-medium border border-md-outline-variant text-md-primary hover:bg-md-primary/8 active:scale-98 disabled:opacity-40 disabled:pointer-events-none transition-all cursor-pointer select-none whitespace-nowrap shrink-0',
    'm3-btn-text': 'inline-flex items-center justify-center gap-1.5 h-8 px-3 rounded-full text-xs font-medium text-md-on-surface-variant hover:bg-md-on-surface/8 hover:text-md-on-surface active:scale-98 disabled:opacity-40 disabled:pointer-events-none transition-all cursor-pointer select-none whitespace-nowrap shrink-0',
    'm3-btn-danger': 'inline-flex items-center justify-center gap-1.5 h-9 px-4 rounded-full text-xs font-medium bg-md-error-container text-md-on-error-container hover:brightness-97 active:scale-98 disabled:opacity-40 disabled:pointer-events-none transition-all cursor-pointer select-none whitespace-nowrap shrink-0',
    'm3-icon-btn': 'inline-flex items-center justify-center w-8 h-8 rounded-full text-md-on-surface-variant hover:bg-md-on-surface/8 hover:text-md-on-surface active:scale-95 disabled:opacity-40 disabled:pointer-events-none transition-all cursor-pointer select-none',
    'm3-input': 'h-9 px-3 rounded-xl text-xs bg-md-surface-lowest border border-md-outline-variant text-md-on-surface placeholder:text-md-on-surface-variant/60 outline-none focus:border-md-primary focus:ring-2 focus:ring-md-primary/20 transition-all',
    'm3-card': 'rounded-2xl bg-md-surface-lowest border border-md-outline-variant/60',
  },
})
