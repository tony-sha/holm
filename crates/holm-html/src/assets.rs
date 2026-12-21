/// Publication-grade Apple-restrained CSS shared across light, dark, narrow mobile, and print modes.
/// Contains zero external URLs, zero CDN fonts, and zero dynamic interpolation.
pub const STATIC_CSS: &str = r#":root {
  color-scheme: light dark;
  --font-sans: -apple-system, BlinkMacSystemFont, "SF Pro Text", "SF Pro Display", "PingFang SC", "Hiragino Sans GB", "Noto Sans SC", system-ui, sans-serif;
  --font-serif: "New York", "Iowan Old Style", Georgia, "Songti SC", "STSong", "Noto Serif SC", serif;
  --font-mono: ui-monospace, "SF Mono", SFMono-Regular, Menlo, Monaco, Consolas, monospace;
  --font-rounded: ui-rounded, "SF Pro Rounded", "Hiragino Maru Gothic ProN", "PingFang SC", system-ui, sans-serif;
  --font-heading: var(--font-sans);
  --font-body: var(--font-sans);

  --sp-1: 4px;
  --sp-2: 8px;
  --sp-3: 12px;
  --sp-4: 16px;
  --sp-5: 20px;
  --sp-6: 24px;
  --sp-8: 32px;
  --card-pad: var(--sp-4);

  --r-sm: 8px;
  --r-md: 12px;
  --r-lg: 16px;
  --r-pill: 999px;

  --bg-surface: #f5f5f7;
  --bg-pattern: none;
  --bg-pattern-size: auto;
  --bg-card: #ffffff;
  --bg-subtle: #f0f0f3;
  --bg-elevated: rgba(255, 255, 255, 0.86);
  --card-backdrop: none;
  --text-primary: #1d1d1f;
  --text-secondary: #515154;
  --text-tertiary: #59595e;
  --border: 1px solid rgba(29, 29, 31, 0.08);
  --border-strong: 1px solid rgba(29, 29, 31, 0.14);
  --shadow-card: 0 1px 2px rgba(0, 0, 0, 0.03), 0 4px 16px rgba(0, 0, 0, 0.03);
  --grid-line: rgba(29, 29, 31, 0.07);

  --accent: #0066cc;
  --accent-soft: rgba(0, 102, 204, 0.11);
  --accent-fg: #ffffff;
  --tone-positive: #15803d;
  --tone-positive-soft: rgba(21, 128, 61, 0.11);
  --tone-warning: #b45309;
  --tone-warning-soft: rgba(180, 83, 9, 0.12);
  --tone-danger: #b91c1c;
  --tone-danger-soft: rgba(185, 28, 28, 0.11);

  --pie-1: var(--accent);
  --pie-2: #0f766e;
  --pie-3: #b45309;
  --pie-4: #4f46e5;
  --pie-5: #be123c;
  --pie-6: #6d28d9;
  --pie-7: #4b5563;
}

@media (prefers-color-scheme: dark) {
  :root:not([data-theme="light"]) {
    --bg-surface: #111113;
    --bg-card: #1c1c1f;
    --bg-subtle: #242428;
    --bg-elevated: rgba(28, 28, 31, 0.88);
    --text-primary: #f5f5f7;
    --text-secondary: #d1d1d6;
    --text-tertiary: #a1a1aa;
    --border: 1px solid rgba(255, 255, 255, 0.09);
    --border-strong: 1px solid rgba(255, 255, 255, 0.16);
    --shadow-card: 0 1px 2px rgba(0, 0, 0, 0.25);
    --grid-line: rgba(255, 255, 255, 0.08);

    --accent: #409cff;
    --accent-soft: rgba(64, 156, 255, 0.16);
    --accent-fg: #0b1929;
    --tone-positive: #4ade80;
    --tone-positive-soft: rgba(74, 222, 128, 0.15);
    --tone-warning: #fbbf24;
    --tone-warning-soft: rgba(251, 191, 36, 0.15);
    --tone-danger: #f87171;
    --tone-danger-soft: rgba(248, 113, 113, 0.15);

    --pie-2: #2dd4bf;
    --pie-3: #fbbf24;
    --pie-4: #818cf8;
    --pie-5: #fb7185;
    --pie-6: #a78bfa;
    --pie-7: #a1a1aa;
  }
}

:root[data-theme="dark"] {
  --bg-surface: #111113;
  --bg-card: #1c1c1f;
  --bg-subtle: #242428;
  --bg-elevated: rgba(28, 28, 31, 0.88);
  --text-primary: #f5f5f7;
  --text-secondary: #d1d1d6;
  --text-tertiary: #a1a1aa;
  --border: 1px solid rgba(255, 255, 255, 0.09);
  --border-strong: 1px solid rgba(255, 255, 255, 0.16);
  --shadow-card: 0 1px 2px rgba(0, 0, 0, 0.25);
  --grid-line: rgba(255, 255, 255, 0.08);

  --accent: #409cff;
  --accent-soft: rgba(64, 156, 255, 0.16);
  --accent-fg: #0b1929;
  --tone-positive: #4ade80;
  --tone-positive-soft: rgba(74, 222, 128, 0.15);
  --tone-warning: #fbbf24;
  --tone-warning-soft: rgba(251, 191, 36, 0.15);
  --tone-danger: #f87171;
  --tone-danger-soft: rgba(248, 113, 113, 0.15);

  --pie-2: #2dd4bf;
  --pie-3: #fbbf24;
  --pie-4: #818cf8;
  --pie-5: #fb7185;
  --pie-6: #a78bfa;
  --pie-7: #a1a1aa;
}

