# ZipFox website

The download and landing page for ZipFox. Plain HTML and CSS, with a small
TypeScript enhancement (platform detection and a copy button). The page works
without JavaScript; the script only highlights the recommended download and
adds the copy button.

## Files

- `index.html` — the page
- `styles.css` — all styling
- `src/main.ts` — TypeScript source
- `main.js` — compiled output, loaded by `index.html`
- `test/main.test.ts` — tests for the platform detection

The logo and screenshot are referenced with relative paths
(`../assets/zipfox-icon.svg` and `../assets/gui-screenshot.png`), so the page
must be served from inside the repository tree, not copied out on its own.

## Preview locally

Serve the repository root, then open the `website/` path in a browser.
Serving the root matters: the `../assets/` references resolve against it.

```sh
# from the repository root
python3 -m http.server 8000
# then open http://localhost:8000/website/
```

## Rebuild the JavaScript

`main.js` is compiled from `src/main.ts` with Bun:

```sh
# from the repository root
bun build website/src/main.ts --format=iife --outfile website/main.js
```

Commit the rebuilt `main.js` together with any change to `src/main.ts`.

## Run the tests

```sh
# from the repository root
bun test website/test/main.test.ts
```

## Enable GitHub Pages

1. Open the repository on GitHub and go to **Settings → Pages**.
2. Under **Build and deployment**, set **Source** to
   **Deploy from a branch**.
3. Choose the default branch and the **/ (root)** folder, then save.

Serving from the repository root keeps the relative `../assets/` paths
working. Once the deployment finishes, the page is available at:

```text
https://thehackdesk.github.io/ZipFox/website/
```

Note that GitHub Pages branch deployments only offer the repository root or a
`docs/` folder as the source, which is why the root is used here and the page
lives under the `website/` path.
