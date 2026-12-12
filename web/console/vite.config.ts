import { fileURLToPath } from "node:url";
import adapter from "@sveltejs/adapter-static";
import { sveltekit } from "@sveltejs/kit/vite";
import tailwindcss from "@tailwindcss/vite";
import { defineConfig } from "vite";
export default defineConfig({
  resolve: {
    alias: { $lib: fileURLToPath(new URL("./src/shared", import.meta.url)) },
  },
  plugins: [
    tailwindcss(),
    sveltekit({ adapter: adapter({ fallback: "index.html" }) }),
  ],
  server: {
    proxy: {
      // Local reader preview: keep the upstream fixed; only select its Host.
      "^/site-backend/[a-z0-9.-]+/": {
        target: process.env.API_TARGET || "http://127.0.0.1:8080",
        rewrite: (path) => path.replace(/^\/site-backend\/[^/]+/, ""),
        bypass: (request) => {
          const host = request.url?.match(
            /^\/site-backend\/([a-z0-9.-]+)\//,
          )?.[1];
          if (host) request.headers.host = host;
        },
      },
      "/backend": {
        target: process.env.API_TARGET || "http://127.0.0.1:8080",
        rewrite: (path) => path.replace(/^\/backend/, ""),
      },
    },
  },
});
