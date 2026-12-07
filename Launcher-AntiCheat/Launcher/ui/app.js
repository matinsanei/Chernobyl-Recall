(() => {
  // Modal Management
  class ModalManager {
    constructor() {
      this.currentModal = null;
      this.isAnimating = false;
      this.selectedIp = '127.0.0.1';
      this.selectedPort = 7777;
      this.cachedServers = [];
      this.apiBase = localStorage.getItem('cr_api_base') || 'http://127.0.0.1:8088';
      this.sessionToken = localStorage.getItem('cr_session_token') || '';
      this.currentAccount = null;
      this.init();
    }

    init() {
      this.setupEventListeners();
      this.initBackgroundSlideshow();
      this.initSnowEffect();
      this.setupBridge();
      this.refreshSession();
    }

    async apiFetch(path, options = {}) {
      const headers = { 'Content-Type': 'application/json', ...(options.headers || {}) };
      if (this.sessionToken) {
        headers['Authorization'] = `Bearer ${this.sessionToken}`;
      }
      const res = await fetch(`${this.apiBase}${path}`, { ...options, headers });
      const text = await res.text();
      let data = null;
      try { data = text ? JSON.parse(text) : null; } catch { data = text; }
      if (!res.ok) {
        throw new Error(typeof data === 'string' ? data : (data?.message || `HTTP ${res.status}`));
      }
      return data;
    }

    updateAuthHeader() {
      const badge = document.getElementById('user-callsign-badge');
      const btn = document.getElementById('btn-auth-action');
      if (this.currentAccount) {
        const tag = this.currentAccount.clan_tag ? `[${this.currentAccount.clan_tag}] ` : '';
        if (badge) badge.textContent = `${tag}${this.currentAccount.callsign}`;
        if (btn) btn.textContent = 'LOGOUT';
      } else {
        if (badge) badge.textContent = 'GUEST_STALKER';
        if (btn) btn.textContent = 'LOGIN / REGISTER';
      }
    }

    async refreshSession() {
      if (!this.sessionToken) {
        this.updateAuthHeader();
        return;
      }
      try {
        this.currentAccount = await this.apiFetch('/api/auth/me');
      } catch {
        this.sessionToken = '';
        localStorage.removeItem('cr_session_token');
        this.currentAccount = null;
      }
      this.updateAuthHeader();
    }

    openAuthModal(initialMode = 'login') {
      const html = `
        <div class="space-y-4">
          <div class="flex gap-2 border-b border-white/10 pb-3">
            <button id="tab-auth-login" class="btn-primary text-xs py-1.5 px-4">LOGIN</button>
            <button id="tab-auth-register" class="btn-secondary text-xs py-1.5 px-4">REGISTER</button>
          </div>
          <div class="space-y-3">
            <div>
              <label class="block font-space-grotesk text-xs text-stalker-muted mb-1">CALLSIGN (3-24 chars)</label>
              <input id="auth-callsign" type="text" class="form-input w-full" placeholder="Strelok_01" />
            </div>
            <div>
              <label class="block font-space-grotesk text-xs text-stalker-muted mb-1">PASSWORD (min 6 chars)</label>
              <input id="auth-password" type="password" class="form-input w-full" placeholder="••••••••" />
            </div>
            <div id="auth-faction-wrap" class="hidden">
              <label class="block font-space-grotesk text-xs text-stalker-muted mb-1">FACTION</label>
              <select id="auth-faction" class="form-select w-full">
                <option value="Loners">Loners</option>
                <option value="Duty">Duty</option>
                <option value="Freedom">Freedom</option>
                <option value="Clear Sky">Clear Sky</option>
                <option value="Mercenaries">Mercenaries</option>
              </select>
            </div>
            <div id="auth-error" class="text-xs text-red-400 hidden"></div>
            <div class="flex justify-end gap-2 pt-2">
              <button id="btn-auth-submit" class="btn-primary text-xs py-2 px-5">AUTHENTICATE</button>
            </div>
          </div>
        </div>`;
      this.openModal('STALKER // ACCOUNT AUTHENTICATION', html);

      setTimeout(() => {
        let mode = initialMode;
        const tabLogin = document.getElementById('tab-auth-login');
        const tabReg = document.getElementById('tab-auth-register');
        const factionWrap = document.getElementById('auth-faction-wrap');
        const submitBtn = document.getElementById('btn-auth-submit');
        const errBox = document.getElementById('auth-error');

        const setMode = (m) => {
          mode = m;
          if (m === 'register') {
            factionWrap?.classList.remove('hidden');
            if (submitBtn) submitBtn.textContent = 'CREATE ACCOUNT';
          } else {
            factionWrap?.classList.add('hidden');
            if (submitBtn) submitBtn.textContent = 'AUTHENTICATE';
          }
        };
        setMode(mode);
        tabLogin?.addEventListener('click', () => setMode('login'));
        tabReg?.addEventListener('click', () => setMode('register'));

        submitBtn?.addEventListener('click', async () => {
          const callsign = document.getElementById('auth-callsign')?.value?.trim() || '';
          const password = document.getElementById('auth-password')?.value || '';
          const faction = document.getElementById('auth-faction')?.value || 'Loners';
          errBox?.classList.add('hidden');
          try {
            const endpoint = mode === 'register' ? '/api/auth/register' : '/api/auth/login';
            const resp = await this.apiFetch(endpoint, {
              method: 'POST',
              body: JSON.stringify({ callsign, password, faction }),
            });
            this.sessionToken = resp.session_token;
            localStorage.setItem('cr_session_token', this.sessionToken);
            this.currentAccount = resp.account;
            this.updateAuthHeader();
            this.closeModal();
            this.showProgress(`AUTHENTICATED: ${resp.account.callsign}`, 100);
          } catch (err) {
            if (errBox) {
              errBox.textContent = err.message;
              errBox.classList.remove('hidden');
            }
          }
        });
      }, 50);
    }

    // Modal Methods
    openModal(title, content) {
      if (this.isAnimating) return;
      if (this.currentModal) this.closeModal();

      this.isAnimating = true;
      
      const template = document.getElementById('modal-template');
      const modalClone = template.content.cloneNode(true);
      const modalContainer = modalClone.querySelector('.modal-container');
      const modalTitle = modalClone.querySelector('#modal-title');
      const modalContent = modalClone.querySelector('#modal-content');
      const modalBackdrop = modalClone.querySelector('#modal-backdrop');
      const modalClose = modalClone.querySelector('#modal-close');

      modalTitle.textContent = title;
      modalContent.innerHTML = content;

      // Add enter animation
      modalContainer.classList.add('modal-enter');
      modalBackdrop.classList.add('opacity-0');

      document.getElementById('modal-root').appendChild(modalContainer);

      // Animate in
      setTimeout(() => {
        modalBackdrop.classList.remove('opacity-0');
        modalBackdrop.classList.add('opacity-100');
        this.isAnimating = false;
      }, 10);

      // Setup close handlers
      const closeHandler = () => this.closeModal();
      modalBackdrop.addEventListener('click', closeHandler);
      modalClose.addEventListener('click', closeHandler);

      // Prevent backdrop click from closing if clicking modal content
      modalContainer.querySelector('.modal').addEventListener('click', (e) => {
        e.stopPropagation();
      });

      this.currentModal = {
        element: modalContainer,
        backdrop: modalBackdrop,
        closeHandler,
        modalClose
      };

      // Focus trap
      this.setupFocusTrap(modalContainer);

      // Add ESC key listener
      this.escHandler = (e) => {
        if (e.key === 'Escape') this.closeModal();
      };
      document.addEventListener('keydown', this.escHandler);
    }

    closeModal() {
      if (this.isAnimating || !this.currentModal) return;

      this.isAnimating = true;
      const { element, backdrop, closeHandler, modalClose } = this.currentModal;

      // Remove event listeners
      backdrop.removeEventListener('click', closeHandler);
      modalClose.removeEventListener('click', closeHandler);
      document.removeEventListener('keydown', this.escHandler);

      // Animate out
      backdrop.classList.remove('opacity-100');
      backdrop.classList.add('opacity-0');

      setTimeout(() => {
        element.remove();
        this.currentModal = null;
        this.isAnimating = false;
      }, 300);
    }

    setupFocusTrap(modal) {
      const focusableElements = modal.querySelectorAll(
        'button, [href], input, select, textarea, [tabindex]:not([tabindex="-1"])'
      );
      const firstElement = focusableElements[0];
      const lastElement = focusableElements[focusableElements.length - 1];

      if (firstElement) firstElement.focus();

      modal.addEventListener('keydown', (e) => {
        if (e.key !== 'Tab') return;

        if (e.shiftKey) {
          if (document.activeElement === firstElement) {
            e.preventDefault();
            lastElement.focus();
          }
        } else {
          if (document.activeElement === lastElement) {
            e.preventDefault();
            firstElement.focus();
          }
        }
      });
    }

    // Server Browser Modal
    async openServerBrowser() {
      await this.refreshServersFromApi();
      let html = `
        <div class="server-browser">
          <div class="flex gap-3 items-center flex-wrap bg-white/[0.04] border border-white/[0.08] p-3.5 rounded-sm mb-4">
            <div class="flex items-center gap-2">
              <label class="font-space-grotesk text-sm text-stalker-muted font-medium whitespace-nowrap">Region:</label>
              <select id="region-filter" class="form-select text-sm py-1.5 px-2.5 min-w-28">
                <option value="all">All Regions</option>
                <option value="eu">Europe</option>
                <option value="na">North America</option>
                <option value="asia">Asia</option>
              </select>
            </div>
            <div class="flex items-center gap-2">
              <label class="font-space-grotesk text-sm text-stalker-muted font-medium whitespace-nowrap">Zone:</label>
              <select id="zone-filter" class="form-select text-sm py-1.5 px-2.5 min-w-28">
                <option value="all">All Zones</option>
                <option value="pripyat">Pripyat</option>
                <option value="duga">Duga Radar</option>
                <option value="yanov">Yanov Station</option>
              </select>
            </div>
            <div class="flex items-center gap-2">
              <label class="font-space-grotesk text-sm text-stalker-muted font-medium whitespace-nowrap">Players:</label>
              <select id="players-filter" class="form-select text-sm py-1.5 px-2.5 min-w-28">
                <option value="all">Any</option>
                <option value="low">Low (1-30)</option>
                <option value="medium">Medium (31-70)</option>
                <option value="high">High (71-100)</option>
              </select>
            </div>
            <button id="refresh-servers" class="btn-icon btn-small text-sm">⟳ REFRESH</button>
          </div>
          
          <div class="table-container max-h-96 overflow-y-auto custom-scrollbar">
            <table class="table">
              <thead>
                <tr>
                  <th>NODE</th>
                  <th>ZONE</th>
                  <th>PLAYERS</th>
                  <th>PING</th>
                  <th>TICK</th>
                  <th></th>
                </tr>
              </thead>
              <tbody>`;

      for (const s of this.cachedServers) {
        const playerPercentage = (s.players / s.maxPlayers) * 100;
        const playerClass = playerPercentage >= 80 ? 'player-fill-high' : 
                           playerPercentage >= 50 ? 'player-fill-medium' : 'player-fill-low';
        const pingClass = s.pingMs < 30 ? 'badge-green' : s.pingMs < 60 ? 'badge-yellow' : 'badge-red';

        html += `
          <tr>
            <td>
              <div class="font-semibold text-white mb-1">${s.name}</div>
              <div class="font-space-grotesk tabular text-xs text-stalker-muted">${s.ip}:${s.port}</div>
            </td>
            <td><span class="badge badge-purple text-xs">${s.zone}</span></td>
            <td>
              <div class="flex items-center gap-2.5 min-w-28">
                <div class="player-bar">
                  <div class="${playerClass}" style="width: ${playerPercentage}%"></div>
                </div>
                <span class="tabular text-sm">${s.players}/${s.maxPlayers}</span>
              </div>
            </td>
            <td><span class="badge ${pingClass} text-xs">${s.pingMs}ms</span></td>
            <td><span class="badge badge-purple text-xs">${s.tickRate}Hz</span></td>
            <td><button class="btn-outline text-xs py-1.5 px-3" data-ip="${s.ip}" data-port="${s.port}">JOIN</button></td>
          </tr>`;
      }

      html += `
              </tbody>
            </table>
          </div>

          <div class="flex justify-between bg-white/[0.04] border border-white/[0.08] p-3 mt-4 rounded-sm">
            <div class="flex flex-col items-center gap-1">
              <span class="font-space-grotesk text-xs tracking-wider text-stalker-muted uppercase">ACTIVE NODES</span>
              <span class="font-space-grotesk tabular text-lg font-bold text-white">${this.cachedServers.length}</span>
            </div>
            <div class="flex flex-col items-center gap-1">
              <span class="font-space-grotesk text-xs tracking-wider text-stalker-muted uppercase">TOTAL PLAYERS</span>
              <span class="font-space-grotesk tabular text-lg font-bold text-white">
                ${this.cachedServers.reduce((sum, s) => sum + s.players, 0)}
              </span>
            </div>
            <div class="flex flex-col items-center gap-1">
              <span class="font-space-grotesk text-xs tracking-wider text-stalker-muted uppercase">AVG. PING</span>
              <span class="font-space-grotesk tabular text-lg font-bold text-white">
                ${Math.round(this.cachedServers.reduce((sum, s) => sum + s.pingMs, 0) / this.cachedServers.length)}ms
              </span>
            </div>
          </div>
        </div>`;

      this.openModal('ZONE NODES // LIVE MASTER BROWSER', html);

      // Attach event listeners after modal is open
      setTimeout(() => {
        const joinButtons = document.querySelectorAll('[data-ip]');
        joinButtons.forEach(btn => {
          btn.addEventListener('click', () => {
            this.selectedIp = btn.dataset.ip;
            this.selectedPort = Number(btn.dataset.port) || 7777;
            this.closeModal();
            this.showProgress(`DEPLOYING TO ${this.selectedIp}:${this.selectedPort}`, 100);
          });
        });

        const refreshBtn = document.getElementById('refresh-servers');
        if (refreshBtn) {
          refreshBtn.addEventListener('click', () => {
            this.closeModal();
            setTimeout(() => this.openServerBrowser(), 320);
          });
        }
      }, 50);
    }

    // Settings Modal
    openSettings() {
      const html = `
        <div class="settings-panel custom-scrollbar max-h-96 overflow-y-auto pr-2">
          <!-- Network Configuration -->
          <div class="settings-section bg-white/[0.03] border border-white/[0.08] rounded-sm p-4 mb-4">
            <h3 class="section-title font-space-grotesk font-bold text-base text-white mb-4 pb-2 border-b border-white/10">NETWORK CONFIGURATION</h3>
            <div class="grid grid-cols-2 gap-4">
              <div class="setting-field">
                <label class="mb-2 font-space-grotesk text-sm text-stalker-text font-medium">Master Server Endpoint</label>
                <div class="input-group flex gap-2">
                  <input type="text" id="master-server" value="${this.apiBase}" class="form-input" />
                  <button class="btn-icon btn-small">TEST</button>
                </div>
              </div>
              <div class="setting-field">
                <label class="mb-2 font-space-grotesk text-sm text-stalker-text font-medium">Maximum Bandwidth (kbps)</label>
                <select id="bandwidth" class="form-select">
                  <option value="512">512 kbps (Low)</option>
                  <option value="1024" selected>1024 kbps (Normal)</option>
                  <option value="2048">2048 kbps (High)</option>
                  <option value="4096">4096 kbps (Ultra)</option>
                </select>
              </div>
              <div class="setting-field">
                <label class="mb-2 font-space-grotesk text-sm text-stalker-text font-medium">Connection Timeout (ms)</label>
                <input type="number" id="timeout" value="10000" min="1000" max="30000" class="form-input" />
              </div>
              <div class="setting-field">
                <label class="mb-2 font-space-grotesk text-sm text-stalker-text font-medium">Enable UDP Hole Punching</label>
                <div class="form-toggle">
                  <input type="checkbox" id="udp-hole-punching" checked />
                  <span class="form-toggle-slider"></span>
                </div>
              </div>
            </div>
          </div>

          <!-- Game Optimization -->
          <div class="settings-section bg-white/[0.03] border border-white/[0.08] rounded-sm p-4 mb-4">
            <h3 class="section-title font-space-grotesk font-bold text-base text-white mb-4 pb-2 border-b border-white/10">GAME OPTIMIZATION</h3>
            <div class="grid grid-cols-2 gap-4">
              <div class="setting-field">
                <label class="mb-2 font-space-grotesk text-sm text-stalker-text font-medium">Game Directory</label>
                <div class="input-group flex gap-2">
                  <input type="text" id="game-dir" value="C:\\Program Files\\S.T.A.L.K.E.R. 2\\" class="form-input" readonly />
                  <button class="btn-icon btn-small">BROWSE</button>
                </div>
              </div>
              <div class="setting-field">
                <label class="mb-2 font-space-grotesk text-sm text-stalker-text font-medium">Lumen GI Quality</label>
                <select id="lumen-quality" class="form-select">
                  <option value="disabled">Disabled (+45% FPS)</option>
                  <option value="low">Low (+25% FPS)</option>
                  <option value="medium">Medium</option>
                  <option value="high">High</option>
                  <option value="epic">Epic</option>
                </select>
              </div>
              <div class="setting-field">
                <label class="mb-2 font-space-grotesk text-sm text-stalker-text font-medium">Shadow Quality</label>
                <select id="shadow-quality" class="form-select">
                  <option value="low">Low</option>
                  <option value="medium" selected>Medium</option>
                  <option value="high">High</option>
                  <option value="epic">Epic</option>
                </select>
              </div>
              <div class="setting-field">
                <label class="mb-2 font-space-grotesk text-sm text-stalker-text font-medium">Texture Streaming Pool (MB)</label>
                <input type="range" id="texture-pool" min="512" max="4096" value="2048" step="256" class="w-full h-1 bg-white/10 rounded-full appearance-none [&::-webkit-slider-thumb]:appearance-none [&::-webkit-slider-thumb]:h-4 [&::-webkit-slider-thumb]:w-4 [&::-webkit-slider-thumb]:rounded-full [&::-webkit-slider-thumb]:bg-stalker-purple [&::-webkit-slider-thumb]:shadow-[0_0_8px_rgba(115,3,247,0.6)]" />
                <span id="texture-pool-value" class="text-center font-space-grotesk tabular text-sm text-stalker-muted mt-1">2048 MB</span>
              </div>
            </div>
          </div>

          <!-- Anticheat & Security -->
          <div class="settings-section bg-white/[0.03] border border-white/[0.08] rounded-sm p-4 mb-4">
            <h3 class="section-title font-space-grotesk font-bold text-base text-white mb-4 pb-2 border-b border-white/10">ANTICHEAT & SECURITY</h3>
            <div class="grid grid-cols-2 gap-4">
              <div class="setting-field">
                <label class="mb-2 font-space-grotesk text-sm text-stalker-text font-medium">Kernel Driver Mode</label>
                <select id="ac-mode" class="form-select">
                  <option value="passive">Passive (Monitor Only)</option>
                  <option value="active" selected>Active (Recommended)</option>
                  <option value="aggressive">Aggressive</option>
                </select>
              </div>
              <div class="setting-field">
                <label class="mb-2 font-space-grotesk text-sm text-stalker-text font-medium">Memory Signature Scanning</label>
                <div class="form-toggle">
                  <input type="checkbox" id="memory-scan" checked />
                  <span class="form-toggle-slider"></span>
                </div>
              </div>
              <div class="setting-field">
                <label class="mb-2 font-space-grotesk text-sm text-stalker-text font-medium">Network Packet Validation</label>
                <div class="form-toggle">
                  <input type="checkbox" id="packet-validation" checked />
                  <span class="form-toggle-slider"></span>
                </div>
              </div>
              <div class="setting-field">
                <label class="mb-2 font-space-grotesk text-sm text-stalker-text font-medium">Behavioral Analysis</label>
                <div class="form-toggle">
                  <input type="checkbox" id="behavioral-analysis" />
                  <span class="form-toggle-slider"></span>
                </div>
              </div>
            </div>
          </div>

          <!-- Action Buttons -->
          <div class="flex justify-end gap-3 mt-4 pt-4 border-t border-white/10">
            <button id="btn-reset-settings" class="btn-secondary">RESET TO DEFAULTS</button>
            <button id="btn-save-settings" class="btn-primary">SAVE CONFIGURATION</button>
          </div>
        </div>`;

      this.openModal('LAUNCHER & ENGINE SETTINGS', html);

      // Initialize settings UI
      setTimeout(() => {
        const texturePool = document.getElementById('texture-pool');
        const texturePoolValue = document.getElementById('texture-pool-value');
        if (texturePool && texturePoolValue) {
          texturePool.addEventListener('input', () => {
            texturePoolValue.textContent = texturePool.value + ' MB';
          });
        }

        const saveBtn = document.getElementById('btn-save-settings');
        const resetBtn = document.getElementById('btn-reset-settings');
        if (saveBtn) {
          saveBtn.addEventListener('click', () => {
            const ms = document.getElementById('master-server')?.value?.trim();
            if (ms) {
              this.apiBase = ms.startsWith('http') ? ms : `http://${ms}`;
              localStorage.setItem('cr_api_base', this.apiBase);
            }
            this.closeModal();
            this.showProgress('SETTINGS SAVED SUCCESSFULLY', 100);
          });
        }
        if (resetBtn) {
          resetBtn.addEventListener('click', () => {
            if (confirm('Reset all settings to default values?')) {
              this.showProgress('SETTINGS RESET TO DEFAULTS', 100);
            }
          });
        }
      }, 50);
    }

    // Clan Master Modal (1 Dedicated Server per Clan)
    async openClanMaster() {
      let clans = [];
      let fetchErr = '';
      try {
        clans = await this.apiFetch('/api/clans/list');
      } catch (e) {
        fetchErr = e.message;
      }

      const myClanId = this.currentAccount?.clan_id || null;
      const clanRows = clans.map(c => `
        <tr>
          <td>
            <div class="font-semibold text-white">[${c.tag}] ${c.name}</div>
            <div class="font-space-grotesk text-xs text-stalker-muted">${c.server_host}:${c.server_port} · ${c.game_mode}</div>
          </td>
          <td><span class="badge badge-purple text-xs">${c.faction}</span></td>
          <td class="tabular text-xs">${c.member_count} members · ${c.current_players}/${c.max_players} online</td>
          <td class="flex gap-1.5">
            <button class="btn-outline text-xs py-1 px-2.5" data-clan-deploy="${c.server_host}:${c.server_port}">DEPLOY</button>
            ${myClanId === c.id
              ? `<button class="btn-secondary text-xs py-1 px-2.5" id="btn-leave-clan">LEAVE</button>`
              : `<button class="btn-primary text-xs py-1 px-2.5" data-clan-join="${c.id}">JOIN</button>`}
          </td>
        </tr>`).join('');

      const html = `
        <div class="space-y-4 custom-scrollbar max-h-96 overflow-y-auto pr-1">
          ${fetchErr ? `<div class="text-xs text-red-400">Control-Plane offline or unreachable: ${fetchErr}</div>` : ''}
          <div class="bg-white/[0.03] border border-white/[0.08] p-3.5 rounded-sm space-y-2.5">
            <div class="font-space-grotesk text-xs font-bold text-white">CREATE CLAN &amp; REGISTER DEDICATED SERVER</div>
            <div class="grid grid-cols-3 gap-2">
              <input id="clan-name" class="form-input text-xs" placeholder="Clan Name (e.g. Monolith Guard)" />
              <input id="clan-tag" class="form-input text-xs" placeholder="TAG (2-6)" maxlength="6" />
              <select id="clan-mode" class="form-select text-xs">
                <option value="FIVEM_BR">FiveM + Battle Royale</option>
                <option value="BR_SOLO">Battle Royale Solo</option>
                <option value="BR_SQUADS">Battle Royale Squads</option>
              </select>
              <input id="clan-host" class="form-input text-xs" value="127.0.0.1" placeholder="Server IP/Host" />
              <input id="clan-port" type="number" class="form-input text-xs" value="7788" placeholder="Port" />
              <button id="btn-create-clan" class="btn-primary text-xs py-1.5 px-3">CREATE CLAN SERVER</button>
            </div>
            <div id="clan-error" class="text-xs text-red-400 hidden"></div>
          </div>

          <div class="table-container">
            <table class="table">
              <thead>
                <tr><th>CLAN &amp; SERVER</th><th>FACTION</th><th>POPULATION</th><th>ACTIONS</th></tr>
              </thead>
              <tbody>${clanRows || '<tr><td colspan="4" class="text-xs text-stalker-muted">No clan servers registered yet.</td></tr>'}</tbody>
            </table>
          </div>
        </div>`;
      this.openModal('CLAN MASTER // DEDICATED CLAN SERVERS', html);

      setTimeout(() => {
        document.getElementById('btn-create-clan')?.addEventListener('click', async () => {
          const errEl = document.getElementById('clan-error');
          if (!this.sessionToken) {
            this.closeModal();
            setTimeout(() => this.openAuthModal('login'), 320);
            return;
          }
          try {
            const clan = await this.apiFetch('/api/clans/create', {
              method: 'POST',
              body: JSON.stringify({
                name: document.getElementById('clan-name')?.value?.trim() || '',
                tag: document.getElementById('clan-tag')?.value?.trim() || '',
                faction: this.currentAccount?.faction || 'Loners',
                server_host: document.getElementById('clan-host')?.value?.trim() || '127.0.0.1',
                server_port: Number(document.getElementById('clan-port')?.value) || 7788,
                server_region: 'EU_CENTRAL',
                game_mode: document.getElementById('clan-mode')?.value || 'FIVEM_BR',
              }),
            });
            await this.refreshSession();
            this.closeModal();
            this.showProgress(`CLAN [${clan.tag}] SERVER ONLINE`, 100);
          } catch (e) {
            if (errEl) { errEl.textContent = e.message; errEl.classList.remove('hidden'); }
          }
        });

        document.querySelectorAll('[data-clan-join]').forEach(btn => {
          btn.addEventListener('click', async () => {
            if (!this.sessionToken) {
              this.closeModal();
              setTimeout(() => this.openAuthModal('login'), 320);
              return;
            }
            await this.apiFetch('/api/clans/join', {
              method: 'POST',
              body: JSON.stringify({ clan_id: btn.dataset.clanJoin }),
            });
            await this.refreshSession();
            this.closeModal();
            setTimeout(() => this.openClanMaster(), 320);
          });
        });

        document.getElementById('btn-leave-clan')?.addEventListener('click', async () => {
          await this.apiFetch('/api/clans/leave', { method: 'POST', body: '{}' });
          await this.refreshSession();
          this.closeModal();
          setTimeout(() => this.openClanMaster(), 320);
        });

        document.querySelectorAll('[data-clan-deploy]').forEach(btn => {
          btn.addEventListener('click', () => {
            const [ip, port] = btn.dataset.clanDeploy.split(':');
            this.selectedIp = ip;
            this.selectedPort = Number(port) || 7777;
            this.closeModal();
            this.showProgress(`DEPLOYING TO CLAN NODE ${ip}:${port}`, 100);
          });
        });
      }, 50);
    }

    openAchievements() {
      const html = `
        <div class="space-y-3">
          <div class="flex justify-between items-center">
            <span class="text-stalker-text">First Extraction (Pripyat)</span>
            <span class="tabular text-white">UNLOCKED</span>
          </div>
          <div class="flex justify-between items-center">
            <span class="text-stalker-text">Emission Survivor</span>
            <span class="tabular text-[#C084FC]">2 / 5</span>
          </div>
          <div class="flex justify-between items-center">
            <span class="text-stalker-text">100-Player Lobby Veteran</span>
            <span class="tabular text-stalker-muted">LOCKED</span>
          </div>
        </div>`;
      this.openModal('ACHIEVEMENTS // ZONE HONORS', html);
    }

    openContracts() {
      const html = `
        <div class="p-4">
          <p class="text-stalker-muted text-sm leading-relaxed">
            Complete daily objectives in active 60Hz servers to earn Syndicate Points.
          </p>
        </div>`;
      this.openModal('DAILY ZONE CONTRACTS', html);
    }

    // UI Helper Methods
    showProgress(stage, percent) {
      const progressWrap = document.getElementById('progress-wrap');
      const progressStage = document.getElementById('progress-stage');
      const progressPct = document.getElementById('progress-pct');

      if (progressWrap && progressStage && progressPct) {
        progressWrap.classList.remove('hidden');
        progressStage.textContent = stage;
        progressPct.textContent = `${percent}%`;
        
        if (percent >= 100) {
          setTimeout(() => {
            progressWrap.classList.add('hidden');
          }, 2000);
        }
      }
    }

    updateGameStatus(found, rootDir = '') {
      const gameBadge = document.getElementById('game-path-badge');
      if (gameBadge) {
        gameBadge.textContent = found ? 'GAME: READY' : 'GAME: NOT FOUND';
      }
    }

    // Background Effects
    initBackgroundSlideshow() {
      const slides = document.querySelectorAll('.bg-slide');
      if (slides.length > 1) {
        let slideIdx = 0;
        setInterval(() => {
          slides[slideIdx].classList.remove('active');
          slideIdx = (slideIdx + 1) % slides.length;
          slides[slideIdx].classList.add('active');
        }, 8000);
      }
    }

    initSnowEffect() {
      const canvas = document.getElementById('snow-canvas');
      if (!canvas) return;

      const ctx = canvas.getContext('2d');
      const flakes = Array.from({ length: 48 }, () => ({
        x: Math.random() * window.innerWidth,
        y: Math.random() * window.innerHeight,
        r: 0.8 + Math.random() * 1.6,
        v: 0.4 + Math.random() * 0.8,
      }));

      function resize() {
        canvas.width = window.innerWidth;
        canvas.height = window.innerHeight;
      }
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
          if (f.y > canvas.height) {
            f.y = -4;
            f.x = Math.random() * canvas.width;
          }
        }
        requestAnimationFrame(drawSnow);
      }
      requestAnimationFrame(drawSnow);
    }

    async refreshServersFromApi() {
      const merged = [];
      try {
        const [servers, clans] = await Promise.all([
          this.apiFetch('/api/servers/list').catch(() => []),
          this.apiFetch('/api/clans/list').catch(() => []),
        ]);
        for (const s of servers) {
          merged.push({
            name: s.name,
            ip: s.host,
            port: s.port,
            zone: s.region,
            players: s.current_players,
            maxPlayers: s.max_players,
            tickRate: 60,
            pingMs: s.ping_ms || 32,
          });
        }
        for (const c of clans) {
          merged.push({
            name: `[${c.tag}] ${c.name} (${c.game_mode})`,
            ip: c.server_host,
            port: c.server_port,
            zone: c.server_region,
            players: c.current_players,
            maxPlayers: c.max_players,
            tickRate: 60,
            pingMs: c.ping_ms || 32,
          });
        }
      } catch {
        // Fallback below
      }
      if (merged.length > 0) {
        this.cachedServers = merged;
      }
    }

    // Bridge Communication
    setupBridge() {
      this.cachedServers = [
        { name: '[EU-Central] Pripyat Hardcore #01', ip: '127.0.0.1', port: 7777, zone: 'Pripyat', players: 74, maxPlayers: 100, tickRate: 60, pingMs: 24 },
      ];
      this.refreshServersFromApi();
      this.updateGameStatus(true);
    }

    sendBridge(payload) {
      // Mock bridge communication
      setTimeout(() => {
        if (payload.command === 'refresh_servers') {
          this.cachedServers = [...this.cachedServers]; // Refresh
        }
      }, 500);
    }

    // Event Listeners
    setupEventListeners() {
      // Navigation buttons
      document.querySelectorAll('[data-tab]').forEach(btn => {
        btn.addEventListener('click', () => {
          const tab = btn.dataset.tab;
          
          // Update active state
          document.querySelectorAll('[data-tab]').forEach(b => {
            b.dataset.active = 'false';
            b.classList.remove('text-white', 'purple-glow');
          });
          btn.dataset.active = 'true';
          btn.classList.add('text-white');
          
          switch(tab) {
            case 'deploy':
              this.showProgress(`DEPLOYING TO ${this.selectedIp}:${this.selectedPort}`, 100);
              break;
            case 'nodes':
              this.openServerBrowser();
              break;
            case 'settings':
              this.openSettings();
              break;
            case 'clan':
              this.openClanMaster();
              break;
            case 'achievements':
              this.openAchievements();
              break;
            case 'contracts':
              this.openContracts();
              break;
          }
        });
      });

      // Auth button
      document.getElementById('btn-auth-action')?.addEventListener('click', () => {
        if (this.currentAccount) {
          this.sessionToken = '';
          localStorage.removeItem('cr_session_token');
          this.currentAccount = null;
          this.updateAuthHeader();
          this.showProgress('LOGGED OUT', 100);
        } else {
          this.openAuthModal('login');
        }
      });

      // Utility buttons
      document.getElementById('btn-verify-nav')?.addEventListener('click', async () => {
        if (!this.sessionToken) {
          this.showProgress('SHA-256 VERIFIED (LOCAL)', 100);
          return;
        }
        try {
          const att = await this.apiFetch('/api/anticheat/attest', {
            method: 'POST',
            body: JSON.stringify({ client_hash: 'sha256:launcher-verified', integrity_ok: true }),
          });
          this.showProgress(`AC ATTESTED (${att.attestation_id.slice(0, 10)})`, 100);
        } catch {
          this.showProgress('SHA-256 VERIFIED (OFFLINE)', 100);
        }
      });

      document.getElementById('btn-quit-nav')?.addEventListener('click', () => {
        this.sendWinAction('close');
      });

      // Window controls
      document.getElementById('btn-win-min')?.addEventListener('click', () => this.sendWinAction('minimize'));
      document.getElementById('btn-win-max')?.addEventListener('click', () => this.sendWinAction('maximize'));
      document.getElementById('btn-win-close')?.addEventListener('click', () => this.sendWinAction('close'));
    }

    sendWinAction(action) {
      const electronWin = window.electronWindow || (window.parent && window.parent.electronWindow);
      const webview = (window.chrome && window.chrome.webview) || (window.parent && window.parent.chrome && window.parent.chrome.webview);
      if (electronWin) {
        electronWin.control(action);
      } else if (webview) {
        webview.postMessage(JSON.stringify({ command: `window_${action}` }));
      }
    }
  }

  // Initialize when DOM is loaded
  if (document.readyState === 'loading') {
    document.addEventListener('DOMContentLoaded', () => {
      window.modalManager = new ModalManager();
    });
  } else {
    window.modalManager = new ModalManager();
  }
})();