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
      this.lastFocusedElement = null;
      this.mmPollTimer = null;
      this.mmTimerInterval = null;
      this.mmStartedAt = null;
      this.mmActive = false;
      this.mmAssignment = null;
      this.mmRegion = 'EU_CENTRAL';
      this.mmMode = 'BR_SOLO';
      this.chatWs = null;
      this.chatChannelType = 'GLOBAL';
      this.chatChannelId = 'zone';
      this.init();
    }

    escapeHtml(str) {
      return String(str ?? '')
        .replace(/&/g, '&amp;')
        .replace(/</g, '&lt;')
        .replace(/>/g, '&gt;')
        .replace(/"/g, '&quot;')
        .replace(/'/g, '&#39;');
    }

    formatElapsed(ms) {
      const totalSec = Math.max(0, Math.floor(ms / 1000));
      const m = String(Math.floor(totalSec / 60)).padStart(2, '0');
      const s = String(totalSec % 60).padStart(2, '0');
      return `${m}:${s}`;
    }

    launchGameToNode(host, port, extra = {}) {
      if (window.electronAPI?.launchGame) {
        try {
          window.electronAPI.launchGame({
            host,
            port,
            callsign: this.currentAccount?.callsign || 'GUEST_STALKER',
            account_id: this.currentAccount?.id || null,
            ...extra,
          });
        } catch (err) {
          console.error('Electron launchGame failed:', err);
        }
      }
      this.showProgress(`DEPLOYING TO ${host}:${port}`, 100);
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
      this.lastFocusedElement = document.activeElement;
      document.getElementById('app-shell')?.setAttribute('inert', '');
      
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
      this.closeCommsSocket();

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
        document.getElementById('app-shell')?.removeAttribute('inert');
        if (this.lastFocusedElement && typeof this.lastFocusedElement.focus === 'function' && document.contains(this.lastFocusedElement)) {
          this.lastFocusedElement.focus();
        }
        this.lastFocusedElement = null;
      }, 300);
    }

    setupFocusTrap(modal) {
      const focusableElements = modal.querySelectorAll(
        'button:not(:disabled), [href], input:not(:disabled), select:not(:disabled), textarea:not(:disabled), [tabindex]:not([tabindex="-1"])'
      );
      if (!focusableElements.length) return;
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

    // 1. Matchmaking Queue & Ready-Up Modal
    openDeployModal() {
      if (!this.currentAccount) {
        const html = `
          <div class="space-y-4">
            <div class="bg-white/[0.03] border border-white/[0.08] p-4 rounded-sm space-y-2">
              <div class="font-space-grotesk text-xs tracking-wider text-[#C084FC] font-semibold">AUTHENTICATION RECOMMENDED</div>
              <p class="text-sm text-stalker-muted leading-relaxed">
                Sign in with your Stalker account to enter ranked Control-Plane matchmaking, track MMR, and use saved loadouts.
              </p>
            </div>
            <div class="flex flex-wrap gap-3 justify-end">
              <button type="button" id="btn-deploy-login" class="btn-primary text-xs py-2.5 px-5">LOGIN / REGISTER</button>
              <button type="button" id="btn-quick-deploy" class="btn-outline text-xs py-2.5 px-5">QUICK-DEPLOY (${this.escapeHtml(this.selectedIp)}:${this.selectedPort})</button>
            </div>
          </div>`;
        this.openModal('DEPLOY // TACTICAL INSERTION', html);
        setTimeout(() => {
          document.getElementById('btn-deploy-login')?.addEventListener('click', () => {
            this.closeModal();
            setTimeout(() => this.openAuthModal('login'), 320);
          });
          document.getElementById('btn-quick-deploy')?.addEventListener('click', () => {
            this.closeModal();
            this.launchGameToNode(this.selectedIp, this.selectedPort);
          });
        }, 50);
        return;
      }

      const acc = this.currentAccount;
      const html = `
        <div class="space-y-4">
          <div class="grid grid-cols-3 gap-3 bg-white/[0.03] border border-white/[0.08] p-3.5 rounded-sm">
            <div>
              <div class="text-xs text-stalker-muted font-space-grotesk">OPERATOR</div>
              <div class="text-sm font-bold text-white">${this.escapeHtml(acc.callsign)}</div>
            </div>
            <div>
              <div class="text-xs text-stalker-muted font-space-grotesk">MMR / TIER</div>
              <div class="text-sm font-bold text-[#C084FC] tabular">${acc.mmr ?? 1000} · ${this.escapeHtml(acc.rank_tier || 'ROOKIE')}</div>
            </div>
            <div>
              <div class="text-xs text-stalker-muted font-space-grotesk">QUICK NODE</div>
              <div class="text-xs text-white tabular">${this.escapeHtml(this.selectedIp)}:${this.selectedPort}</div>
            </div>
          </div>

          <div class="grid grid-cols-2 gap-4">
            <div>
              <label for="mm-region" class="block font-space-grotesk text-xs text-stalker-muted mb-1.5">PREFERRED REGION</label>
              <select id="mm-region" class="form-select">
                <option value="EU_CENTRAL" ${this.mmRegion === 'EU_CENTRAL' ? 'selected' : ''}>EU_CENTRAL (Frankfurt)</option>
                <option value="EU_WEST" ${this.mmRegion === 'EU_WEST' ? 'selected' : ''}>EU_WEST (London)</option>
                <option value="NA_EAST" ${this.mmRegion === 'NA_EAST' ? 'selected' : ''}>NA_EAST (Virginia)</option>
              </select>
            </div>
            <div>
              <label for="mm-mode" class="block font-space-grotesk text-xs text-stalker-muted mb-1.5">DEPLOYMENT MODE</label>
              <select id="mm-mode" class="form-select">
                <option value="BR_SOLO" ${this.mmMode === 'BR_SOLO' ? 'selected' : ''}>BR_SOLO (Party: 1)</option>
                <option value="BR_SQUADS" ${this.mmMode === 'BR_SQUADS' ? 'selected' : ''}>BR_SQUADS (Party: 4)</option>
                <option value="FIVEM_CLAN_BR" ${this.mmMode === 'FIVEM_CLAN_BR' ? 'selected' : ''}>FIVEM_CLAN_BR (Clan War)</option>
              </select>
            </div>
          </div>

          <div id="mm-status-card" class="bg-white/[0.03] border border-white/[0.08] p-4 rounded-sm ${this.mmActive || this.mmAssignment ? '' : 'hidden'}">
            <div id="mm-status-body"></div>
          </div>

          <div id="mm-error" class="text-xs text-red-400 hidden" role="alert"></div>

          <div class="flex flex-wrap justify-between items-center gap-3 pt-2 border-t border-white/10">
            <button type="button" id="btn-mm-quick" class="btn-secondary text-xs py-2 px-4">DIRECT DEPLOY (${this.escapeHtml(this.selectedIp)}:${this.selectedPort})</button>
            <div class="flex gap-2">
              <button type="button" id="btn-mm-cancel" class="btn-outline text-xs py-2 px-4 ${this.mmActive ? '' : 'hidden'}">CANCEL QUEUE</button>
              <button type="button" id="btn-mm-find" class="btn-primary text-xs py-2 px-6" ${this.mmActive ? 'disabled' : ''}>${this.mmActive ? 'QUEUING...' : 'FIND MATCH'}</button>
            </div>
          </div>
        </div>`;

      this.openModal('MATCHMAKING // DEPLOY', html);

      setTimeout(() => {
        this.renderMatchmakingModalState();

        document.getElementById('btn-mm-quick')?.addEventListener('click', () => {
          this.closeModal();
          this.launchGameToNode(this.selectedIp, this.selectedPort);
        });

        document.getElementById('btn-mm-find')?.addEventListener('click', async () => {
          const region = document.getElementById('mm-region')?.value || 'EU_CENTRAL';
          const mode = document.getElementById('mm-mode')?.value || 'BR_SOLO';
          await this.startMatchmaking(region, mode);
        });

        document.getElementById('btn-mm-cancel')?.addEventListener('click', async () => {
          await this.cancelMatchmaking();
        });
      }, 50);
    }

    renderMatchmakingModalState(statusData = null) {
      const card = document.getElementById('mm-status-card');
      const body = document.getElementById('mm-status-body');
      const findBtn = document.getElementById('btn-mm-find');
      const cancelBtn = document.getElementById('btn-mm-cancel');
      if (!card || !body) return;

      if (this.mmAssignment) {
        const a = this.mmAssignment;
        card.classList.remove('hidden');
        body.innerHTML = `
          <div class="space-y-2.5">
            <div class="flex items-center justify-between">
              <span class="badge badge-green text-xs">MATCH FOUND // READY-UP</span>
              <span class="tabular text-xs text-stalker-muted">LOBBY: ${this.escapeHtml(a.lobby_id || 'N/A')}</span>
            </div>
            <div class="grid grid-cols-2 gap-3 text-xs">
              <div><span class="text-stalker-muted">MATCH ID:</span> <span class="text-white tabular">${this.escapeHtml(a.match_id || 'N/A')}</span></div>
              <div><span class="text-stalker-muted">SERVER:</span> <span class="text-[#C084FC] tabular font-bold">${this.escapeHtml(a.server_host)}:${a.server_port}</span></div>
            </div>
            <div class="pt-1">
              <button type="button" id="btn-mm-launch-found" class="btn-primary text-xs py-2 px-5">LAUNCH INTO MATCH</button>
            </div>
          </div>`;
        if (findBtn) { findBtn.disabled = false; findBtn.textContent = 'FIND MATCH'; }
        if (cancelBtn) cancelBtn.classList.add('hidden');
        document.getElementById('btn-mm-launch-found')?.addEventListener('click', () => {
          this.closeModal();
          this.launchGameToNode(a.server_host, a.server_port, { match_id: a.match_id, lobby_id: a.lobby_id });
        });
        return;
      }

      if (this.mmActive) {
        card.classList.remove('hidden');
        const pos = statusData?.queue_position ?? statusData?.position ?? '--';
        const elapsed = this.formatElapsed(Date.now() - (this.mmStartedAt || Date.now()));
        body.innerHTML = `
          <div class="flex items-center justify-between">
            <div class="flex items-center gap-2.5">
              <span class="mm-pulse-dot" aria-hidden="true"></span>
              <span class="font-space-grotesk text-xs font-bold text-white">SEARCHING ${this.escapeHtml(this.mmRegion)} // ${this.escapeHtml(this.mmMode)}</span>
            </div>
            <div class="flex items-center gap-4 tabular text-xs">
              <span class="text-stalker-muted">POS #<span id="mm-modal-pos">${pos}</span></span>
              <span id="mm-modal-timer" class="text-[#C084FC] font-bold">${elapsed}</span>
            </div>
          </div>`;
        if (findBtn) { findBtn.disabled = true; findBtn.textContent = 'QUEUING...'; }
        if (cancelBtn) cancelBtn.classList.remove('hidden');
      } else {
        card.classList.add('hidden');
        if (findBtn) { findBtn.disabled = false; findBtn.textContent = 'FIND MATCH'; }
        if (cancelBtn) cancelBtn.classList.add('hidden');
      }
    }

    updateQueueBanner(statusData = null) {
      const banner = document.getElementById('mm-queue-banner');
      const textEl = document.getElementById('mm-banner-text');
      const timerEl = document.getElementById('mm-banner-timer');
      const posEl = document.getElementById('mm-banner-pos');
      if (!banner) return;

      if (!this.mmActive) {
        banner.classList.add('hidden');
        return;
      }
      banner.classList.remove('hidden');
      if (textEl) textEl.textContent = `QUEUING // ${this.mmRegion} // ${this.mmMode}`;
      if (timerEl) timerEl.textContent = this.formatElapsed(Date.now() - (this.mmStartedAt || Date.now()));
      if (posEl && statusData) {
        const pos = statusData.queue_position ?? statusData.position ?? '--';
        posEl.textContent = `POS #${pos}`;
      }
    }

    async startMatchmaking(region, mode) {
      if (!this.currentAccount) return;
      const errEl = document.getElementById('mm-error');
      errEl?.classList.add('hidden');

      this.mmRegion = region;
      this.mmMode = mode;
      this.mmAssignment = null;
      const partySize = mode === 'BR_SQUADS' ? 4 : 1;

      try {
        await this.apiFetch('/api/matchmaking/queue', {
          method: 'POST',
          body: JSON.stringify({
            account_id: this.currentAccount.id,
            callsign: this.currentAccount.callsign,
            mmr: this.currentAccount.mmr ?? 1000,
            preferred_region: region,
            party_size: partySize,
          }),
        });

        this.mmActive = true;
        this.mmStartedAt = Date.now();
        this.updateQueueBanner({ queue_position: 1 });
        this.renderMatchmakingModalState({ queue_position: 1 });

        clearInterval(this.mmTimerInterval);
        this.mmTimerInterval = setInterval(() => {
          const elapsed = this.formatElapsed(Date.now() - (this.mmStartedAt || Date.now()));
          const bt = document.getElementById('mm-banner-timer');
          const mt = document.getElementById('mm-modal-timer');
          if (bt) bt.textContent = elapsed;
          if (mt) mt.textContent = elapsed;
        }, 1000);

        clearInterval(this.mmPollTimer);
        this.mmPollTimer = setInterval(() => this.pollMatchmakingStatus(), 2000);
      } catch (err) {
        if (errEl) {
          errEl.textContent = `Matchmaking error: ${err.message}`;
          errEl.classList.remove('hidden');
        }
      }
    }

    async pollMatchmakingStatus() {
      if (!this.mmActive || !this.currentAccount) return;
      try {
        const status = await this.apiFetch(`/api/matchmaking/status?account_id=${encodeURIComponent(this.currentAccount.id)}`);
        this.updateQueueBanner(status);
        this.renderMatchmakingModalState(status);

        if (status?.assignment) {
          this.mmActive = false;
          this.mmAssignment = status.assignment;
          clearInterval(this.mmPollTimer);
          clearInterval(this.mmTimerInterval);
          this.updateQueueBanner();
          this.renderMatchmakingModalState(status);
          this.launchGameToNode(
            status.assignment.server_host,
            status.assignment.server_port,
            { match_id: status.assignment.match_id, lobby_id: status.assignment.lobby_id }
          );
        }
      } catch (err) {
        console.warn('Matchmaking poll failed:', err.message);
      }
    }

    async cancelMatchmaking() {
      clearInterval(this.mmPollTimer);
      clearInterval(this.mmTimerInterval);
      this.mmActive = false;
      this.updateQueueBanner();
      this.renderMatchmakingModalState();

      if (this.currentAccount) {
        try {
          await this.apiFetch('/api/matchmaking/cancel', {
            method: 'POST',
            body: JSON.stringify({ account_id: this.currentAccount.id }),
          });
        } catch {
          // Ignore cancel error if already dequeued
        }
      }
      this.showProgress('MATCHMAKING CANCELLED', 100);
    }

    // 2. Loadout / Armory Editor Modal
    async openLoadoutModal() {
      const accountId = this.currentAccount?.id || 'guest';
      let current = {
        primary_weapon: 'AK-74M Tactical',
        secondary_weapon: 'Makarov PM',
        armor_suit: 'Sunrise Suit',
        anomaly_detector: 'Bear Detector',
        attachments_json: '{"optic":"PSO-1","muzzle":"PBS-4 Suppressor"}',
      };
      let loadNote = '';
      if (this.currentAccount) {
        try {
          const data = await this.apiFetch(`/api/loadout/get?account_id=${encodeURIComponent(accountId)}`);
          if (data && data.primary_weapon) {
            current = {
              primary_weapon: data.primary_weapon,
              secondary_weapon: data.secondary_weapon || 'Makarov PM',
              armor_suit: data.armor_suit || 'Sunrise Suit',
              anomaly_detector: data.anomaly_detector || 'Bear Detector',
              attachments_json: typeof data.attachments_json === 'string'
                ? data.attachments_json
                : JSON.stringify(data.attachments_json || {}),
            };
          }
        } catch (err) {
          loadNote = `Using default armory preset (${err.message})`;
        }
      } else {
        loadNote = 'Guest mode: login required to persist loadout to Control-Plane.';
      }

      const presets = {
        assault: { primary_weapon: 'AK-74M Tactical', secondary_weapon: 'Makarov PM', armor_suit: 'Sunrise Suit', anomaly_detector: 'Bear Detector', attachments_json: '{"optic":"Kobra EKP-1S","muzzle":"PBS-4 Suppressor"}' },
        recon: { primary_weapon: 'VSS Vintorez', secondary_weapon: 'Makarov PM', armor_suit: 'SEVA Suit', anomaly_detector: 'Veles Detector', attachments_json: '{"optic":"PSO-1M2","muzzle":"Integral Suppressor"}' },
        sniper: { primary_weapon: 'SVD-M', secondary_weapon: 'Makarov PM', armor_suit: 'Exoskeleton', anomaly_detector: 'Echo Detector', attachments_json: '{"optic":"1P59 Hyperon","bipod":"Harris Tactical"}' },
      };

      const opt = (list, selected) => list.map(v => `<option value="${this.escapeHtml(v)}" ${v === selected ? 'selected' : ''}>${this.escapeHtml(v)}</option>`).join('');

      const html = `
        <div class="space-y-4 custom-scrollbar max-h-96 overflow-y-auto pr-1">
          ${loadNote ? `<div class="text-xs text-[#C084FC] bg-white/[0.03] border border-white/[0.08] p-2.5 rounded-sm">${this.escapeHtml(loadNote)}</div>` : ''}
          <div class="flex flex-wrap gap-2">
            <span class="font-space-grotesk text-xs text-stalker-muted self-center mr-1">PRESETS:</span>
            <button type="button" class="btn-outline btn-small text-xs" data-preset="assault">ASSAULT // AK-74M</button>
            <button type="button" class="btn-outline btn-small text-xs" data-preset="recon">RECON // VSS VINTOREZ</button>
            <button type="button" class="btn-outline btn-small text-xs" data-preset="sniper">HEAVY // SVD-M + EXO</button>
          </div>

          <div class="grid grid-cols-2 gap-4">
            <div>
              <label for="lo-primary" class="block font-space-grotesk text-xs text-stalker-muted mb-1">PRIMARY WEAPON</label>
              <select id="lo-primary" class="form-select">${opt(['AK-74M Tactical', 'VSS Vintorez', 'SVD-M'], current.primary_weapon)}</select>
            </div>
            <div>
              <label for="lo-secondary" class="block font-space-grotesk text-xs text-stalker-muted mb-1">SECONDARY WEAPON</label>
              <select id="lo-secondary" class="form-select">${opt(['Makarov PM', 'UDP Compact', 'PB Silenced'], current.secondary_weapon)}</select>
            </div>
            <div>
              <label for="lo-armor" class="block font-space-grotesk text-xs text-stalker-muted mb-1">ARMOR SUIT</label>
              <select id="lo-armor" class="form-select">${opt(['Sunrise Suit', 'SEVA Suit', 'Exoskeleton'], current.armor_suit)}</select>
            </div>
            <div>
              <label for="lo-detector" class="block font-space-grotesk text-xs text-stalker-muted mb-1">ANOMALY DETECTOR</label>
              <select id="lo-detector" class="form-select">${opt(['Echo Detector', 'Bear Detector', 'Veles Detector'], current.anomaly_detector)}</select>
            </div>
          </div>

          <div>
            <label for="lo-attachments" class="block font-space-grotesk text-xs text-stalker-muted mb-1">ATTACHMENTS JSON</label>
            <textarea id="lo-attachments" rows="2" class="form-input font-space-grotesk text-xs">${this.escapeHtml(current.attachments_json)}</textarea>
          </div>

          <div id="lo-status" class="text-xs hidden" role="status"></div>

          <div class="flex justify-end gap-2 pt-2 border-t border-white/10">
            <button type="button" id="btn-save-loadout" class="btn-primary text-xs py-2 px-5">SAVE LOADOUT</button>
          </div>
        </div>`;

      this.openModal('ARMORY // TACTICAL LOADOUT', html);

      setTimeout(() => {
        document.querySelectorAll('[data-preset]').forEach(btn => {
          btn.addEventListener('click', () => {
            const p = presets[btn.dataset.preset];
            if (!p) return;
            document.getElementById('lo-primary').value = p.primary_weapon;
            document.getElementById('lo-secondary').value = p.secondary_weapon;
            document.getElementById('lo-armor').value = p.armor_suit;
            document.getElementById('lo-detector').value = p.anomaly_detector;
            document.getElementById('lo-attachments').value = p.attachments_json;
          });
        });

        document.getElementById('btn-save-loadout')?.addEventListener('click', async () => {
          const statusEl = document.getElementById('lo-status');
          if (!this.currentAccount) {
            this.closeModal();
            setTimeout(() => this.openAuthModal('login'), 320);
            return;
          }
          try {
            await this.apiFetch('/api/loadout/save', {
              method: 'POST',
              body: JSON.stringify({
                account_id: this.currentAccount.id,
                primary_weapon: document.getElementById('lo-primary').value,
                secondary_weapon: document.getElementById('lo-secondary').value,
                armor_suit: document.getElementById('lo-armor').value,
                anomaly_detector: document.getElementById('lo-detector').value,
                attachments_json: document.getElementById('lo-attachments').value,
              }),
            });
            if (statusEl) {
              statusEl.textContent = 'LOADOUT SAVED TO CONTROL-PLANE';
              statusEl.className = 'text-xs text-green-400';
              statusEl.classList.remove('hidden');
            }
            this.showProgress('LOADOUT UPDATED', 100);
          } catch (err) {
            if (statusEl) {
              statusEl.textContent = `Save failed: ${err.message}`;
              statusEl.className = 'text-xs text-red-400';
              statusEl.classList.remove('hidden');
            }
          }
        });
      }, 50);
    }

    // 3. Live Radio Comms / Chat Modal
    closeCommsSocket() {
      if (this.chatWs) {
        try { this.chatWs.close(); } catch { /* ignore */ }
        this.chatWs = null;
      }
    }

    async openCommsModal() {
      this.closeCommsSocket();
      const hasClan = Boolean(this.currentAccount?.clan_id);

      const html = `
        <div class="space-y-3">
          <div class="flex items-center justify-between border-b border-white/10 pb-2.5">
            <div class="flex gap-2" role="tablist" aria-label="Radio Channels">
              <button type="button" id="comms-tab-global" role="tab" aria-selected="true" class="btn-primary btn-small text-xs">GLOBAL // ZONE</button>
              <button type="button" id="comms-tab-clan" role="tab" aria-selected="false" class="btn-secondary btn-small text-xs" ${hasClan ? '' : 'title="Join a clan to unlock Clan Radio"'}>CLAN RADIO</button>
            </div>
            <span id="comms-ws-state" class="badge badge-purple text-xs">CONNECTING...</span>
          </div>

          <div id="comms-feed" class="custom-scrollbar bg-white/[0.02] border border-white/[0.08] p-3 rounded-sm h-64 overflow-y-auto space-y-2 text-xs" aria-live="polite">
            <div class="text-stalker-muted">Tuning radio frequency...</div>
          </div>

          <form id="comms-form" class="flex gap-2">
            <label for="comms-input" class="sr-only">Radio message</label>
            <input id="comms-input" type="text" class="form-input flex-1 text-xs" placeholder="Transmit to Zone frequency..." maxlength="280" autocomplete="off" />
            <button type="submit" class="btn-primary text-xs py-2 px-4">TRANSMIT</button>
          </form>
          <div id="comms-error" class="text-xs text-red-400 hidden" role="alert"></div>
        </div>`;

      this.openModal('RADIO COMMS // LIVE FREQUENCY', html);

      const appendMsg = (msg) => {
        const feed = document.getElementById('comms-feed');
        if (!feed) return;
        const sender = this.escapeHtml(msg.sender_callsign || msg.callsign || 'STALKER');
        const text = this.escapeHtml(msg.message || msg.content || '');
        const ts = msg.created_at ? new Date(msg.created_at).toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' }) : '';
        const row = document.createElement('div');
        row.className = 'border-b border-white/[0.04] pb-1.5';
        row.innerHTML = `<span class="tabular text-stalker-muted mr-2">${this.escapeHtml(ts)}</span><span class="font-bold text-[#C084FC] mr-1.5">[${sender}]</span><span class="text-stalker-text">${text}</span>`;
        feed.appendChild(row);
        feed.scrollTop = feed.scrollHeight;
      };

      const loadChannel = async (type, id) => {
        this.chatChannelType = type;
        this.chatChannelId = id;
        const feed = document.getElementById('comms-feed');
        if (feed) feed.innerHTML = '<div class="text-stalker-muted">Loading transmissions...</div>';
        try {
          const msgs = await this.apiFetch(`/api/chat/messages?channel_type=${encodeURIComponent(type)}&channel_id=${encodeURIComponent(id)}&limit=30`);
          if (feed) {
            feed.innerHTML = '';
            const list = Array.isArray(msgs) ? msgs : (msgs?.messages || []);
            if (!list.length) {
              feed.innerHTML = '<div class="text-stalker-muted">No recent transmissions on this frequency.</div>';
            } else {
              list.forEach(appendMsg);
            }
          }
        } catch (err) {
          if (feed) feed.innerHTML = `<div class="text-red-400">Failed to load messages: ${this.escapeHtml(err.message)}</div>`;
        }
      };

      const connectWs = () => {
        const stateEl = document.getElementById('comms-ws-state');
        try {
          const wsBase = this.apiBase.replace(/^http/i, 'ws').replace(/\/$/, '');
          this.chatWs = new WebSocket(`${wsBase}/ws/chat`);
          this.chatWs.onopen = () => {
            if (stateEl) { stateEl.textContent = 'LIVE WS'; stateEl.className = 'badge badge-green text-xs'; }
            this.chatWs.send(JSON.stringify({ type: 'subscribe', channel_type: this.chatChannelType, channel_id: this.chatChannelId }));
          };
          this.chatWs.onmessage = (evt) => {
            try {
              const payload = JSON.parse(evt.data);
              if (!payload.channel_type || (payload.channel_type === this.chatChannelType && payload.channel_id === this.chatChannelId)) {
                appendMsg(payload);
              }
            } catch { /* ignore malformed frame */ }
          };
          this.chatWs.onerror = () => {
            if (stateEl) { stateEl.textContent = 'HTTP POLL'; stateEl.className = 'badge badge-yellow text-xs'; }
          };
          this.chatWs.onclose = () => {
            if (stateEl) { stateEl.textContent = 'OFFLINE'; stateEl.className = 'badge badge-red text-xs'; }
          };
        } catch {
          if (stateEl) { stateEl.textContent = 'HTTP ONLY'; stateEl.className = 'badge badge-yellow text-xs'; }
        }
      };

      setTimeout(() => {
        const tabGlobal = document.getElementById('comms-tab-global');
        const tabClan = document.getElementById('comms-tab-clan');
        loadChannel('GLOBAL', 'zone');
        connectWs();

        tabGlobal?.addEventListener('click', () => {
          tabGlobal.className = 'btn-primary btn-small text-xs';
          tabClan.className = 'btn-secondary btn-small text-xs';
          tabGlobal.setAttribute('aria-selected', 'true');
          tabClan.setAttribute('aria-selected', 'false');
          loadChannel('GLOBAL', 'zone');
        });

        tabClan?.addEventListener('click', () => {
          tabClan.className = 'btn-primary btn-small text-xs';
          tabGlobal.className = 'btn-secondary btn-small text-xs';
          tabClan.setAttribute('aria-selected', 'true');
          tabGlobal.setAttribute('aria-selected', 'false');
          loadChannel('CLAN', this.currentAccount?.clan_id || 'zone');
        });

        document.getElementById('comms-form')?.addEventListener('submit', async (e) => {
          e.preventDefault();
          const input = document.getElementById('comms-input');
          const errEl = document.getElementById('comms-error');
          const msgText = input?.value?.trim() || '';
          if (!msgText) return;
          errEl?.classList.add('hidden');

          try {
            await this.apiFetch('/api/chat/send', {
              method: 'POST',
              body: JSON.stringify({
                channel_type: this.chatChannelType,
                channel_id: this.chatChannelId,
                account_id: this.currentAccount?.id || null,
                sender_callsign: this.currentAccount?.callsign || 'GUEST_STALKER',
                message: msgText,
              }),
            });
            input.value = '';
            if (!this.chatWs || this.chatWs.readyState !== WebSocket.OPEN) {
              appendMsg({ sender_callsign: this.currentAccount?.callsign || 'GUEST_STALKER', message: msgText, created_at: Date.now() });
            }
          } catch (err) {
            if (errEl) {
              errEl.textContent = `Transmit failed: ${err.message}`;
              errEl.classList.remove('hidden');
            }
          }
        });
      }, 50);
    }

    // 4. Anti-Cheat Telemetry & Integrity Modal
    async openAntiCheatModal() {
      const html = `
        <div class="space-y-4 custom-scrollbar max-h-96 overflow-y-auto pr-1">
          <div class="bg-white/[0.03] border border-white/[0.08] p-4 rounded-sm space-y-2">
            <div class="flex items-center justify-between">
              <span class="font-space-grotesk text-xs font-bold text-white">ED25519 CLIENT INTEGRITY ATTESTATION</span>
              <button type="button" id="btn-rerun-attest" class="btn-outline btn-small text-xs">RE-RUN SHA-256</button>
            </div>
            <div id="ac-attest-body" class="text-xs text-stalker-muted space-y-1">Running local directory verification &amp; Control-Plane attestation...</div>
          </div>

          <div class="space-y-2">
            <div class="font-space-grotesk text-xs font-bold text-white">RECENT SERVER-AUTHORITATIVE FLAGS</div>
            <div class="table-container">
              <table class="table">
                <thead>
                  <tr><th>PLAYER</th><th>FLAG TYPE</th><th>SEVERITY</th><th>TIMESTAMP</th></tr>
                </thead>
                <tbody id="ac-flags-body">
                  <tr><td colspan="4" class="text-xs text-stalker-muted">Fetching telemetry flags...</td></tr>
                </tbody>
              </table>
            </div>
          </div>
        </div>`;

      this.openModal('ANTI-CHEAT & INTEGRITY TELEMETRY', html);

      const runAttestation = async () => {
        const attestEl = document.getElementById('ac-attest-body');
        if (!attestEl) return;
        attestEl.textContent = 'Verifying local game files...';

        let clientHash = 'sha256:launcher-ui-verified';
        let integrityOk = true;
        if (window.electronAPI?.verifyGameDirectory) {
          try {
            const localRes = await window.electronAPI.verifyGameDirectory();
            clientHash = localRes?.hash || clientHash;
            integrityOk = localRes?.ok !== false;
          } catch {
            integrityOk = false;
          }
        }

        try {
          const att = await this.apiFetch('/api/anticheat/attest', {
            method: 'POST',
            body: JSON.stringify({ client_hash: clientHash, integrity_ok: integrityOk }),
          });
          attestEl.innerHTML = `
            <div class="grid grid-cols-2 gap-2 pt-1">
              <div><span class="text-stalker-muted">ATTESTATION ID:</span> <span class="text-white tabular">${this.escapeHtml(att.attestation_id || 'N/A')}</span></div>
              <div><span class="text-stalker-muted">INTEGRITY:</span> <span class="badge ${att.integrity_ok !== false ? 'badge-green' : 'badge-red'} text-xs">${att.integrity_ok !== false ? 'VERIFIED' : 'MISMATCH'}</span></div>
              <div class="col-span-2 truncate"><span class="text-stalker-muted">ED25519 SIG:</span> <span class="text-[#C084FC] tabular">${this.escapeHtml(att.signature || att.ed25519_sig || 'SIGNED')}</span></div>
            </div>`;
        } catch (err) {
          attestEl.innerHTML = `<div class="text-yellow-300">Local SHA-256: ${this.escapeHtml(clientHash)} (${integrityOk ? 'OK' : 'WARN'}) · Control-Plane offline: ${this.escapeHtml(err.message)}</div>`;
        }
      };

      const loadFlags = async () => {
        const flagsBody = document.getElementById('ac-flags-body');
        if (!flagsBody) return;
        try {
          const flags = await this.apiFetch('/api/anticheat/flags');
          const list = Array.isArray(flags) ? flags : (flags?.flags || []);
          if (!list.length) {
            flagsBody.innerHTML = '<tr><td colspan="4" class="text-xs text-stalker-muted">No recent anti-cheat flags recorded.</td></tr>';
            return;
          }
          flagsBody.innerHTML = list.slice(0, 10).map(f => {
            const sev = (f.severity || 'MEDIUM').toUpperCase();
            const badgeCls = sev === 'HIGH' || sev === 'CRITICAL' ? 'badge-red' : 'badge-yellow';
            return `
              <tr>
                <td class="text-xs">${this.escapeHtml(f.callsign || f.account_id || 'UNKNOWN')}</td>
                <td class="text-xs">${this.escapeHtml(f.flag_type || f.reason || 'INTEGRITY')}</td>
                <td><span class="badge ${badgeCls} text-xs">${this.escapeHtml(sev)}</span></td>
                <td class="tabular text-xs text-stalker-muted">${this.escapeHtml(f.created_at || 'RECENT')}</td>
              </tr>`;
          }).join('');
        } catch (err) {
          flagsBody.innerHTML = `<tr><td colspan="4" class="text-xs text-red-400">Unable to fetch flags: ${this.escapeHtml(err.message)}</td></tr>`;
        }
      };

      setTimeout(() => {
        runAttestation();
        loadFlags();
        document.getElementById('btn-rerun-attest')?.addEventListener('click', runAttestation);
      }, 50);
    }

    // 5. Honors / Achievements & Contracts
    openAchievements() {
      const acc = this.currentAccount;
      const mmr = acc?.mmr ?? 1000;
      const profileCard = acc
        ? `
          <div class="grid grid-cols-4 gap-3 bg-white/[0.03] border border-white/[0.08] p-3.5 rounded-sm mb-4">
            <div>
              <div class="text-xs text-stalker-muted font-space-grotesk">MMR</div>
              <div class="text-base font-bold text-[#C084FC] tabular">${mmr}</div>
            </div>
            <div>
              <div class="text-xs text-stalker-muted font-space-grotesk">RANK TIER</div>
              <div class="text-sm font-bold text-white">${this.escapeHtml(acc.rank_tier || 'ROOKIE')}</div>
            </div>
            <div>
              <div class="text-xs text-stalker-muted font-space-grotesk">FACTION</div>
              <div class="text-sm font-bold text-white">${this.escapeHtml(acc.faction || 'Loners')}</div>
            </div>
            <div>
              <div class="text-xs text-stalker-muted font-space-grotesk">CLAN TAG</div>
              <div class="text-sm font-bold text-white">${acc.clan_tag ? `[${this.escapeHtml(acc.clan_tag)}]` : 'NONE'}</div>
            </div>
          </div>`
        : `<div class="text-xs text-stalker-muted bg-white/[0.03] border border-white/[0.08] p-3 rounded-sm mb-4">Login to sync your live MMR, Rank Tier, Faction, and Clan Honors.</div>`;

      const html = `
        ${profileCard}
        <div class="space-y-3">
          <div class="flex justify-between items-center border-b border-white/[0.06] pb-2">
            <span class="text-stalker-text">First Extraction (Pripyat)</span>
            <span class="badge badge-green text-xs">UNLOCKED</span>
          </div>
          <div class="flex justify-between items-center border-b border-white/[0.06] pb-2">
            <span class="text-stalker-text">Zone Veteran (1200+ MMR)</span>
            <span class="badge ${mmr >= 1200 ? 'badge-green' : 'badge-purple'} text-xs tabular">${mmr >= 1200 ? 'UNLOCKED' : `${mmr} / 1200`}</span>
          </div>
          <div class="flex justify-between items-center border-b border-white/[0.06] pb-2">
            <span class="text-stalker-text">Squad Allegiance (Join a Clan)</span>
            <span class="badge ${acc?.clan_tag ? 'badge-green' : 'badge-purple'} text-xs">${acc?.clan_tag ? 'UNLOCKED' : 'LOCKED'}</span>
          </div>
          <div class="flex justify-between items-center">
            <span class="text-stalker-text">100-Player Lobby Veteran</span>
            <span class="tabular text-xs text-stalker-muted">LOCKED</span>
          </div>
        </div>`;
      this.openModal('ACHIEVEMENTS // ZONE HONORS', html);
    }

    async openContracts() {
      let servers = [];
      try {
        const res = await this.apiFetch('/api/servers/list');
        if (Array.isArray(res)) servers = res;
      } catch {
        servers = [];
      }

      const totalPlayers = servers.reduce((sum, s) => sum + (s.current_players || 0), 0);
      const serverListHtml = servers.length
        ? servers.slice(0, 4).map(s => `
            <div class="flex justify-between items-center text-xs border-b border-white/[0.05] py-1.5">
              <span class="text-white font-medium">${this.escapeHtml(s.name)}</span>
              <span class="tabular text-[#C084FC]">${s.current_players}/${s.max_players} online</span>
            </div>`).join('')
        : '<div class="text-xs text-stalker-muted">No live 60Hz servers reported by Control-Plane.</div>';

      const html = `
        <div class="space-y-4 custom-scrollbar max-h-96 overflow-y-auto pr-1">
          <div class="bg-white/[0.03] border border-white/[0.08] p-3.5 rounded-sm space-y-2">
            <div class="flex justify-between items-center">
              <span class="font-space-grotesk text-xs font-bold text-white">LIVE ZONE POPULATION</span>
              <span class="badge badge-purple text-xs tabular">${servers.length} NODES · ${totalPlayers} STALKERS</span>
            </div>
            ${serverListHtml}
          </div>

          <div class="space-y-2.5">
            <div class="font-space-grotesk text-xs font-bold text-white">ACTIVE DAILY CONTRACTS</div>
            <div class="bg-white/[0.03] border border-white/[0.08] p-3 rounded-sm flex justify-between items-center">
              <div>
                <div class="text-sm font-semibold text-white">Pripyat Artifact Sweep</div>
                <div class="text-xs text-stalker-muted">Extract 2 artifacts from anomaly fields</div>
              </div>
              <span class="badge badge-purple text-xs tabular">+250 SP</span>
            </div>
            <div class="bg-white/[0.03] border border-white/[0.08] p-3 rounded-sm flex justify-between items-center">
              <div>
                <div class="text-sm font-semibold text-white">60Hz Survivalist</div>
                <div class="text-xs text-stalker-muted">Survive 15 minutes in a ranked BR match</div>
              </div>
              <span class="badge badge-purple text-xs tabular">+400 SP</span>
            </div>
          </div>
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
      if (window.matchMedia('(prefers-reduced-motion: reduce)').matches) return;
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
      if (window.matchMedia('(prefers-reduced-motion: reduce)').matches) {
        canvas.style.display = 'none';
        return;
      }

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
              this.openDeployModal();
              break;
            case 'nodes':
              this.openServerBrowser();
              break;
            case 'loadout':
              this.openLoadoutModal();
              break;
            case 'comms':
              this.openCommsModal();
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

      // Live queue banner cancel button
      document.getElementById('mm-banner-cancel')?.addEventListener('click', () => {
        this.cancelMatchmaking();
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

      // Anti-cheat telemetry & integrity triggers
      document.getElementById('ac-badge')?.addEventListener('click', () => {
        this.openAntiCheatModal();
      });

      document.getElementById('btn-verify-nav')?.addEventListener('click', () => {
        this.openAntiCheatModal();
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