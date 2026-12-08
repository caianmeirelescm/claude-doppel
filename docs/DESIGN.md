# Design

The macOS interface follows Apple's current Human Interface Guidelines (macOS 27, Liquid Glass). This page lists
the principles, the rules taken from each HIG page, the tokens, and how the styling is split per platform.

![The instances screen](images/instances.png)

## Principles

1. **Glass is the functional layer, content is not glass.** Liquid Glass is used for the sidebar, the toolbar
   controls, sheets and dialogs, menus and toasts. Instance cards, settings sections and form fields are content:
   they use plain, opaque standard surfaces with no highlight.
2. **Regular glass only.** The regular variant (blur plus luminosity adjustment) everywhere. The clear variant is
   for rich media backgrounds, which this app does not have.
3. **Sparingly.** Only a handful of elements carry `backdrop-filter` (sidebar fallback, two toolbar controls, the
   toolbar edge, a sheet or menu, toasts). Cards never blur.
4. **Real material first.** In the Tauri window on macOS the OS draws the sidebar material (`NSVisualEffectView`,
   `Sidebar`, through the `window-vibrancy` crate) behind a transparent window. In a browser, in mock mode, and
   wherever the material is not available, the page paints its own glass over a quiet neutral gradient (no
   wallpaper).
5. **Readable by default.** Labels are solid colours checked against WCAG AA (4.5:1) on the surface they sit on.
   Reduce Transparency, Increase Contrast and Reduce Motion are honoured.

## HIG rules applied

| HIG page | Rule | Where |
| --- | --- | --- |
| Materials | Don't use Liquid Glass in the content layer; use standard materials there | `.card-surface`, `.panel`, `.content` are opaque |
| Materials | Use Liquid Glass sparingly; limit it to the most important functional elements | glass classes: `.sidebar` (fallback), `.tool`, `.sheet`, `.popover` |
| Materials | Regular variant by default, clear only over rich backgrounds | one blur recipe, `--glass-blur` |
| Materials | Reduced transparency and increased contrast change the material | `@media (prefers-reduced-transparency)`, `(prefers-contrast: more)` |
| Sidebars | Sidebar on the leading side with familiar symbols; icons use the accent colour | `.side-item .glyph` uses `--accent-icon` |
| Sidebars | At most two levels; no critical information at the bottom | three flat items, nothing below them |
| Toolbars | Title is the section name, not the app name; reduce custom backgrounds and tints | `h1` is "Instances" / "Settings" / "About"; one tint only |
| Toolbars | One prominent action, on the trailing side; few groups; separate text actions from symbol-only ones | "New instance" split button; max three groups (title, "Update all outdated", "New instance") |
| Toolbars | Borderless symbols | card actions and the sheet close button are borderless |
| Sheets | Centered, a reasonable size, never the whole window; Cancel next to the primary action | `Modal.svelte`: centered, `max-width` 480 px, 28 px margin to the window, Cancel left of the primary button |
| Layout | Don't put critical information or actions at the bottom of the window | the Claude version moved from the sidebar bottom to the toolbar subtitle; toasts appear at the top right |
| Layout | Respect safe areas and the title bar | the sidebar leaves 52 px for the traffic lights; the toolbar and sidebar top are drag regions |
| Color / Accessibility | Sufficient contrast in light and dark; do not rely on colour alone | `scripts/contrast.mjs`; status chips pair a dot with a text label |

macOS 27 refinements (from secondary sources, not the HIG text): glass is a little more opaque and diffuses busy
content better; a darker edge plus a brighter specular highlight give depth; the active window casts a stronger
shadow; corners are less round than in macOS 26 and nested shapes are concentric; the sidebar is not floating but
runs edge to edge, full height. The user can pick clear or tinted glass in System Settings. A web view cannot read
that slider, so the app keeps the regular variant and follows the accessibility media queries.

## Tokens

Defined in `app/src/styles/theme-macos.css`. Light / dark values.

**Surfaces (content layer)**

| Token | Light | Dark |
| --- | --- | --- |
| `--content-bg` | `#f6f4f1` | `#1e1d1c` |
| `--surface` (cards, fields) | `#ffffff` | `#2a2927` |
| `--surface-2` | `#faf9f7` | `#242321` |
| `--text` | `#1d1d1f` | `#f5f5f7` |
| `--text-2` | `#52525a` | `#c2c2c8` |
| `--text-3` | `#6a6a70` | `#9d9da4` |
| `--accent` (terracotta) | `#bd4d26` | `#dc6a42` |
| `--accent-icon` (sidebar symbols) | `#c9572f` | `#ee7b52` |

**Liquid Glass (functional layer)**

