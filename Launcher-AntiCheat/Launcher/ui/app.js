(() => {
  const drawer = document.getElementById('stage-drawer');
  const drawerTitle = document.getElementById('drawer-title');
  const drawerBody = document.getElementById('drawer-body');
  const progressWrap = document.getElementById('progress-wrap');
  const progressStage = document.getElementById('progress-stage');
  const progressPct = document.getElementById('progress-pct');
  const gameBadge = document.getElementById('game-path-badge');

  let selectedIp = '127.0.0.1';
  let cachedServers = [];

  // Background Slideshow (4 clean wallpapers, 8s interval with 1.8s crossfade)
  const slides = Array.from(document.querySelectorAll('.bg-slide'));
  if (slides.length > 1) {
    let slideIdx = 0;
    setInterval(() => {
      slides[slideIdx].classList.remove('active');
      slideIdx = (slideIdx + 1) % slides.length;
      slides[slideIdx].classList.add('active');
    }, 8000);
  }

  // Subtle <1% CPU falling snow particles
  const canvas = document.getElementById('snow-canvas');
  const ctx = canvas.getContext('2d');
  const flakes = Array.from({ length: 48 }, () => ({
    x: Math.random() * window.innerWidth,
    y: Math.random() * window.innerHeight,
    r: 0.8 + Math.random() * 1.6,
    v: 0.4 + Math.random() * 0.8,
  }));

  function resize() { canvas.width = window.innerWidth; canvas.height = window.innerHeight; }
  window.addEventListener('resize', resize);
  resize();

  function drawSnow() {
    ctx.clearRect(0, 0, canvas.width, canvas.height);
    ctx.fillStyle = 'rgba(226, 232, 240, 0.42)';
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
    if (payload.command === 'get_status') {
      handleResponse({ type: 'status', found: true, rootDir: 'Mock/Stalker2' });
    } else if (payload.command === 'refresh_servers') {
      handleResponse({
        type: 'server_list',
        servers: [
          { name: '[EU-Central] Pripyat Hardcore #01', ip: '127.0.0.1', port: 7777, zone: 'Pripyat', players: 74, maxPlayers: 100, tickRate: 60, pingMs: 24 },
          { name: '[EU-West] Duga Radar Squads #02', ip: '127.0.0.1', port: 7778, zone: 'Duga Radar', players: 58, maxPlayers: 100, tickRate: 60, pingMs: 31 },
          { name: '[NA-East] Yanov Winter #03', ip: '127.0.0.1', port: 7779, zone: 'Yanov Station', players: 41, maxPlayers: 100, tickRate: 60, pingMs: 48 },
        ],
      });
    } else if (payload.command === 'install_or_repair') {
      handleResponse({ type: 'progress_event', stage: 'SHA-256 VERIFIED (6/6 FILES)', percent: 100 });
    } else if (payload.command === 'launch_game') {
      handleResponse({ type: 'progress_event', stage: `DEPLOYING TO ${payload.ip}:7777`, percent: 100 });
    }
  }

  function handleResponse(msg) {
    if (msg.type === 'status') {
      gameBadge.textContent = msg.found ? 'GAME: READY' : 'GAME: NOT FOUND';
    } else if (msg.type === 'server_list') {
      cachedServers = msg.servers;
    } else if (msg.type === 'progress_event') {
      progressWrap.classList.remove('hidden');
      progressStage.textContent = msg.stage;
      progressPct.textContent = `${msg.percent}%`;
    }
  }

  function openDrawer(title, htmlContent) {
    drawerTitle.textContent = title;
    drawerBody.innerHTML = htmlContent;
    drawer.classList.remove('is-closed');
    drawer.setAttribute('aria-hidden', 'false');
  }

  function closeDrawer() {
    drawer.classList.add('is-closed');
    drawer.setAttribute('aria-hidden', 'true');
  }

  function openServerDrawer() {
    let html = `<table class="server-table"><thead><tr><th>NODE</th><th>ZONE</th><th>PLAYERS</th><th>PING</th><th></th></tr></thead><tbody>`;
    for (const s of cachedServers) {
      html += `<tr><td>${s.name}</td><td>${s.zone}</td><td class="tabular">${s.players}/${s.maxPlayers}</td><td class="tabular">${s.pingMs}ms</td><td><button class="btn-select" data-ip="${s.ip}">SELECT</button></td></tr>`;
    }
    html += `</tbody></table>`;
    openDrawer('ZONE NODES // LIVE MASTER BROWSER', html);
    drawerBody.querySelectorAll('.btn-select').forEach((btn) => {
      btn.addEventListener('click', () => {
        selectedIp = btn.dataset.ip;
        closeDrawer();
        handleResponse({ type: 'progress_event', stage: `NODE SELECTED: ${selectedIp}`, percent: 100 });
      });
    });
  }

  document.getElementById('btn-close-drawer').addEventListener('click', closeDrawer);
  document.getElementById('btn-verify-nav').addEventListener('click', () => sendBridge({ command: 'install_or_repair' }));
  document.getElementById('btn-quit-nav').addEventListener('click', () => sendWinAction('close'));

  const sendWinAction = (action) => {
    if (window.electronWindow) {
      window.electronWindow.control(action);
    } else if (window.chrome && window.chrome.webview) {
      window.chrome.webview.postMessage(JSON.stringify({ command: `window_${action}` }));
    }
  };
  document.getElementById('btn-win-min').addEventListener('click', () => sendWinAction('minimize'));
  document.getElementById('btn-win-max').addEventListener('click', () => sendWinAction('maximize'));
  document.getElementById('btn-win-close').addEventListener('click', () => sendWinAction('close'));

  document.querySelectorAll('.nav-item[data-tab]').forEach((btn) => {
    btn.addEventListener('click', () => {
      const tab = btn.dataset.tab;
      if (tab === 'deploy') {
        closeDrawer();
        sendBridge({ command: 'launch_game', ip: selectedIp });
      } else if (tab === 'nodes') {
        openServerDrawer();
      } else if (tab === 'settings') {
        openDrawer('LAUNCHER & ENGINE SETTINGS', `
          <div class="settings-rows">
            <div class="setting-row"><span>Game Directory Override</span><span class="tabular" style="color:#C084FC;">AUTO-DETECT</span></div>
            <div class="setting-row"><span>UE 5.5.4 Lumen GI Override</span><span class="tabular" style="color:#FFFFFF;">DISABLED (+45% FPS)</span></div>
            <div class="setting-row"><span>Master Server Endpoint</span><span class="tabular" style="color:#FFFFFF;">127.0.0.1:17770</span></div>
          </div>
        `);
      } else if (tab === 'clan') {
        openDrawer('CLAN MASTER // ZONE SYNDICATE', `
          <p style="color:#A1A1AA;font-size:0.84rem;line-height:1.5;">
            Syndicate Tag: <strong style="color:#FFFFFF;">[CHRN]</strong> &nbsp;|&nbsp; Status: <strong style="color:#C084FC;">ACTIVE</strong><br/>
            Manage clan rosters, dedicated node reservations, and tournament tickets.
          </p>
        `);
      } else if (tab === 'achievements') {
        openDrawer('ACHIEVEMENTS // ZONE HONORS', `
          <div class="settings-rows">
            <div class="setting-row"><span>First Extraction (Pripyat)</span><span class="tabular" style="color:#FFFFFF;">UNLOCKED</span></div>
            <div class="setting-row"><span>Emission Survivor</span><span class="tabular" style="color:#C084FC;">2 / 5</span></div>
            <div class="setting-row"><span>100-Player Lobby Veteran</span><span class="tabular" style="color:#A1A1AA;">LOCKED</span></div>
          </div>
        `);
      } else if (tab === 'contracts') {
        openDrawer('DAILY ZONE CONTRACTS', `
          <p style="color:#A1A1AA;font-size:0.84rem;">Complete daily objectives in active 60Hz servers to earn Syndicate Points.</p>
        `);
      }
    });
  });

  if (window.chrome && window.chrome.webview) {
    window.chrome.webview.addEventListener('message', (e) => handleResponse(JSON.parse(e.data)));
  }

  sendBridge({ command: 'get_status' });
  sendBridge({ command: 'refresh_servers' });
})();