.accent-amber { --accent: #b43c0b; --accent-soft: rgba(180, 60, 11, 0.11); --accent-fg: #ffffff; }
.accent-orange { --accent: #b43c0b; --accent-soft: rgba(180, 60, 11, 0.11); --accent-fg: #ffffff; }
.accent-emerald { --accent: #047857; --accent-soft: rgba(4, 120, 87, 0.11); --accent-fg: #ffffff; }
.accent-green { --accent: #15803d; --accent-soft: rgba(21, 128, 61, 0.11); --accent-fg: #ffffff; }
.accent-indigo { --accent: #4338ca; --accent-soft: rgba(67, 56, 202, 0.11); --accent-fg: #ffffff; }
.accent-blue { --accent: #0066cc; --accent-soft: rgba(0, 102, 204, 0.11); --accent-fg: #ffffff; }
.accent-teal { --accent: #0f766e; --accent-soft: rgba(15, 118, 110, 0.11); --accent-fg: #ffffff; }
.accent-cyan { --accent: #0e7490; --accent-soft: rgba(14, 116, 144, 0.11); --accent-fg: #ffffff; }
.accent-mint { --accent: #0f766e; --accent-soft: rgba(15, 118, 110, 0.11); --accent-fg: #ffffff; }
.accent-yellow { --accent: #854d0e; --accent-soft: rgba(133, 77, 14, 0.12); --accent-fg: #ffffff; }
.accent-red { --accent: #b91c1c; --accent-soft: rgba(185, 28, 28, 0.11); --accent-fg: #ffffff; }
.accent-pink { --accent: #be185d; --accent-soft: rgba(190, 24, 93, 0.11); --accent-fg: #ffffff; }
.accent-purple { --accent: #7e22ce; --accent-soft: rgba(126, 34, 206, 0.11); --accent-fg: #ffffff; }
.accent-brown { --accent: #78350f; --accent-soft: rgba(120, 53, 15, 0.11); --accent-fg: #ffffff; }
.accent-gray, .accent-neutral { --accent: #3f3f46; --accent-soft: rgba(63, 63, 70, 0.10); --accent-fg: #ffffff; }

@media (prefers-color-scheme: dark) {
  :root:not([data-theme="light"]).accent-amber,
  :root:not([data-theme="light"]).accent-orange,
  :root:not([data-theme="light"]) .accent-amber,
  :root:not([data-theme="light"]) .accent-orange { --accent: #fb923c; --accent-soft: rgba(251, 146, 60, 0.16); --accent-fg: #141414; }
  :root:not([data-theme="light"]).accent-emerald,
  :root:not([data-theme="light"]).accent-green,
  :root:not([data-theme="light"]) .accent-emerald,
  :root:not([data-theme="light"]) .accent-green { --accent: #34d399; --accent-soft: rgba(52, 211, 153, 0.16); --accent-fg: #0a1410; }
  :root:not([data-theme="light"]).accent-indigo,
  :root:not([data-theme="light"]) .accent-indigo { --accent: #818cf8; --accent-soft: rgba(129, 140, 248, 0.18); --accent-fg: #10131c; }
  :root:not([data-theme="light"]).accent-blue,
  :root:not([data-theme="light"]) .accent-blue { --accent: #60a5fa; --accent-soft: rgba(96, 165, 250, 0.16); --accent-fg: #0b1929; }
  :root:not([data-theme="light"]).accent-teal,
  :root:not([data-theme="light"]).accent-mint,
  :root:not([data-theme="light"]) .accent-teal,
  :root:not([data-theme="light"]) .accent-mint { --accent: #2dd4bf; --accent-soft: rgba(45, 212, 191, 0.16); --accent-fg: #0a1414; }
  :root:not([data-theme="light"]).accent-cyan,
  :root:not([data-theme="light"]) .accent-cyan { --accent: #22d3ee; --accent-soft: rgba(34, 211, 238, 0.16); --accent-fg: #0a1418; }
  :root:not([data-theme="light"]).accent-yellow,
  :root:not([data-theme="light"]) .accent-yellow { --accent: #facc15; --accent-soft: rgba(250, 204, 21, 0.16); --accent-fg: #14120a; }
  :root:not([data-theme="light"]).accent-red,
  :root:not([data-theme="light"]) .accent-red { --accent: #f87171; --accent-soft: rgba(248, 113, 113, 0.16); --accent-fg: #1c0c0c; }
  :root:not([data-theme="light"]).accent-pink,
  :root:not([data-theme="light"]) .accent-pink { --accent: #f472b6; --accent-soft: rgba(244, 114, 182, 0.16); --accent-fg: #1c0d16; }
  :root:not([data-theme="light"]).accent-purple,
  :root:not([data-theme="light"]) .accent-purple { --accent: #c084fc; --accent-soft: rgba(192, 132, 252, 0.16); --accent-fg: #160e21; }
  :root:not([data-theme="light"]).accent-brown,
  :root:not([data-theme="light"]) .accent-brown { --accent: #d6a47c; --accent-soft: rgba(214, 164, 124, 0.16); --accent-fg: #1b140f; }
  :root:not([data-theme="light"]).accent-gray,
  :root:not([data-theme="light"]).accent-neutral,
  :root:not([data-theme="light"]) .accent-gray,
  :root:not([data-theme="light"]) .accent-neutral { --accent: #d4d4d8; --accent-soft: rgba(212, 212, 216, 0.14); --accent-fg: #141416; }
}

:root[data-theme="dark"].accent-amber,
:root[data-theme="dark"].accent-orange,
:root[data-theme="dark"] .accent-amber,
:root[data-theme="dark"] .accent-orange { --accent: #fb923c; --accent-soft: rgba(251, 146, 60, 0.16); --accent-fg: #141414; }
:root[data-theme="dark"].accent-emerald,
:root[data-theme="dark"].accent-green,
:root[data-theme="dark"] .accent-emerald,
:root[data-theme="dark"] .accent-green { --accent: #34d399; --accent-soft: rgba(52, 211, 153, 0.16); --accent-fg: #0a1410; }
:root[data-theme="dark"].accent-indigo,
:root[data-theme="dark"] .accent-indigo { --accent: #818cf8; --accent-soft: rgba(129, 140, 248, 0.18); --accent-fg: #10131c; }
:root[data-theme="dark"].accent-blue,
:root[data-theme="dark"] .accent-blue { --accent: #60a5fa; --accent-soft: rgba(96, 165, 250, 0.16); --accent-fg: #0b1929; }
:root[data-theme="dark"].accent-teal,
:root[data-theme="dark"].accent-mint,
:root[data-theme="dark"] .accent-teal,
:root[data-theme="dark"] .accent-mint { --accent: #2dd4bf; --accent-soft: rgba(45, 212, 191, 0.16); --accent-fg: #0a1414; }
:root[data-theme="dark"].accent-cyan,
:root[data-theme="dark"] .accent-cyan { --accent: #22d3ee; --accent-soft: rgba(34, 211, 238, 0.16); --accent-fg: #0a1418; }
:root[data-theme="dark"].accent-yellow,
:root[data-theme="dark"] .accent-yellow { --accent: #facc15; --accent-soft: rgba(250, 204, 21, 0.16); --accent-fg: #14120a; }
:root[data-theme="dark"].accent-red,
:root[data-theme="dark"] .accent-red { --accent: #f87171; --accent-soft: rgba(248, 113, 113, 0.16); --accent-fg: #1c0c0c; }
:root[data-theme="dark"].accent-pink,
:root[data-theme="dark"] .accent-pink { --accent: #f472b6; --accent-soft: rgba(244, 114, 182, 0.16); --accent-fg: #1c0d16; }
:root[data-theme="dark"].accent-purple,
:root[data-theme="dark"] .accent-purple { --accent: #c084fc; --accent-soft: rgba(192, 132, 252, 0.16); --accent-fg: #160e21; }
:root[data-theme="dark"].accent-brown,
:root[data-theme="dark"] .accent-brown { --accent: #d6a47c; --accent-soft: rgba(214, 164, 124, 0.16); --accent-fg: #1b140f; }
:root[data-theme="dark"].accent-gray,
:root[data-theme="dark"].accent-neutral,
:root[data-theme="dark"] .accent-gray,
:root[data-theme="dark"] .accent-neutral { --accent: #d4d4d8; --accent-soft: rgba(212, 212, 216, 0.14); --accent-fg: #141416; }

/* === Holm v0.3.0 Curated Visual Genes (6 styles x light/dark, WCAG AA >= 4.5:1) === */

/* 1. editorial_paper */
:root.theme-editorial-paper {
  --bg-surface: #f6f1e7;
  --bg-pattern: radial-gradient(rgba(94, 86, 75, 0.14) 0.9px, transparent 0.9px);
  --bg-pattern-size: 16px 16px;
  --bg-card: #fbf8f1;
  --bg-subtle: #ede6d6;
  --bg-elevated: rgba(251, 248, 241, 0.94);
  --text-primary: #231f1a;
  --text-secondary: #5e564b;
  --text-tertiary: #635b4f;
  --border: 1px solid #d8cfc0;
  --border-strong: 1px solid #bfb39f;
  --shadow-card: none;
  --grid-line: rgba(94, 86, 75, 0.18);
  --r-sm: 2px;
  --r-md: 4px;
  --r-lg: 4px;
  --accent: #8c3b2b;
  --accent-soft: rgba(140, 59, 43, 0.11);
  --accent-fg: #ffffff;
  --font-heading: var(--font-serif);
  --font-body: var(--font-sans);
  --pie-2: #5b6d5b;
  --pie-3: #b07d3c;
  --pie-4: #4c5c78;
  --pie-5: #7d4e57;
  --pie-6: #6b5b4f;
  --pie-7: #8a8174;
}
@media (prefers-color-scheme: dark) {
  :root:not([data-theme="light"]).theme-editorial-paper {
    --bg-surface: #1b1814;
    --bg-pattern: radial-gradient(rgba(239, 232, 218, 0.08) 0.9px, transparent 0.9px);
    --bg-pattern-size: 16px 16px;
    --bg-card: #24201a;
    --bg-subtle: #2d2820;
    --bg-elevated: rgba(36, 32, 26, 0.94);
    --text-primary: #efe8da;
    --text-secondary: #bdb3a2;
    --text-tertiary: #a89e8e;
    --border: 1px solid #3c352b;
    --border-strong: 1px solid #52483b;
    --shadow-card: none;
    --grid-line: rgba(239, 232, 218, 0.12);
    --accent: #e29578;
    --accent-soft: rgba(226, 149, 120, 0.16);
    --accent-fg: #1b1814;
    --pie-2: #9ab39a;
    --pie-3: #d9b179;
    --pie-4: #8fa3c4;
    --pie-5: #c9929c;
    --pie-6: #b8a596;
    --pie-7: #9a9183;
  }
}
:root[data-theme="dark"].theme-editorial-paper {
  --bg-surface: #1b1814;
  --bg-pattern: radial-gradient(rgba(239, 232, 218, 0.08) 0.9px, transparent 0.9px);
  --bg-pattern-size: 16px 16px;
  --bg-card: #24201a;
  --bg-subtle: #2d2820;
  --bg-elevated: rgba(36, 32, 26, 0.94);
  --text-primary: #efe8da;
  --text-secondary: #bdb3a2;
  --text-tertiary: #a89e8e;
  --border: 1px solid #3c352b;
  --border-strong: 1px solid #52483b;
  --shadow-card: none;
  --grid-line: rgba(239, 232, 218, 0.12);
  --accent: #e29578;
  --accent-soft: rgba(226, 149, 120, 0.16);
  --accent-fg: #1b1814;
  --pie-2: #9ab39a;
  --pie-3: #d9b179;
  --pie-4: #8fa3c4;
  --pie-5: #c9929c;
  --pie-6: #b8a596;
  --pie-7: #9a9183;
}

/* 2. swiss_brutal */
:root.theme-swiss-brutal {
  --bg-surface: #fff8e7;
  --bg-pattern: none;
  --bg-pattern-size: auto;
  --bg-card: #ffffff;
  --bg-subtle: #f4ecd6;
  --bg-elevated: #ffffff;
  --text-primary: #0f0f0f;
  --text-secondary: #333333;
  --text-tertiary: #4a4a4a;
  --border: 2px solid #0f0f0f;
  --border-strong: 2px solid #0f0f0f;
  --shadow-card: 3px 3px 0 #0f0f0f;
  --grid-line: rgba(15, 15, 15, 0.22);
  --r-sm: 2px;
  --r-md: 2px;
  --r-lg: 2px;
  --accent: #c83200;
  --accent-soft: rgba(200, 50, 0, 0.12);
  --accent-fg: #ffffff;
  --font-heading: var(--font-sans);
  --font-body: var(--font-sans);
  --pie-2: #0057b8;
  --pie-3: #008248;
  --pie-4: #a85500;
  --pie-5: #6b21a8;
  --pie-6: #0f0f0f;
  --pie-7: #525252;
}
:root.theme-swiss-brutal .holm-page-title,
:root.theme-swiss-brutal .holm-section-title,
:root.theme-swiss-brutal .holm-metric-value { font-weight: 800; letter-spacing: -0.03em; }
:root.theme-swiss-brutal .holm-metric-value { font-family: var(--font-mono); }
@media (prefers-color-scheme: dark) {
  :root:not([data-theme="light"]).theme-swiss-brutal {
    --bg-surface: #141414;
    --bg-card: #1e1e1e;
    --bg-subtle: #292929;
    --bg-elevated: #1e1e1e;
    --text-primary: #ffffff;
    --text-secondary: #d4d4d4;
    --text-tertiary: #bdbdbd;
    --border: 2px solid #f5f5f5;
    --border-strong: 2px solid #f5f5f5;
    --shadow-card: 3px 3px 0 #f5f5f5;
    --grid-line: rgba(245, 245, 245, 0.22);
    --accent: #ff7a45;
    --accent-soft: rgba(255, 122, 69, 0.18);
    --accent-fg: #141414;
    --pie-2: #58a6ff;
    --pie-3: #3fb950;
    --pie-4: #f2cc60;
    --pie-5: #d2a8ff;
    --pie-6: #f5f5f5;
    --pie-7: #a3a3a3;
  }
}
:root[data-theme="dark"].theme-swiss-brutal {
  --bg-surface: #141414;
  --bg-card: #1e1e1e;
  --bg-subtle: #292929;
  --bg-elevated: #1e1e1e;
  --text-primary: #ffffff;
  --text-secondary: #d4d4d4;
  --text-tertiary: #bdbdbd;
  --border: 2px solid #f5f5f5;
  --border-strong: 2px solid #f5f5f5;
  --shadow-card: 3px 3px 0 #f5f5f5;
  --grid-line: rgba(245, 245, 245, 0.22);
  --accent: #ff7a45;
  --accent-soft: rgba(255, 122, 69, 0.18);
  --accent-fg: #141414;
  --pie-2: #58a6ff;
  --pie-3: #3fb950;
  --pie-4: #f2cc60;
  --pie-5: #d2a8ff;
  --pie-6: #f5f5f5;
  --pie-7: #a3a3a3;
}

/* 3. cyber_telemetry */
:root.theme-cyber-telemetry {
  --bg-surface: #ebf1f5;
  --bg-pattern: linear-gradient(to right, rgba(15, 33, 48, 0.06) 1px, transparent 1px), linear-gradient(to bottom, rgba(15, 33, 48, 0.06) 1px, transparent 1px);
  --bg-pattern-size: 24px 24px;
  --bg-card: #f7fafc;
  --bg-subtle: #dfe9f0;
  --bg-elevated: rgba(247, 250, 252, 0.92);
  --text-primary: #0f2130;
  --text-secondary: #3d5568;
  --text-tertiary: #435b6e;
  --border: 1px solid #9ab3c4;
  --border-strong: 1px solid #6b8ba0;
  --shadow-card: none;
  --grid-line: rgba(15, 33, 48, 0.12);
  --r-sm: 4px;
  --r-md: 6px;
  --r-lg: 6px;
  --accent: #00796b;
  --accent-soft: rgba(0, 121, 107, 0.12);
  --accent-fg: #ffffff;
  --font-heading: var(--font-mono);
  --font-body: var(--font-mono);
  --pie-2: #0284c7;
  --pie-3: #b45309;
  --pie-4: #4f46e5;
  --pie-5: #be123c;
  --pie-6: #0f766e;
  --pie-7: #475569;
}
@media (prefers-color-scheme: dark) {
  :root:not([data-theme="light"]).theme-cyber-telemetry {
    --bg-surface: #0a0f14;
    --bg-pattern: linear-gradient(to right, rgba(0, 212, 170, 0.06) 1px, transparent 1px), linear-gradient(to bottom, rgba(0, 212, 170, 0.06) 1px, transparent 1px);
    --bg-pattern-size: 24px 24px;
    --bg-card: #111922;
    --bg-subtle: #182330;
    --bg-elevated: rgba(17, 25, 34, 0.9);
    --text-primary: #e6f4f1;
    --text-secondary: #8ba7b3;
    --text-tertiary: #8ba7b3;
    --border: 1px solid rgba(0, 229, 180, 0.28);
    --border-strong: 1px solid rgba(0, 229, 180, 0.48);
    --shadow-card: 0 0 18px rgba(0, 212, 170, 0.09);
    --grid-line: rgba(0, 212, 170, 0.13);
    --accent: #00d4aa;
    --accent-soft: rgba(0, 212, 170, 0.16);
    --accent-fg: #0a0f14;
    --pie-2: #38bdf8;
    --pie-3: #fbbf24;
    --pie-4: #818cf8;
    --pie-5: #fb7185;
    --pie-6: #2dd4bf;
    --pie-7: #8ba7b3;
  }
}
:root[data-theme="dark"].theme-cyber-telemetry {
  --bg-surface: #0a0f14;
  --bg-pattern: linear-gradient(to right, rgba(0, 212, 170, 0.06) 1px, transparent 1px), linear-gradient(to bottom, rgba(0, 212, 170, 0.06) 1px, transparent 1px);
  --bg-pattern-size: 24px 24px;
  --bg-card: #111922;
  --bg-subtle: #182330;
  --bg-elevated: rgba(17, 25, 34, 0.9);
  --text-primary: #e6f4f1;
  --text-secondary: #8ba7b3;
  --text-tertiary: #8ba7b3;
  --border: 1px solid rgba(0, 229, 180, 0.28);
  --border-strong: 1px solid rgba(0, 229, 180, 0.48);
  --shadow-card: 0 0 18px rgba(0, 212, 170, 0.09);
  --grid-line: rgba(0, 212, 170, 0.13);
  --accent: #00d4aa;
  --accent-soft: rgba(0, 212, 170, 0.16);
  --accent-fg: #0a0f14;
  --pie-2: #38bdf8;
  --pie-3: #fbbf24;
  --pie-4: #818cf8;
  --pie-5: #fb7185;
  --pie-6: #2dd4bf;
  --pie-7: #8ba7b3;
}

/* 4. bento_glass */
:root.theme-bento-glass {
  --bg-surface: #eef2f9;
  --bg-pattern: radial-gradient(circle at 12% 14%, rgba(129, 140, 248, 0.16), transparent 45%), radial-gradient(circle at 86% 18%, rgba(236, 72, 153, 0.12), transparent 40%), linear-gradient(135deg, #eef2f9 0%, #f5eff7 100%);
  --bg-pattern-size: cover;
  --bg-card: rgba(255, 255, 255, 0.72);
  --bg-subtle: rgba(255, 255, 255, 0.56);
  --bg-elevated: rgba(255, 255, 255, 0.74);
  --card-backdrop: blur(16px) saturate(160%);
  --text-primary: #181c26;
  --text-secondary: #4a5268;
  --text-tertiary: #515a70;
  --border: 1px solid rgba(255, 255, 255, 0.65);
  --border-strong: 1px solid rgba(67, 56, 202, 0.22);
  --shadow-card: 0 8px 32px rgba(24, 28, 38, 0.06);
  --grid-line: rgba(24, 28, 38, 0.08);
  --r-sm: 12px;
  --r-md: 16px;
  --r-lg: 20px;
  --accent: #4338ca;
  --accent-soft: rgba(67, 56, 202, 0.12);
  --accent-fg: #ffffff;
  --font-heading: var(--font-rounded);
  --font-body: var(--font-rounded);
  --pie-2: #0891b2;
  --pie-3: #c026d3;
  --pie-4: #059669;
  --pie-5: #e11d48;
  --pie-6: #d97706;
  --pie-7: #64748b;
}
@media (prefers-color-scheme: dark) {
  :root:not([data-theme="light"]).theme-bento-glass {
    --bg-surface: #10131c;
    --bg-pattern: radial-gradient(circle at 12% 14%, rgba(129, 140, 248, 0.18), transparent 45%), radial-gradient(circle at 86% 18%, rgba(192, 132, 252, 0.14), transparent 40%), linear-gradient(135deg, #10131c 0%, #181421 100%);
    --bg-pattern-size: cover;
    --bg-card: rgba(30, 34, 46, 0.68);
    --bg-subtle: rgba(39, 44, 60, 0.62);
    --bg-elevated: rgba(24, 27, 38, 0.78);
    --text-primary: #f3f5fa;
    --text-secondary: #b6becf;
    --text-tertiary: #a4adbf;
    --border: 1px solid rgba(255, 255, 255, 0.12);
    --border-strong: 1px solid rgba(129, 140, 248, 0.34);
    --shadow-card: 0 8px 32px rgba(0, 0, 0, 0.32);
    --grid-line: rgba(243, 245, 250, 0.10);
    --accent: #818cf8;
    --accent-soft: rgba(129, 140, 248, 0.18);
    --accent-fg: #10131c;
    --pie-2: #22d3ee;
    --pie-3: #e879f9;
    --pie-4: #34d399;
    --pie-5: #fb7185;
    --pie-6: #fbbf24;
    --pie-7: #94a3b8;
  }
}
:root[data-theme="dark"].theme-bento-glass {
  --bg-surface: #10131c;
  --bg-pattern: radial-gradient(circle at 12% 14%, rgba(129, 140, 248, 0.18), transparent 45%), radial-gradient(circle at 86% 18%, rgba(192, 132, 252, 0.14), transparent 40%), linear-gradient(135deg, #10131c 0%, #181421 100%);
  --bg-pattern-size: cover;
  --bg-card: rgba(30, 34, 46, 0.68);
  --bg-subtle: rgba(39, 44, 60, 0.62);
  --bg-elevated: rgba(24, 27, 38, 0.78);
  --text-primary: #f3f5fa;
  --text-secondary: #b6becf;
  --text-tertiary: #a4adbf;
  --border: 1px solid rgba(255, 255, 255, 0.12);
  --border-strong: 1px solid rgba(129, 140, 248, 0.34);
  --shadow-card: 0 8px 32px rgba(0, 0, 0, 0.32);
  --grid-line: rgba(243, 245, 250, 0.10);
  --accent: #818cf8;
  --accent-soft: rgba(129, 140, 248, 0.18);
  --accent-fg: #10131c;
  --pie-2: #22d3ee;
  --pie-3: #e879f9;
  --pie-4: #34d399;
  --pie-5: #fb7185;
  --pie-6: #fbbf24;
  --pie-7: #94a3b8;
}

/* 5. eink_mono (strictly zero color; monochrome lock overrides any accent-* class) */
:root.theme-eink-mono,
:root.theme-eink-mono[class*="accent-"] {
  --bg-surface: #f4f4f0;
  --bg-pattern: none;
  --bg-pattern-size: auto;
  --bg-card: #ffffff;
  --bg-subtle: #e9e9e3;
  --bg-elevated: #f4f4f0;
  --text-primary: #000000;
  --text-secondary: #404040;
  --text-tertiary: #4a4a4a;
  --border: 1.5px solid #000000;
  --border-strong: 1.5px solid #000000;
  --shadow-card: none;
  --grid-line: rgba(0, 0, 0, 0.25);
  --r-sm: 2px;
  --r-md: 2px;
  --r-lg: 2px;
  --accent: #000000;
  --accent-soft: #e6e6e0;
  --accent-fg: #ffffff;
  --tone-positive: #000000;
  --tone-positive-soft: #e6e6e0;
  --tone-warning: #262626;
  --tone-warning-soft: #e6e6e0;
  --tone-danger: #000000;
  --tone-danger-soft: #d9d9d2;
  --pie-1: #000000;
  --pie-2: #3d3d3d;
  --pie-3: #666666;
  --pie-4: #8c8c8c;
  --pie-5: #b0b0b0;
  --pie-6: #d1d1cc;
  --pie-7: #262626;
}
@media (prefers-color-scheme: dark) {
  :root:not([data-theme="light"]).theme-eink-mono,
  :root:not([data-theme="light"]).theme-eink-mono[class*="accent-"] {
    --bg-surface: #121210;
    --bg-card: #1a1a17;
    --bg-subtle: #262622;
    --bg-elevated: #121210;
    --text-primary: #f5f5f0;
    --text-secondary: #c4c4be;
    --text-tertiary: #b3b3ac;
    --border: 1.5px solid #f5f5f0;
    --border-strong: 1.5px solid #f5f5f0;
    --shadow-card: none;
    --grid-line: rgba(245, 245, 240, 0.25);
    --accent: #f5f5f0;
    --accent-soft: #2e2e29;
    --accent-fg: #121210;
    --tone-positive: #f5f5f0;
    --tone-positive-soft: #2e2e29;
    --tone-warning: #d8d8d0;
    --tone-warning-soft: #2e2e29;
    --tone-danger: #f5f5f0;
    --tone-danger-soft: #3a3a33;
    --pie-1: #f5f5f0;
    --pie-2: #c9c9c2;
    --pie-3: #9e9e97;
    --pie-4: #767670;
    --pie-5: #52524d;
    --pie-6: #33332f;
    --pie-7: #e0e0d8;
  }
}
:root[data-theme="dark"].theme-eink-mono,
:root[data-theme="dark"].theme-eink-mono[class*="accent-"] {
  --bg-surface: #121210;
  --bg-card: #1a1a17;
  --bg-subtle: #262622;
  --bg-elevated: #121210;
  --text-primary: #f5f5f0;
  --text-secondary: #c4c4be;
  --text-tertiary: #b3b3ac;
  --border: 1.5px solid #f5f5f0;
  --border-strong: 1.5px solid #f5f5f0;
  --shadow-card: none;
  --grid-line: rgba(245, 245, 240, 0.25);
  --accent: #f5f5f0;
  --accent-soft: #2e2e29;
  --accent-fg: #121210;
  --tone-positive: #f5f5f0;
  --tone-positive-soft: #2e2e29;
  --tone-warning: #d8d8d0;
  --tone-warning-soft: #2e2e29;
  --tone-danger: #f5f5f0;
  --tone-danger-soft: #3a3a33;
  --pie-1: #f5f5f0;
  --pie-2: #c9c9c2;
  --pie-3: #9e9e97;
  --pie-4: #767670;
  --pie-5: #52524d;
  --pie-6: #33332f;
  --pie-7: #e0e0d8;
}

/* === Safe Knob Overrides: surface / typography / density / banner === */
:root.surface-clean { --bg-pattern: none; --bg-pattern-size: auto; --card-backdrop: none; }
:root.surface-textured { --bg-pattern: radial-gradient(rgba(120, 120, 128, 0.14) 0.9px, transparent 0.9px); --bg-pattern-size: 16px 16px; }
:root.surface-glass { --card-backdrop: blur(16px) saturate(160%); }
:root.surface-flat { --bg-pattern: none; --bg-pattern-size: auto; --shadow-card: none; --card-backdrop: none; }

:root.typo-sans { --font-heading: var(--font-sans); --font-body: var(--font-sans); }
:root.typo-serif { --font-heading: var(--font-serif); --font-body: var(--font-serif); }
:root.typo-mono { --font-heading: var(--font-mono); --font-body: var(--font-mono); }
:root.typo-rounded { --font-heading: var(--font-rounded); --font-body: var(--font-rounded); }

:root.density-compact {
  --sp-2: 6px;
  --sp-3: 8px;
  --sp-4: 12px;
  --sp-5: 14px;
  --sp-6: 16px;
  --sp-8: 22px;
  --card-pad: 12px;
}

.holm-ambient-banner {
  height: 56px;
  border-radius: var(--r-lg);
  border: var(--border);
  margin-bottom: var(--sp-4);
  background-color: var(--bg-subtle);
}
:root.banner-horizon .holm-ambient-banner {
  background-image: linear-gradient(115deg, var(--accent-soft) 0%, transparent 55%, var(--bg-subtle) 100%);
}
:root.banner-grid .holm-ambient-banner {
  background-image: linear-gradient(to right, var(--grid-line) 1px, transparent 1px), linear-gradient(to bottom, var(--grid-line) 1px, transparent 1px);
  background-size: 18px 18px;
}
:root.banner-dots .holm-ambient-banner {
  background-image: radial-gradient(var(--accent) 1px, transparent 1px);
  background-size: 12px 12px;
  opacity: 0.35;
}
:root.banner-wash .holm-ambient-banner {
  background-image: radial-gradient(ellipse at 20% 20%, var(--accent-soft), transparent 62%), radial-gradient(ellipse at 85% 80%, var(--accent-soft), transparent 55%);
}

*, *::before, *::after { box-sizing: border-box; }

html, body {
  margin: 0;
  padding: 0;
  background-color: var(--bg-surface);
  background-image: var(--bg-pattern);
  background-size: var(--bg-pattern-size);
  color: var(--text-primary);
  font-family: var(--font-body);
  font-size: 15px;
  line-height: 1.5;
  -webkit-font-smoothing: antialiased;
  overflow-x: hidden;
  min-height: 100%;
}

.tabular { font-variant-numeric: tabular-nums; }
.mono { font-family: var(--font-mono); }

.tone-neutral { --tone-fg: var(--text-primary); --tone-bg: var(--bg-subtle); }
.tone-accent { --tone-fg: var(--accent); --tone-bg: var(--accent-soft); }
.tone-positive { --tone-fg: var(--tone-positive); --tone-bg: var(--tone-positive-soft); }
.tone-warning { --tone-fg: var(--tone-warning); --tone-bg: var(--tone-warning-soft); }
.tone-danger { --tone-fg: var(--tone-danger); --tone-bg: var(--tone-danger-soft); }

.holm-topbar {
  position: sticky;
  top: 0;
  z-index: 20;
  background: var(--bg-elevated);
  backdrop-filter: saturate(180%) blur(18px);
  -webkit-backdrop-filter: saturate(180%) blur(18px);
  border-bottom: var(--border);
}

.holm-topbar-inner {
  max-width: 1080px;
  margin: 0 auto;
  padding: var(--sp-2) var(--sp-4);
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--sp-3);
}

.holm-brand {
  display: flex;
  align-items: center;
  gap: var(--sp-2);
  font-size: 13px;
  font-weight: 600;
  color: var(--text-primary);
  min-width: 0;
}

.holm-brand-dot {
  width: 8px;
  height: 8px;
  border-radius: var(--r-pill);
  background: var(--accent);
  flex-shrink: 0;
}

.holm-mode-pill {
  font-size: 11px;
  font-weight: 500;
  padding: 2px 8px;
  border-radius: var(--r-pill);
  background: var(--accent-soft);
  color: var(--accent);
  white-space: nowrap;
}

.holm-mode-pill.archive {
  background: var(--tone-warning-soft);
  color: var(--tone-warning);
}

.holm-topbar-actions {
  display: flex;
  align-items: center;
  gap: var(--sp-2);
  flex-shrink: 0;
}

.holm-tool-btn {
  appearance: none;
  border: var(--border-strong);
  background: var(--bg-card);
  color: var(--text-primary);
  font: inherit;
  font-size: 12px;
  font-weight: 500;
  padding: 5px 10px;
  border-radius: var(--r-sm);
  cursor: pointer;
  display: inline-flex;
  align-items: center;
  gap: 6px;
  transition: background 120ms ease, border-color 120ms ease;
}

.holm-tool-btn:hover { background: var(--bg-subtle); }
.holm-tool-btn.primary {
  background: var(--accent);
  color: var(--accent-fg, #ffffff);
  border-color: transparent;
}
.holm-tool-btn.primary:hover { filter: brightness(0.95); }

.holm-shell {
  max-width: 1080px;
  margin: 0 auto;
  padding: var(--sp-6) var(--sp-4) var(--sp-8);
}

.holm-page-header {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  gap: var(--sp-4);
  margin-bottom: var(--sp-6);
}

.holm-page-title-wrap {
  display: flex;
  align-items: flex-start;
  gap: var(--sp-3);
  min-width: 0;
}

.holm-island-badge {
  width: 40px;
  height: 40px;
  border-radius: var(--r-md);
  background: var(--accent-soft);
  color: var(--accent);
  display: flex;
  align-items: center;
  justify-content: center;
  flex-shrink: 0;
}

.holm-island-badge svg { width: 20px; height: 20px; }

.holm-page-title {
  margin: 0;
  font-family: var(--font-heading);
  font-size: 26px;
  font-weight: 650;
  letter-spacing: -0.02em;
  line-height: 1.2;
}

.holm-page-subtitle {
  margin: 4px 0 0;
  font-size: 14px;
  color: var(--text-secondary);
}

.holm-page-toolbar {
  display: flex;
  align-items: center;
  gap: var(--sp-2);
  flex-wrap: wrap;
}

.holm-grid {
  display: grid;
  gap: var(--sp-4);
  grid-template-columns: minmax(0, 1fr);
}

.holm-grid.layout-two-column,
.holm-grid.layout-split {
  grid-template-columns: repeat(2, minmax(0, 1fr));
}

.holm-grid > .col-full { grid-column: 1 / -1; }
.holm-grid > .col-left { grid-column: 1; }
.holm-grid > .col-right { grid-column: 2; }

.holm-section {
  background: var(--bg-card);
  backdrop-filter: var(--card-backdrop);
  -webkit-backdrop-filter: var(--card-backdrop);
  border: var(--border);
  border-radius: var(--r-lg);
  padding: var(--card-pad);
  box-shadow: var(--shadow-card);
  break-inside: avoid;
  page-break-inside: avoid;
}

.holm-section-header {
  margin-bottom: var(--sp-3);
}

.holm-section-title {
  margin: 0;
  font-family: var(--font-heading);
  font-size: 15px;
  font-weight: 600;
  color: var(--text-primary);
}

.holm-section-subtitle {
  margin: 2px 0 0;
  font-size: 12px;
  color: var(--text-tertiary);
}

.holm-vstack {
  display: flex;
  flex-direction: column;
  gap: var(--sp-3);
}

.holm-hstack {
  display: flex;
  flex-direction: row;
  align-items: center;
  flex-wrap: wrap;
  gap: var(--sp-2);
}

.align-leading { align-items: flex-start; }
.align-center { align-items: center; }
.align-trailing { align-items: flex-end; }
.align-top { align-items: flex-start; }
.align-bottom { align-items: flex-end; }

.holm-metric-grid {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: var(--sp-3);
}
.holm-metric-grid.cols-1 { grid-template-columns: minmax(0, 1fr); }
.holm-metric-grid.cols-3 { grid-template-columns: repeat(3, minmax(0, 1fr)); }
.holm-metric-grid.cols-4 { grid-template-columns: repeat(4, minmax(0, 1fr)); }

.holm-metric-card {
  background: var(--bg-card);
  backdrop-filter: var(--card-backdrop);
  -webkit-backdrop-filter: var(--card-backdrop);
  border: var(--border);
  border-radius: var(--r-md);
  padding: var(--card-pad);
  box-shadow: var(--shadow-card);
  break-inside: avoid;
  min-width: 0;
}

.holm-metric-label {
  font-size: 12px;
  font-weight: 500;
  color: var(--text-secondary);
}

.holm-metric-value {
  margin-top: var(--sp-1);
  font-size: clamp(17px, 4.6vw, 26px);
  font-weight: 650;
  letter-spacing: -0.02em;
  line-height: 1.15;
  color: var(--tone-fg, var(--text-primary));
  font-variant-numeric: tabular-nums;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}

.holm-metric-subtitle {
  margin-top: 6px;
  font-size: 12px;
  color: var(--text-tertiary);
}

.holm-progress-card {
  background: var(--bg-subtle);
  border-radius: var(--r-md);
  padding: var(--sp-3);
  display: flex;
  flex-direction: column;
  gap: 6px;
}

.holm-progress-head {
  display: flex;
  align-items: baseline;
  justify-content: space-between;
  gap: var(--sp-2);
  font-size: 13px;
}

.holm-progress-label { font-weight: 500; color: var(--text-primary); }
.holm-progress-pct { font-size: 12px; font-weight: 600; color: var(--tone-fg, var(--accent)); font-variant-numeric: tabular-nums; }

.holm-progress-track {
  width: 100%;
  height: 8px;
  border-radius: var(--r-pill);
  background: rgba(120, 120, 128, 0.16);
  overflow: hidden;
}

.holm-progress-fill {
  height: 100%;
  border-radius: var(--r-pill);
  background: var(--tone-fg, var(--accent));
}

.holm-progress-subtitle { font-size: 12px; color: var(--text-tertiary); font-variant-numeric: tabular-nums; }

.holm-chart-card {
  display: flex;
  flex-direction: column;
  gap: var(--sp-2);
  min-width: 0;
}

.holm-chart-head {
  display: flex;
  align-items: baseline;
  justify-content: space-between;
  gap: var(--sp-2);
}

.holm-chart-title { font-size: 14px; font-weight: 600; color: var(--text-primary); }
.holm-chart-unit { font-size: 12px; color: var(--text-tertiary); }

.holm-chart-svg {
  width: 100%;
  height: auto;
  display: block;
  overflow: visible;
  font-variant-numeric: tabular-nums;
}

.holm-chart-svg text {
  font-family: var(--font-body);
  font-variant-numeric: tabular-nums;
}

.holm-pie-wrap {
  display: grid;
  grid-template-columns: minmax(160px, 210px) minmax(0, 1fr);
  align-items: center;
  gap: var(--sp-4);
}

.holm-pie-legend {
  list-style: none;
  margin: 0;
  padding: 0;
  display: flex;
  flex-direction: column;
  gap: 8px;
}

.holm-pie-legend-item {
  display: grid;
  grid-template-columns: 10px minmax(0, 1fr) auto;
  align-items: center;
  gap: 8px;
  font-size: 13px;
}

.holm-pie-swatch { width: 10px; height: 10px; border-radius: 3px; }
.pie-swatch-0 { background: var(--pie-1); }
.pie-swatch-1 { background: var(--pie-2); }
.pie-swatch-2 { background: var(--pie-3); }
.pie-swatch-3 { background: var(--pie-4); }
.pie-swatch-4 { background: var(--pie-5); }
.pie-swatch-5 { background: var(--pie-6); }
.pie-swatch-6 { background: var(--pie-7); }

.pct-0 { width: 0%; }
.pct-5 { width: 5%; }
.pct-10 { width: 10%; }
.pct-15 { width: 15%; }
.pct-20 { width: 20%; }
.pct-25 { width: 25%; }
.pct-30 { width: 30%; }
.pct-35 { width: 35%; }
.pct-40 { width: 40%; }
.pct-45 { width: 45%; }
.pct-50 { width: 50%; }
.pct-55 { width: 55%; }
.pct-60 { width: 60%; }
.pct-65 { width: 65%; }
.pct-70 { width: 70%; }
.pct-75 { width: 75%; }
.pct-80 { width: 80%; }
.pct-85 { width: 85%; }
.pct-90 { width: 90%; }
.pct-95 { width: 95%; }
.pct-100 { width: 100%; }
.holm-pie-name { color: var(--text-primary); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.holm-pie-val { color: var(--text-secondary); font-size: 12px; font-variant-numeric: tabular-nums; white-space: nowrap; }

.holm-list {
  display: flex;
  flex-direction: column;
  border: var(--border);
  border-radius: var(--r-md);
  overflow: hidden;
  background: var(--bg-card);
}

.holm-record-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--sp-3);
  padding: var(--sp-3) var(--sp-4);
  border-bottom: var(--border);
  min-width: 0;
}

.holm-record-row:last-child { border-bottom: none; }
.holm-record-row[hidden] { display: none; }

.holm-record-main { min-width: 0; flex: 1; }
.holm-record-title-line { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; }
.holm-record-title { font-size: 14px; font-weight: 500; color: var(--text-primary); }
.holm-record-subtitle { margin-top: 2px; font-size: 12px; color: var(--text-tertiary); }

.holm-badge {
  display: inline-flex;
  align-items: center;
  font-size: 11px;
  font-weight: 500;
  padding: 2px 7px;
  border-radius: var(--r-pill);
  background: var(--tone-bg, var(--bg-subtle));
  color: var(--tone-fg, var(--text-secondary));
}

.holm-record-trailing {
  font-size: 14px;
  font-weight: 600;
  color: var(--tone-fg, var(--text-primary));
  font-variant-numeric: tabular-nums;
  white-space: nowrap;
}

.holm-row-progress {
  margin-top: 6px;
  height: 4px;
  border-radius: var(--r-pill);
  background: rgba(120, 120, 128, 0.16);
  overflow: hidden;
  max-width: 240px;
}

.holm-row-progress > span {
  display: block;
  height: 100%;
  border-radius: var(--r-pill);
  background: var(--tone-fg, var(--accent));
}

.holm-empty {
  text-align: center;
  padding: var(--sp-6) var(--sp-4);
  color: var(--text-secondary);
}

.holm-empty-icon {
  width: 36px;
  height: 36px;
  margin: 0 auto var(--sp-2);
  border-radius: var(--r-md);
  background: var(--bg-subtle);
  color: var(--text-tertiary);
  display: flex;
  align-items: center;
  justify-content: center;
}

.holm-empty-title { font-size: 14px; font-weight: 600; color: var(--text-primary); }
.holm-empty-subtitle { margin-top: 4px; font-size: 13px; color: var(--text-tertiary); }

.holm-text { margin: 0; color: var(--tone-fg, var(--text-primary)); }
.holm-text.style-headline { font-size: 17px; font-weight: 600; }
.holm-text.style-subheadline { font-size: 14px; font-weight: 500; color: var(--text-secondary); }
.holm-text.style-body { font-size: 14px; }
.holm-text.style-caption { font-size: 12px; color: var(--text-tertiary); }
.holm-text.style-monospace { font-family: var(--font-mono); font-size: 13px; }

.holm-chips {
  display: flex;
  flex-wrap: wrap;
  gap: var(--sp-2);
}

.holm-chip, .holm-btn, .holm-icon-btn {
  appearance: none;
  font: inherit;
  cursor: pointer;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 6px;
  transition: background 120ms ease, opacity 120ms ease;
}

.holm-chip {
  font-size: 13px;
  font-weight: 500;
  padding: 6px 12px;
  border-radius: var(--r-pill);
  border: var(--border-strong);
  background: var(--bg-subtle);
  color: var(--text-primary);
}

.holm-chip.active {
  background: var(--accent-soft);
  color: var(--accent);
  border-color: var(--accent);
}

.holm-btn {
  font-size: 13px;
  font-weight: 500;
  padding: 7px 14px;
  border-radius: var(--r-sm);
  border: var(--border-strong);
  background: var(--bg-card);
  color: var(--text-primary);
}

.holm-btn.btn-primary {
  background: var(--accent);
  color: var(--accent-fg, #ffffff);
  border-color: transparent;
}

.holm-btn.btn-destructive {
  background: var(--tone-danger-soft);
  color: var(--tone-danger);
  border-color: transparent;
}

.holm-btn.btn-plain {
  background: transparent;
  border-color: transparent;
  color: var(--accent);
  padding-inline: 8px;
}

.holm-btn:disabled, .holm-icon-btn:disabled {
  opacity: 0.45;
  cursor: not-allowed;
}

.holm-icon-btn {
  width: 32px;
  height: 32px;
  border-radius: var(--r-sm);
  border: var(--border-strong);
  background: var(--bg-card);
  color: var(--text-primary);
}

.holm-shortcut {
  font-family: var(--font-mono);
  font-size: 10px;
  opacity: 0.72;
  padding: 1px 4px;
  border-radius: 4px;
  border: var(--border);
}

.holm-search-wrap {
  position: relative;
  display: flex;
  align-items: center;
}

.holm-search-icon {
  position: absolute;
  left: 11px;
  color: var(--text-tertiary);
  pointer-events: none;
  display: flex;
}

.holm-search-input {
  width: 100%;
  appearance: none;
  border: var(--border-strong);
  border-radius: var(--r-sm);
  background: var(--bg-subtle);
  color: var(--text-primary);
  font: inherit;
  font-size: 14px;
  padding: 8px 12px 8px 34px;
  outline: none;
}

.holm-search-input:focus {
  border-color: var(--accent);
  background: var(--bg-card);
}

.holm-segmented-wrap {
  display: flex;
  flex-direction: column;
  gap: 6px;
}

.holm-segmented-label { font-size: 12px; font-weight: 500; color: var(--text-secondary); }

.holm-segmented {
  display: inline-flex;
  flex-wrap: wrap;
  padding: 3px;
  gap: 2px;
  border-radius: var(--r-sm);
  background: var(--bg-subtle);
  border: var(--border);
}

.holm-seg-btn {
  appearance: none;
  border: none;
  background: transparent;
  color: var(--text-secondary);
  font: inherit;
  font-size: 13px;
  font-weight: 500;
  padding: 5px 12px;
  border-radius: 6px;
  cursor: pointer;
  display: inline-flex;
  align-items: center;
  gap: 5px;
}

.holm-seg-btn[aria-pressed="true"] {
  background: var(--bg-card);
  color: var(--text-primary);
  box-shadow: 0 1px 2px rgba(0, 0, 0, 0.08);
}

.holm-details {
  margin-top: var(--sp-4);
  background: var(--bg-card);
  border: var(--border);
  border-radius: var(--r-lg);
  overflow: hidden;
  break-inside: avoid;
}

.holm-details > summary {
  cursor: pointer;
  list-style: none;
  padding: var(--sp-3) var(--sp-4);
  font-size: 14px;
  font-weight: 600;
  color: var(--text-primary);
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--sp-2);
}

.holm-details > summary::-webkit-details-marker { display: none; }
.holm-details > summary::after { content: "▾"; color: var(--text-tertiary); font-size: 12px; }
.holm-details:not([open]) > summary::after { content: "▸"; }

.holm-details-body {
  padding: 0 var(--sp-4) var(--sp-4);
  border-top: var(--border);
}

.holm-form-meta {
  display: flex;
  flex-wrap: wrap;
  gap: var(--sp-2);
  padding: var(--sp-3) 0;
  font-size: 12px;
  color: var(--text-secondary);
}

.holm-field-list {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(220px, 1fr));
  gap: var(--sp-2);
}

.holm-field-item {
  border: var(--border);
  border-radius: var(--r-sm);
  padding: var(--sp-2) var(--sp-3);
  background: var(--bg-subtle);
}

.holm-field-label { font-size: 13px; font-weight: 500; color: var(--text-primary); display: flex; align-items: center; justify-content: space-between; gap: 6px; }
.holm-field-meta { margin-top: 4px; font-size: 11px; color: var(--text-tertiary); font-family: var(--font-mono); }

.holm-schema-table {
  width: 100%;
  border-collapse: collapse;
  font-size: 13px;
  margin-top: var(--sp-3);
}

.holm-schema-table th, .holm-schema-table td {
  text-align: left;
  padding: 8px 10px;
  border-bottom: var(--border);
}

.holm-schema-table th { font-size: 11px; font-weight: 600; color: var(--text-tertiary); text-transform: uppercase; letter-spacing: 0.04em; }

.holm-footer {
  max-width: 1080px;
  margin: 0 auto;
  padding: var(--sp-4) var(--sp-4) var(--sp-8);
  font-size: 12px;
  color: var(--text-tertiary);
  display: flex;
  justify-content: space-between;
  flex-wrap: wrap;
  gap: var(--sp-2);
}

.holm-toast {
  position: fixed;
  left: 50%;
  bottom: 20px;
  transform: translateX(-50%);
  z-index: 50;
  padding: 8px 14px;
  border-radius: var(--r-pill);
  background: var(--text-primary);
  color: var(--bg-card);
  font-size: 13px;
  font-weight: 500;
  box-shadow: 0 8px 24px rgba(0, 0, 0, 0.18);
  max-width: calc(100vw - 32px);
}

.holm-toast[hidden] { display: none; }

.holm-icon { display: inline-block; vertical-align: middle; flex-shrink: 0; }

.sr-only {
  position: absolute;
  width: 1px;
  height: 1px;
  padding: 0;
  margin: -1px;
  overflow: hidden;
  clip: rect(0, 0, 0, 0);
  white-space: nowrap;
  border: 0;
}

@media (max-width: 640px) {
  .holm-shell { padding: var(--sp-4) var(--sp-3) var(--sp-6); }
  .holm-page-header { flex-direction: column; gap: var(--sp-3); }
  .holm-grid.layout-two-column,
  .holm-grid.layout-split { grid-template-columns: minmax(0, 1fr); }
  .holm-grid > .col-left,
  .holm-grid > .col-right { grid-column: auto; }
  .holm-metric-grid,
  .holm-metric-grid.cols-3,
  .holm-metric-grid.cols-4 { grid-template-columns: repeat(2, minmax(0, 1fr)); }
  .holm-pie-wrap { grid-template-columns: minmax(0, 1fr); }
  .holm-record-row { padding: var(--sp-3); }
  .holm-topbar-actions .btn-label { display: none; }
}

@media print {
  :root, :root[data-theme="dark"] {
    --bg-surface: #ffffff;
    --bg-pattern: none;
    --bg-card: #ffffff;
    --bg-subtle: #f7f7f8;
    --card-backdrop: none;
    --text-primary: #111111;
    --text-secondary: #444444;
    --text-tertiary: #555555;
    --shadow-card: none;
  }
  .holm-topbar, .holm-toast { display: none !important; }
  .holm-shell { max-width: none; padding: 0; }
  .holm-section, .holm-metric-card, .holm-details { break-inside: avoid; page-break-inside: avoid; }
  .holm-details > .holm-details-body { display: block !important; }
  .holm-grid.layout-two-column,
  .holm-grid.layout-split { grid-template-columns: repeat(2, minmax(0, 1fr)); }
  svg { shape-rendering: geometricPrecision; }
}
"#;

/// Compact (< 4 KiB), zero-network progressive-enhancement inline JS.
/// Strictly forbids `eval`, `new Function`, `document.write`, `innerHTML`, `outerHTML`, `fetch`, and `localStorage`.
pub const STATIC_INLINE_JS: &str = r#"(function(){
  var root=document.documentElement;
  var toast=document.getElementById('holm-toast');
  var timer=null;
  function showToast(msg){
    if(!toast||!msg)return;
    toast.textContent=msg;
    toast.hidden=false;
    if(timer)clearTimeout(timer);
    timer=setTimeout(function(){toast.hidden=true;},2400);
  }
  var themeBtn=document.getElementById('holm-theme-toggle');
  if(themeBtn){
    themeBtn.addEventListener('click',function(){
      var cur=root.getAttribute('data-theme');
      if(cur==='dark'){root.setAttribute('data-theme','light');}
      else if(cur==='light'){root.removeAttribute('data-theme');}
      else{root.setAttribute('data-theme',window.matchMedia&&window.matchMedia('(prefers-color-scheme: dark)').matches?'light':'dark');}
    });
  }
  var printBtn=document.getElementById('holm-print-btn');
  if(printBtn){
    printBtn.addEventListener('click',function(){window.print();});
  }
  var searchInputs=document.querySelectorAll('[data-holm-search]');
  var activeSeg={};
  function applyFilters(){
    var q='';
    for(var i=0;i<searchInputs.length;i++){
      var v=(searchInputs[i].value||'').trim().toLowerCase();
      if(v){q=v;break;}
    }
    var segVals=[];
    for(var k in activeSeg){
      if(Object.prototype.hasOwnProperty.call(activeSeg,k)){
        var sv=activeSeg[k];
        if(sv&&sv!=='all')segVals.push(sv.toLowerCase());
      }
    }
    var rows=document.querySelectorAll('.holm-record-row');
    for(var r=0;r<rows.length;r++){
      var hay=(rows[r].getAttribute('data-search-text')||'').toLowerCase();
      var ok=true;
      if(q&&hay.indexOf(q)===-1)ok=false;
      if(ok){
        for(var s=0;s<segVals.length;s++){
          if(hay.indexOf(segVals[s])===-1){ok=false;break;}
        }
      }
      rows[r].hidden=!ok;
    }
  }
  for(var i=0;i<searchInputs.length;i++){
    searchInputs[i].addEventListener('input',applyFilters);
  }
  var segButtons=document.querySelectorAll('[data-seg-group][data-seg-value]');
  for(var j=0;j<segButtons.length;j++){
    segButtons[j].addEventListener('click',function(ev){
      var btn=ev.currentTarget;
      var group=btn.getAttribute('data-seg-group');
      var val=btn.getAttribute('data-seg-value')||'';
      var peers=document.querySelectorAll('[data-seg-group]');
      for(var p=0;p<peers.length;p++){
        if(peers[p].getAttribute('data-seg-group')===group){
          peers[p].setAttribute('aria-pressed',peers[p]===btn?'true':'false');
        }
      }
      if(val.toLowerCase()==='all'||val===''){delete activeSeg[group];}
      else{activeSeg[group]=btn.getAttribute('data-seg-label')||val;}
      applyFilters();
    });
  }
  var chipButtons=document.querySelectorAll('[data-filter-chip-group][data-filter-chip-value]');
  for(var c=0;c<chipButtons.length;c++){
    chipButtons[c].addEventListener('click',function(ev){
      var btn=ev.currentTarget;
      var group=btn.getAttribute('data-filter-chip-group');
      var val=btn.getAttribute('data-filter-chip-value')||'';
      var peers=document.querySelectorAll('[data-filter-chip-group]');
      for(var p=0;p<peers.length;p++){
        if(peers[p].getAttribute('data-filter-chip-group')===group){
          var isSel=peers[p]===btn;
          peers[p].setAttribute('aria-pressed',isSel?'true':'false');
          peers[p].classList.toggle('active',isSel);
        }
      }
      if(val.toLowerCase()==='all'||val===''){delete activeSeg[group];}
      else{activeSeg[group]=btn.getAttribute('data-filter-chip-label')||val;}
      applyFilters();
    });
  }
  var hints=document.querySelectorAll('[data-readonly-hint]');
  for(var h=0;h<hints.length;h++){
    hints[h].addEventListener('click',function(ev){
      var el=ev.currentTarget;
      if(el.disabled)return;
      showToast(el.getAttribute('data-readonly-hint'));
    });
  }
})();"#;

/// Pinned Base64 SHA-256 hash of `STATIC_INLINE_JS` bytes for strict CSP `script-src 'sha256-...'`.
/// Verified by unit tests so any JS modification without updating this pin fails immediately.
pub const STATIC_INLINE_JS_SHA256: &str = "h4qhD+NMwIm21l29XtTeJu6p0UCFqiplRQIecLTeTkA=";
