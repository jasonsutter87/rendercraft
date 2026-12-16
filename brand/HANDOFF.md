# RenderCraft: brand handoff

You're building with the RenderCraft identity. This folder is the complete brand: tokens, logos,
icons, imagery, layout references and rules. **Read this file first, then open `guidelines.html`
in a browser** to see everything in use.

- **What RenderCraft is:** a free desktop app that turns plain SketchCraft and SketchUp models into realistic pictures, for people who design rooms and houses
- **Personality:** Clear, warm, handy. Never techy, glossy or grand.
- **The system in one line:** Pale walls and dark slate; blue for buttons; yellow only for light; one slant everywhere; an engraved raccoon with a lantern, the beaver's friend

## 1. Files

```
brand/
  HANDOFF.md              this file
  guidelines.html         brand book, open it in a browser
  tokens/
    tokens.json           SOURCE OF TRUTH (W3C design tokens). Edit this, then regenerate.
    tokens.css            CSS custom properties, light + dark       (generated)
    tailwind.preset.js    Tailwind theme that maps to the CSS vars  (generated)
    tokens.flat.json      flat name → value, for other platforms     (generated)
  logo/                   SVG masters + png/, favicon.ico, site.webmanifest.json
  icons/                  UI icons (currentColor SVGs), sprite.svg, README.md
  imagery/                SVG illustrations/patterns, art-direction.md
  type/type.md            fonts, roles, scale
  color/contrast.md       approved text/background pairs with ratios (generated)
  layouts/<name>/index.html  reference pages built only from tokens
```

To change a token, edit `tokens/tokens.json` and run
`node ~/.claude/skills/design/scripts/brand-export.mjs brand`. Never hand-edit generated files.

The logo, icon and picture files come from `build.py` (the raccoon from `raccoon.py`): change those, not the SVGs. After a change run
`python3 brand/build.py`, then `brand-export`, then `python3 packaging/icon.py` for the app's own icon files.
Two PNGs are drawn by hand from the SVGs in any browser: `logo/png/icon-small-1024.png` (from `app-icon-small.svg`) and the app's `assets/raccoon.png`
(from `imagery/raccoon.svg`, 512 px, clear background).

## 2. Install

### Plain CSS / HTML

1. Copy `tokens/tokens.css` into the project and load it before any other stylesheet.
2. Load the fonts:
   ```html
   <link rel="preconnect" href="https://fonts.googleapis.com"><link rel="preconnect" href="https://fonts.gstatic.com" crossorigin>
   <link rel="stylesheet" href="https://fonts.googleapis.com/css2?family=Hanken+Grotesk:wght@400;500;600;700&display=swap">
   ```
3. Use only the variables: `color: var(--color-text); background: var(--color-bg);`. No raw hex
   values anywhere in the app.

### Tailwind / React

1. Import `tokens.css` once at the app root (it carries the variables and dark mode).
2. Add the preset:
   ```js
   // tailwind.config.js
   module.exports = { presets: [require('./brand/tokens/tailwind.preset.js')], content: [/* … */] };
   ```
3. Use the token classes: `bg-bg text-text`, `bg-brand text-on-brand`, `font-display`,
   `rounded-card`. Avoid Tailwind's default palette (`blue-500` and the like): it's off-brand.
4. Icons in React: inline the SVG from `icons/` as a component; they use `currentColor`, so set the colour with a text class.

### Dark mode

The app follows the computer (`prefers-color-scheme`). The website and emails are light only: put `data-theme="light"` on `<html>`.

## 3. Logo

| File | Use it for |
| --- | --- |
| `logo/logo.svg` | Default: site header, footer, documents |
| `logo/logo-stacked.svg` | Square-ish spaces |
| `logo/mark.svg` | Where the name is already present, avatars |
| `logo/logo-mono.svg` / `logo-reversed.svg` | One-color contexts / on dark or brand-color backgrounds |
| `logo/favicon.ico`, `logo/png/*` | Favicons and app icons (snippet below) |

- **Minimum size:** logo 110 px wide. The engraved raccoon 32 px; under that use the small cut (`favicon.svg`)
- **Clear space:** a quarter of the tile on every side
- **Never:** stretch it, recolor it outside the provided versions, add effects, or put it on a busy
  photo without a solid plate.
- **One mark:** the raccoon on his blue tile, beside the name, on the app and in the tab: as the beaver is for SketchCraft. No version number next to the name.

