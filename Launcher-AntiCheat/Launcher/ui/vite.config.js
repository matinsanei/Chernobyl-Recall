import { defineConfig } from 'vite';
import react from '@vitejs/plugin-react';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const __dirname = path.dirname(fileURLToPath(import.meta.url));

function copyLauncherAssets() {
  return {
    name: 'copy-launcher-assets',
    configureServer(server) {
      const assetsDir = path.resolve(__dirname, 'assets');
      server.middlewares.use('/assets', (req, res, next) => {
        const cleanPath = (req.url || '/').split('?')[0].replace(/^\/+/, '');
        const filePath = path.resolve(assetsDir, cleanPath);
        if (!filePath.startsWith(assetsDir) || !fs.existsSync(filePath) || fs.statSync(filePath).isDirectory()) {
          return next();
        }
        const ext = path.extname(filePath).toLowerCase();
        const mimeTypes = {
          '.png': 'image/png',
          '.jpg': 'image/jpeg',
          '.jpeg': 'image/jpeg',
          '.otf': 'font/otf',
          '.woff2': 'font/woff2',
          '.svg': 'image/svg+xml',
        };
        if (mimeTypes[ext]) {
          res.setHeader('Content-Type', mimeTypes[ext]);
        }
        fs.createReadStream(filePath).pipe(res);
      });
    },
    closeBundle() {
      const distDir = path.resolve(__dirname, 'dist-ui');
      const assetsSrc = path.resolve(__dirname, 'assets');
      const assetsDest = path.resolve(distDir, 'assets');
      if (fs.existsSync(assetsSrc)) {
        fs.cpSync(assetsSrc, assetsDest, { recursive: true });
      }
    },
  };
}

export default defineConfig({
  plugins: [react(), copyLauncherAssets()],
  base: './',
  publicDir: false,
  build: {
    outDir: 'dist-ui',
    emptyOutDir: true,
  },
});
