# Mizan design system

This is the visual and interaction system for the Mizan desktop app (Rust + Slint 1.19). It turns the design concepts in `concepts/` into one set of tokens and component rules. `crates/shell-slint/ui/theme.slint` implements them.

- **Spec sections served.** §5.2 (ADR-001 shell), §13.3 (review UI), §20.2 (RTL and Arabic), §20.3 (app accessibility), §10.6 (Saudi grade scale), §11.3 (CLO attainment display), §12.1–12.2 (item analysis flags) and Appendix A (severity, exception codes).
- **Plan of record.** A11 in `docs/IMPLEMENTATION.md` (screens render headlessly; review flow driven through accessible labels).

| Artifact | Path |
|---|---|
| Tokens and components (Slint) | `crates/shell-slint/ui/theme.slint` |
| Fonts (OFL 1.1), app icon, icon set, girih tiles | `crates/shell-slint/ui/assets/` |
| Design concepts (HTML + 1440×900 PNG) | `docs/design/concepts/` |
| Slint proof gallery and headless renders | `docs/design/slint/` (`gallery.slint`, `harness/`, `renders/`) |
| Accessibility check of the components (Slint testing backend) | `docs/design/slint/a11y-check/` |

---

## 1. How the concepts were produced

| Screen | Source | Files |
|---|---|---|
| Review queue | AIDesigner `generate_design` (classic, desktop) | `concepts/review-queue.{html,png}` |
| Exams dashboard | AIDesigner `generate_design` (classic, desktop) | `concepts/exams-dashboard.{html,png}` |
| Results and outcomes | Hand-authored after the AIDesigner credits ran out, already on the final tokens | `concepts/results-outcomes.{html,png}`, `results-outcomes-dark.png` |
| Scan and recognise (live batch) | Hand-authored, same reason | `concepts/scan-live.{html,png}` |
| App icon | Four concepts generated with Figma AI, then the chosen direction hand-built as vectors; `examples/brand_icons.rs` renders it with resvg | `assets/icon.svg` (48 px and up), `assets/brand/icon-<n>.svg` (16–40 px), `assets/brand/icon-mac-<n>.svg` (macOS, 16 and 32 px), `assets/brand/glyph.svg` (rail logo), `omr-winres/assets/mizan.ico`, `packaging/macos/Mizan.icns` (16 and 32 px at 1x as ARGB, the rest PNG) |

The account had 5 AIDesigner credits. They went as follows:
- one credit was lost to a client-side 60 s timeout before an editor session existed, so its result could not be retrieved;
- the review and dashboard concepts were retrieved from the linked editor session;
- the results generation was refused for lack of credits after the balance had reached 0.

The PNG screenshots were taken with Playwright and Chromium at 1440×900. Tailwind's Play CDN is blocked by the proxy, so it was served from a vendored copy (`tailwindcss-cdn@3.4.10`) for the screenshot only. The HTML files are unchanged generator output.

**What we kept from the concepts.**
- The deep-teal nav rail with a faint girih tile.
- Warm sand canvas with near-white cards.
- The three-pane review layout: list 300, canvas flexible, decision 340.
- Keycap hints on every action.
- Severity shapes (diamond and triangle).
- Selected-row teal bar.
- Stacked severity mini-bars and status pills in the exams table.
- The side drawer for exam detail.