| Token | Light | Dark |
| --- | --- | --- |
| `--glass-bg` (toolbar controls) | white 66% | `#3c3a38` 60% |
| `--glass-bg-sheet` (sheets, menus, toasts) | `#faf9f7` 82% | `#2c2a28` 84% |
| `--glass-bg-sidebar` (fallback only) | `#f0ede8` 66% | `#2c2a28` 62% |
| `--glass-blur` | `blur(24px) saturate(1.7)` | same |
| `--glass-blur-sheet` | `blur(36px) saturate(1.7)` | same |
| Edge (darker) / specular (brighter) | `rgba(0,0,0,.14)` / `rgba(255,255,255,.9)` | `rgba(0,0,0,.5)` / `rgba(255,255,255,.22)` |
| `--scrim` (behind sheets, no blur) | `rgba(20,14,8,.2)` | `rgba(0,0,0,.42)` |

The rim is one `box-shadow`: `inset 0 0 0 .5px edge, inset 0 1px 0 specular`.

**Shape.** Less round than macOS 26. Where shapes nest, the outer radius is the inner radius plus the inset.

| Token | Value | Used for |
| --- | --- | --- |
| `--radius-sm` | 7 px | buttons, fields |
| `--radius` | 14 px | cards, settings sections |
| `--radius-popover` | 12 px | menus, toasts (items 6 px in a 6 px inset) |
| `--radius-sheet` | 18 px | sheets and dialogs |
| `--radius-pill` | 999 px | toolbar controls, chips, counters |

**Elevation.** `--shadow-1` for cards (a hairline plus a soft 1 px shadow); `--shadow-2` for menus and toasts
(`0 8px 24px` at 18%); `--shadow-modal` for sheets (`0 28px 70px` at 30%). In an unfocused window
(`:root.window-inactive`, toggled from the Tauri focus events in `lib/chrome.ts`) the floating shadows are about
half as strong and the sidebar symbols turn neutral, like a system window.

**Window.** Sidebar 232 px (204 px below 860 px width); toolbar 52 px; traffic lights live in the sidebar's top
strip. The toolbar scrolls with the content and fades the content out under it (scroll edge effect).

## Accessibility

- `prefers-reduced-transparency: reduce`: every glass token becomes an opaque surface, blur is removed, the
  toolbar edge is solid, the scrim is darker.
- `prefers-contrast: more`: stronger borders and separators, `--text-2` and `--text-3` nearly as dark as the body
  text, opaque glass, thicker focus ring.
- `prefers-reduced-motion: reduce`: animations and transitions are cut to nothing.
- Focus is always visible (3 px accent ring). Icon-only buttons have an `aria-label` and a tooltip. The grid's
  "New instance" tile is a pointer shortcut for the toolbar button and is hidden from assistive technology so the
  action is not announced twice.
- The official Claude app's card (`OfficialCard.svelte`) is the same opaque card as an instance, first in the grid.
  It is told apart by an **outlined** "Official app" tag (`--text-2` text and a `--text-3` rim on `--surface`), so it
  never reads as a status, which are filled chips; its only action is a plain **Open** button, or **Quit** while it
  runs, as on an instance card. In Windows contrast
  themes (`forced-colors`) the outline stays, and the filled "Running" chip gets a `CanvasText` border.
- Measured contrast (`PUPPETEER_DIR=... node scripts/contrast.mjs`, rendered pixels in the browser fallback):
  sidebar labels 11.2:1 selected and 13.7:1 unselected in light, 9.7:1 and 13.3:1 in dark; toolbar "Update all
  outdated" 16.3:1 light and 12.3:1 dark; the prominent "New instance" 5.0:1 light and 4.8:1 dark. Over the real
  OS material the system controls the backdrop, so those numbers are the fallback's.

## One theme per platform

Components never hard-code a colour, radius, shadow or blur. They use semantic tokens (`--surface`, `--text-2`,
`--radius`, ...) and semantic classes (`.sidebar`, `.tool`, `.tool-prominent`, `.sheet`, `.popover`, `.panel`,
`.card-surface`, `.btn`), and `app/src/app.css` only holds structure: layout, sizes, states.

- `app/src/styles/theme-macos.css`: Liquid Glass, as above.
- `app/src/styles/theme-windows.css`: Fluent / WinUI 3 (4 px / 8 px radii, Segoe UI Variable, native title bar, the
  colours of WinUI). It defines the same tokens and classes. `main.ts` loads the file of the platform and sets
  `data-platform`; in a browser, `?platform=windows` picks it.

On the Rust side, `app/src-tauri/src/window.rs` applies the macOS material and answers the `window_vibrancy`
command; on other targets it compiles to "not available" and the page stays opaque. The frontend adds the
`native-vibrancy` class (transparent sidebar) only when the backend says the material is there.

## Reproducing the screenshots

```sh
pnpm -C app build
PUPPETEER_DIR=/tmp/shots node scripts/screenshots.mjs            # docs/images
PUPPETEER_DIR=/tmp/shots node scripts/screenshots.mjs --review   # light, dark, sheets, reduced transparency, ...
```
