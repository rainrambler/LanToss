# LanToss Website

The English official website — a static, dependency-free single page (no build step).

## Files

| File | Purpose |
| --- | --- |
| `index.html` | The whole page: hero, features, security, how-it-works, screenshots, platforms, download |
| `style.css` | Styling, matching the product's design tokens (`src/web/style.css`) |
| `main.js` | Optional enhancements: mobile menu, hero progress animation, reveal-on-scroll (site works without JS) |
| `assets/` | Favicon and English product screenshots captured from the running app's web UI |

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

All screenshots are taken from the real web UI in English (fresh config defaults aside, switch
via the language picker in the top bar):

```bash
lantoss --web --no-open --config-dir /tmp/lantoss-shots   # serve the UI on http://127.0.0.1:53318
# open the URL, switch the language to English, capture:
#   web-ui.png    – the send view at the top of the page
#   incoming.png  – the incoming-transfer dialog (send with `lantoss send --to 127.0.0.1:53317`)
#   transfers.png – the transfers panel with a pending confirmation
```
