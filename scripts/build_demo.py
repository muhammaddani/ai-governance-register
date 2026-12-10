"""Package the browser demo from the WebAssembly build and the shared UI."""

import shutil
from pathlib import Path

root = Path(__file__).resolve().parents[1]
output = root / "target" / "pages"
assets = output / "assets"
assets.mkdir(parents=True, exist_ok=True)
wasm = root / "target" / "wasm32-unknown-unknown" / "release" / "ai_governance_register.wasm"
shutil.copyfile(wasm, assets / "register.wasm")
for filename in ("app.js", "styles.css", "sandbox.mjs"):
    shutil.copyfile(root / "web" / filename, assets / filename)
html = (root / "web" / "index.html").read_text(encoding="utf-8")
(output / "index.html").write_text(html.replace('<html lang="id">', '<html lang="id" data-mode="sandbox">', 1), encoding="utf-8")
print(output)