**What we fixed while synthesising.**
- The review concept's suggestion card lost its answer letter, and its option group was mislabelled "Resolve identity". The specification shows the letter at display size, and the group is "What is marked?".
- Its fill chart rendered broken bars. The spec (§3.3) is a vertical bar per bubble with a threshold line and a hysteresis band.
- The ambiguous amber `#B26B00` and the gold accent were too close to each other, and too light on scan grey. The mark colours were re-derived and validated (§4).
- In the dashboard, Arabic course names were forced `text-align:left` inside LTR runs, so the Arabic-Indic digit `١` landed on the wrong side. Arabic strings are now isolated runs set in `font-arabic` (§5.3).
- The dashboard's 10 px table text and 9 px keycaps are now at least 11 px.
- The concepts used `#B26B00` warning text at 4.13:1. Warning text is now `#955800` (5.62:1 on surface, 4.65:1 on a selected row's `primary-soft`); dark `ink-3` is `#95A29E` (4.69:1 on `primary-soft`).
- Cards use one radius (8 px) everywhere; the concepts mixed 4 to 12 px.

---

## 2. Principles

1. **Paper first.** The scan is the evidence. Overlay colours do not change with the theme, and chrome never sits on top of a bubble. Overlays use shape as well as colour.
2. **Calm authority.** Deep teal, warm sand, ink and a sparing gold give an academic, trustworthy tone with no generic SaaS blue. Gold marks *where you are* (active nav, focus, engine suggestion); it is never decoration.
3. **Density with air.** The base is 13 px body text on a 4 px grid, with 36–44 px rows. Numbers, codes and IDs are monospaced, so columns align.
4. **Keyboard is the primary input.** Every action shows its key as a keycap, and focus is always visible as a gold ring 2 px outside the control.
5. **Never colour alone** (WCAG 1.4.1):
   - severities: circle, triangle, diamond, octagon;
   - statuses: icon and word;
   - mark states: solid, dashed, hatched, dotted;
   - charts: direct labels; the grade distribution has a table view, and the score histogram gives its counts in its description.
6. **Ornament is an accent.** The girih (8-point star) pattern appears only in the nav rail (≤ 7 % opacity), page-header dividers and the app mark. It never sits behind data.

---

## 3. Colour tokens

All tokens live in the `Theme` global. `Theme.dark` selects the column. "Contrast" is the WCAG 2.x ratio against the named background, computed by script (§11). Text needs at least 4.5:1, while non-text UI and graphics need at least 3:1.

### 3.1 Surfaces, lines, text

| Token | Light | Dark | Role |
|---|---|---|---|
| `canvas` | `#F5F0E6` | `#0F1716` | App background (warm sand / deep ink-teal) |
| `surface` | `#FFFDF8` | `#16211F` | Cards, panes, top bar |
| `surface-raised` | `#FFFFFF` | `#1D2A28` | Inputs, keycaps, option chips, popovers |
| `surface-sunken` | `#F0EADF` | `#121B1A` | Table headers, group headers, status bar, wells |
| `surface-hover` / `surface-pressed` | `#F3EDE2` / `#E9E1D2` | `#22312E` / `#2A3B38` | Interaction states |
| `scan-backdrop` | `#E8E2D5` | `#0B1211` | Behind the scanned crop |
| `scrim` | `#1C243066` | `#000000A6` | Modal backdrop |
| `border` | `#E3DACB` | `#2A3936` | Decorative hairlines (not a control boundary) |
| `border-strong` | `#8C8270` | `#6B7C78` | Control boundaries: inputs, secondary buttons, chips (≥ 3:1) |
| `track` | `#E8E1D3` | `#2A3936` | Progress and meter tracks |
| `ink` | `#1C2430` | `#ECE6DA` | Primary text |
| `ink-2` | `#55606E` | `#B7BFBB` | Secondary text, labels |
| `ink-3` | `#5D6672` | `#95A29E` | Placeholders and captions (≥ 4.5:1, on selected rows too) |
| `ink-disabled` | `#A39B8B` | `#5E6B68` | Disabled only (exempt from 1.4.3) |
| `ink-inverse` | `#FFFDF8` | `#0F1716` | Text on `ink` fills (selected filter chip) |

### 3.2 Brand, navigation, status

| Token | Light | Dark | Role |
|---|---|---|---|
| `primary` | `#0E5E57` | `#5CC2B1` | Deep teal: primary actions, selection, links |
| `primary-hover` / `primary-pressed` | `#0B4A45` / `#083A36` | `#7AD0C1` / `#46A999` | States |
| `on-primary` | `#FFFFFF` | `#06231F` | Text and icons on `primary` |
| `primary-soft` | `#DCEBE6` | `#173A35` | Selected rows, suggestion card, active tab |
| `accent` | `#B0832A` | `#D9AE55` | Gold marks on surfaces: suggestion underline, proposed tag (the rail uses `nav-accent`) |
| `accent-ink` / `accent-soft` | `#7A5815` / `#F6EBD3` | `#E2BD6E` / `#3A2F17` | Gold as text / tint |
| `focus` | `#8A6414` | `#E2BD6E` | Focus ring on surfaces |
| `nav-focus` | `#E2BD6E` | `#E2BD6E` | Focus ring on `nav-bg` |
| `nav-accent` | `#D9AE55` | `#D9AE55` | Gold on the rail: active-item marker and count badge |
| `nav-bg` | `#0B3B37` | `#08201E` | Nav rail |
| `nav-fg` / `nav-fg-2` | `#FFFFFF` / `#A8C3BE` | `#FFFFFF` / `#9FB8B3` | Active / idle nav label and icon |
| `nav-active-bg` / `nav-hover-bg` | `#FFFFFF17` / `#FFFFFF0D` | same | Nav item fills |
| `success` / `success-soft` | `#2A7148` / `#E2EFE5` | `#6BCB8F` / `#18352A` | Released, attained, auto-accepted |
| `warning` / `warning-soft` | `#955800` / `#FAEBD3` | `#E7A846` / `#3A2C12` | WARN, in review, within CI |
| `error` / `error-soft` | `#B3261E` / `#F7E0DC` | `#F08A7E` / `#3E1F1C` | ERROR, not attained, mis-key |
| `error-hover` / `error-pressed` | `#962019` / `#7A1A14` | `#F4A398` / `#D9746A` | Danger button states |
| `blocker` | `#7F1D17` | `#FFB4A8` | BLOCKER (octagon) |
| `info` / `info-soft` | `#3D5A80` / `#E2E8F0` | `#9DB4DA` / `#1E2A3D` | INFO, scanning (muted slate, not SaaS blue) |
| `on-error` | `#FFFFFF` | `#2A0B08` | Danger button text |

### 3.3 Contrast audit (computed)

| Pair | Needs | Light | Dark |
|---|---|---|---|
| ink on canvas | 4.5:1 | 13.75 PASS | 14.64 PASS |
| ink on surface | 4.5:1 | 15.37 PASS | 13.29 PASS |
| ink-2 on surface | 4.5:1 | 6.29 PASS | 8.80 PASS |
| ink-2 on surface-sunken | 4.5:1 | 5.34 PASS | 9.34 PASS |
| ink-3 on canvas | 4.5:1 | 5.12 PASS | 6.88 PASS |
| ink-3 on surface-sunken | 4.5:1 | 4.86 PASS | 6.63 PASS |
| ink-3 on surface-raised | 4.5:1 | 5.82 PASS | 5.61 PASS |
| ink on primary-soft (selected row) | 4.5:1 | 12.70 PASS | 9.98 PASS |
| primary text on surface | 4.5:1 | 7.49 PASS | 7.71 PASS |
| primary text on primary-soft | 4.5:1 | 6.19 PASS | 5.79 PASS |
| on-primary on primary | 4.5:1 | 7.62 PASS | 7.73 PASS |
| on-primary on primary-hover | 4.5:1 | 10.10 PASS | 9.16 PASS |
| on-primary on primary-pressed | 4.5:1 | 12.58 PASS | 5.83 PASS |
| ink-inverse on ink (selected chip) | 4.5:1 | 15.37 PASS | 14.64 PASS |
| nav-fg on nav-bg | 4.5:1 | 12.39 PASS | 16.99 PASS |
| nav-fg-2 on nav-bg | 4.5:1 | 6.62 PASS | 8.08 PASS |
| accent-ink on surface | 4.5:1 | 6.39 PASS | 9.23 PASS |
| accent-ink on accent-soft | 4.5:1 | 5.49 PASS | 7.34 PASS |
| success on success-soft | 4.5:1 | 4.98 PASS | 6.68 PASS |
| warning on warning-soft | 4.5:1 | 4.87 PASS | 6.51 PASS |
| error on error-soft | 4.5:1 | 5.18 PASS | 6.10 PASS |
| info on info-soft | 4.5:1 | 5.73 PASS | 6.86 PASS |
| on-error on error (danger button) | 4.5:1 | 6.54 PASS | 7.52 PASS |
| blocker on surface | 4.5:1 | 9.88 PASS | 9.71 PASS |
| border-strong on surface (control edge) | 3:1 | 3.73 PASS | 3.76 PASS |
| border-strong on canvas | 3:1 | 3.34 PASS | 4.14 PASS |
| focus on surface | 3:1 | 5.28 PASS | 9.23 PASS |
| focus on canvas | 3:1 | 4.72 PASS | 10.17 PASS |
| nav-focus on nav-bg | 3:1 | 6.93 PASS | 9.50 PASS |
| nav-accent (nav marker) on the active nav fill (`nav-active-bg` over `nav-bg`) | 3:1 | 4.56 PASS | 6.36 PASS |
| ink `#1C2430` badge text on nav-accent | 4.5:1 | 7.54 PASS | 7.54 PASS |
| accent (suggestion border) on surface-raised | 3:1 | 3.43 PASS | 7.17 PASS |
| primary (progress fill) on track | 3:1 | 5.85 PASS | 5.65 PASS |
| chart-target on surface | 3:1 | 15.37 PASS | 13.29 PASS |
| series-2 (MeterBar π fill) on track | 3:1 | 2.62 relief | 3.83 PASS |

`focus` (`#8A6414`) on `nav-bg` is only 2.31:1 in light mode, which is why `nav-focus` exists. The light `accent` (`#B0832A`) is 3.61:1 on `nav-bg` but only 2.76:1 on the active item's fill, where the marker actually sits, which is why the rail uses `nav-accent`. The gold `accent` reaches only 2.64–3.43:1 on light fills, so it is never used for text, and a suggested chip's underline turns `accent-ink` while hovered or pressed. Text in gold uses `accent-ink`.

`series-2` on `track` (2.62:1 in light) is the one sub-3:1 pair in use. It is legal under 1.4.11 because a `MeterBar` always prints its value as text beside the bar; never use a `MeterBar` without `value-text`.

### 3.4 Data-visualisation palette

| Slot | Hue | Light | Dark |
|---|---|---|---|
| `series-1` | teal | `#08856A` | `#16A384` |
| `series-2` | ochre | `#B7810F` | `#BD871C` |
| `series-3` | plum | `#A25089` | `#B25E98` |
| `series-4` | olive | `#648828` | `#6F9436` |
| `series-5` | indigo | `#5658AB` | `#7275CC` |
| `series-6` | terracotta | `#C06143` | `#CA6A4C` |

Other chart tokens are `chart-grid` (`#ECE5D8` / `#24312F`), `chart-axis` (`#C9BFAE` / `#3A4A47`) and `chart-target` (= `ink`).

**Validation.** The palette was checked with the dataviz skill's `validate_palette.js`: Machado 2009 CVD simulation, OKLab ΔE ×100, on `surface`. The slot order is the only order of these six hues, with teal fixed in slot 1, that passes every gate in both modes.

| Check | Light | Dark |
|---|---|---|
| Lightness band | all inside 0.43–0.77 | all inside 0.48–0.67 |
| Chroma | all ≥ 0.10 | all ≥ 0.10 |
| Worst adjacent CVD ΔE | 10.1 (target ≥ 8) | 11.2 |
| Worst adjacent normal-vision ΔE | 19.5 (floor ≥ 15) | 18.4 |
| Contrast vs surface | all ≥ 3:1 | all ≥ 3:1 |
| All-pairs (scatter, small multiples) | slots 1–2 pass (CVD 10.1) | slots 1–2 pass (CVD 11.2) |

The all-pairs result sets a **series cap of 2** for scatter, bubble and small-multiple forms. A third series needs facets or folds into "Other". The worst adjacent tritan ΔE in dark mode is 5.6; it is reported but not gated, as tritanopia is rare.

**Rules.**
- Assign slots in order, never cycled.
- A single series uses `series-1` and gets no legend box. The grade distribution is one series in teal; F is drawn in `error` with a hatch and the word "Fail", because it *means* fail.
- Values and labels use ink, never the series colour.
- The target is an `ink` line with a diamond cap, labelled "Target 70 %". It is never gold, because gold sits too close to `series-2`.
- Status colours are reserved and never reused as series colours.
- The grade distribution has a table view, and the score histogram gives its counts in its description: the relief for any sub-3:1 case and for screen readers.

---

## 4. Mark overlays on the scan

Overlays do not change with the theme because they sit on paper, which is light in both themes. Each overlay ring gets a 1 px white halo (`mark-halo`) so it reads over pencil.

| State | Token | Colour | Shape | Badge | Contrast on paper `#F4F1EA` / scan grey `#E9E9E9` |
|---|---|---|---|---|---|
| Filled / selected | `mark-selected` | `#007F68` | Solid ring, 3 px | Check | 4.40 / 4.08 |
| Ambiguous (MRK-001 band, multi-candidate) | `mark-ambiguous` | `#B06C00` | Dashed ring (12 dashes) | `?` in black (white is only 4.21:1 on the amber, black 4.99:1) | 3.73 / 3.47 |
| Unreadable (`UNREADABLE`, never `EMPTY`) | `mark-unreadable` | `#9E1B32` | Hatched square, 2 px | `!` | 7.01 / 6.51 |
| Blank | `mark-blank` | `#6E6A62` | Dotted ring (24 dots) | `–` | 4.77 / 4.43 |

**CVD validation.** The three hued states were checked all-pairs on paper and on scan grey, since any two can be neighbours. The worst CVD pair is deep crimson against teal: deuteranopia ΔE 8.7 (target ≥ 8). The worst normal-vision pair is crimson against amber, ΔE 18.5 (floor 15). Badge glyphs use `Theme.mark-badge-fg()`: white on the teal, crimson and grey badges (4.96, 7.90, 5.38:1), black on the amber. Even before colour, the four shapes differ in kind: closed, dashed, square and dotted.

**Behaviour.**
- `Space` toggles all overlays; on a notice, which shows its page with no overlays, it does nothing. `F2` switches between the original and the registered image where the item keeps an original beside its crop. A real exam keeps none (its crop is the scan itself): there the canvas offers no Registered/Original chip, `F2` does nothing and the overlays stay.
- Blank overlays draw only when "show all" is on. By default, only the selected and ambiguous bubbles in the current question get overlays.
- Blind verify items (§13.4) show **no** overlays, suggestion, fill bars, threshold line or "other answers" strip. The canvas shows only the registered crop with the zoom and, where an original is kept, the `F2` toggle; it has no Overlay chip, and `Space` does nothing. A second resolution under the two-person rule (`awaiting_second`) is shown the same way: no suggestion and never the first resolution.
- Off the paper (option chips, legends), `MarkGlyph` keeps the paper colours. In dark mode the crimson and grey glyphs are only 1.9–2.8:1 on `surface-raised`; that is legal because the chip's text label ("Unreadable", "Blank") carries the meaning, but never use a `MarkGlyph` without its word. Off the paper, the 14 px Blank glyph is a ring of 8 dots.
- The fill-bar chart uses the same state colours, with a `warning` threshold line and a `warning-soft` hysteresis band.

---

## 5. Typography

### 5.1 Families

All three families are vendored in `assets/fonts/` with `OFL.txt` (SIL Open Font License 1.1, © IBM Corp., Reserved Font Name "Plex"). They are embedded via `import` in `theme.slint`, so screenshots do not depend on the host.

| Token | Family | Files | Use |
|---|---|---|---|
| `font-sans` | IBM Plex Sans | Regular, Medium, SemiBold | All UI text |
| `font-arabic` | IBM Plex Sans Arabic | Regular, SemiBold | Every Arabic string: names, notes, Arabic grade letters, course titles. It includes Latin glyphs, so mixed strings shape in one face |
| `font-mono` | IBM Plex Mono | Regular, Medium | Codes (`MRK-001`), IDs, serials, hashes, keycaps, numeric table columns (tabular by construction) |

The spec (§20.2) names Noto Naskh Arabic, IBM Plex Sans Arabic and Noto Sans for UI and PDFs. The UI uses the Plex family, and reports may add Noto Naskh Arabic for long-form Arabic.

The font weights were checked in the Slint software renderer. Weight 500/600 with family "IBM Plex Sans" picks the Medium/SemiBold files through their typographic family name. An Arabic string *without* `font-family: Theme.font-arabic` falls back to a system font, so always set it.

### 5.2 Scale (desktop, dense)

| Token | Size | Weight | Use |
|---|---|---|---|
| `text-2xs` | 11 px | 500–600 | Keycaps, nav labels, small-caps tile labels (+0.6 px tracking) |
| `text-xs` | 12 px | 400–500 | Captions, chips, pills, table meta, secondary lines |
| `text-sm` | 13 px | 400 | **Body default**, table cells, buttons |
| `text-md` | 14 px | 500–600 | Large buttons, list titles (Q17) |
| `text-lg` | 16 px | 600 | Card titles |
| `text-xl` | 20 px | 600 | Page titles, option letters |
| `text-2xl` | 24 px | 600 | Stat values |
| `text-3xl` | 32 px | 600 | Gauge value |
| `text-display` | 40 px | 600 | Suggested answer letter |

The weights are `weight-regular` 400, `weight-medium` 500 and `weight-semibold` 600. No text is below 11 px, except the toolkit's Made with Slint badge in About Mizan (10 px), which the app cannot restyle.

### 5.3 Arabic, bidi and digits (§20.2)

- **GA is an English UI with Arabic data.** Arabic strings are separate runs with their own `Text`, `font-arabic` and natural RTL shaping. They are not mirrored containers. In a table, the Arabic line sits under the English line, left-aligned with the column; the run itself flows RTL.
- **Arabic grade letters** (أ+ أ ب+ ب ج+ ج د+ د هـ) appear under the Latin letters in the grade chart. As RTL runs, "أ+" displays with the plus to the left, as in official Arabic documents.
- **Digits** default to Latin in the UI. Report templates choose `latn` or `arab`. IDs, course codes and paths inside Arabic text are LTR-isolated (LRI…PDI).
- **Never mirrored:** the scan canvas, bubble grids, item order and numeric axes.

---

## 6. Space, shape, elevation, motion

| Group | Tokens |
|---|---|
| Spacing (4 px grid) | `space-2xs` 2 · `space-xs` 4 · `space-sm` 8 · `space-md` 12 · `space-lg` 16 · `space-xl` 24 · `space-2xl` 32 · `space-3xl` 48 |
| Radii | `radius-xs` 3 (keycaps, tags) · `radius-sm` 4 (bars, swatches) · `radius-md` 6 (buttons, inputs) · `radius-lg` 8 (cards, tiles, option chips, floating bars and cards, the close dialog) · `radius-xl` 12 (not used; the docked drawer is square) · `radius-full` (pills) |
| Elevation | `shadow-1`: blur 8, y 2, `#1C243014` / `#00000066` (cards, tiles). `shadow-2`: blur 24, y 8, `#1C24301F` / `#0000008C` (drawers, popovers). Nothing else casts a shadow. Three small exceptions: the keycap's 1 px bottom line, the selected segment and the scan paper. A drawer, card or bar over a screen is clipped to the band between the top bar and the status bar, right of the nav rail, so its shadow never falls on the bars or the rail. A run's notice is clipped above the status bar and right of the rail, and sits at the window's foot, clear of the top bar. The *Close Mizan?* card sits over a scrim and is not clipped |
| Layout sizes | `nav-rail-width` 72 · `top-bar-height` 56 · `status-bar-height` 28 · `list-pane-width` 300 · `decision-pane-width` 340 · `drawer-width` 360 · `control-height` 32 / `-lg` 40 · `row-height` 36 / `-compact` 28 · `target-min` 24 (WCAG 2.5.8) · icons 16 / 20 / 24 · `focus-width` 2, `focus-offset` 2 · `scroll-lane` 14 (the scroll bar's lane at a list's right edge) |
| Motion | `duration-fast` 120 ms (hover-in and release on buttons, a switch knob's colour) · `duration-base` 180 ms (a switch moved by the pointer, a floating surface fading in) · `duration-slow` 260 ms (a bar's value). Easing in the Motion global: `ease-enter` cubic-bezier(0.23, 1, 0.32, 1), `ease-move` cubic-bezier(0.77, 0, 0.175, 1), `ease-state` ease, `ease-progress` linear |

**Motion rules.**
- Nothing moves in the review canvas between items. The next item swaps in instantly (≤ 50 ms budget, §13.2).
- Selection, keyboard actions, review decisions and page changes never animate. Nor does a scroll Mizan makes: the markup sets a list's place at once, and a test refuses `ScrollBehavior.smooth` and any scroll call not told `ScrollBehavior.instant`.
- The only animations in `ui/` are eight `animate` blocks: Button and IconButton colour, the Switch's track, knob position and knob colour, the ProgressBar and MeterBar value, and FloatingSurface's fade-in. A test refuses any other there. The toolkit has two motions of its own, both started by the pointer: its scroll bars widen under the pointer over 150 ms, and a turn of the mouse wheel glides the list to its place in a short animation (on Windows every wheel notch arrives as such a turn; other systems are not checked). Mizan's Reduce motion setting reaches neither; the Windows system setting stops both.
- `Theme.reduce-motion = true` sets every duration to 0 ms. The shell sets it from the saved setting; on Windows the toolkit also stops animations when the system asks for less motion; the macOS and Linux settings are not read yet. **Headless screenshot tests must set it too**: with frozen test time, animated colours are captured mid-transition, which was observed in the first dark-mode render.

---

## 7. Iconography

- **App mark** (`assets/icon.svg`): *mizan* is a balance.
  - A level balance in gold on a deep-teal rounded square; its two pans are filled answer bubbles,
    so it reads as grading rather than law.
  - The pivot is a solid 8-point girih star. It has no central circle: an 8-point star with one is
    the Rub el Hizb sign that marks Quran sections.
  - A faint girih star sits behind the balance and disappears below 64 px.
  - A lighter rim keeps the plate's edge visible on the dark Windows taskbar.
  - 16–40 px use separately drawn, pixel-fitted versions (`assets/brand/icon-<n>.svg`: no lattice,
    hangers only from 24 px); the rail logo is the balance without its plate (`brand/glyph.svg`).
  - The Windows `.ico` holds 16, 20, 24, 30, 32, 36, 40, 48, 60, 64, 72, 80, 96, 128 and 256 px
    (the sizes Windows asks for at 100–200 % scaling), embedded in both executables by `omr-winres`;
    Linux gets 256 and 512 px PNGs and a desktop entry (`packaging/linux`).
  - Checked at every size on light (`#F3F3F3`) and dark (`#202020`) taskbars and on `nav-bg`.
  - macOS gets `packaging/macos/Mizan.icns` (16–1024 px), with the plate on the macOS 11 icon grid
    (at 1024 px a centred 824 px rounded square, 100 px from each edge): 16 and 32 px are drawn
    for that grid (`assets/brand/icon-mac-<n>.svg`), 64 px and up place `icon.svg` on it. The 16
    and 32 px images at 1x are ARGB (`ic04`, `ic05`), because macOS can draw a PNG in those small
    slots of an app's icon scrambled; the rest are PNG. Not yet checked on a Mac.
- **UI icons** (`assets/icons/*.svg`, 29 icons).
  - Drawn for this product on a 24 px grid: 1.75 px stroke, round caps and joins, single colour.
  - Applied with `colorize` in Slint.
  - Set: `exams setup scan review results outcomes export settings search sun moon check chevron-right chevron-down plus filter keyboard help defer escalate rescan undo zoom-in overlay release close pause play refresh`.
  - Icon-only buttons always carry an accessible label and a tooltip.
- **Shape-coded glyphs** (`SeverityGlyph`, `MarkGlyph`, `StatusPill`) are vector paths in `theme.slint`, not icon files, so they scale and recolour:

| Glyph | Shape |
|---|---|
| INFO | Ring |
| WARN | Triangle |
| ERROR | Diamond |
| BLOCKER | Octagon |
| success | Ring + check |

- **Ornament.** `assets/girih-tile.svg` is a 48 px seamless 8-point-star lattice for the nav rail; `assets/girih-strip.svg` is a 32 px rule with a star, used for page-header dividers. Both are single-colour and colourised at use.

---

## 8. Components

The behaviour shared by all components:
- Interactive components are a `TouchArea` plus a `FocusScope`.
- `Enter` or `Space` activates the component, and so does `accessible-action-default`.
- Focus shows as an outside `FocusRing`.
- Accessible names carry the visible text plus state, e.g. "B, suggested" or "Review, 38 open".
- Each control is exactly one AT node: its inner texts and keycaps set `accessible-role: none`, so a test or screen reader finds the control, not its label text, by name.

| Component | Anatomy and sizes | States | Accessibility |
|---|---|---|---|
| `NavRail` | 72 px column, `nav-bg` + girih tile at `pattern-opacity` (7 % light / 5 % dark); logo 36 px; items top-aligned; Settings pinned at the bottom with a stretch spacer; above it a DEMO DATA mark in the demo, or a TEST BUILD mark in a test build | — | Container |
| `NavItem` | 72×60, 24 px icon over an 11 px label; `nav-accent` 3×28 bar on the left when active; `nav-accent` count badge (mono 11 px, ink text) at the top right | idle `nav-fg-2`; hover `nav-hover-bg`; active `nav-active-bg` + `nav-fg` + semibold; focus `nav-focus` ring | role tab, item-selected = active (as Slint's TabWidget), label "Review, 38 open" |
| `TopBar` | 56 px, `surface`, bottom hairline; `Breadcrumb` (last part semibold; in a bar too narrow its first part, the course or else the exam, ends in "…" down to 72 px, then its second part, down to 72 px too, before any control gives way), lane or view chips, progress, `SearchField` (`/`), theme `IconButton` | — | — |
| `StatusBar` | 28 px, `surface-sunken`, top hairline; save `StatusPill`, audit-chain head (mono), policy notes, engine version | — | Each status-line message is announced, politely (assertively for a failure); run progress at most once per 5 s (4.1.3) |
| `Card` | `surface`, 1 px `border`, `radius-lg`, `shadow-1`; title 16/600 + subtitle 12 `ink-2` with 16 px padding; content padding `inset` (0 for edge-to-edge tables) | `elevated: false` for nested cards | Title exposed as text |
| `FloatingSurface` | A bar or card over a screen (New exam, the Remark import, Add scans, Cancel run, Exports, Release, Compare, About Mizan, a run's notice, the *Close Mizan?* card): `surface-raised`, 1 px `border-strong`, `radius-lg`, `shadow-2`; no scrim, except the close dialog's | fades in over `duration-base` (`ease-enter`) when the pointer opened it, and so does a run's notice, which the end of a run raises; a key opens it at once, and Reduce motion shows every one at once; the close dialog's card never fades; each closes at once, with no scale or slide | None of its own: a run's notice, About Mizan and the close dialog's card are group boxes labelled with their titles |
| `StatTile` | min 160 wide; small-caps label 11/600 `ink-2`; value 24/600 `ink`; unit 12; caption 12 tinted by tone | — | One label "Open exceptions: 147, 38 ERROR"; child texts hidden |
| Data table (`TableRow`, `TableHeaderCell`, `TableCell`) | header 32 px `surface-sunken`, 12/500 `ink-2`; rows 44 px (36 compact), 1 px `border` divider; numeric columns mono, right-aligned; second line 12 px `ink-2` (Arabic → `font-arabic`) | hover `surface-hover`; selected `primary-soft` + 3 px `primary` left bar | Row role list-item, item-selectable + item-selected (not "checked"), default action = `clicked`; the shell sets the row label. Virtualise long tables with `ListView` in the shell |
| `Chip` (filter / segment) | 28 px pill, 12/500 text + mono count; hugs content | idle `surface` + `border-strong`; hover; selected = `ink` fill + `ink-inverse` text | role button, checkable; with `toggle: false` a plain button with no pressed state |
| `StatusPill` | 22 px pill, `tone-soft` fill, tone text 12/500, 10 px shape glyph | tones: success, warning, error, info, neutral, primary, accent | Text role with the word (one node) |
| `Tag` | 18 px, `radius-xs`, mono 11/500; neutral = sunken + border | tone variants | — |
| `Keycap` | 18 px tall, ≥ 18 wide, mono 11/500 (an Arabic letter in `font-arabic`), `border-strong` + 1 px bottom shadow; `inverse` on primary fills uses `on-primary` | — | Hidden (the key is in the parent's label or description) |
| `Button` (`Primary`, `Secondary`, `Ghost`, `Danger`) | height 32 (`large` 40), radius 6, padding 12/12 (16/12 large); optional 16 px icon; trailing `Keycap`; label 13 (14 large); 600 on filled, 500 otherwise | hover, pressed (Danger: `error-pressed`), disabled (`surface-sunken` + `ink-disabled`; keycap dimmed; secondary edge `border`), focus ring | role button, enabled state exposed, description = key hint |
| `IconButton` | 32×32, 20 px icon | hover; pressed `surface-pressed`; `active` = `primary-soft` + primary icon; disabled; a tooltip with the label after 500 ms | Label required; enabled state exposed; the default action does nothing while disabled |
| `OptionChip` (review decision) | Answers: ≥ 52×60, letter 20/600 over keycap. Specials (Blank, Multi, Unreadable): at least 84×52 and never narrower than their content, with `MarkGlyph` | idle `surface-raised` + `border-strong`; **suggested**: gold border + 3 px gold underline; **selected**: `primary` fill, `on-primary` text, check badge at top right; pressed `surface-pressed`, or `primary-pressed` when selected; the suggested underline is `accent-ink` while hovered or pressed | role button, checkable, "B, suggested", description = key |
| `ProgressBar` | 6 px track, rounded; fill by tone | animated value (`duration-slow`, linear); Review's progress does not animate | progress-indicator, value % |
| `MeterBar` (CLO, attainment) | 8 px bar on a track; target = 2 px `ink` line with diamond cap; optional Wilson 95% CI whisker (1 px `ink-2` with end ticks); mono value right | animated value (`duration-slow`, `ease-enter`); Setup's CLO share does not animate | progress-indicator, value text |
| `Gauge` | 180×120 semicircle, 12 px round-capped arc on `track`; floor tick (`ink`, e.g. 40 pages/s); value 32/600 + unit 12 | — | label "Throughput", value "62 pages a second" |
| `BubbleOverlay` | Size about 1.6× bubble diameter; ring or square path + halo; badge 36 % of size, top right, glyph colour from `mark-badge-fg` | four `MarkState`s (§4) | image role, "B: filled" |
| `GroupHeader` | 32 px `surface-sunken`; severity glyph, mono code, title, count `Tag`, chevron (down = expanded, right = collapsed) | expanded / collapsed; pressed `surface-pressed`; focusable, `Enter`/`Space` toggle; inset focus ring | button, expandable + expanded, "MRK-001 Low-confidence mark, 41 items" |
| `SearchField` | 32 px, `surface-raised`, `border-strong` (primary when focused), search icon, placeholder `ink-3`, key hint `/` | focus: primary border + gold `FocusRing`; the whole field takes a click | One text-input node (inner `TextInput` and placeholder hidden, focus forwarded, as Slint's `LineEdit`): label and placeholder-text = placeholder, value = text, set-value action |
| `SeverityGlyph`, `MarkGlyph` | 10–14 px vector shapes (§7) | — | image role with the severity word |
| `GirihDivider` | 10 px tiled strip in `border` colour under page titles | — | Hidden |
| `FocusRing` | 2 px ring, 2 px outside the parent, radius + 4 | `ring-color` defaults to `focus` | — |
| `TabStop` | A `FocusScope` that fills its parent and draws nothing; one just before and one just after a single-line `TextInput` (in `SearchField`, and in the shell's `TextField` and `EditCell`) | Tab reaches the first stop and Shift+Tab the second; either hands the keyboard to the input with all its text selected, so typing replaces the value on every system (Slint's `TextInput` selects on Tab by itself only on Windows and Linux). A click goes through to what lies under it. While the input has the keyboard both stops stand aside, so Tab and Shift+Tab leave it; a disabled input's stops are skipped with it | No role: the field stays one text-input node |
| `Switch` (`widgets.slint`) | at least 40 px tall; label 13/500 `ink` over an optional 12 px `ink-2` description; 36×20 track with a 14 px knob | off: `track` + 1 px `border-strong`, knob `ink-2`; on: `primary`, knob `on-primary`; hover: off knob `ink`, on track `primary-hover`; pressed: off knob `ink`, on track `primary-pressed`; `FocusRing` on the track, corner 10; moved by the pointer it slides over `duration-base`, by a key at once | role switch, checkable + checked, label = the setting's name |
| `Segment`, `SegmentGroup` (`widgets.slint`) | group `control-height` (32 px), `surface-sunken`, 1 px `border`, `radius-lg`, segments 2 px inside; segment 28 px, `radius-md`, 13 px text | transparent, text `ink-2`; selected `surface-raised` + 1 px `border` + small shadow, text `primary`; hover `surface-hover`; pressed `surface-pressed`; selected stays; `FocusRing` | role radio-button, checkable + checked |
| `TextField` (`widgets.slint`) | 32 px, `radius-md`, 13 px text (12 px mono), placeholder `ink-3` | `surface-raised` + 1 px `border-strong`, text `ink`; invalid: 2 px `error` edge while enabled and not focused; focus: `primary` edge + `FocusRing`; disabled: `surface-sunken` + 1 px `border`, text `ink-2` | One text-input node: label, placeholder-text, value, description, enabled state, set-value action |
| `EditCell` (`widgets.slint`) | a table cell: 26 px, `radius-sm`, mono 12 px; `framed` (Setup's weight and note): the `TextField` look, `radius-md`, 32 px, 1 px `border-strong` | in a table: transparent; highlighted `primary-soft`; invalid `error-soft`; selected 1 px `primary` edge; editing `surface-raised` + 2 px `focus` edge inside, no outside ring. `framed`: invalid 1 px `error` edge; editing 1 px `primary` edge + `FocusRing` | One text-input node with a unique label, set-value action |
| `StepButton` (`widgets.slint`) | a step of Setup's stepper that opens what it needs: status glyph, number and name 12/500; `radius-sm` | transparent; active `surface-pressed`; hover `surface-hover`; pressed `surface-pressed`; `FocusRing`, corner `radius-sm` | role button, label "4 Roster, warnings" |

**Built since this list was written:** tooltips (inside `IconButton`) and floating bars and cards (`FloatingSurface`: `radius-lg`, `shadow-2`; the close dialog keeps its `scrim`, and whether other bars and cards get one is open). **Not in `theme.slint` yet.** These belong in the shell, built from these tokens:
- dropdowns or selects;
- toasts (bottom-left, never covering focus, 2.4.11);
- the scan canvas itself;
- virtualised tables.

---

## 9. Screen layouts

All screens are 1440×900 nominal and work down to 1280×800. The frame is:
- `NavRail` (72);
- a content column holding `TopBar` (56), the body and `StatusBar` (28);
- 24 px body padding, a 16 px gutter between cards and 12 px between tiles.

Nav order: **Exams, Setup, Scan, Review, Results, Outcomes, Export**, then Settings at the bottom. `Ctrl+1`…`Ctrl+7` jump between them; these chords do not collide with review keys (§13.3).

The built shell has no Export screen: exports are written when a run ends and from Results' **Export…** bar, so `Ctrl+1`…`Ctrl+6` reach Exams to Outcomes. Screenshots of every built screen, rendered headless from synthetic data, are in `screens/` (demo data) and `screens/real/` (synthetic exams graded through the core), light, dark and 1280×800.

**Keys on a Mac.** This section writes keys as Windows and Linux show them. On a Mac, where Slint reports the Command key as Ctrl, the window writes the modifiers of every shortcut as Apple does, as symbols in Apple's order with nothing between them (`⌘4`, `⇧Enter`, and `⌘,` for Settings). The shell writes each one for the system it runs on (`platform::shortcut`): the markup's through the `Shortcuts` global, Review's decision chips through their view-model. No shortcut uses Alt or Meta, and these keys do nothing with either held: Review's keys, the window's shortcuts and screen chords, the Exams table's keys and a letter typed into a Setup key cell. On a Mac, Meta is the Control key, so Control+D never chooses answer D. Space and Return on a focused control, Escape in an open card or bar (not in the Exams drawer or on a run's notice), and Delete or Backspace in a key cell still act with them held.

**Completion notice** (on every screen; `screens/real/scan-notice-light.png`). When a background run ends (a new exam graded, scans added, a roster given), a `surface-raised` card with `shadow-2` and `radius-lg` sits 12 px above the `StatusBar`, across the content column (24 px in from each side), in room every screen gives up for it while it shows (`App.notice-room`), so it never lies over a control, the New-exam card's Grade exam included. A 4 px bar at its start carries the tone (success; warning when a key is inferred or waits for confirmation; info when cancelled), and the words say it too. It shows the title (text-sm/600, "CS 213 Quiz 1 is graded"), one line of what happened and what waits (text-xs, `ink-2`: booklets, items to review, where the exports are, and, once a decision or key change follows, that those exports are older than the exam), the next steps as buttons (the first primary: **Review N items**, **Open results**, **Open exports folder**, **Confirm the key in Setup**, **Replace the key in Setup**, **Edit and grade again**, **Show the Scan log**) and a close `IconButton` "Dismiss the notice" (Escape too; the keyboard goes back to the window). A step that leads to another screen dismisses it, and so do New exam and grading another exam; *Open exports folder* leaves it on show. It is a live region, polite (assertive when the run failed), since it never takes the keyboard.

### 9.1 Exams dashboard (concept: `exams-dashboard.png`)

- **Top bar.**
  - Left: wordmark "Mizan" and the term selector ("Term 1448-1 (Fall 2026)").
  - Right: global search (`Ctrl+K` or `Ctrl+F`), **Open folder…** (`Ctrl+O`, another exams folder), a refresh `IconButton` (`F5`, reads the folder again), primary **New exam**, theme toggle and user (name · role).
- **Page header.** "Exams" (20/600), with a `GirihDivider` under it and filter `Chip`s with counts: All, Setup, Scanning, In review, Ready to release, Released. A view toggle (table / cards) sits on the right.
- **Stat row.** Four `StatTile`s:
  - Sheets scanned this week;
  - Open exceptions, with an ERROR caption;
  - Median review time (seconds an item);
  - Throughput (pages a second).
- **Exams table** in a `Card` with `inset: 0`. The columns are:

| Column | Content |
|---|---|
| Course | Mono code + English title; Arabic title on line 2 in `font-arabic` |
| Assessment | Midterm, Final or Quiz |
| Date | Gregorian; Hijri `… AH` on line 2 |
| Versions | Mono `Tag`s A–D |
| Sheets | scanned/expected + `ProgressBar` (success when complete, warning when short) |
| Exceptions | Severity-stacked mini bar + counts with glyphs, or "None" |
| Status | `StatusPill`: Setup (neutral), Scanning (info), In review (warning), Ready (success ring), Released (success check) |
| Actions | Row actions on hover or focus: Scan, Review, Results, Export (`IconButton`s) |

- **Detail drawer.** Selecting a row (`Enter`) opens a 360 px drawer (`shadow-2`) with:
  - the course header;
  - a status call-out such as "38 ERROR exceptions block release" with primary **Continue review (38)**;
  - configuration: Answer key "Key v2 · published" and the CLO mapping, "25 of 29 items approved" with a coverage ring "86 %";
  - logistics: roster count, sections, last scan, batch ID;
  - **Open results**.
- **Keyboard.** `↑`/`↓` move rows, `PageUp`/`PageDown`/`Home`/`End` scroll the table and leave the selection, `Enter` opens the drawer, `Esc` closes it, `Ctrl+N` starts a new exam. Single-character keys are reserved for the review canvas (§10, 2.1.4).
- **Empty state** (`screens/real/exams-empty-light.png`). The girih line art, "No exams in this folder yet", one sentence on what goes here, and **New exam…** (primary), **Open another folder…**, **Import from Remark export…** and, where the window can start one, **See a demo** (invented exams in a second window). A filter or search that hides every exam says so instead ("No exams with this status") with **Show all exams**.

### 9.1.1 New exam card (`screens/real/exams-new-ask-light.png`, `exams-new-ready-light.png`)

**New exam** opens a card over the dashboard (`surface-raised`, `shadow-2`; the top bar stays above it) with a one-line explanation: every value is proposed from the scans and the files given, with where it came from, and what the card shows is what is graded.
- **Left column: what the instructor gives.**
  - Path fields, each with **Browse…** beside it (and **Folder…** for the scans) when the window has file dialogs: Scan files or folders, Answer key file, Key sheets, Roster file, CLO mapping file.
  - Values typed over the proposal: Exam title, Course code, Number of questions, Versions, Options per question. An empty field shows, as its placeholder, the value it will grade and its source ("30 · key file").
  - **Advanced options**: the sheet, output folder, term, student-ID scheme, cancel mode (locked when the sheet prints it, as the IAU sheet and most spec files do), second review (chosen from its three choices, never typed) and high stakes. Codes are written in plain words ("Erase to change", "IAU student number"). Folded, these fields do not exist.
  - Under the scans field, the check of the scans: "Checking the scans: 6 of 12 pages read" with a `ProgressBar` and **Stop checking**, then "Checked 12 pages in 0.5 s: the card is made from them".
  - A question about a typed value is also said under its field (its accessible description).
- **Right column: What is graded.**
  - The questions first, each in a `warning-soft` box: its text and one-click answers as secondary buttons (an answer is recorded; a file to choose opens its dialog; a field to type in takes the focus).
  - **Show notes (n)**, folded.
  - One row per value: the label (`ink-2`), the value and its source ("A, B — the sheets"; a missing value in `error`), the evidence under it (text-xs, `ink-3`), and "question" (`error`) or "note" (`ink-3`) at the row's end.
- **Footer.** **Import from Remark export…** at the start; at the end why grading waits (text-xs), **Cancel** and primary **Grade exam**, disabled with that reason while anything blocks it (another exam being graded, the scans being checked, a question).

### 9.2 Exam setup: template, key and CLO mapping (no concept; spec §6, §10.3, §11.2)

- **Stepper tabs** in the top bar: 1 Template · 2 Versions and key · 3 CLO mapping · 4 Roster · 5 Policies. Each step shows a status glyph (ring = todo, check = done, triangle = lint warnings).
- **Template** (two panes).
  - Left 300: field list (ID grid, name box, MCQ blocks, page code) with lint results (`GroupHeader` per code).
  - Centre: sheet preview at fit-width, with the selected zone outlined in `primary` and 0.1 / 1 mm arrow-key nudging (2.5.7).
  - Right 340: properties (question count, options A–E, label set Latin or Arabic, versions 1–4).
- **Versions and key.** A grid with one row per master item and columns:
  - Q;
  - one column per version (A–D), showing the printed position, mono;
  - Key (option chips A–E, toggle for multi-key);
  - Points (mono, right);
  - Policy (Tag: bonus, void, drop).
  The key version `Tag` ("Key v2 · draft") goes with **Publish key…**, which needs four-eyes after release.
- **CLO mapping matrix.** A table with:
  - rows = master items (Q01…Q50);
  - columns = CLO1…CLOn;
  - each cell is a weight input (mono, right; empty = no mapping; `w` > 0 tinted `primary-soft`);
  - a **Weight** column showing Σ w for split mode (error tint if ≠ 1) and a **Note** column (free bilingual text, Arabic in `font-arabic`);
  - a status `Tag` per row: draft, proposed (gold `accent` tone), approved (success).

  Rows sit in a sticky header grid with the CLO titles truncated and the full text in a tooltip. Below it, a **coverage strip** shows one `MeterBar` per CLO for Σ e<sub>i,c</sub> share and lint chips (unmapped items, thin evidence SCO-014, Bloom gap SCO-015). Keyboard: `Tab` moves between the cells; digits type the weight, and an empty cell maps nothing. **Approve imported mappings** approves every imported row at once.
- **Roster.** An import drop zone and a table with masked national IDs (`••••••3456`, mono).
  - Built so far: **Add roster…** in the top bar (while the exam has no roster) and step **4 Roster** open a bar under the top bar with the roster file (**Browse…**) and **Add roster and match students**, for an exam graded without one or to replace it. The file is checked first; the students are then matched again in the background, followed on the Scan screen and closed by the completion notice. There is no drop zone or roster table yet.

### 9.3 Scan and recognise, live batch (concept: `scan-live.png`)

- **Top bar.**
  - Breadcrumb "CHEM 101 / Midterm 1 / Batch 3 of 5" and source `Tag` (hot folder or file import);
  - a pill with the scans' resolution and kind ("300 dpi · greyscale scan");
  - **Pause** (`Ctrl+Space`) and ghost **Stop**, for a capture agent's batch only (not built: a file import runs to its end);
  - **Cancel grading…** while a new exam is being graded: a bar under the top bar asks "Cancel grading? Nothing is saved; your scan files are unchanged." with **Keep grading** and **Cancel grading**; while a roster is matched, **Stop matching…** in its place asks "Stop matching the roster? The exam keeps the roster it had." with **Keep matching** and **Stop matching**;
  - **Add scans…** (a floating bar with the scan files or folder, **Browse…**, **Folder…** and **Add and regrade**);
  - primary **Open review · N** (`Ctrl+4`).
- **Body.** A grid of a flexible left column plus a 360 px right column.
- **Left column, row 1.** A `Gauge` card (pages/s, floor tick at the 40 pages/s spec floor, max = stretch target ×1.2) and four `StatTile`s:
  - Pages (n of expected, %);
  - Auto-accepted (%, abstention rate AR);
  - Time to first result (s; target < 3 s);
  - Remaining (ETA).
- **Left column, Pipeline card.** A stacked bar over done, in-flight and queued, plus mono stage counters: Ingest, Decode, Register, Recognise, Identify, Not graded.
- **Left column, Sheets card.** A thumbnail grid (10 columns at 1440; at least 96 px wide). Each thumbnail is a page render with a status tag strip at the bottom: glyph + serial, or glyph + code.

| Thumbnail state | Appearance |
|---|---|
| auto | success ring-check + serial |
| needs review | the **severity glyph of its worst open code** + the code, e.g. error diamond + `MRK-001`, error diamond + `IDN-004`, warning triangle + `REG-003`. A code always carries the same glyph as in "Exceptions by code" and the review queue |
| rejected | severity glyph + code (e.g. error diamond + `CAP-002` below 100 dpi), desaturated |
| reading | info ring + a static scan line |
| queued | the page at 45 % opacity, the tag strip at full strength |

Codes whose Appendix A severity varies by instance (e.g. MRK-003 INFO/ERROR, REG-003 WARN/ERROR) show the worst open instance.

  Arrows move through the grid, `Enter` opens the sheet, and the focus ring is gold. A filter-pill row sits in the card header.
- **Right column.**
  - **Exceptions by code**: rows of glyph · mono code · bar (`ink-3` on `track`) · count, sorted by severity then count; `Enter` on a row opens the review queue filtered to that code.
  - **Batch reconciliation**: key–value table (header sheet expected, scanned, missing serials in error, duplicates ignored, blank backs dropped) and **Rescan pull list** (`Ctrl+R`).
  - **Activity**: a mono log of the last 20 events.
- **Status bar.** The run's state ("Recognising", "Paused", "Failed", "Cancelled" or "Idle"), the worker count, a determinism note (A5) and the exam's configuration.

### 9.4 Review queue (concept: `review-queue.png`; Slint proof: `slint/renders/slint-review-*.png`)

- **Top bar.**
  - Breadcrumb;
  - lane `Chip`s with counts: Marks, Identity, Capture, Scoring (only lanes the role may see, §13.2);
  - "128 of 412 resolved" + `ProgressBar`;
  - `SearchField` "Roster search" (`/` or `Ctrl+F`);
  - theme and help (`F1` opens help for the current code: what it means and what to do with the window's controls, ending "Every key is listed in Settings (Ctrl+comma)", ⌘, on a Mac).
- **Left pane, 300 px: queue.** A header "Exception queue" with a filter `IconButton`, then a `GroupHeader` per code of the selected lane only, ordered by severity (highest first) and then code (§13.2) (severity glyph, mono code, title, count, chevron). Each item row is 62 px:
  - Q number (14/600, primary when selected) and "Version B";
  - severity glyph at the right;
  - booklet serial (mono 12);
  - a 5-dot fill sparkline (dot opacity = darkness).

  The selected row gets `primary-soft` and a 3 px primary bar. A click on a group header folds or opens the group and leaves the list where it is, the header under the pointer; the list also stays where the wheel or the scroll bar leaves it. It shows the item on show again once another item is chosen, when the queue's rows or the list's height change, or when Review is drawn anew. Folded groups belong to the exam: another exam opens with every group open.
- **Centre pane (flexible): canvas** on `scan-backdrop`.
  - A centred chip row: Registered/Original (`F2`, only where the item keeps an original), Overlay (`Space`, none on blind items and notices), All bubbles (mark items only), Zoom 3× (`+`/`-`).
  - The paper crop of the answer row, at least 620 px wide, with `shadow-2`, showing the item number and the bubbles with `BubbleOverlay`s.
  - Under the crop, two cards. **Fill by bubble** is a vertical bar per option with mono values, a `warning` threshold line and a `warning-soft` hysteresis band. Each value stands over its own bar on a `surface` plate (`radius-xs`, 14 px high, the value's width + 6 px), so the line and the band never strike through it. **Student's other answers** is a strip of the student's fills with "typical full fill 0.79", and a sunken line carrying the AccessKit summary ("Question 17, version B. B filled 0.82, D light 0.31. Suggestion B, engine."). For a group of two or more items a third card, "Contact sheet · n", shows the first six of its n crops for group confirm.
  - **No key is ever shown.**
  - A lane with nothing left reads "Nothing to review" and "No open items in the Capture lane", with a `SecondaryButton` for each other lane that still has open items ("Identity · 5"), which opens that lane on its first item. The queue reads "Lane clear" and the decision pane stays empty.
- **Right pane, 340 px: decision.**
  - Suggestion card (`primary-soft`): the letter at `text-display` in primary, "Engine suggestion", mono "Filled 0.82 · margin 0.51", code `Tag`.
  - "What is marked?" followed by `OptionChip` A–E (suggested = gold underline; current choice = filled). Chip labels follow the template's label set (A–E, 1–n or أ ب ج د …, §6.5, §20.2); keys bind to physical key positions and also accept typed Arabic answer letters (§13.3; physical-key events in Slint are unverified, ADR-001 S4).
  - The special chips Blank (Backspace), Multi (`Ctrl+M`) and Unreadable (`Ctrl+U`).
  - Large primary **Accept B** (`Enter`; it names the answer it records, and reads *Choose what is marked*, disabled, while there is none), then secondary **Apply to group · 40** (`Shift+Enter`, disabled with the reason when §13.2 conditions fail).
  - Ghost rows: Defer (`Ctrl+D`), Escalate to instructor (`Ctrl+E`), Add to rescan list (`Ctrl+R`).
  - Reason select + note field, labelled "Reviewer note (personal data, PDPL)".
  - Keyboard legend grid with keycaps and a "median 1.4 seconds an item" tag.
  - The column scrolls when it is taller than the pane, as an identity override's is at 1280 × 800, so nothing of it lies under the status bar. Each item opens at the column's top. When the item asks for a reason or a note, the column shows its end, where Accept and the note are. A control the keyboard reaches comes into view at once. The reasons list grows and folds where it is, and a reason chosen folds it back to the first reasons and the chosen one.
- **Identity items** reuse the frame:
  - the centre shows name, ID-box and ID-grid crops at 2×;
  - the right pane shows the top 3 candidates as option rows (keys `1`–`3`), each with per-channel agree/disagree glyphs (check-ring vs cross-diamond), the writer-error hypothesis in words, masked national ID, section, campus, track and seat, plus seat-map neighbours (§13.3). The Latin name shares the first line with the posterior and is elided first; the Arabic name has the line below to itself, in `font-arabic`, right-aligned and whole (a long one wraps: elided, it lost its end, the family name). A name in Arabic letters only, from a roster whose name column holds Arabic names, is shown as the Arabic name, and the row grows with the line. The suggestion card gives the posterior first, then the candidate's name as an isolated run (FSI … PDI), so a long name cut at the line's end never takes the posterior with it;
  - actions: `N` not on roster, `D` duplicate (the demo's only: a real exam does not record a duplicate, so its identity help and the Settings keymap offer `1`–`3` and `N`).
- **Blind verify items** hide the suggestion card, fill chart (bars and threshold line), the "other answers" strip and the overlays; a `Tag` reads "Blind verify". Accept reads *Choose what is marked*, disabled, until the reviewer enters the state with the mark keys (§13.4).
- **Second resolutions** (`awaiting_second`, two-person rule) use the same blind layout: no suggestion and never the first resolution (§13.4).
- **Status bar.** Save state, audit head, "Two-person rule: on", engine version. A warning that asks the reviewer for something first (what is marked, a reason, a number in digits) leaves the status line once that is given or another item opens.

### 9.5 Results and outcomes (concept: `results-outcomes.png`, `results-outcomes-dark.png`)

- **Top bar.**
  - Breadcrumb and segmented tabs (Grades and outcomes · Items · Integrity · Students);
  - `Tag` "Key v2 · published";
  - secondary **What-if preview** (`Ctrl+P`);
  - primary **Release results…**, which is disabled while blocked and shows a reason (e.g. "38 ERROR open").
- **Stat strip.** Six `StatTile`s: Students (N of roster), Mean (median, SD), Pass rate, Cronbach α (Feldt CI), SEM, Open exceptions.
- **Left column, 430 px.**
  - **Grade distribution** (Saudi scale): 9 bars A+…F, counts above in mono, Latin letter + Arabic letter below, F hatched in `error` with the word "Fail". The line under the title reads "Saudi scale (CUA 1444/9/1) · GPA basis 5.00", and there is a **Table** toggle.
  - **Release readiness**: a checklist (glyph + sentence + action keycap) covering open ERRORs by lane, mis-key flags, blind-verify disagreement, batch reconciliation and the two-person rule. The overall `StatusPill` is Blocked, Ready or Released.
- **Right column.**
  - **CLO attainment**: one row per CLO, made of the mono id + short title, two `MeterBar`s, mono values and a verdict `StatusPill`. The bars are average μ (`series-1`) and threshold-proportion π (`series-2`) with a Wilson 95% CI whisker. Both share a 70 % target marker. The verdict pill follows the policy's `class_method` and `verdict_basis` (§11.3, §11.4) and the subtitle names them (e.g. "verdict on π, point basis"): Attained (success check) or Not attained (error diamond). When the 95 % CI contains T, a separate warning `±` badge "≈ target (95 % CI)" ("statistically indistinguishable from target", §11.3) appears **under** the verdict; it never replaces it. A CLO with no evidence reads "μ –" and "π –" with no CI and a neutral "Not assessed" pill (`ink-2` on `surface-sunken`), never 0 % (SCO-012); while answers wait in Review each verdict's note ends "· provisional" (SCO-033) and the B.1 summary says so. The legend is at the top right.
  - **Item analysis**: table columns Q, p, r<sub>ir</sub> (negative in `error`), a 5-step discrimination meter + band word, an options A–E distribution sparkline (keyed option in `series-1`), and flag `StatusPill`s: "Probable mis-key: D · SCO-001", "Top group prefers C · SCO-002", "Too easy", "Too hard or guessed". The key is hidden by default. Under the table, the selected item's flag is written whole (13 px), its stability on the line below (12 px, `ink-2`); ↑ / ↓ move the selection and Esc clears it.
  - Gold note: "NCAAA TP-154 tables ready → Export".

### 9.6 Export (no concept; spec §16.3, §17)

- **Left, 300 px:** export catalogue grouped as Grades (LMS CSV, SIS CSV), Accreditation (TP-154 A.1, B.1, PLO roll-up, ABET FCAR/EAMU), Item analysis, Student reports, Audit evidence pack. Each row shows its format `Tag`s (XLSX, CSV, HTML).
- **Centre:** a live preview of the selected table, rendered with data-table rules, plus a classification banner: "Restricted" (`warning-soft`, lock glyph).
- **Right, 340 px:** options (language Arabic/English, digits `latn`/`arab`, Hijri dates on/off, include provisional), destination path (mono), and primary **Export** (`Ctrl+E` in this view). Below that, an "Export history" list with hashes (mono) and the SUPERSEDED watermark state.
- An export that would carry identities before release shows a blocking `error` call-out with the §17.4 reason.
- Built so far: no Export screen. Results' **Export…** opens a floating bar with **Write all exports**, the Blackboard upload into a new or an existing column (**Write Blackboard CSV**) and **Open exports folder**; the exports are also written when a run ends (Settings, §9.7).

### 9.7 Settings (no concept; `screens/real/settings-light.png`)

Two columns of `Card`s.
- **Left.**
  - **Appearance**: Theme (segments Light · Dark, also the top bars' toggle) and Reduce motion.
  - **Review**: "Your name in the audit trail" (a text field with **Save**; Enter saves too; the status bar says why a name is refused), recorded on every decision from then on; while the field differs from the name recorded, the line under it says it is not saved yet, and Settings shown again shows the name recorded; Single-key shortcuts; Show blank-bubble overlays.
  - **About**: Version (mono), Exams folder, **Change…** (the folder dialog) and the file manager's button (**Show in Explorer** on Windows, **Show in Finder** on a Mac, **Show folder** on Linux), and the data note.
- **Right.**
  - **Grading**: Write exports after grading (on by default).
  - **Review keymap**: every key with its keycaps and what it does.
- **Top bar**: **About Mizan…** opens a floating card with the version (mono), the Made with Slint badge, the typeface licence, Mizan's own data folder with the file manager's button, and what that folder holds.

Every setting is kept for the next start.

---

## 10. Accessibility checklist (WCAG 2.2 AA, §20.3)

| Criterion | How the system meets it |
|---|---|
| 1.4.1 Use of colour | Severity, status, mark and verdict all have shape or text twins (§4, §7) |
| 1.4.3 / 1.4.11 Contrast | Computed table §3.3; controls use `border-strong` (≥ 3:1); focus ≥ 3:1 everywhere, including `nav-focus` |
| 1.4.4 / 1.4.10 Resize, reflow | Panes reflow at 200–400 % into one column (queue → canvas → decision); the scan canvas zooms instead |
| 2.1.1 / 2.1.4 Keyboard | Every action has a key; single-letter keys are active only while the review canvas has focus, are listed in Settings and have an off switch there (no keymap editor yet). Known gap: a list whose lines take no focus and that the page keys do not scroll (the Scan activity log; Setup's CLO and key-sheet lists; Outcomes' CLO list; a Remark import's lists; the parallel run's side list while it lists differences) scrolls by wheel and scroll bar only |
| 2.4.7 / 2.4.11 Focus | 2 px gold ring 2 px outside; toasts and drawers never cover the focused control |
| 2.5.7 Dragging | Template zones nudge by arrows; no drag-only action |
| 2.5.8 Target size | All targets ≥ 24 × 24 (`target-min`); option chips ≥ 52 × 60 |
| 2.3.3 / motion | `reduce-motion` sets durations to 0; no auto-playing motion |
| 4.1.2 Name, role, value | Components set `accessible-role`, `-label`, `-value`, `-description` (key hint) and their state: `-enabled`, `-checked` (toggle chips), `-item-selected` (nav tabs, table rows), `-expanded` (group headers) |
| 4.1.3 Status | The status line announces each message politely and a failure assertively; batch progress is announced politely, at most once per 5 s |

---

## 11. Verification performed

1. **`theme.slint` compiles** with Slint 1.18.1 (slint-build) and renders through the software renderer. `docs/design/slint/harness` is a stand-alone crate outside the workspace. It compiles `docs/design/slint/gallery.slint`, which imports the theme by relative path, and writes `renders/slint-review-{light,dark}.png` and `renders/slint-components-{light,dark}.png` at 1440×900. Every exported component is used in the gallery (`TabStop` only inside `SearchField`), except `FloatingSurface`, which was added after the 2026-12-02 runs below. This harness and the check in item 5 pin Slint 1.18.1. Both were run again on Windows on 2026-12-02, after `TabStop` was added to `theme.slint`: the check passes, and the harness draws the theme from before and after that change to byte-identical images. Those images differ from the committed renders, which were left as they are, because the difference does not come from the change. The app itself, which compiles the same `theme.slint`, now builds and passes its tests with Slint 1.19.1 (on Windows, 2026-12-02). To reproduce the renders:

   ```sh
   cd docs/design/slint/harness
   CARGO_TARGET_DIR=../../../../target-ui-design cargo run --offline -- ../renders/slint
   ```

2. **Contrast** was checked by script for every token pair in §3.3 and every overlay colour in §4.
3. **The categorical and overlay palettes** were run through the dataviz skill's `validate_palette.js` (§3.4, §4).
4. **Concept screenshots** were taken with Playwright + Chromium at 1440×900. `results-outcomes-dark.png` shows the dark tokens.
5. **Accessibility of the components.** `docs/design/slint/a11y-check` (stand-alone, like the harness) compiles a test window from the theme with the default `slint` features (the shell's configuration) and drives it through `i-slint-backend-testing`, as the A11 review-flow test will. It checks that each control is exactly one AT node findable by its label (inner texts, keycaps and the inner `TextInput` are hidden), that state is exposed (`enabled`, `item-selected` on nav tabs and rows, `expandable`/`expanded` on group headers, placeholder and value on the search field), and that accessible actions respect `enabled` (a disabled button or icon button ignores the default action). Run `cd docs/design/slint/a11y-check && cargo test --offline`.

### Slint implementation notes (for the shell owner)

- **Global and dark mode.**
  - `import { Theme, … } from "theme.slint";` and set `default-font-family: Theme.font-sans; background: Theme.canvas;` on the window.
  - From Rust: `ui.global::<Theme>().set_dark(…)` and `set_reduce_motion(…)`. Export `Theme` from `app.slint` (`export { Theme }`) so Rust can see it.
- **Fonts** are registered by the `import "assets/fonts/*.ttf"` lines at the top of `theme.slint`. Nothing is loaded at run time.
- **Layout gotcha.** A fixed-width child (`width: 620px`, a row of fixed 12 px bars) caps a layout's *maximum* width. A pane can then refuse to stretch, which leaves a gap at the window edge. Pad with `Rectangle { horizontal-stretch: 1; }` spacers instead of `alignment: center`.
- **`accessible-role` naming.** Inside a component that has a property called `text`, `accessible-role: text;` resolves to the property. The theme always writes `AccessibleRole.text`, etc.
- **No `parent` in a component root.** A component's root bindings cannot use `parent`. That is why `FocusRing` fills its parent and draws an inner rectangle.
- **SVG assets** need Slint's SVG support. The default `slint` features have it. With `EmbedForSoftwareRenderer`, they are rasterised at build time.
- **`accessible-role` must be a constant.** A binding such as `header ? none : list-item` compiles only while every instance sets the condition to a literal, and breaks as soon as one binds it. `TableRow` therefore always has role `list-item` (header rows are never selectable).
- **Headless A11 tests.** The `ElementHandle` API needs the compiler's debug info: `CompilerConfiguration::with_debug_info(true)` in `build.rs` (or `SLINT_EMIT_DEBUG_INFO=1`). Use `i-slint-backend-testing = "=1.19.1"` **without** the `internal` feature: with it, the crates.io package fails to build (it `include_bytes!`s test fonts from Slint's repository). An item can be reported once per element of its inheritance chain by `ElementQuery::find_all`; compare by label or type, not by count.
- **`forbid(unsafe_code)` conflicts with Slint codegen.** Slint 1.19.1 generated code expands `ItemTreeVTable_static!`, which carries `#[allow(unsafe_code)]`. Under a crate-level `#![forbid(unsafe_code)]`, rustc rejects it with E0453. The render harness hit this with Slint 1.18.1 and therefore omits `forbid`.
  - **Resolved in the shell:** `crates/shell-slint/src/lib.rs` uses the audited R6 exception (crate-level `#![deny(unsafe_code)]`, generated code only under `#[allow(unsafe_code)] mod generated { slint::include_modules!(); }`, re-exported as `ui`), and `cargo check -p shell-slint` passes. `main.rs` holds no generated code and keeps `#![forbid(unsafe_code)]`.

---

## 12. Deviations and deferrals

- **Only two of four concepts come from AIDesigner.** The account had 5 credits. One was lost to a client timeout before an editor session existed, and the generation for the third screen was refused once the balance hit zero. Results/outcomes and scan-live were hand-authored on the final tokens. The app icon's concepts came from Figma AI; the final mark was built by hand as vectors, since traced AI output is neither geometric nor fit to small sizes.
- **Exam setup and export have layout specs only** (§9.2, §9.6), no concept renders.
- **Overlay colours don't follow the concepts.** They were re-derived from `#B26B00` and the concept crimson to pass the CVD all-pairs gate on scan grey.
- **Not built in `theme.slint`:** dropdown, toast and virtualised table components. The shell builds them from these tokens. Tooltips are built inside `IconButton`, and floating bars and cards as `FloatingSurface`.
- **The mirrored Arabic UI is P3** (§20.2). Tokens are direction-neutral: logical padding and no left/right-specific colours, except the selection bar, which moves to the inline-start edge when mirroring lands.