```html
<link rel="icon" href="/favicon.ico" sizes="any">
<link rel="icon" href="/logo/favicon.svg" type="image/svg+xml">
<link rel="apple-touch-icon" href="/logo/png/apple-touch-icon-180.png">
<link rel="manifest" href="/site.webmanifest">
<meta name="theme-color" content="#EDF0F3">
```

## 4. Color

| Token | Hex | Role | Rules |
| --- | --- | --- | --- |
| `--color-bg` | #EDF0F3 | Page, like a pale wall | Most of every page |
| `--color-surface` | #FFFFFF | Cards, alternate sections | |
| `--color-text` | #18222E | Text, the logo | |
| `--color-night` | #18222E | Dark bands, around a picture | |
| `--color-muted` | #516070 | Second-level text | |
| `--color-brand` | #2B55A0 | Buttons, selection, focus | The sofa's blue. Nothing decorative |
| `--color-sun` | #FFC94D | Light: the sun, the lantern, progress, the download band | Never a button, never text |
| `--color-border` / `--color-control` | #D3DAE1 / #7B8998 | Dividing lines / edges of controls | |

- **Proportion:** 70% wall and white, 20% slate, 5% blue, 5% sun
- **Text pairs:** use only the pairs in `color/contrast.md`. Anything else may fail accessibility.
- **Status colors:** `success` saved, `warning` something was guessed or missing, `danger` it failed, `info` same as brand. Always with an icon or words

## 5. Type

| Role | Token | Font | Size / line height | Weight | Tracking | Case |
| --- | --- | --- | --- | --- | --- | --- |
| Display | `--font-display` | Hanken Grotesk | 44 to 104 px / .94 | 700 | -0.055em | Sentence |
| Heading | `--font-display` | Hanken Grotesk | 34 to 64 px / 1 | 700 | -0.045em | Sentence |
| Body | `--font-body` | Hanken Grotesk | 18 px / 1.55 | 400 | 0 | Sentence |
| Small / UI | `--font-body` | Hanken Grotesk | 15 px, app 14 px / 1.4 | 400, 600 | 0 | Sentence |

See `type/type.md`. No mono. Numbers as digits.

## 6. Layout and components

- **Grid:** 1200 px wide with 20 px at the sides; two columns that stack at 820 px; hero changes at 1000 and 560 px
- **Spacing rhythm:** `--space-9` above and below sections, `--space-5` inside cards, `--space-2`/`3` between controls
- **Shape:** 4 px controls, 8 px cards, 12 px windows. Flat: separate with background colour, then a line. Shadow only on things that float
- **Buttons:** primary `brand` with `on-brand`, hover `brand-hover`; secondary `surface` with a 1 px `control` edge, hover edge `text`; disabled 45% opacity. One primary per screen
- **Inputs, cards, nav, footer:** inputs like secondary buttons; cards `surface` without a border; nav is plain text links; footer `bg` with `muted`
- **Focus:** 3 px `brand` outline, 3 px away (2 and 2 in the app)
- **Motion:** `--motion-fast` for hover, `--motion-normal` for panels. The before/after slider moves only when dragged. Nothing fades in on scroll

The `layouts/` pages are the reference implementation. When unsure, copy their structure and
classes. Build new pages by composing the same pieces, not by inventing new styles.

## 7. Icons

24 grid, 2 px line, square ends, sharp corners, `currentColor`. Our own: `window-light`, `lantern`, `before-after`, `inside`. How to add one: `icons/README.md`.

## 8. Imagery

Rooms are always real RenderCraft pictures. The raccoon stands on the top edge of something, once per screen; he never talks. The slant (45° in the tile and beams, steeper in the before/after) is the one shape we repeat. Full rules in `imagery/art-direction.md`.

## 9. Voice

- **Sounds like:** "It finds the window and lets the sun in." "About 25 s left." "The beaver builds it. The raccoon lights it."
- **Never sounds like:** "Photorealistic GPU path tracing, reimagined."
- **Rules:** sentence case; buttons say what happens ("Save picture"); say what you see, not how it works; errors say what to do next

## 10. Acceptance checklist

Before calling a page done, check every item:

- [ ] No raw hex, px font sizes or font names outside the token files
- [ ] Only approved text/background pairs from `color/contrast.md`
- [ ] Logo is an approved file, at or above minimum size, with clear space
- [ ] Favicons and theme-color are installed
- [ ] Works at 375, 768 and 1280 px, with no horizontal scroll
- [ ] Keyboard focus is visible on every interactive element
- [ ] `prefers-reduced-motion` respected
- [ ] Dark mode works in the app; website is light only
- [ ] Copy follows the voice rules
- [ ] Side by side with the matching `layouts/` page, it reads as the same brand
