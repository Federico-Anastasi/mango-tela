import { defineConfig } from "vite";
import solid from "vite-plugin-solid";
import { viteSingleFile } from "vite-plugin-singlefile";

// The editor for a chat: one HTML file with its script, styles, fonts and pictures inside, since a host shows an MCP
// App from that one document. `build.rs` runs it and gives the version.
export default defineConfig({
  plugins: [solid(), viteSingleFile()],
  define: { TELA_VERSION: JSON.stringify(process.env.TELA_VERSION ?? "0.0.0") },
  build: {
    outDir: "dist-chat",
    emptyOutDir: true,
    rollupOptions: { input: "chat.html" },
  },
});
