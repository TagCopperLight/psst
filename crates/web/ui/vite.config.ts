import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";

import preact from "@preact/preset-vite";
import { defineConfig, type Plugin } from "vite";

const PUBLIC = ["wordmark.svg", "icon.svg", "manifest.webmanifest"];
const LATIN = /-latin-(wght|400)-\w+-[\w-]+\.woff2$/;

const shell = (): Plugin => ({
  name: "shell",
  enforce: "post",
  generateBundle(_, bundle) {
    const worker = bundle["sw.js"];
    if (worker?.type !== "chunk") throw new Error("the service worker is missing");
    const built = Object.values(bundle)
      .map((file) => file.fileName)
      .filter((name) => /^assets\/.*\.(js|css)$/.test(name) || LATIN.test(name));
    const version = createHash("sha256");
    for (const name of built) version.update(name);
    for (const name of ["index.html", ...PUBLIC.map((name) => `public/${name}`)]) version.update(readFileSync(name));
    const files = ["/", ...[...PUBLIC, ...built].map((name) => `/${name}`)];
    worker.code = worker.code.replaceAll("__SHELL__", JSON.stringify({ version: version.digest("hex").slice(0, 12), files }));
  },
});

export default defineConfig({
  plugins: [preact(), shell()],
  build: {
    rollupOptions: {
      input: { app: "index.html", sw: "src/sw.ts" },
      output: {
        entryFileNames: (chunk) => (chunk.name === "sw" ? "sw.js" : "assets/[name]-[hash].js"),
      },
    },
  },
});
