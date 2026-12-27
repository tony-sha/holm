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

  --bg-surface: #f6f7f2;
  --bg-pattern: none;
  --bg-pattern-size: auto;
  --bg-card: #ffffff;
  --bg-subtle: #e4ede5;
  --bg-elevated: rgba(255, 255, 255, 0.92);
  --card-backdrop: none;
  --text-primary: #172e2b;
  --text-secondary: #52645e;
  --text-tertiary: #52645e;
  --border: 1px solid #d8e0d8;
  --border-strong: 1px solid rgba(23, 46, 43, 0.2);
  --shadow-card: 0 1px 2px rgba(23, 46, 43, 0.04), 0 4px 16px rgba(23, 46, 43, 0.04);
  --grid-line: rgba(23, 46, 43, 0.08);

  --accent: #15584d;
  --accent-soft: rgba(21, 88, 77, 0.12);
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

  --hm-l0: #e5e5ea;
  --hm-l1: rgba(0, 102, 204, 0.24);
  --hm-l2: rgba(0, 102, 204, 0.46);
  --hm-l3: rgba(0, 102, 204, 0.72);
  --hm-l4: var(--accent);
  --hm-r: 3px;
}

@media (prefers-color-scheme: dark) {
  :root:not([data-theme="light"]) {
    --bg-surface: #111513;
    --bg-card: #191f1d;
    --bg-subtle: #182924;
    --bg-elevated: rgba(25, 31, 29, 0.92);
    --text-primary: #ecf2ef;
    --text-secondary: #94a8a0;
    --text-tertiary: #94a8a0;
    --border: 1px solid #293430;
    --border-strong: 1px solid rgba(236, 242, 239, 0.18);
    --shadow-card: 0 1px 2px rgba(0, 0, 0, 0.28);
    --grid-line: rgba(236, 242, 239, 0.08);

    --accent: #4fb89c;
    --accent-soft: rgba(79, 184, 156, 0.16);
    --accent-fg: #0b1a16;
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
  --bg-surface: #111513;
  --bg-card: #191f1d;
  --bg-subtle: #182924;
  --bg-elevated: rgba(25, 31, 29, 0.92);
  --text-primary: #ecf2ef;
  --text-secondary: #94a8a0;
  --text-tertiary: #94a8a0;
  --border: 1px solid #293430;
  --border-strong: 1px solid rgba(236, 242, 239, 0.18);
  --shadow-card: 0 1px 2px rgba(0, 0, 0, 0.28);
  --grid-line: rgba(236, 242, 239, 0.08);

  --accent: #4fb89c;
  --accent-soft: rgba(79, 184, 156, 0.16);
  --accent-fg: #0b1a16;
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

.accent-pine { --accent: #15584d; --accent-soft: rgba(21, 88, 77, 0.12); --accent-fg: #ffffff; }
.accent-slate { --accent: #3e544e; --accent-soft: rgba(62, 84, 78, 0.12); --accent-fg: #ffffff; }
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
  :root:not([data-theme="light"]).accent-pine,
  :root:not([data-theme="light"]) .accent-pine { --accent: #4fb89c; --accent-soft: rgba(79, 184, 156, 0.16); --accent-fg: #0b1a16; }
  :root:not([data-theme="light"]).accent-slate,
  :root:not([data-theme="light"]) .accent-slate { --accent: #8fa6a0; --accent-soft: rgba(143, 166, 160, 0.16); --accent-fg: #0f1715; }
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

:root[data-theme="dark"].accent-pine,
:root[data-theme="dark"] .accent-pine { --accent: #4fb89c; --accent-soft: rgba(79, 184, 156, 0.16); --accent-fg: #0b1a16; }
:root[data-theme="dark"].accent-slate,
:root[data-theme="dark"] .accent-slate { --accent: #8fa6a0; --accent-soft: rgba(143, 166, 160, 0.16); --accent-fg: #0f1715; }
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

/* 1. editorial_paper (PressPlot editorial newsprint + crimson rule) */
:root.theme-editorial-paper {
  --bg-surface: #f7f2e7;
  --bg-pattern: radial-gradient(rgba(94, 86, 75, 0.12) 0.9px, transparent 0.9px);
  --bg-pattern-size: 16px 16px;
  --bg-card: #fcf9f2;
  --bg-subtle: #efe8d8;
  --bg-elevated: rgba(252, 249, 242, 0.95);
  --text-primary: #221d18;
  --text-secondary: #5c4e41;
  --text-tertiary: #6e5a48;
  --border: 1px solid #d9cfbe;
  --border-strong: 1px solid #bfb29b;
  --shadow-card: none;
  --grid-line: rgba(94, 86, 75, 0.16);
  --r-sm: 2px;
  --r-md: 4px;
  --r-lg: 4px;
  --accent: #b43b2e;
  --accent-soft: rgba(180, 59, 46, 0.11);
  --accent-fg: #ffffff;
  --font-heading: var(--font-serif);
  --font-body: var(--font-sans);
  --pie-2: #5b6d5b;
  --pie-3: #6e5a48;
  --pie-4: #4c5c78;
  --pie-5: #7d4e57;
  --pie-6: #6b5b4f;
  --pie-7: #8a8174;
}
:root.theme-editorial-paper .holm-page-header { border-top: 3px solid var(--accent); padding-top: 12px; }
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

/* 2. swiss_brutal (risograph warm print paper + vermilion & cobalt ink) */
:root.theme-swiss-brutal {
  --bg-surface: #fbf5e6;
  --bg-pattern: none;
  --bg-pattern-size: auto;
  --bg-card: #fffdf7;
  --bg-subtle: #f3ead4;
  --bg-elevated: #fffdf7;
  --text-primary: #161616;
  --text-secondary: #383530;
  --text-tertiary: #4e4a44;
  --border: 2px solid #161616;
  --border-strong: 2px solid #161616;
  --shadow-card: 3px 3px 0 #161616;
  --grid-line: rgba(22, 22, 22, 0.20);
  --r-sm: 2px;
  --r-md: 2px;
  --r-lg: 2px;
  --accent: #ce3724;
  --accent-soft: rgba(206, 55, 36, 0.12);
  --accent-fg: #ffffff;
  --font-heading: var(--font-sans);
  --font-body: var(--font-sans);
  --pie-2: #1a53a6;
  --pie-3: #008248;
  --pie-4: #a85500;
  --pie-5: #6b21a8;
  --pie-6: #161616;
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

/* 4. bento_glass (architectural drafting sheet + crisp ink & vermilion taboo accents) */
:root.theme-bento-glass {
  --bg-surface: #f7f7f5;
  --bg-pattern: repeating-linear-gradient(-45deg, transparent 0px, transparent 14px, rgba(47, 58, 71, 0.03) 14px, rgba(47, 58, 71, 0.03) 15px);
  --bg-pattern-size: auto;
  --bg-card: #ffffff;
  --bg-subtle: #eff0ec;
  --bg-elevated: rgba(255, 255, 255, 0.94);
  --card-backdrop: blur(12px) saturate(130%);
  --text-primary: #181a1d;
  --text-secondary: #4a515b;
  --text-tertiary: #57606b;
  --border: 1px solid #dcdfd9;
  --border-strong: 1px solid #b8bec7;
  --shadow-card: 0 2px 10px rgba(24, 26, 29, 0.04);
  --grid-line: rgba(24, 26, 29, 0.08);
  --r-sm: 8px;
  --r-md: 12px;
  --r-lg: 14px;
  --accent: #2f3a47;
  --accent-soft: rgba(47, 58, 71, 0.10);
  --accent-fg: #ffffff;
  --font-heading: var(--font-sans);
  --font-body: var(--font-sans);
  --pie-2: #0891b2;
  --pie-3: #c62e24;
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

/* === Holm v0.4.0 Six Additional Curated Visual Genes (12 total x light/dark, WCAG AA >= 4.5:1) === */

/* 6. washi_journal (Kyoto woodblock paper + indigo double border + vermilion seal) */
:root.theme-washi-journal {
  --bg-surface: #f7f3ea;
  --bg-pattern: linear-gradient(to right, rgba(43, 70, 102, 0.06) 1px, transparent 1px), linear-gradient(to bottom, rgba(43, 70, 102, 0.06) 1px, transparent 1px);
  --bg-pattern-size: 20px 20px;
  --bg-card: #fcf9f2;
  --bg-subtle: #eee7d9;
  --bg-elevated: rgba(252, 249, 242, 0.95);
  --text-primary: #231e18;
  --text-secondary: #564c40;
  --text-tertiary: #625648;
  --border: 1px solid #d9cfbe;
  --border-strong: 1px solid #2b4666;
  --shadow-card: none;
  --grid-line: rgba(43, 70, 102, 0.13);
  --r-sm: 4px;
  --r-md: 6px;
  --r-lg: 8px;
  --accent: #2b4666;
  --accent-soft: rgba(43, 70, 102, 0.11);
  --accent-fg: #ffffff;
  --font-heading: var(--font-serif);
  --font-body: var(--font-sans);
  --pie-2: #b83b2a;
  --pie-3: #6d7f5d;
  --pie-4: #b88442;
  --pie-5: #7e5b69;
  --pie-6: #695d51;
  --pie-7: #8c8276;
  --hm-l0: #ebe3d3;
  --hm-l1: rgba(43, 70, 102, 0.24);
  --hm-l2: rgba(43, 70, 102, 0.48);
  --hm-l3: rgba(43, 70, 102, 0.74);
  --hm-l4: #2b4666;
  --hm-r: 3px;
}
:root.theme-washi-journal .holm-badge {
  border-radius: 3px;
  transform: rotate(-1deg);
  border: 1px dashed rgba(168, 68, 50, 0.32);
}
@media (prefers-color-scheme: dark) {
  :root:not([data-theme="light"]).theme-washi-journal {
    --bg-surface: #1a1714;
    --bg-pattern: linear-gradient(to right, rgba(242, 236, 225, 0.05) 1px, transparent 1px), linear-gradient(to bottom, rgba(242, 236, 225, 0.05) 1px, transparent 1px);
    --bg-pattern-size: 20px 20px;
    --bg-card: #24201b;
    --bg-subtle: #2f2922;
    --bg-elevated: rgba(36, 32, 27, 0.94);
    --text-primary: #f2ece1;
    --text-secondary: #c2b7a6;
    --text-tertiary: #ada18f;
    --border: 1px solid #3e362c;
    --border-strong: 1px solid #594e3f;
    --shadow-card: none;
    --grid-line: rgba(242, 236, 225, 0.10);
    --accent: #e59886;
    --accent-soft: rgba(229, 152, 134, 0.16);
    --accent-fg: #1a1714;
    --pie-2: #88b0c2;
    --pie-3: #a4bd8e;
    --pie-4: #e0b473;
    --pie-5: #c79aae;
    --pie-6: #b5a594;
    --pie-7: #988f83;
    --hm-l0: #332c24;
    --hm-l4: #e59886;
  }
}
:root[data-theme="dark"].theme-washi-journal {
  --bg-surface: #1a1714;
  --bg-pattern: linear-gradient(to right, rgba(242, 236, 225, 0.05) 1px, transparent 1px), linear-gradient(to bottom, rgba(242, 236, 225, 0.05) 1px, transparent 1px);
  --bg-pattern-size: 20px 20px;
  --bg-card: #24201b;
  --bg-subtle: #2f2922;
  --bg-elevated: rgba(36, 32, 27, 0.94);
  --text-primary: #f2ece1;
  --text-secondary: #c2b7a6;
  --text-tertiary: #ada18f;
  --border: 1px solid #3e362c;
  --border-strong: 1px solid #594e3f;
  --shadow-card: none;
  --grid-line: rgba(242, 236, 225, 0.10);
  --accent: #e59886;
  --accent-soft: rgba(229, 152, 134, 0.16);
  --accent-fg: #1a1714;
  --pie-2: #88b0c2;
  --pie-3: #a4bd8e;
  --pie-4: #e0b473;
  --pie-5: #c79aae;
  --pie-6: #b5a594;
  --pie-7: #988f83;
  --hm-l0: #332c24;
  --hm-l4: #e59886;
}

/* 7. retro_arcade (pixel dot matrix + hard LCD border + monospace score digits) */
:root.theme-retro-arcade {
  --bg-surface: #e9f0df;
  --bg-pattern: radial-gradient(rgba(24, 38, 24, 0.12) 1px, transparent 1px);
  --bg-pattern-size: 8px 8px;
  --bg-card: #f6faef;
  --bg-subtle: #dce6ce;
  --bg-elevated: #f6faef;
  --text-primary: #182618;
  --text-secondary: #3a4d35;
  --text-tertiary: #43573d;
  --border: 2px solid #2b4628;
  --border-strong: 2px solid #182618;
  --shadow-card: 2px 2px 0 #2b4628;
  --grid-line: rgba(24, 38, 24, 0.18);
  --r-sm: 2px;
  --r-md: 2px;
  --r-lg: 2px;
  --accent: #235a2c;
  --accent-soft: rgba(35, 90, 44, 0.14);
  --accent-fg: #ffffff;
  --font-heading: var(--font-mono);
  --font-body: var(--font-mono);
  --pie-2: #546e22;
  --pie-3: #a14b16;
  --pie-4: #2c4d75;
  --pie-5: #7b335e;
  --pie-6: #3b5239;
  --pie-7: #617255;
  --hm-l0: #d5e1c6;
  --hm-l1: #a4c694;
  --hm-l2: #6ea362;
  --hm-l3: #3e7a42;
  --hm-l4: #235a2c;
  --hm-r: 0px;
}
:root.theme-retro-arcade .holm-metric-value,
:root.theme-retro-arcade .holm-timer-readout { font-family: var(--font-mono); letter-spacing: 0.04em; }
@media (prefers-color-scheme: dark) {
  :root:not([data-theme="light"]).theme-retro-arcade {
    --bg-surface: #0f1612;
    --bg-pattern: radial-gradient(rgba(139, 217, 90, 0.10) 1px, transparent 1px);
    --bg-pattern-size: 8px 8px;
    --bg-card: #17221b;
    --bg-subtle: #1f2e24;
    --bg-elevated: #17221b;
    --text-primary: #d8f3b8;
    --text-secondary: #9cb88a;
    --text-tertiary: #8ca87b;
    --border: 2px solid rgba(95, 158, 74, 0.65);
    --border-strong: 2px solid #8bd95a;
    --shadow-card: 2px 2px 0 rgba(95, 158, 74, 0.55);
    --grid-line: rgba(139, 217, 90, 0.14);
    --accent: #8bd95a;
    --accent-soft: rgba(139, 217, 90, 0.16);
    --accent-fg: #0f1612;
    --pie-2: #c4e86b;
    --pie-3: #f2a65a;
    --pie-4: #6ec6e6;
    --pie-5: #e58fd8;
    --pie-6: #7ba86c;
    --pie-7: #9cb88a;
    --hm-l0: #223328;
    --hm-l1: #355930;
    --hm-l2: #4e803b;
    --hm-l3: #6cad49;
    --hm-l4: #8bd95a;
  }
}
:root[data-theme="dark"].theme-retro-arcade {
  --bg-surface: #0f1612;
  --bg-pattern: radial-gradient(rgba(139, 217, 90, 0.10) 1px, transparent 1px);
  --bg-pattern-size: 8px 8px;
  --bg-card: #17221b;
  --bg-subtle: #1f2e24;
  --bg-elevated: #17221b;
  --text-primary: #d8f3b8;
  --text-secondary: #9cb88a;
  --text-tertiary: #8ca87b;
  --border: 2px solid rgba(95, 158, 74, 0.65);
  --border-strong: 2px solid #8bd95a;
  --shadow-card: 2px 2px 0 rgba(95, 158, 74, 0.55);
  --grid-line: rgba(139, 217, 90, 0.14);
  --accent: #8bd95a;
  --accent-soft: rgba(139, 217, 90, 0.16);
  --accent-fg: #0f1612;
  --pie-2: #c4e86b;
  --pie-3: #f2a65a;
  --pie-4: #6ec6e6;
  --pie-5: #e58fd8;
  --pie-6: #7ba86c;
  --pie-7: #9cb88a;
  --hm-l0: #223328;
  --hm-l1: #355930;
  --hm-l2: #4e803b;
  --hm-l3: #6cad49;
  --hm-l4: #8bd95a;
}

/* 8. film_studio (champagne monograph paper + fine gold rule, strictly light in light mode) */
:root.theme-film-studio {
  --bg-surface: #f5efe4;
  --bg-pattern: repeating-linear-gradient(to bottom, transparent 0px, transparent 18px, rgba(154, 111, 43, 0.04) 18px, rgba(154, 111, 43, 0.04) 19px);
  --bg-pattern-size: auto;
  --bg-card: #fbf8f1;
  --bg-subtle: #ebe3d4;
  --bg-elevated: rgba(251, 248, 241, 0.95);
  --text-primary: #231e1a;
  --text-secondary: #5a4c3e;
  --text-tertiary: #7a4f2b;
  --border: 1px solid #d7cbb8;
  --border-strong: 1px solid #b78d43;
  --shadow-card: 0 2px 8px rgba(35, 30, 26, 0.05);
  --grid-line: rgba(154, 111, 43, 0.14);
  --r-sm: 3px;
  --r-md: 4px;
  --r-lg: 6px;
  --accent: #7a4f2b;
  --accent-soft: rgba(122, 79, 43, 0.12);
  --accent-fg: #ffffff;
  --font-heading: var(--font-serif);
  --font-body: var(--font-sans);
  --pie-2: #8a6427;
  --pie-3: #525b66;
  --pie-4: #3d5a66;
  --pie-5: #6d4c52;
  --pie-6: #5e5650;
  --pie-7: #847b74;
  --hm-l0: #e5dccb;
  --hm-l1: rgba(122, 79, 43, 0.25);
  --hm-l2: rgba(122, 79, 43, 0.50);
  --hm-l3: rgba(122, 79, 43, 0.76);
  --hm-l4: #7a4f2b;
  --hm-r: 1px;
}
:root.theme-film-studio .holm-page-header { border-top: 1.5px solid #b78d43; padding-top: 12px; }
:root.theme-film-studio .holm-timeline-date { color: #7f5318; font-weight: 600; letter-spacing: 0.05em; }
@media (prefers-color-scheme: dark) {
  :root:not([data-theme="light"]).theme-film-studio {
    --bg-surface: #120f0f;
    --bg-pattern: repeating-linear-gradient(to bottom, transparent 0px, transparent 22px, rgba(240, 113, 103, 0.04) 22px, rgba(240, 113, 103, 0.04) 23px);
    --bg-card: #1c1717;
    --bg-subtle: #272020;
    --bg-elevated: rgba(28, 23, 23, 0.94);
    --text-primary: #f2e9e4;
    --text-secondary: #c2b2ac;
    --text-tertiary: #b09f99;
    --border: 1px solid #3b3131;
    --border-strong: 1px solid #594a4a;
    --shadow-card: 0 0 14px rgba(240, 113, 103, 0.08);
    --grid-line: rgba(242, 233, 228, 0.10);
    --accent: #f07167;
    --accent-soft: rgba(240, 113, 103, 0.16);
    --accent-fg: #120f0f;
    --pie-2: #9bb1c4;
    --pie-3: #e6b472;
    --pie-4: #84a9b8;
    --pie-5: #c8959e;
    --pie-6: #b2a49c;
    --pie-7: #948a84;
    --hm-l0: #2b2323;
    --hm-l4: #f07167;
  }
  :root:not([data-theme="light"]).theme-film-studio .holm-timeline-date { color: #e6b472; }
}
:root[data-theme="dark"].theme-film-studio {
  --bg-surface: #120f0f;
  --bg-pattern: repeating-linear-gradient(to bottom, transparent 0px, transparent 22px, rgba(240, 113, 103, 0.04) 22px, rgba(240, 113, 103, 0.04) 23px);
  --bg-card: #1c1717;
  --bg-subtle: #272020;
  --bg-elevated: rgba(28, 23, 23, 0.94);
  --text-primary: #f2e9e4;
  --text-secondary: #c2b2ac;
  --text-tertiary: #b09f99;
  --border: 1px solid #3b3131;
  --border-strong: 1px solid #594a4a;
  --shadow-card: 0 0 14px rgba(240, 113, 103, 0.08);
  --grid-line: rgba(242, 233, 228, 0.10);
  --accent: #f07167;
  --accent-soft: rgba(240, 113, 103, 0.16);
  --accent-fg: #120f0f;
  --pie-2: #9bb1c4;
  --pie-3: #e6b472;
  --pie-4: #84a9b8;
  --pie-5: #c8959e;
  --pie-6: #b2a49c;
  --pie-7: #948a84;
  --hm-l0: #2b2323;
  --hm-l4: #f07167;
}
:root[data-theme="dark"].theme-film-studio .holm-timeline-date { color: #e6b472; }

/* 9. botanical_zen (botanical copperplate paper + mineral jade palette) */
:root.theme-botanical-zen {
  --bg-surface: #f1f4ec;
  --bg-pattern: radial-gradient(rgba(43, 98, 68, 0.10) 0.9px, transparent 0.9px);
  --bg-pattern-size: 18px 18px;
  --bg-card: #fafbf7;
  --bg-subtle: #e5ebe0;
  --bg-elevated: rgba(250, 251, 247, 0.95);
  --text-primary: #1d2921;
  --text-secondary: #46574b;
  --text-tertiary: #4e6053;
  --border: 1px solid #ccd7c8;
  --border-strong: 1px solid #9eb59d;
  --shadow-card: 0 2px 10px rgba(29, 41, 33, 0.04);
  --grid-line: rgba(43, 98, 68, 0.10);
  --r-sm: 6px;
  --r-md: 10px;
  --r-lg: 14px;
  --accent: #2b6244;
  --accent-soft: rgba(43, 98, 68, 0.11);
  --accent-fg: #ffffff;
  --font-heading: var(--font-serif);
  --font-body: var(--font-sans);
  --pie-2: #5b7a58;
  --pie-3: #8f6b4a;
  --pie-4: #4f6b7a;
  --pie-5: #7a625b;
  --pie-6: #5c6b5e;
  --pie-7: #829183;
  --hm-l0: #e0e8dc;
  --hm-l1: rgba(43, 98, 68, 0.25);
  --hm-l2: rgba(43, 98, 68, 0.48);
  --hm-l3: rgba(43, 98, 68, 0.72);
  --hm-l4: #2b6244;
  --hm-r: 4px;
}
@media (prefers-color-scheme: dark) {
  :root:not([data-theme="light"]).theme-botanical-zen {
    --bg-surface: #111713;
    --bg-pattern: radial-gradient(rgba(232, 239, 233, 0.07) 0.9px, transparent 0.9px);
    --bg-pattern-size: 18px 18px;
    --bg-card: #19221c;
    --bg-subtle: #222e26;
    --bg-elevated: rgba(25, 34, 28, 0.94);
    --text-primary: #e8efe9;
    --text-secondary: #aebeb1;
    --text-tertiary: #9bac9e;
    --border: 1px solid #2f4034;
    --border-strong: 1px solid #445c4b;
    --shadow-card: none;
    --grid-line: rgba(232, 239, 233, 0.08);
    --accent: #81c798;
    --accent-soft: rgba(129, 199, 152, 0.16);
    --accent-fg: #111713;
    --pie-2: #9ec496;
    --pie-3: #cfa882;
    --pie-4: #88b4c4;
    --pie-5: #bfa198;
    --pie-6: #92a895;
    --pie-7: #7c8f7e;
    --hm-l0: #233027;
    --hm-l4: #81c798;
  }
}
:root[data-theme="dark"].theme-botanical-zen {
  --bg-surface: #111713;
  --bg-pattern: radial-gradient(rgba(232, 239, 233, 0.07) 0.9px, transparent 0.9px);
  --bg-pattern-size: 18px 18px;
  --bg-card: #19221c;
  --bg-subtle: #222e26;
  --bg-elevated: rgba(25, 34, 28, 0.94);
  --text-primary: #e8efe9;
  --text-secondary: #aebeb1;
  --text-tertiary: #9bac9e;
  --border: 1px solid #2f4034;
  --border-strong: 1px solid #445c4b;
  --shadow-card: none;
  --grid-line: rgba(232, 239, 233, 0.08);
  --accent: #81c798;
  --accent-soft: rgba(129, 199, 152, 0.16);
  --accent-fg: #111713;
  --pie-2: #9ec496;
  --pie-3: #cfa882;
  --pie-4: #88b4c4;
  --pie-5: #bfa198;
  --pie-6: #92a895;
  --pie-7: #7c8f7e;
  --hm-l0: #233027;
  --hm-l4: #81c798;
}

/* 10. blueprint_arch (light blueprint manuscript + Prussian blue & amber accents) */
:root.theme-blueprint-arch {
  --bg-surface: #edf3f9;
  --bg-pattern: linear-gradient(to right, rgba(22, 78, 135, 0.09) 1px, transparent 1px), linear-gradient(to bottom, rgba(22, 78, 135, 0.09) 1px, transparent 1px);
  --bg-pattern-size: 24px 24px;
  --bg-card: #f8fbfe;
  --bg-subtle: #e0ebf5;
  --bg-elevated: rgba(248, 251, 254, 0.95);
  --text-primary: #0f2742;
  --text-secondary: #314d6d;
  --text-tertiary: #3b5878;
  --border: 1px solid #96b7d9;
  --border-strong: 1px solid #164e87;
  --shadow-card: none;
  --grid-line: rgba(22, 78, 135, 0.15);
  --r-sm: 2px;
  --r-md: 3px;
  --r-lg: 4px;
  --accent: #164e87;
  --accent-soft: rgba(22, 78, 135, 0.11);
  --accent-fg: #ffffff;
  --font-heading: var(--font-mono);
  --font-body: var(--font-sans);
  --pie-2: #1e6f9f;
  --pie-3: #2b8a8e;
  --pie-4: #b45e0c;
  --pie-5: #4c4b8c;
  --pie-6: #2e4a66;
  --pie-7: #5d7894;
  --hm-l0: #d8e5f3;
  --hm-l1: rgba(22, 78, 135, 0.25);
  --hm-l2: rgba(22, 78, 135, 0.50);
  --hm-l3: rgba(22, 78, 135, 0.75);
  --hm-l4: #164e87;
  --hm-r: 0px;
}
@media (prefers-color-scheme: dark) {
  :root:not([data-theme="light"]).theme-blueprint-arch {
    --bg-surface: #0b1b2e;
    --bg-pattern: linear-gradient(to right, rgba(124, 196, 250, 0.11) 1px, transparent 1px), linear-gradient(to bottom, rgba(124, 196, 250, 0.11) 1px, transparent 1px);
    --bg-pattern-size: 24px 24px;
    --bg-card: #122742;
    --bg-subtle: #1a3557;
    --bg-elevated: rgba(18, 39, 66, 0.94);
    --text-primary: #e8f2fc;
    --text-secondary: #a9c6e2;
    --text-tertiary: #97b6d5;
    --border: 1px solid rgba(59, 108, 158, 0.9);
    --border-strong: 1px solid #7cc4fa;
    --shadow-card: none;
    --grid-line: rgba(124, 196, 250, 0.16);
    --accent: #7cc4fa;
    --accent-soft: rgba(124, 196, 250, 0.16);
    --accent-fg: #0b1b2e;
    --pie-2: #67e8f9;
    --pie-3: #5eead4;
    --pie-4: #fcd34d;
    --pie-5: #a5b4fc;
    --pie-6: #93c5fd;
    --pie-7: #7ea3c4;
    --hm-l0: #183252;
    --hm-l4: #7cc4fa;
  }
}
:root[data-theme="dark"].theme-blueprint-arch {
  --bg-surface: #0b1b2e;
  --bg-pattern: linear-gradient(to right, rgba(124, 196, 250, 0.11) 1px, transparent 1px), linear-gradient(to bottom, rgba(124, 196, 250, 0.11) 1px, transparent 1px);
  --bg-pattern-size: 24px 24px;
  --bg-card: #122742;
  --bg-subtle: #1a3557;
  --bg-elevated: rgba(18, 39, 66, 0.94);
  --text-primary: #e8f2fc;
  --text-secondary: #a9c6e2;
  --text-tertiary: #97b6d5;
  --border: 1px solid rgba(59, 108, 158, 0.9);
  --border-strong: 1px solid #7cc4fa;
  --shadow-card: none;
  --grid-line: rgba(124, 196, 250, 0.16);
  --accent: #7cc4fa;
  --accent-soft: rgba(124, 196, 250, 0.16);
  --accent-fg: #0b1b2e;
  --pie-2: #67e8f9;
  --pie-3: #5eead4;
  --pie-4: #fcd34d;
  --pie-5: #a5b4fc;
  --pie-6: #93c5fd;
  --pie-7: #7ea3c4;
  --hm-l0: #183252;
  --hm-l4: #7cc4fa;
}

/* 11. warm_clay (warm terracotta coffee paper + caramel & pine green accents) */
:root.theme-warm-clay {
  --bg-surface: #f6efe6;
  --bg-pattern: radial-gradient(circle at 18% 12%, rgba(255, 255, 255, 0.55), transparent 46%), linear-gradient(145deg, #f6efe6 0%, #eee4d7 100%);
  --bg-pattern-size: cover;
  --bg-card: #fcf8f2;
  --bg-subtle: #ece2d4;
  --bg-elevated: rgba(252, 248, 242, 0.95);
  --text-primary: #291f18;
  --text-secondary: #5e4a3d;
  --text-tertiary: #695347;
  --border: 1px solid #dfcebe;
  --border-strong: 1px solid #c9b19f;
  --shadow-card: 4px 4px 12px rgba(156, 78, 38, 0.07), -3px -3px 8px rgba(255, 255, 255, 0.72);
  --grid-line: rgba(94, 74, 61, 0.11);
  --r-sm: 10px;
  --r-md: 14px;
  --r-lg: 18px;
  --accent: #9c4e26;
  --accent-soft: rgba(156, 78, 38, 0.12);
  --accent-fg: #ffffff;
  --font-heading: var(--font-rounded);
  --font-body: var(--font-rounded);
  --pie-2: #2a694b;
  --pie-3: #b87a40;
  --pie-4: #597180;
  --pie-5: #8d5668;
  --pie-6: #756054;
  --pie-7: #98867a;
  --hm-l0: #e9dccf;
  --hm-l1: rgba(156, 78, 38, 0.25);
  --hm-l2: rgba(156, 78, 38, 0.48);
  --hm-l3: rgba(156, 78, 38, 0.74);
  --hm-l4: #9c4e26;
  --hm-r: 6px;
}
@media (prefers-color-scheme: dark) {
  :root:not([data-theme="light"]).theme-warm-clay {
    --bg-surface: #1b1411;
    --bg-pattern: radial-gradient(circle at 20% 10%, rgba(231, 157, 127, 0.09), transparent 45%), linear-gradient(145deg, #1b1411 0%, #241b17 100%);
    --bg-pattern-size: cover;
    --bg-card: #261d19;
    --bg-subtle: #332721;
    --bg-elevated: rgba(38, 29, 25, 0.94);
    --text-primary: #f5eae3;
    --text-secondary: #ccb5a8;
    --text-tertiary: #ba9f92;
    --border: 1px solid #45362e;
    --border-strong: 1px solid #5e493e;
    --shadow-card: 6px 6px 14px rgba(0, 0, 0, 0.36), -3px -3px 8px rgba(255, 224, 206, 0.04);
    --grid-line: rgba(245, 234, 227, 0.09);
    --accent: #e79d7f;
    --accent-soft: rgba(231, 157, 127, 0.16);
    --accent-fg: #1b1411;
    --pie-2: #9fb58e;
    --pie-3: #e0aa70;
    --pie-4: #91b0c4;
    --pie-5: #ce92a6;
    --pie-6: #bfa698;
    --pie-7: #9d8b80;
    --hm-l0: #362922;
    --hm-l4: #e79d7f;
  }
}
:root[data-theme="dark"].theme-warm-clay {
  --bg-surface: #1b1411;
  --bg-pattern: radial-gradient(circle at 20% 10%, rgba(231, 157, 127, 0.09), transparent 45%), linear-gradient(145deg, #1b1411 0%, #241b17 100%);
  --bg-pattern-size: cover;
  --bg-card: #261d19;
  --bg-subtle: #332721;
  --bg-elevated: rgba(38, 29, 25, 0.94);
  --text-primary: #f5eae3;
  --text-secondary: #ccb5a8;
  --text-tertiary: #ba9f92;
  --border: 1px solid #45362e;
  --border-strong: 1px solid #5e493e;
  --shadow-card: 6px 6px 14px rgba(0, 0, 0, 0.36), -3px -3px 8px rgba(255, 224, 206, 0.04);
  --grid-line: rgba(245, 234, 227, 0.09);
  --accent: #e79d7f;
  --accent-soft: rgba(231, 157, 127, 0.16);
  --accent-fg: #1b1411;
  --pie-2: #9fb58e;
  --pie-3: #e0aa70;
  --pie-4: #91b0c4;
  --pie-5: #ce92a6;
  --pie-6: #bfa698;
  --pie-7: #9d8b80;
  --hm-l0: #362922;
  --hm-l4: #e79d7f;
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

/* === v0.4.0 WS-B Time & Rhythm Primitives (HeatmapGrid / LiveTimer / Timeline) === */
.holm-hm-head, .holm-timer-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--sp-2);
  margin-bottom: var(--sp-3);
  flex-wrap: wrap;
}
.holm-hm-ranges {
  display: inline-flex;
  padding: 2px;
  gap: 2px;
  border-radius: var(--r-sm);
  background: var(--bg-subtle);
  border: var(--border);
}
.holm-hm-range-btn {
  appearance: none;
  border: none;
  background: transparent;
  color: var(--text-secondary);
  font: inherit;
  font-size: 11px;
  font-weight: 500;
  padding: 3px 8px;
  border-radius: calc(var(--r-sm) - 2px);
  cursor: pointer;
}
.holm-hm-range-btn[aria-pressed="true"] {
  background: var(--bg-card);
  color: var(--text-primary);
}
.holm-hm-scroll {
  overflow-x: auto;
  padding-bottom: 4px;
}
.holm-hm-grid {
  display: grid;
  grid-auto-flow: column;
  grid-template-rows: repeat(7, 16px);
  grid-auto-columns: 16px;
  gap: 5px;
  width: max-content;
  margin: 0 auto;
  justify-content: center;
  align-items: center;
}
.holm-hm-cell {
  appearance: none;
  border: 1px solid rgba(120, 120, 128, 0.14);
  padding: 0;
  width: 16px;
  height: 16px;
  aspect-ratio: 1 / 1;
  border-radius: var(--hm-r, 3px);
  background: var(--hm-l0, var(--bg-subtle));
  cursor: pointer;
}
.holm-hm-cell[data-hm-hidden="1"] { display: none; }
.holm-hm-cell.lvl-1, .holm-hm-swatch.lvl-1 { background: var(--hm-l1, var(--accent-soft)); }
.holm-hm-cell.lvl-2, .holm-hm-swatch.lvl-2 { background: var(--hm-l2, var(--accent-soft)); }
.holm-hm-cell.lvl-3, .holm-hm-swatch.lvl-3 { background: var(--hm-l3, var(--accent)); }
.holm-hm-cell.lvl-4, .holm-hm-swatch.lvl-4 { background: var(--hm-l4, var(--accent)); }
.holm-hm-cell.selected { outline: 2px solid var(--text-primary); outline-offset: 1px; }
:root.theme-eink-mono .holm-hm-cell.lvl-0, :root.theme-eink-mono .holm-hm-swatch.lvl-0 { background: var(--bg-card); border: 1px solid var(--text-primary); }
:root.theme-eink-mono .holm-hm-cell.lvl-1, :root.theme-eink-mono .holm-hm-swatch.lvl-1 { background: var(--pie-6); border: 1px solid var(--text-primary); }
:root.theme-eink-mono .holm-hm-cell.lvl-2, :root.theme-eink-mono .holm-hm-swatch.lvl-2 { background: var(--pie-4); border: 1px solid var(--text-primary); }
:root.theme-eink-mono .holm-hm-cell.lvl-3, :root.theme-eink-mono .holm-hm-swatch.lvl-3 { background: var(--pie-2); border: 1px solid var(--text-primary); }
:root.theme-eink-mono .holm-hm-cell.lvl-4, :root.theme-eink-mono .holm-hm-swatch.lvl-4 { background: var(--text-primary); border: 1px solid var(--text-primary); }
.holm-hm-foot {
  margin-top: var(--sp-3);
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--sp-2);
  flex-wrap: wrap;
  font-size: 11px;
  color: var(--text-tertiary);
}
.holm-hm-detail { font-variant-numeric: tabular-nums; color: var(--text-secondary); }
.holm-hm-legend { display: inline-flex; align-items: center; gap: 4px; }
.holm-hm-swatch {
  display: inline-block;
  width: 10px;
  height: 10px;
  border-radius: var(--hm-r, 2px);
  background: var(--hm-l0, var(--bg-subtle));
  border: 1px solid rgba(120, 120, 128, 0.14);
}

.holm-timer-body {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: var(--sp-3);
  padding: var(--sp-2) 0;
}
.holm-timer-ring-wrap {
  position: relative;
  width: 128px;
  height: 128px;
  display: flex;
  align-items: center;
  justify-content: center;
}
.holm-timer-ring {
  position: absolute;
  inset: 0;
  width: 128px;
  height: 128px;
  transform: rotate(-90deg);
}
.holm-timer-track { stroke: var(--bg-subtle); }
.holm-timer-arc { stroke: var(--tone-fg, var(--accent)); transition: stroke-dashoffset 220ms linear; }
.holm-timer-readout {
  font-size: 26px;
  font-weight: 700;
  color: var(--text-primary);
  font-variant-numeric: tabular-nums;
}
.holm-timer-presets, .holm-timer-controls {
  display: flex;
  flex-wrap: wrap;
  justify-content: center;
  gap: var(--sp-2);
}

.holm-timeline-list {
  list-style: none;
  margin: 0;
  padding: 0 0 0 18px;
  position: relative;
  border-left: 2px solid var(--grid-line);
  display: flex;
  flex-direction: column;
  gap: var(--sp-3);
}
:root.theme-film-studio .holm-timeline-list {
  border-left-style: dashed;
  border-left-width: 3px;
}
.holm-timeline-item {
  position: relative;
  padding: var(--sp-3);
  border-radius: var(--r-md);
  background: var(--bg-subtle);
  border: var(--border);
}
.holm-timeline-node {
  position: absolute;
  left: -25px;
  top: 16px;
  width: 12px;
  height: 12px;
  border-radius: 999px;
  background: var(--tone-fg, var(--accent));
  border: 2px solid var(--bg-card);
}
:root.theme-swiss-brutal .holm-timeline-node,
:root.theme-retro-arcade .holm-timeline-node,
:root.theme-blueprint-arch .holm-timeline-node {
  border-radius: 1px;
}
.holm-timeline-meta {
  display: flex;
  align-items: center;
  gap: 8px;
  flex-wrap: wrap;
  margin-bottom: 4px;
}
.holm-timeline-date {
  font-size: 11px;
  color: var(--text-tertiary);
  font-variant-numeric: tabular-nums;
}
.holm-timeline-title {
  font-size: 14px;
  font-weight: 600;
  color: var(--text-primary);
}
.holm-timeline-subtitle {
  margin-top: 2px;
  font-size: 12px;
  color: var(--text-secondary);
}
.holm-timeline-media-placeholder {
  margin-top: 8px;
  padding: 10px 12px;
  border-radius: var(--r-sm);
  border: 1px dashed var(--grid-line);
  background: var(--bg-card);
  color: var(--text-tertiary);
  font-size: 12px;
}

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

/* === v0.6.0 / IR v1.0 Pure-CSS Procedural Textures (pure CSS gradients only) === */
.pat-dots { background-image: radial-gradient(rgba(120, 120, 128, 0.2) 1px, transparent 1px); background-size: 14px 14px; }
.pat-grid { background-image: linear-gradient(to right, rgba(120, 120, 128, 0.12) 1px, transparent 1px), linear-gradient(to bottom, rgba(120, 120, 128, 0.12) 1px, transparent 1px); background-size: 18px 18px; }
.pat-diagonal { background-image: repeating-linear-gradient(-45deg, transparent 0 8px, rgba(120, 120, 128, 0.1) 8px 10px); }
.pat-paper-grain { background-image: radial-gradient(rgba(110, 96, 78, 0.11) 0.7px, transparent 0.7px), radial-gradient(rgba(110, 96, 78, 0.08) 0.6px, transparent 0.6px); background-size: 11px 11px, 7px 7px; background-position: 0 0, 4px 5px; }
.pat-linen-weave { background-image: repeating-linear-gradient(0deg, rgba(120, 120, 128, 0.07) 0 1px, transparent 1px 4px), repeating-linear-gradient(90deg, rgba(120, 120, 128, 0.07) 0 1px, transparent 1px 4px); }
.pat-halftone-soft { background-image: radial-gradient(rgba(120, 120, 128, 0.14) 1.5px, transparent 1.6px); background-size: 10px 10px; }
.pat-terrazzo-subtle { background-image: radial-gradient(circle at 18% 28%, rgba(168, 68, 50, 0.12) 2px, transparent 2.5px), radial-gradient(circle at 72% 18%, rgba(15, 118, 110, 0.12) 2.5px, transparent 3px), radial-gradient(circle at 46% 76%, rgba(180, 83, 9, 0.11) 2px, transparent 2.5px); background-size: 32px 32px; }

/* === v0.6.0 / IR v1.0 PageArchetypes === */
.arch-editorial-magazine .holm-grid { max-width: 68ch; margin: 0 auto; gap: var(--sp-6); }
.arch-editorial-magazine .holm-page-title { font-family: var(--font-serif); font-size: clamp(1.8rem, 4vw, 2.5rem); letter-spacing: -0.02em; }
.arch-artifact-card .holm-grid { max-width: 640px; margin: 0 auto; }
.arch-journey-path .holm-grid { border-inline-start: 2px solid var(--grid-line); padding-inline-start: var(--sp-5); gap: var(--sp-5); }
.arch-workbench-split .holm-grid { display: grid; grid-template-columns: 260px minmax(0, 1fr); gap: var(--sp-5); align-items: start; }
@media (max-width: 760px) {
  .arch-workbench-split .holm-grid { grid-template-columns: minmax(0, 1fr); }
}

/* === v0.6.0 / IR v1.0 NodeStyle Orthogonal Modifiers === */
.ns-surf-card { background: var(--bg-card); border: var(--border); border-radius: var(--r-md); padding: var(--sp-4); }
.ns-surf-tinted { background: var(--accent-soft); border-radius: var(--r-md); padding: var(--sp-4); }
.ns-surf-translucent { background: var(--bg-elevated); backdrop-filter: blur(12px); border: var(--border); border-radius: var(--r-md); }
.ns-surf-outlined { background: transparent; border: var(--border-strong); border-radius: var(--r-md); }
.ns-surf-inverted { background: var(--text-primary); color: var(--bg-card); border-radius: var(--r-md); }
.ns-emph-subtle { opacity: 0.88; }
.ns-emph-elevated { box-shadow: 0 8px 24px rgba(0, 0, 0, 0.08); }
.ns-emph-hero { box-shadow: 0 12px 32px rgba(0, 0, 0, 0.12); border: var(--border-strong); }
.ns-shape-sharp { border-radius: 2px; }
.ns-shape-rounded { border-radius: 16px; }
.ns-shape-pill { border-radius: var(--r-pill); }
.ns-shape-chamfer { clip-path: polygon(10px 0, calc(100% - 10px) 0, 100% 10px, 100% calc(100% - 10px), calc(100% - 10px) 100%, 10px 100%, 0 calc(100% - 10px), 0 10px); }
.ns-span-2 { grid-column: span 2; }
.ns-span-full { grid-column: 1 / -1; }
.ns-rspan-2 { grid-row: span 2; }
@media (prefers-reduced-motion: no-preference) {
  .ns-mot-spring { transition: transform 240ms cubic-bezier(0.22, 1, 0.36, 1); }
  .ns-mot-float { animation: holm-float 4s ease-in-out infinite; }
  .ns-mot-pulse { animation: holm-pulse 2.6s ease-in-out infinite; }
}
@keyframes holm-float { 0%, 100% { transform: translateY(0); } 50% { transform: translateY(-4px); } }
@keyframes holm-pulse { 0%, 100% { opacity: 1; } 50% { opacity: 0.86; } }

/* === v0.6.0 / IR v1.0 Morphological Theme Tokens === */
.morph-prog-sharp .holm-progress-track, .morph-prog-sharp .holm-progress-fill { border-radius: 0; }
.morph-prog-segmented .holm-progress-fill { background-image: repeating-linear-gradient(90deg, transparent 0 10px, var(--bg-card) 10px 12px); }
.morph-prog-ticks .holm-progress-track { background-image: repeating-linear-gradient(90deg, transparent 0 7px, var(--grid-line) 7px 8px); }
.morph-prog-ink .holm-progress-fill { border-radius: 2px 999px 999px 2px; }
.morph-div-dashed .holm-record-row { border-bottom-style: dashed; }
.morph-div-double .holm-section-header { border-bottom: 3px double var(--grid-line); padding-bottom: 6px; }
.morph-div-dotted .holm-record-row { border-bottom-style: dotted; }
.morph-div-spacer .holm-record-row { border-bottom-color: transparent; }
.morph-elev-flat .holm-section, .morph-elev-flat .holm-metric-card { box-shadow: none; }
.morph-elev-hard .holm-section, .morph-elev-hard .holm-metric-card { box-shadow: 3px 3px 0 var(--text-primary); }
.morph-elev-frosted .holm-section, .morph-elev-frosted .holm-metric-card { backdrop-filter: blur(14px); }
.morph-elev-recessed .holm-metric-card { box-shadow: inset 0 1px 4px rgba(0, 0, 0, 0.12); }

/* === v0.6.0 / IR v1.0 Variants, MicroAtoms, LayoutFrame, VisualPlot, Living Primitives === */
.mc-hero .holm-metric-value { font-size: clamp(2rem, 5vw, 2.8rem); letter-spacing: -0.03em; }
.mc-ticker .holm-metric-value { font-family: var(--font-mono); font-variant-numeric: tabular-nums; }
.mc-gauge, .mc-ring, .mc-spark { display: flex; flex-direction: column; gap: 6px; }
.rr-ticket { border-left: 3px dashed var(--accent); border-radius: 4px; }
.rr-card { background: var(--bg-card); border: var(--border); border-radius: var(--r-md); padding: var(--sp-3); }
.rr-bubble { background: var(--accent-soft); border-radius: 18px 18px 18px 4px; padding: var(--sp-2) var(--sp-3); }
.rr-compact { padding: 6px 10px; font-size: 13px; }
.sec-bare { background: transparent; border: none; box-shadow: none; padding: 0; }
.sec-notebook { background-image: repeating-linear-gradient(to bottom, transparent 0 27px, var(--grid-line) 27px 28px); }
.sec-terminal { font-family: var(--font-mono); border-left: 3px solid var(--accent); }

.holm-bento-grid { display: grid; gap: var(--sp-4); grid-template-columns: repeat(2, minmax(0, 1fr)); align-items: stretch; }
.holm-bento-grid > * { min-width: 0; border-right: none; }
.holm-bento-grid > .holm-section, .holm-bento-grid > .holm-metric-card { border: 1px solid var(--grid-line); box-shadow: 0 1px 2px rgba(0, 0, 0, 0.04); }
.holm-bento-grid.bento-cols-3 { grid-template-columns: repeat(3, minmax(0, 1fr)); }
.holm-bento-grid.bento-cols-4 { grid-template-columns: repeat(4, minmax(0, 1fr)); }
@media (max-width: 640px) {
  .holm-bento-grid, .holm-bento-grid.bento-cols-3, .holm-bento-grid.bento-cols-4 { grid-template-columns: minmax(0, 1fr); }
  .ns-span-2 { grid-column: auto; }
}
.holm-tabs-bar, .holm-lens-bar { display: inline-flex; flex-wrap: wrap; gap: 4px; padding: 3px; border-radius: var(--r-sm); background: var(--bg-subtle); border: var(--border); margin-bottom: var(--sp-3); }
.holm-tab-btn, .holm-lens-btn { appearance: none; border: none; background: transparent; color: var(--text-secondary); font: inherit; font-size: 13px; font-weight: 500; padding: 5px 12px; border-radius: 6px; cursor: pointer; }
.holm-tab-btn[aria-selected="true"], .holm-lens-btn[aria-pressed="true"] { background: var(--bg-card); color: var(--text-primary); box-shadow: 0 1px 2px rgba(0, 0, 0, 0.08); }
.holm-carousel { display: flex; gap: var(--sp-3); overflow-x: auto; padding-bottom: 6px; }
.holm-carousel.is-snap { scroll-snap-type: x mandatory; }
.holm-carousel-item { flex: 0 0 min(280px, 82vw); scroll-snap-align: start; }
.holm-lens-grid { display: grid; gap: var(--sp-2); grid-template-columns: repeat(auto-fill, minmax(180px, 1fr)); }
.holm-lens-card, .holm-lens-col { background: var(--bg-subtle); border: var(--border); border-radius: var(--r-sm); padding: var(--sp-2) var(--sp-3); }
.holm-lens-col-hd { font-size: 12px; font-weight: 600; color: var(--text-secondary); margin-bottom: 6px; }

.holm-ma-row { display: flex; align-items: center; gap: 8px; }
.holm-ma-col { display: flex; flex-direction: column; gap: 4px; }
.holm-ma-spacer.sp-w-1 { flex: 1; }
.holm-ma-spacer.sp-w-2 { flex: 2; }
.holm-ma-spacer.sp-w-3 { flex: 3; }
.holm-ma-spacer.sp-w-4 { flex: 4; }
.holm-ma-dots { display: inline-flex; gap: 4px; }
.holm-ma-dot { width: 8px; height: 8px; border-radius: 999px; background: var(--bg-subtle); border: var(--border); }
.holm-ma-dot.is-lit { background: var(--tone-fg, var(--accent)); border-color: transparent; }
.holm-ma-thumb { display: inline-flex; align-items: center; justify-content: center; border-radius: var(--r-sm); background: var(--bg-subtle); overflow: hidden; }
.holm-ma-thumb.asp-square { width: 40px; height: 40px; }
.holm-ma-thumb.asp-portrait { width: 34px; height: 46px; }
.holm-ma-thumb.asp-landscape { width: 56px; height: 36px; }
.clamp-1, .clamp-2, .clamp-3 { overflow: hidden; display: -webkit-box; -webkit-box-orient: vertical; }
.clamp-1 { -webkit-line-clamp: 1; }
.clamp-2 { -webkit-line-clamp: 2; }
.clamp-3 { -webkit-line-clamp: 3; }

.holm-plot-svg { width: 100%; height: auto; display: block; }
.holm-plot-tick, .holm-plot-ref-lbl, .holm-plot-ann text { font-size: 10px; fill: var(--text-tertiary); font-variant-numeric: tabular-nums; }
.holm-cf-trigger { cursor: pointer; }
.is-cf-active { outline: 2px solid var(--text-primary); outline-offset: 2px; stroke-width: 2.5; }
.holm-jar-head, .holm-sketch-head { display: flex; align-items: center; justify-content: space-between; gap: var(--sp-2); margin-bottom: var(--sp-2); }
.holm-jar-stage, .holm-scene-stage { display: flex; justify-content: center; padding: var(--sp-2) 0; }
.holm-pebble-lbl { font-size: 8px; fill: #ffffff; font-weight: 600; }
.holm-lv-pct { font-size: 18px; font-weight: 700; fill: var(--text-primary); font-variant-numeric: tabular-nums; }
.holm-diorama-svg { width: 100%; max-width: 360px; height: auto; border-radius: var(--r-md); display: block; }
.holm-scene-cap { font-size: 12px; color: var(--text-secondary); text-align: center; margin: 6px 0 0; }
.holm-mb-board { position: relative; display: flex; flex-wrap: wrap; gap: var(--sp-3); padding: var(--sp-4); min-height: 180px; border-radius: var(--r-md); background: var(--bg-subtle); border: var(--border); overflow: hidden; }
.holm-mb-card { position: relative; margin: 0; width: 124px; background: #fff; color: #1d1d1f; padding: 8px 8px 18px; border-radius: 3px; box-shadow: 0 3px 10px rgba(0, 0, 0, 0.12); overflow: hidden; }
.holm-mb-tape { position: absolute; top: -6px; left: 50%; transform: translateX(-50%) rotate(-3deg); width: 42px; height: 14px; background: rgba(250, 204, 21, 0.45); }
.holm-mb-frame { height: 76px; display: flex; align-items: center; justify-content: center; background: #f3f4f6; border-radius: 2px; }
.holm-mb-card figcaption { margin-top: 6px; font-size: 11px; text-align: center; }
.holm-sketch-pad { min-height: 140px; border-radius: var(--r-md); border: var(--border-strong); background-color: var(--bg-card); display: flex; align-items: center; justify-content: center; padding: var(--sp-4); }
.holm-sketch-note { font-size: 12px; color: var(--text-tertiary); }
.holm-dev-hd { display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: 8px; margin-bottom: 10px; }
.holm-dev-title { display: inline-flex; flex-wrap: wrap; align-items: center; gap: 8px; font-size: 13px; }
.holm-dev-path { font-family: var(--font-mono); font-size: 11px; color: var(--text-secondary); background: var(--bg-subtle); padding: 2px 6px; border-radius: 5px; }
.holm-dev-meta { display: inline-flex; flex-wrap: wrap; align-items: center; gap: 6px; font-family: var(--font-mono); font-size: 11px; }
.holm-dev-chip { padding: 2px 7px; border-radius: 999px; background: var(--bg-subtle); color: var(--text-secondary); }
.holm-dev-chip.is-ok, .holm-diff-add { color: var(--tone-positive); background: var(--tone-positive-soft); padding: 2px 6px; border-radius: 5px; font-weight: 600; }
.holm-dev-chip.is-warn { color: var(--tone-warning); background: var(--tone-warning-soft); }
.holm-dev-chip.is-err, .holm-diff-del { color: var(--tone-danger); background: var(--tone-danger-soft); padding: 2px 6px; border-radius: 5px; font-weight: 600; }
.holm-diff-body, .holm-log-body, .holm-json-body { font-family: var(--font-mono); font-size: 12px; line-height: 1.5; border: var(--border); border-radius: var(--r-sm); overflow-x: auto; background: var(--bg-surface); }
.holm-diff-row { display: grid; grid-template-columns: 36px 36px minmax(0, 1fr); gap: 6px; padding: 1px 8px; }
.holm-diff-row.is-add { background: var(--tone-positive-soft); }
.holm-diff-row.is-del { background: var(--tone-danger-soft); }
.holm-diff-row.is-hunk, .holm-diff-row.is-file { background: var(--accent-soft); color: var(--accent); font-weight: 600; }
.holm-diff-ln { text-align: right; color: var(--text-tertiary); user-select: none; font-variant-numeric: tabular-nums; }
.holm-diff-code { white-space: pre; }
.holm-log-grp > summary { cursor: pointer; padding: 6px 10px; font-weight: 600; color: var(--text-primary); background: var(--bg-subtle); border-bottom: var(--border); }
.holm-log-row { display: flex; flex-wrap: wrap; align-items: baseline; gap: 8px; padding: 4px 10px; border-bottom: var(--border); }
.holm-log-row:last-child { border-bottom: none; }
.holm-log-ts { color: var(--text-tertiary); font-size: 11px; font-variant-numeric: tabular-nums; }
.holm-log-lvl { font-size: 10px; font-weight: 700; padding: 1px 5px; border-radius: 4px; background: var(--bg-subtle); color: var(--text-secondary); }
.holm-log-lvl.is-ok { color: var(--tone-positive); background: var(--tone-positive-soft); }
.holm-log-lvl.is-warn { color: var(--tone-warning); background: var(--tone-warning-soft); }
.holm-log-lvl.is-err { color: var(--tone-danger); background: var(--tone-danger-soft); }
.holm-log-msg { color: var(--text-primary); flex: 1; min-width: 140px; word-break: break-word; }
.holm-log-det pre { margin: 4px 0 0; padding: 6px 8px; background: var(--bg-card); border-radius: 6px; white-space: pre-wrap; }
.holm-json-body { padding: 8px 10px; }
.holm-json-kids { padding-left: 14px; border-left: var(--border); margin-left: 4px; }
.holm-json-branch > summary { cursor: pointer; padding: 2px 0; }
.holm-json-leaf { padding: 2px 0; }
.holm-json-k { color: var(--accent); font-weight: 600; }
.holm-json-v.is-str { color: var(--tone-positive); }
.holm-json-v.is-num { color: var(--tone-warning); }
.holm-json-v.is-bool { color: var(--accent); font-weight: 600; }
.holm-json-v.is-null, .holm-json-v.is-ctr { color: var(--text-tertiary); }
.holm-json-err { color: var(--tone-danger); background: var(--tone-danger-soft); padding: 8px 10px; border-radius: var(--r-sm); font-family: var(--font-mono); font-size: 12px; }
.holm-dev-foot { margin-top: 6px; font-size: 11px; color: var(--text-tertiary); }
.holm-ac-wrap, .holm-ng-wrap, .holm-it-wrap { background: var(--bg-card); border: var(--border); border-radius: var(--r-sm); padding: 12px; margin: 8px 0; }
.holm-cmd-hdr { display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: 8px; margin-bottom: 10px; }
.holm-cmd-title { font-weight: 600; font-size: 13px; color: var(--text-primary); }
.holm-cmd-badge { font-size: 11px; font-weight: 600; padding: 2px 7px; border-radius: 999px; background: var(--bg-subtle); color: var(--text-secondary); font-variant-numeric: tabular-nums; }
.holm-ac-grid { display: grid; grid-template-columns: repeat(auto-fit, minmax(180px, 1fr)); gap: 8px; }
.holm-ac-card { background: var(--bg-subtle); border: var(--border); border-radius: 8px; padding: 10px; display: flex; flex-direction: column; gap: 4px; }
.holm-ac-card-ph { height: 72px; border-radius: 6px; border: 1px dashed var(--text-tertiary); display: flex; align-items: center; justify-content: center; font-size: 11px; color: var(--text-tertiary); text-align: center; padding: 0 8px; }
.holm-ac-card-lbl { font-size: 12px; font-weight: 600; color: var(--text-primary); }
.holm-ac-card-cap { font-size: 11px; color: var(--text-secondary); }
.holm-ac-checks { display: flex; flex-wrap: wrap; gap: 6px; margin-top: 8px; }
.holm-ac-pill { font-size: 11px; font-weight: 600; padding: 2px 8px; border-radius: 999px; background: var(--bg-subtle); color: var(--text-secondary); }
.holm-ac-pill.is-pass { color: var(--tone-positive); background: var(--tone-positive-soft); }
.holm-ac-pill.is-warn { color: var(--tone-warning); background: var(--tone-warning-soft); }
.holm-ac-pill.is-fail { color: var(--tone-danger); background: var(--tone-danger-soft); }
.holm-ng-svg { width: 100%; height: auto; display: block; border-radius: 8px; background: var(--bg-subtle); }
.holm-ng-node { fill: var(--bg-card); stroke: var(--accent); stroke-width: 1.25; }
.holm-ng-node.is-warn { stroke: var(--tone-warning); }
.holm-ng-node.is-error { stroke: var(--tone-danger); }
.holm-ng-node.is-idle { stroke: var(--text-tertiary); }
.holm-ng-edge { fill: none; stroke: var(--text-tertiary); stroke-width: 1.25; }
.holm-ng-edge.is-dashed { stroke-dasharray: 4 3; }
.holm-ng-lbl { font-size: 11px; font-weight: 600; fill: var(--text-primary); }
.holm-ng-sub { font-size: 9.5px; fill: var(--text-secondary); }
.holm-ng-list { list-style: none; padding: 0; margin: 8px 0 0; display: grid; grid-template-columns: repeat(auto-fit, minmax(180px, 1fr)); gap: 6px; }
.holm-ng-li { font-size: 11px; padding: 6px 8px; border-radius: 6px; background: var(--bg-subtle); color: var(--text-secondary); }
.holm-it-row { display: grid; grid-template-columns: minmax(110px, 170px) 1fr auto; align-items: center; gap: 8px; padding: 5px 0; border-bottom: var(--border); font-size: 12px; }
.holm-it-row:last-child { border-bottom: none; }
.holm-it-lbl { color: var(--text-primary); font-weight: 500; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.holm-it-track { display: block; width: 100%; height: 14px; border-radius: 4px; background: var(--bg-subtle); overflow: hidden; }
.holm-it-bar { fill: var(--accent); }
.holm-it-bar.is-warn { fill: var(--tone-warning); }
.holm-it-bar.is-error { fill: var(--tone-danger); }
.holm-it-bar.is-running { fill: var(--tone-positive); }
.holm-it-lbl.d1 { padding-left: 12px; } .holm-it-lbl.d2 { padding-left: 24px; } .holm-it-lbl.d3 { padding-left: 36px; } .holm-it-lbl.d4 { padding-left: 48px; }
.holm-it-dur { font-family: var(--font-mono); font-size: 11px; color: var(--text-secondary); font-variant-numeric: tabular-nums; white-space: nowrap; }
.holm-it-det { grid-column: 1 / -1; font-size: 11px; color: var(--text-secondary); padding: 4px 0 2px; }
"#;

/// Compact (<= 6 KiB), zero-network progressive-enhancement inline JS.
/// Strictly forbids `eval`, `new Function`, `document.write`, `innerHTML`, `outerHTML`, `fetch`, and `localStorage`.
pub const STATIC_INLINE_JS: &str = r#"(function(){var d=document,r=d.documentElement,T=d.getElementById('holm-toast'),tm=0;function Q(s,p){return (p||d).querySelectorAll(s);}function q(s,p){return (p||d).querySelector(s);}function A(e,k){return e.getAttribute(k);}function S(e,k,v){e.setAttribute(k,v);}function E(l,f){for(var i=0;i<l.length;i++)f(l[i],i);}function st(m){if(!T||!m)return;T.textContent=m;T.hidden=false;clearTimeout(tm);tm=setTimeout(function(){T.hidden=true;},2400);}var tb=d.getElementById('holm-theme-toggle');if(tb)tb.addEventListener('click',function(){var c=A(r,'data-theme');if(c==='dark')S(r,'data-theme','light');else if(c==='light')r.removeAttribute('data-theme');else S(r,'data-theme',window.matchMedia&&window.matchMedia('(prefers-color-scheme: dark)').matches?'light':'dark');});var pb=d.getElementById('holm-print-btn');if(pb)pb.addEventListener('click',function(){window.print();});var si=Q('[data-holm-search]'),ag={};function af(){var qv='',sv=[];E(si,function(x){var v=(x.value||'').trim().toLowerCase();if(!qv&&v)qv=v;});E(Object.keys(ag),function(k){if(ag[k])sv.push(ag[k].toLowerCase());});E(Q('.holm-record-row'),function(row){var h=(A(row,'data-search-text')||'').toLowerCase(),ok=!qv||h.indexOf(qv)>-1;if(ok)E(sv,function(v){if(h.indexOf(v)<0)ok=false;});row.hidden=!ok;});}E(si,function(x){x.addEventListener('input',af);});function bg(ga,va,la,cl){E(Q('['+ga+']['+va+']'),function(b){b.addEventListener('click',function(){var g=A(b,ga),val=A(b,va)||'';E(Q('['+ga+']'),function(p){if(A(p,ga)===g){var o=p===b;S(p,'aria-pressed',o?'true':'false');if(cl)p.classList.toggle(cl,o);}});if(!val||val.toLowerCase()==='all')delete ag[g];else ag[g]=A(b,la)||val;af();});});}bg('data-seg-group','data-seg-value','data-seg-label',0);bg('data-filter-chip-group','data-filter-chip-value','data-filter-chip-label','active');E(Q('[data-readonly-hint]'),function(h){h.addEventListener('click',function(){if(!h.disabled)st(A(h,'data-readonly-hint'));});});E(Q('[data-hm-id]'),function(el){var dt=q('[data-hm-detail]',el),rb=Q('[data-hm-set-range]',el),cs=Q('[data-hm-date]',el);E(rb,function(b){b.addEventListener('click',function(){var rg=+A(b,'data-hm-set-range')||90;S(el,'data-hm-range',rg);E(rb,function(p){S(p,'aria-pressed',p===b?'true':'false');});E(cs,function(c){if((+A(c,'data-hm-age')||0)>rg)S(c,'data-hm-hidden','1');else c.removeAttribute('data-hm-hidden');});});});E(cs,function(b){b.addEventListener('click',function(){E(cs,function(p){p.classList.toggle('selected',p===b);});if(dt)dt.textContent=A(b,'data-hm-info')||'';});});});E(Q('[data-timer-id]'),function(el){var md=A(el,'data-timer-mode'),tot=+A(el,'data-timer-default')||1500,es=0,iv=0,ro=q('[data-timer-readout]',el),arc=q('[data-timer-arc]',el),tg=q('[data-timer-toggle]',el),rs=q('[data-timer-reset]',el),fn=q('[data-timer-finish]',el),ps=Q('[data-timer-preset]',el),sL=A(el,'data-timer-start')||'Start',pL=A(el,'data-timer-pause')||'Pause',dm=A(el,'data-timer-done-msg')||'Done';function P(x){return (x<10?'0':'')+x;}function dr(){var c=md==='countdown'?Math.max(0,tot-es):es;if(ro)ro.textContent=P(c/60|0)+':'+P(c%60);if(arc)S(arc,'stroke-dashoffset',(339.29*(tot>0?Math.min(1,es/tot):0)).toFixed(2));}function sp(){if(iv){clearInterval(iv);iv=0;}if(tg)tg.textContent=sL;}function dn(){sp();es=tot;dr();st(dm);}if(tg)tg.addEventListener('click',function(){if(iv){sp();return;}tg.textContent=pL;iv=setInterval(function(){es+=1;if(md==='countdown'&&es>=tot)dn();else dr();},1000);});if(rs)rs.addEventListener('click',function(){sp();es=0;dr();});if(fn)fn.addEventListener('click',dn);E(ps,function(b){b.addEventListener('click',function(){sp();tot=+A(b,'data-timer-preset')||tot;es=0;E(ps,function(p){p.classList.toggle('active',p===b);});dr();});});dr();});E(Q('.holm-compare-range'),function(r){var s=r.closest('.holm-compare-stage');if(s)r.addEventListener('input',function(){s.style.setProperty('--split',r.value+'%');});});E(Q('.holm-pin-dot'),function(b){b.addEventListener('click',function(){var p=b.closest('.holm-pin');if(p)p.classList.toggle('is-open');});});E(Q('[data-dial-id]'),function(el){var rg=q('[data-dial-range]',el),ro=q('[data-dial-readout]',el),mn=+A(el,'data-dial-min')||0,mx=+A(el,'data-dial-max')||10,sp=+A(el,'data-dial-step')||1,dc=+A(el,'data-dial-dec')||0;function fd(v){var n=Math.min(mx,Math.max(mn,mn+Math.round((v-mn)/sp)*sp));var r=Number(n.toFixed(dc));return r===0?(0).toFixed(dc):r.toFixed(dc);}if(rg&&ro){rg.addEventListener('input',function(){var f=fd(+rg.value);ro.textContent=f;S(rg,'aria-valuenow',f);S(rg,'aria-valuetext',f+(A(el,'data-dial-unit')||''));});}});var cf={},P='data-holm-';function sv(g,k,p,i,a,el){var id=A(el,i);E(Q('['+P+g+']'),function(x){if(A(x,P+g)===k)S(x,a,x===el?'true':'false');});E(Q('['+P+p+']'),function(n){if(A(n,P+p)===k)n.hidden=A(n,i)!==id;});}d.addEventListener('click',function(e){var t=e.target,b=t&&t.closest?t.closest('['+P+'tab-grp],['+P+'lens-grp],['+P+'cf-src],['+P+'cf-clear]'):null;if(!b)return;var g=A(b,P+'tab-grp');if(g)return sv('tab-grp',g,'tab-panel',P+'tab-idx','aria-selected',b);g=A(b,P+'lens-grp');if(g)return sv('lens-grp',g,'lens-panel',P+'lens-idx','aria-pressed',b);var c=A(b,P+'cf-clear'),h=c||A(b,P+'cf-src');if(!h)return;var v=c?null:A(b,P+'cf-val')||'';if(c||cf[h]===v)delete cf[h];else cf[h]=v;var a=cf[h];E(Q('['+P+'cf-src]'),function(x){if(A(x,P+'cf-src')===h)x.classList.toggle('is-cf-active',a!=null&&A(x,P+'cf-val')===a);});E(Q('['+P+'cf-tgt]'),function(n){if(A(n,P+'cf-tgt')===h)n.hidden=a!=null&&A(n,P+'cf-val')!==a;});});})();"#;

/// Pinned Base64 SHA-256 hash of `STATIC_INLINE_JS` bytes for strict CSP `script-src 'sha256-...'`.
/// Verified by unit tests so any JS modification without updating this pin fails immediately.
pub const STATIC_INLINE_JS_SHA256: &str = "C8vOLdVpmxZ+DzDV6FBtnjsLpAjp4PSWNMknnVUWZpo=";
