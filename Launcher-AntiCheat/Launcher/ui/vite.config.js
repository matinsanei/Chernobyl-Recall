import { defineConfig } from 'vite';
import react from '@vitejs/plugin-react';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const __dirname = path.dirname(fileURLToPath(import.meta.url));

function copyLauncherAssets() {
  const mimeTypes = {
    '.png': 'image/png',
    '.jpg': 'image/jpeg',
    '.jpeg': 'image/jpeg',
    '.otf': 'font/otf',
    '.woff2': 'font/woff2',
    '.svg': 'image/svg+xml',
  };

  function makeStaticMiddleware(baseDir) {
    return (req, res, next) => {
      if (req.url && /[?&](import|url|raw|inline)\b/.test(req.url)) {
        return next();
      }
      const cleanPath = (req.url || '/').split('?')[0].replace(/^\/+/, '');
      const filePath = path.resolve(baseDir, cleanPath);
      if (!filePath.startsWith(baseDir) || !fs.existsSync(filePath) || fs.statSync(filePath).isDirectory()) {
        return next();
      }
      const ext = path.extname(filePath).toLowerCase();
      if (mimeTypes[ext]) {
        res.setHeader('Content-Type', mimeTypes[ext]);
      }
      fs.createReadStream(filePath).pipe(res);
    };
  }

  return {
    name: 'copy-launcher-assets',
    configureServer(server) {
      const assetsDir = path.resolve(__dirname, 'assets');
      const playstationDir = path.resolve(__dirname, 'assets/playstation');
      server.middlewares.use('/assets', makeStaticMiddleware(assetsDir));
      server.middlewares.use('/playstation', makeStaticMiddleware(playstationDir));
    },
    closeBundle() {
      const distDir = path.resolve(__dirname, 'dist-ui');
      const assetsSrc = path.resolve(__dirname, 'assets');
      const assetsDest = path.resolve(distDir, 'assets');
      if (fs.existsSync(assetsSrc)) {
        fs.cpSync(assetsSrc, assetsDest, { recursive: true });
      }
      const psSrc = path.resolve(__dirname, 'assets/playstation');
      const psDest = path.resolve(distDir, 'playstation');
      if (fs.existsSync(psSrc)) {
        fs.cpSync(psSrc, psDest, { recursive: true });
      }
    },
  };
}

export default defineConfig({
  plugins: [react(), copyLauncherAssets()],
  base: './',
  publicDir: false,
  server: {
    host: '0.0.0.0',
    port: 3000,
    allowedHosts: true,
    hmr: false,
  },
  build: {
    outDir: 'dist-ui',
    emptyOutDir: true,
  },
});
