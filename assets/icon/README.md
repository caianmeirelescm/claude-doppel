# Doppel for Claude icon

An original design for the Doppel app itself. It does not use the Claude starburst, the Claude name or any
Anthropic branding.

## Concept

The name comes from "doppelganger": identical copies that each keep their own identity. The icon shows two
overlapping rounded windows on a macOS-style squircle. The pale window behind is the original, and the cream
window in front, with a title bar and three dots, is its double. The warm terracotta palette is a nod to the
warmth Claude users know, but the shapes (rounded rectangles) have nothing in common with a radial starburst.

## Files

| File              | Purpose                                                                       |
| ----------------- | ----------------------------------------------------------------------------- |
| `doppel.svg`      | Source of truth. 1024x1024 viewBox, macOS icon grid (824x824 body, centered). |
| `doppel-mono.svg` | Black-on-transparent template variant, for the tray / menu bar icon later on. |
| `doppel-1024.png` | Render of `doppel.svg`, the input for `tauri icon`.                           |

The SVGs are hand-written, with no external fonts or images, so they render the same everywhere.

## Palette

| Role          | Colors                          |
| ------------- | ------------------------------- |
| Squircle body | `#E8895F` to `#B8472B`          |
| Back window   | `#F6C9AD` to `#EDA880`          |
| Front window  | `#FFFBF5` to `#F8E8D8`          |
| Title bar     | `#EFC9AE`                       |
| Dots          | `#C9552F`, `#E8895F`, `#F2B591` |
| Content lines | `#E6B999`                       |

## Regenerate

Render the SVG to a 1024 px PNG with any SVG renderer. For example, with `@resvg/resvg-js` (not a project
dependency, install it in a scratch directory):

```sh
node render.mjs assets/icon/doppel.svg assets/icon/doppel-1024.png 1024
```

where `render.mjs` is:

```js
import { Resvg } from '@resvg/resvg-js';
import { readFileSync, writeFileSync } from 'node:fs';
const [, , src, out, size] = process.argv;
const png = new Resvg(readFileSync(src), { fitTo: { mode: 'width', value: Number(size) } })
  .render()
  .asPng();
writeFileSync(out, png);
```

Then regenerate the Tauri icon set:

```sh
pnpm -C app tauri icon ../assets/icon/doppel-1024.png
```

The command also writes `app/src-tauri/icons/android/` and `app/src-tauri/icons/ios/`. The desktop app does
not use them, so do not commit those two folders.
