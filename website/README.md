# LanToss Website

The English official website — a static, dependency-free single page (no build step).

## Files

| File | Purpose |
| --- | --- |
| `index.html` | The whole page: hero, features, security, how-it-works, screenshots, platforms, download |
| `style.css` | Styling, matching the product's design tokens (`src/web/style.css`) |
| `main.js` | Optional enhancements: mobile menu, hero progress animation, reveal-on-scroll (site works without JS) |
| `assets/` | Favicon and product screenshots copied from `src/web/` and `docs/` |

## Preview locally

```bash
python3 -m http.server 8000 --directory website
# open http://localhost:8000
```

## Deploy (GitHub Pages)

All asset paths are relative, so the site works at a repository subpath:

```bash
# Settings → Pages → Deploy from branch → main → /website
```

or with a workflow using `actions/upload-pages-artifact` with `path: website`.

## Updating screenshots

If `docs/*.png` change, re-copy them:

```bash
cp docs/native-ui.png docs/android-ui.png docs/native-incoming.png website/assets/
```
