import react from "@vitejs/plugin-react";
import { defineConfig } from "vite";

export default defineConfig({
  plugins: [react()],
  server: { port: 1420, strictPort: true },
  // Never inline fonts as data URIs: the CSP only allows our own files.
  build: { target: "safari15", assetsInlineLimit: 0 },
});
