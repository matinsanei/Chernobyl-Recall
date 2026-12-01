(() => {
  const tbody = document.getElementById('server-tbody');
  const stageEl = document.getElementById('progress-stage');
  const pctEl = document.getElementById('progress-pct');
  const fillEl = document.getElementById('progress-fill');
  const gameBadge = document.getElementById('game-path-badge');

  let selectedIp = '127.0.0.1';

  // Subtle <1% CPU falling snow particles
  const canvas = document.getElementById('snow-canvas');
  const ctx = canvas.getContext('2d');
  const flakes = Array.from({ length: 42 }, () => ({
    x: Math.random() * window.innerWidth,
    y: Math.random() * window.innerHeight,
    r: 0.8 + Math.random() * 1.6,
    v: 0.4 + Math.random() * 0.8,
  }));

  function resizeCanvas() {
    canvas.width = window.innerWidth;
    canvas.height = window.innerHeight;
  }
  window.addEventListener('resize', resizeCanvas);
  resizeCanvas();

  function drawSnow() {
    ctx.clearRect(0, 0, canvas.width, canvas.height);
    ctx.fillStyle = 'rgba(226, 232, 240, 0.45)';
    for (const f of flakes) {
      ctx.beginPath();
      ctx.arc(f.x, f.y, f.r, 0, Math.PI * 2);
      ctx.fill();
      f.y += f.v;
      f.x += Math.sin(f.y * 0.01) * 0.25;
      if (f.y > canvas.height) { f.y = -4; f.x = Math.random() * canvas.width; }
    }
    requestAnimationFrame(drawSnow);
  }
  requestAnimationFrame(drawSnow);

  function sendBridge(payload) {
    if (window.chrome && window.chrome.webview) {
      window.chrome.webview.postMessage(JSON.stringify(payload));
      return;
    }
    // Offline browser preview fallback
    if (payload.command === 'get_status') {
      handleBridgeResponse({ type: 'status', found: true, rootDir: 'Mock/Stalker2' });
    } else if (payload.command === 'refresh_servers') {
      handleBridgeResponse({
        type: 'server_list',
        servers: [
          { name: '[EU-Central] Pripyat Hardcore #01', ip: '127.0.0.1', port: 7777, zone: 'Pripyat', players: 74, maxPlayers: 100, tickRate: 60, pingMs: 24 },
          { name: '[EU-West] Duga Radar Squads #02', ip: '127.0.0.1', port: 7778, zone: 'Duga Radar', players: 58, maxPlayers: 100, tickRate: 60, pingMs: 31 },
        ],
      });
    } else if (payload.command === 'install_or_repair') {
      handleBridgeResponse({ type: 'progress_event', stage: 'SHA-256 Verified (6/6 files)', percent: 100 });
    } else if (payload.command === 'launch_game') {
      handleBridgeResponse({ type: 'progress_event', stage: `SESSION READY -> ${payload.ip}`, percent: 100 });
    }
  }

  function handleBridgeResponse(msg) {
    if (msg.type === 'status') {
      gameBadge.textContent = msg.found ? `GAME: READY` : 'GAME: NOT FOUND';
    } else if (msg.type === 'server_list') {
      tbody.innerHTML = '';
      for (const s of msg.servers) {
        const tr = document.createElement('tr');
        tr.innerHTML = `
          <td>${s.name}</td>
          <td>${s.zone}</td>
          <td>${s.players}/${s.maxPlayers}</td>
          <td>${s.tickRate}Hz</td>
          <td>${s.pingMs}ms</td>
          <td><button class="btn btn-secondary btn-join">SELECT</button></td>`;
        tr.querySelector('.btn-join').addEventListener('click', () => {
          selectedIp = s.ip;
          stageEl.textContent = `TARGET: ${s.name}`;
        });
        tbody.appendChild(tr);
      }
    } else if (msg.type === 'progress_event') {
      stageEl.textContent = msg.stage;
      pctEl.textContent = `${msg.percent}%`;
      fillEl.style.width = `${msg.percent}%`;
    }
  }

  if (window.chrome && window.chrome.webview) {
    window.chrome.webview.addEventListener('message', (e) => handleBridgeResponse(JSON.parse(e.data)));
  }

  document.getElementById('btn-refresh').addEventListener('click', () => sendBridge({ command: 'refresh_servers' }));
  document.getElementById('btn-verify').addEventListener('click', () => sendBridge({ command: 'install_or_repair' }));
  document.getElementById('btn-deploy').addEventListener('click', () => sendBridge({ command: 'launch_game', ip: selectedIp }));

  sendBridge({ command: 'get_status' });
  sendBridge({ command: 'refresh_servers' });
})();
