import http from 'node:http';
import fs from 'node:fs';
import path from 'node:path';
import { createRequire } from 'node:module';
import { fileURLToPath, pathToFileURL } from 'node:url';
import express from 'express';
import { WebSocketServer } from 'ws';
import { createControlPlaneStore } from './controlPlaneStore.mjs';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const UI_ROOT = path.resolve(__dirname, 'Launcher-AntiCheat/Launcher/ui');
const DIST_DIR = path.resolve(UI_ROOT, 'dist-ui');
const PORT = Number(process.env.PORT || 3000);
const HOST = process.env.HOST || '0.0.0.0';
const IS_PROD = process.env.NODE_ENV === 'production';

function extractBearer(req) {
  const header = req.headers.authorization || '';
  if (header.toLowerCase().startsWith('bearer ')) {
    return header.slice(7).trim();
  }
  return '';
}

async function startServer() {
  const app = express();
  const store = createControlPlaneStore();

  app.use(express.json({ limit: '1mb' }));

  // WebSocket client tracking per chat channel
  const wsSubscriptions = new Map(); // WebSocket -> { channel_type, channel_id }

  function broadcastChat(msg) {
    const serialized = JSON.stringify(msg);
    for (const [socket, sub] of wsSubscriptions.entries()) {
      if (
        socket.readyState === 1 &&
        sub.channel_type === msg.channel_type &&
        sub.channel_id === msg.channel_id
      ) {
        socket.send(serialized);
      }
    }
  }

  // Health & readiness endpoints
  app.get(['/health', '/healthz', '/readyz'], (_req, res) => {
    res.json({
      status: 'OPERATIONAL',
      service: 'Chernobyl: Recall Control-Plane (Node.js Local Emulation)',
      timestamp: new Date().toISOString(),
    });
  });

  // Auth endpoints
  app.post('/api/auth/register', (req, res) => {
    const result = store.register(req.body || {});
    if (result.error) return res.status(result.error.status).json({ error: result.error.message });
    return res.json(result.data);
  });

  app.post('/api/auth/login', (req, res) => {
    const result = store.login(req.body || {});
    if (result.error) return res.status(result.error.status).json({ error: result.error.message });
    return res.json(result.data);
  });

  app.get('/api/auth/me', (req, res) => {
    const account = store.getAccountFromToken(extractBearer(req));
    if (!account) return res.status(401).json({ error: 'INVALID_SESSION' });
    return res.json(account);
  });

  // Servers & Clans endpoints
  app.get('/api/servers/list', (_req, res) => {
    res.json(store.listServers());
  });

  app.get('/api/clans/list', (_req, res) => {
    res.json(store.listClans());
  });

  app.post('/api/clans/create', (req, res) => {
    const result = store.createClan(extractBearer(req), req.body || {});
    if (result.error) return res.status(result.error.status).json({ error: result.error.message });
    return res.json(result.data);
  });

  app.post('/api/clans/join', (req, res) => {
    const result = store.joinClan(extractBearer(req), req.body?.clan_id);
    if (result.error) return res.status(result.error.status).json({ error: result.error.message });
    return res.json(result.data);
  });

  app.post('/api/clans/leave', (req, res) => {
    const result = store.leaveClan(extractBearer(req));
    if (result.error) return res.status(result.error.status).json({ error: result.error.message });
    return res.json(result.data);
  });

  // Matchmaking endpoints
  app.post('/api/matchmaking/queue', (req, res) => {
    const result = store.enqueueMatchmaking(req.body || {});
    if (result.error) return res.status(result.error.status).json({ error: result.error.message });
    return res.json(result.data);
  });

  app.get('/api/matchmaking/status', (req, res) => {
    const accountId = String(req.query.account_id || '');
    return res.json(store.getMatchmakingStatus(accountId));
  });

  app.post('/api/matchmaking/cancel', (req, res) => {
    const accountId = String(req.body?.account_id || '');
    return res.json(store.cancelMatchmaking(accountId));
  });

  // Loadout endpoints
  app.get('/api/loadout/get', (req, res) => {
    const accountId = String(req.query.account_id || 'guest');
    return res.json(store.getLoadout(accountId));
  });

  app.post('/api/loadout/save', (req, res) => {
    const result = store.saveLoadout(req.body || {});
    if (result.error) return res.status(result.error.status).json({ error: result.error.message });
    return res.json(result.data);
  });

  // Anti-cheat endpoints
  app.post('/api/anticheat/attest', (req, res) => {
    const result = store.attestAntiCheat(extractBearer(req), req.body || {});
    if (result.error) return res.status(result.error.status).json({ error: result.error.message });
    return res.json(result.data);
  });

  app.get('/api/anticheat/flags', (_req, res) => {
    res.json(store.getAntiCheatFlags(50));
  });

  // Chat endpoints
  app.get('/api/chat/messages', (req, res) => {
    const channelType = String(req.query.channel_type || 'GLOBAL');
    const channelId = String(req.query.channel_id || 'zone-global');
    const limit = Number(req.query.limit || 30);
    res.json(store.getChatMessages(channelType, channelId, limit));
  });

  app.post('/api/chat/send', (req, res) => {
    const result = store.sendChatMessage(req.body || {});
    if (result.error) return res.status(result.error.status).json({ error: result.error.message });
    broadcastChat(result.data);
    return res.json(result.data);
  });

  // Frontend serving: Vite middleware in dev, static dist-ui in production
  if (IS_PROD && fs.existsSync(path.join(DIST_DIR, 'index.html'))) {
    app.use(express.static(DIST_DIR));
    app.get('*', (_req, res) => {
      res.sendFile(path.join(DIST_DIR, 'index.html'));
    });
  } else {
    const uiRequire = createRequire(path.join(UI_ROOT, 'package.json'));
    const viteEntry = uiRequire.resolve('vite');
    const { createServer: createViteServer } = await import(pathToFileURL(viteEntry).href);
    const vite = await createViteServer({
      configFile: path.resolve(UI_ROOT, 'vite.config.js'),
      root: UI_ROOT,
      server: {
        middlewareMode: true,
        hmr: false,
      },
      appType: 'spa',
    });
    app.use(vite.middlewares);
  }

  const httpServer = http.createServer(app);
  const wss = new WebSocketServer({ noServer: true });

  httpServer.on('upgrade', (request, socket, head) => {
    const url = new URL(request.url || '/', `http://${request.headers.host || 'localhost'}`);
    if (url.pathname === '/ws/chat') {
      wss.handleUpgrade(request, socket, head, (ws) => {
        const channel_type = url.searchParams.get('channel_type') || 'GLOBAL';
        const channel_id = url.searchParams.get('channel_id') || 'zone-global';
        wsSubscriptions.set(ws, { channel_type, channel_id });

        ws.on('message', (raw) => {
          try {
            const data = JSON.parse(String(raw));
            if (data?.type === 'subscribe' && data.channel_type && data.channel_id) {
              wsSubscriptions.set(ws, {
                channel_type: String(data.channel_type),
                channel_id: String(data.channel_id),
              });
            }
          } catch {
            // ignore malformed ws client frame
          }
        });

        ws.on('close', () => {
          wsSubscriptions.delete(ws);
        });
      });
    } else {
      socket.destroy();
    }
  });

  httpServer.listen(PORT, HOST, () => {
    console.log(`Chernobyl: Recall Launcher running at http://${HOST}:${PORT}`);
  });
}

startServer().catch((err) => {
  console.error('Failed to start Chernobyl: Recall server:', err);
  process.exit(1);
});
