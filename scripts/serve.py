#!/usr/bin/env python3
"""Serves web/ with the headers that shared memory needs. Usage: serve.py [port] [--pages]

--pages serves like GitHub Pages instead: without those headers, under /ProceduralVRUniverse/,
from the copy of web/ that would be published."""
import functools, http.server, pathlib, subprocess, sys

args = [a for a in sys.argv[1:] if a != "--pages"]
pages = len(args) < len(sys.argv) - 1
base = "/ProceduralVRUniverse/" if pages else "/"

class Handler(http.server.SimpleHTTPRequestHandler):
    def translate_path(self, path):
        # Anything outside the sub-path must fail here, as it would on GitHub Pages.
        return super().translate_path(path[len(base) - 1:] if path.startswith(base) else "/outside-the-site")
    def end_headers(self):
        if not pages:
            self.send_header("Cross-Origin-Opener-Policy", "same-origin")
            self.send_header("Cross-Origin-Embedder-Policy", "require-corp")
        self.send_header("Cache-Control", "no-store")
        super().end_headers()

port = int(args[0]) if args else 8080
root = pathlib.Path(__file__).resolve().parent.parent / ("_site" if pages else "web")
if pages:
    subprocess.run(["sh", str(root.parent / "scripts/stamp-web.sh"), "_site", "local"], check=True)
print(f"http://localhost:{port}{base}")
http.server.ThreadingHTTPServer(("127.0.0.1", port), functools.partial(Handler, directory=root)).serve_forever()
