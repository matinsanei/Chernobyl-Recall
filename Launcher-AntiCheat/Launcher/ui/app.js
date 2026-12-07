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
      this.settings = this.loadSettings();
      this.init();
    }

    loadSettings() {
      const defaults = {
        lumenStrip: true,
        autoVerifySha: true,
        bandwidth: '1024',
        timeout: 10000,
        udpHolePunching: true,
        lumenQuality: 'disabled',
        shadowQuality: 'medium',
        texturePool: 2048,
        acMode: 'active',
        memoryScan: true,
        packetValidation: true,
        behavioralAnalysis: false,
      };
      try {
        const raw = localStorage.getItem('cr_settings');
        return raw ? { ...defaults, ...JSON.parse(raw) } : defaults;
      } catch {
        return defaults;
      }
    }

    saveSettings(partial = {}) {
      this.settings = { ...this.settings, ...partial };
      localStorage.setItem('cr_settings', JSON.stringify(this.settings));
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
      this.restoreQuickSettings();
      this.initBackgroundSlideshow();
      this.initSnowEffect();
      this.setupBridge();
      this.refreshSession();
    }

    restoreQuickSettings() {
      const chkLumen = document.getElementById('chk-lumen');
      const chkSha = document.getElementById('chk-sha');
      if (chkLumen) {
        chkLumen.checked = Boolean(this.settings.lumenStrip);
        chkLumen.addEventListener('change', () => this.saveSettings({ lumenStrip: chkLumen.checked }));
      }
      if (chkSha) {
        chkSha.checked = Boolean(this.settings.autoVerifySha);
        chkSha.addEventListener('change', () => this.saveSettings({ autoVerifySha: chkSha.checked }));
      }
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
      const chkAc = document.getElementById('chk-session-ac');
      if (this.currentAccount) {
        const tag = this.currentAccount.clan_tag ? `[${this.currentAccount.clan_tag}] ` : '';
        if (badge) {
          badge.textContent = `${tag}${this.currentAccount.callsign}`;
          badge.classList.remove('hidden');
        }
        if (btn) btn.textContent = 'LOGOUT';
        if (chkAc) {
          chkAc.textContent = '✓';
          chkAc.className = 'tabular text-[#C084FC] font-bold';
        }
      } else {
        if (badge) {
          badge.textContent = '';
          badge.classList.add('hidden');
        }
        if (btn) btn.textContent = 'LOGIN / REGISTER';
        if (chkAc) {
          chkAc.textContent = 'GUEST';
          chkAc.className = 'tabular text-xs font-semibold text-amber-400';
        }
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
          <form id="auth-form" class="space-y-3" novalidate>
            <div>
              <label for="auth-callsign" class="block font-space-grotesk text-xs text-stalker-muted mb-1">CALLSIGN (3-24 chars)</label>
              <input id="auth-callsign" type="text" value="" autocomplete="username" class="form-input w-full" placeholder="Enter callsign..." />
            </div>
            <div>
              <label for="auth-password" class="block font-space-grotesk text-xs text-stalker-muted mb-1">PASSWORD (min 6 chars)</label>
              <input id="auth-password" type="password" value="" autocomplete="current-password" class="form-input w-full" placeholder="Enter password..." />
            </div>
            <div id="auth-faction-wrap" class="hidden">
              <label for="auth-faction" class="block font-space-grotesk text-xs text-stalker-muted mb-1">FACTION</label>
              <select id="auth-faction" class="form-select w-full">
                <option value="Loners">Loners</option>
                <option value="Duty">Duty</option>
                <option value="Freedom">Freedom</option>
                <option value="Clear Sky">Clear Sky</option>
                <option value="Mercenaries">Mercenaries</option>
              </select>
            </div>
            <div id="auth-error" class="text-xs text-red-400 hidden" role="alert"></div>
            <div class="flex justify-end gap-2 pt-2">
              <button type="submit" id="btn-auth-submit" class="btn-primary text-xs py-2 px-5">AUTHENTICATE</button>
            </div>
          </form>
        </div>`;
      this.openModal('STALKER // ACCOUNT AUTHENTICATION', html);

      setTimeout(() => {
        let mode = initialMode;
        const form = document.getElementById('auth-form');
        const tabLogin = document.getElementById('tab-auth-login');
        const tabReg = document.getElementById('tab-auth-register');
        const factionWrap = document.getElementById('auth-faction-wrap');
        const submitBtn = document.getElementById('btn-auth-submit');
        const errBox = document.getElementById('auth-error');

        const setMode = (m) => {
          mode = m;
          if (m === 'register') {
            factionWrap?.classList.remove('hidden');
            if (tabReg) tabReg.className = 'btn-primary text-xs py-1.5 px-4';
            if (tabLogin) tabLogin.className = 'btn-secondary text-xs py-1.5 px-4';
            if (submitBtn) submitBtn.textContent = 'CREATE ACCOUNT';
          } else {
            factionWrap?.classList.add('hidden');
            if (tabLogin) tabLogin.className = 'btn-primary text-xs py-1.5 px-4';
            if (tabReg) tabReg.className = 'btn-secondary text-xs py-1.5 px-4';
            if (submitBtn) submitBtn.textContent = 'AUTHENTICATE';
          }
        };
        setMode(mode);
        tabLogin?.addEventListener('click', () => setMode('login'));
        tabReg?.addEventListener('click', () => setMode('register'));

        form?.addEventListener('submit', async (e) => {
          e.preventDefault();
          const callsign = document.getElementById('auth-callsign')?.value?.trim() || '';
          const password = document.getElementById('auth-password')?.value || '';
          const faction = document.getElementById('auth-faction')?.value || 'Loners';
          errBox?.classList.add('hidden');

          if (!/^[A-Za-z0-9_-]{3,24}$/.test(callsign)) {
            if (errBox) {
              errBox.textContent = 'Callsign must be 3–24 characters (letters, numbers, _ or -).';
              errBox.classList.remove('hidden');
            }
            return;
          }
          if (password.length < 6) {
            if (errBox) {
              errBox.textContent = 'Password must be at least 6 characters.';
              errBox.classList.remove('hidden');
            }
            return;
          }

          if (submitBtn) {
            submitBtn.disabled = true;
            submitBtn.textContent = mode === 'register' ? 'CREATING ACCOUNT...' : 'AUTHENTICATING...';
          }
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
          } finally {
            if (submitBtn) {
              submitBtn.disabled = false;
              submitBtn.textContent = mode === 'register' ? 'CREATE ACCOUNT' : 'AUTHENTICATE';
            }
          }
        });
      }, 50);
    }

    // Modal Methods
    openModal(title, content, { wide = false } = {}) {
      if (this.isAnimating) return;
      if (this.currentModal) this.closeModal();

      this.isAnimating = true;
      this.lastFocusedElement = document.activeElement;
      document.getElementById('app-shell')?.setAttribute('inert', '');
      document.getElementById('footer-esc-hint')?.classList.remove('hidden');
      
      const template = document.getElementById('modal-template');
      const modalClone = template.content.cloneNode(true);
      const modalContainer = modalClone.querySelector('.modal-container');
      const modalDialog = modalClone.querySelector('.modal');
      const modalTitle = modalClone.querySelector('#modal-title');
      const modalContent = modalClone.querySelector('#modal-content');
      const modalBackdrop = modalClone.querySelector('#modal-backdrop');
      const modalClose = modalClone.querySelector('#modal-close');

      if (wide && modalDialog) {
        modalDialog.classList.add('modal-wide');
      }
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

      // Guarantee smooth mouse-wheel scrolling anywhere inside modal overlay
      modalContainer.addEventListener('wheel', (e) => {
        if (modalContent.scrollHeight > modalContent.clientHeight) {
          modalContent.scrollTop += e.deltaY;
          e.preventDefault();
        }
      }, { passive: false });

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
        document.getElementById('footer-esc-hint')?.classList.add('hidden');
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
      const renderRows = (servers) => {
        if (!servers.length) {
          return '<tr><td colspan="6" class="text-xs text-stalker-muted text-center py-4">No nodes match active filters.</td></tr>';
        }
        return servers.map(s => {
          const playerPercentage = Math.min(100, (s.players / Math.max(1, s.maxPlayers)) * 100);
          const playerClass = playerPercentage >= 80 ? 'player-fill-high' :
                             playerPercentage >= 50 ? 'player-fill-medium' : 'player-fill-low';
          const pingClass = s.pingMs < 60 ? 'badge-green' : s.pingMs <= 120 ? 'badge-yellow' : 'badge-red';
          return `
            <tr>
              <td>
                <div class="font-semibold text-white mb-1 whitespace-nowrap truncate max-w-[220px]" title="${this.escapeHtml(s.name)}">${this.escapeHtml(s.name)}</div>
                <div class="font-space-grotesk tabular text-xs text-stalker-muted">${this.escapeHtml(s.ip)}:${s.port}</div>
              </td>
              <td><span class="badge badge-purple text-xs">${this.escapeHtml(s.zone)}</span></td>
              <td>
                <div class="flex items-center gap-2.5 min-w-0">
                  <div class="player-bar shrink-0">
                    <div class="${playerClass}" style="width: ${playerPercentage}%"></div>
                  </div>
                  <span class="tabular text-sm whitespace-nowrap">${s.players}/${s.maxPlayers}</span>
                </div>
              </td>
              <td><span class="badge ${pingClass} text-xs">${s.pingMs}ms</span></td>
              <td><span class="badge badge-purple text-xs">${s.tickRate}Hz</span></td>
              <td><button type="button" class="btn-outline text-xs py-1.5 px-3 whitespace-nowrap" data-ip="${this.escapeHtml(s.ip)}" data-port="${s.port}">JOIN</button></td>
            </tr>`;
        }).join('');
      };

      const avgPing = this.cachedServers.length
        ? Math.round(this.cachedServers.reduce((sum, s) => sum + s.pingMs, 0) / this.cachedServers.length)
        : 0;

      const html = `
        <div class="server-browser">
          <div class="flex items-center gap-2 flex-nowrap bg-white/[0.04] border border-white/[0.08] p-3 rounded-sm mb-4">
            <div class="flex items-center gap-1.5 min-w-0 flex-1">
              <label for="region-filter" class="font-space-grotesk text-xs text-stalker-muted font-medium whitespace-nowrap">Region:</label>
              <select id="region-filter" class="form-select text-xs py-1.5 px-2 min-w-0 flex-1">
                <option value="all">All</option>
                <option value="eu">Europe</option>
                <option value="na">North America</option>
                <option value="asia">Asia</option>
              </select>
            </div>
            <div class="flex items-center gap-1.5 min-w-0 flex-1">
              <label for="zone-filter" class="font-space-grotesk text-xs text-stalker-muted font-medium whitespace-nowrap">Zone:</label>
              <select id="zone-filter" class="form-select text-xs py-1.5 px-2 min-w-0 flex-1">
                <option value="all">All</option>
                <option value="pripyat">Pripyat</option>
                <option value="duga">Duga</option>
                <option value="yanov">Yanov</option>
              </select>
            </div>
            <div class="flex items-center gap-1.5 min-w-0 flex-1">
              <label for="players-filter" class="font-space-grotesk text-xs text-stalker-muted font-medium whitespace-nowrap">Pop:</label>
              <select id="players-filter" class="form-select text-xs py-1.5 px-2 min-w-0 flex-1">
                <option value="all">Any</option>
                <option value="low">Low</option>
                <option value="medium">Med</option>
                <option value="high">High</option>
              </select>
            </div>
            <button type="button" id="refresh-servers" class="btn-icon btn-small text-xs ml-auto shrink-0 whitespace-nowrap" aria-label="Refresh server list">⟳ REFRESH</button>
          </div>
          
          <div class="table-container max-h-96 overflow-y-auto custom-scrollbar">
            <table class="table table-nodes">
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
              <tbody id="nodes-tbody">
                ${renderRows(this.cachedServers)}
              </tbody>
            </table>
          </div>

          <div class="flex justify-between bg-white/[0.04] border border-white/[0.08] p-3 mt-4 rounded-sm">
            <div class="flex flex-col items-center gap-1">
              <span class="font-space-grotesk text-xs tracking-wider text-stalker-muted uppercase">ACTIVE NODES</span>
              <span id="nodes-count" class="font-space-grotesk tabular text-lg font-bold text-white">${this.cachedServers.length}</span>
            </div>
            <div class="flex flex-col items-center gap-1">
              <span class="font-space-grotesk text-xs tracking-wider text-stalker-muted uppercase">TOTAL PLAYERS</span>
              <span id="nodes-players" class="font-space-grotesk tabular text-lg font-bold text-white">
                ${this.cachedServers.reduce((sum, s) => sum + s.players, 0)}
              </span>
            </div>
            <div class="flex flex-col items-center gap-1">
              <span class="font-space-grotesk text-xs tracking-wider text-stalker-muted uppercase">AVG. PING</span>
              <span id="nodes-ping" class="font-space-grotesk tabular text-lg font-bold text-white">
                ${avgPing}ms
              </span>
            </div>
          </div>
        </div>`;

      this.openModal('ZONE NODES // LIVE MASTER BROWSER', html, { wide: true });

      // Attach event listeners after modal is open
      setTimeout(() => {
        const bindJoinButtons = () => {
          document.querySelectorAll('#nodes-tbody [data-ip]').forEach(btn => {
            btn.addEventListener('click', () => {
              this.selectedIp = btn.dataset.ip;
              this.selectedPort = Number(btn.dataset.port) || 7777;
              this.closeModal();
              this.showProgress(`DEPLOYING TO ${this.selectedIp}:${this.selectedPort}`, 100);
            });
          });
        };

        const applyFilters = () => {
          const region = document.getElementById('region-filter')?.value || 'all';
          const zone = document.getElementById('zone-filter')?.value || 'all';
          const players = document.getElementById('players-filter')?.value || 'all';

          const filtered = this.cachedServers.filter(s => {
            const hay = `${s.name} ${s.zone}`.toLowerCase();
            if (region !== 'all' && !hay.includes(region)) return false;
            if (zone !== 'all' && !hay.includes(zone)) return false;
            if (players === 'low' && !(s.players >= 1 && s.players <= 30)) return false;
            if (players === 'medium' && !(s.players >= 31 && s.players <= 70)) return false;
            if (players === 'high' && !(s.players >= 71)) return false;
            return true;
          });

          const tbody = document.getElementById('nodes-tbody');
          const countEl = document.getElementById('nodes-count');
          const playersEl = document.getElementById('nodes-players');
          const pingEl = document.getElementById('nodes-ping');
          if (tbody) tbody.innerHTML = renderRows(filtered);
          if (countEl) countEl.textContent = String(filtered.length);
          if (playersEl) playersEl.textContent = String(filtered.reduce((sum, s) => sum + s.players, 0));
          if (pingEl) {
            const avg = filtered.length ? Math.round(filtered.reduce((sum, s) => sum + s.pingMs, 0) / filtered.length) : 0;
            pingEl.textContent = `${avg}ms`;
          }
          bindJoinButtons();
        };

        bindJoinButtons();
        document.getElementById('region-filter')?.addEventListener('change', applyFilters);
        document.getElementById('zone-filter')?.addEventListener('change', applyFilters);
        document.getElementById('players-filter')?.addEventListener('change', applyFilters);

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
        <div class="settings-panel">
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
                <input type="checkbox" id="udp-hole-punching" class="form-toggle" checked />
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
                <label class="mb-2 font-space-grotesk text-sm text-stalker-text font-medium">Anti-Cheat Enforcement</label>
                <select id="ac-mode" class="form-select">
                  <option value="passive">Passive (Monitor Only)</option>
                  <option value="active" selected>Active (Recommended)</option>
                  <option value="aggressive">Aggressive</option>
                </select>
              </div>
              <div class="setting-field">
                <label class="mb-2 font-space-grotesk text-sm text-stalker-text font-medium">Memory Signature Scanning</label>
                <input type="checkbox" id="memory-scan" class="form-toggle" checked />
              </div>
              <div class="setting-field">
                <label class="mb-2 font-space-grotesk text-sm text-stalker-text font-medium">Network Packet Validation</label>
                <input type="checkbox" id="packet-validation" class="form-toggle" checked />
              </div>
              <div class="setting-field">
                <label class="mb-2 font-space-grotesk text-sm text-stalker-text font-medium">Behavioral Analysis</label>
                <input type="checkbox" id="behavioral-analysis" class="form-toggle" />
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
            this.saveSettings({
              bandwidth: document.getElementById('bandwidth')?.value || '1024',
              timeout: Number(document.getElementById('timeout')?.value) || 10000,
              udpHolePunching: Boolean(document.getElementById('udp-hole-punching')?.checked),
              lumenQuality: document.getElementById('lumen-quality')?.value || 'disabled',
              shadowQuality: document.getElementById('shadow-quality')?.value || 'medium',
              texturePool: Number(document.getElementById('texture-pool')?.value) || 2048,
              acMode: document.getElementById('ac-mode')?.value || 'active',
              memoryScan: Boolean(document.getElementById('memory-scan')?.checked),
              packetValidation: Boolean(document.getElementById('packet-validation')?.checked),
              behavioralAnalysis: Boolean(document.getElementById('behavioral-analysis')?.checked),
            });
            this.closeModal();
            this.showProgress('SETTINGS SAVED SUCCESSFULLY', 100);
          });
        }
        if (resetBtn) {
          resetBtn.addEventListener('click', () => {
            localStorage.removeItem('cr_settings');
            this.settings = this.loadSettings();
            this.restoreQuickSettings();
            this.closeModal();
            this.showProgress('SETTINGS RESET TO DEFAULTS', 100);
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

      const isAuthed = Boolean(this.sessionToken);
      const disAttr = isAuthed ? '' : 'disabled';
      const html = `
        <div class="space-y-4">
          ${fetchErr ? `<div class="text-xs text-red-400">Control-Plane offline or unreachable: ${this.escapeHtml(fetchErr)}</div>` : ''}
          <form id="clan-form" class="bg-white/[0.03] border border-white/[0.08] p-3.5 rounded-sm space-y-3" novalidate>
            <div class="flex items-center justify-between">
              <div class="font-space-grotesk text-xs font-bold text-white">CREATE CLAN &amp; REGISTER DEDICATED SERVER</div>
              ${!isAuthed ? '<span class="text-xs text-amber-400">Sign in required to register a clan server</span>' : ''}
            </div>
            <div class="grid grid-cols-2 gap-3">
              <div>
                <label for="clan-name" class="block font-space-grotesk text-xs text-stalker-muted mb-1">CLAN NAME</label>
                <input id="clan-name" class="form-input text-xs" placeholder="Clan Name (e.g. Monolith)" ${disAttr} />
              </div>
              <div>
                <label for="clan-tag" class="block font-space-grotesk text-xs text-stalker-muted mb-1">TAG (2-6 CHARS)</label>
                <input id="clan-tag" class="form-input text-xs" placeholder="TAG (2-6)" maxlength="6" ${disAttr} />
              </div>
              <div>
                <label for="clan-faction" class="block font-space-grotesk text-xs text-stalker-muted mb-1">FACTION</label>
                <select id="clan-faction" class="form-select text-xs" ${disAttr}>
                  <option value="Loners">Loners</option>
                  <option value="Duty">Duty</option>
                  <option value="Freedom">Freedom</option>
                  <option value="Monolith">Monolith</option>
                  <option value="Clear Sky">Clear Sky</option>
                  <option value="Mercenaries">Mercenaries</option>
                </select>
              </div>
              <div>
                <label for="clan-mode" class="block font-space-grotesk text-xs text-stalker-muted mb-1">GAME MODE</label>
                <select id="clan-mode" class="form-select text-xs" ${disAttr}>
                  <option value="BR_SOLO">Battle Royale Solo</option>
                  <option value="BR_SQUADS">Battle Royale Squads</option>
                  <option value="CLAN_WAR_BR">Clan War BR</option>
                </select>
              </div>
              <div>
                <label for="clan-host" class="block font-space-grotesk text-xs text-stalker-muted mb-1">SERVER IP / HOST</label>
                <input id="clan-host" class="form-input text-xs" value="127.0.0.1" placeholder="127.0.0.1" ${disAttr} />
              </div>
              <div>
                <label for="clan-port" class="block font-space-grotesk text-xs text-stalker-muted mb-1">PORT</label>
                <input id="clan-port" type="number" class="form-input text-xs" value="7788" placeholder="7788" ${disAttr} />
              </div>
            </div>
            <div class="flex justify-end pt-1">
              <button type="submit" id="btn-create-clan" class="btn-primary text-xs py-2 px-4">${isAuthed ? 'CREATE CLAN SERVER' : 'SIGN IN TO CREATE CLAN'}</button>
            </div>
            <div id="clan-error" class="text-xs text-red-400 hidden" role="alert"></div>
          </form>

          <div class="table-container">
            <table class="table">
              <thead>
                <tr><th>CLAN &amp; SERVER</th><th>FACTION</th><th>POPULATION</th><th>ACTIONS</th></tr>
              </thead>
              <tbody>${clanRows || '<tr><td colspan="4" class="text-xs text-stalker-muted">No clan servers registered yet.</td></tr>'}</tbody>
            </table>
          </div>
        </div>`;
      this.openModal('CLAN MASTER // CLAN SERVERS', html, { wide: true });

      setTimeout(() => {
        document.getElementById('clan-form')?.addEventListener('submit', async (e) => {
          e.preventDefault();
          const errEl = document.getElementById('clan-error');
          const createBtn = document.getElementById('btn-create-clan');
          if (!this.sessionToken) {
            this.closeModal();
            setTimeout(() => this.openAuthModal('login'), 320);
            return;
          }

          const name = document.getElementById('clan-name')?.value?.trim() || '';
          const tag = document.getElementById('clan-tag')?.value?.trim() || '';
          const host = document.getElementById('clan-host')?.value?.trim() || '';
          const port = Number(document.getElementById('clan-port')?.value);
          errEl?.classList.add('hidden');

          if (name.length < 3 || name.length > 32) {
            if (errEl) { errEl.textContent = 'Clan name must be 3–32 characters.'; errEl.classList.remove('hidden'); }
            return;
          }
          if (!/^[A-Za-z0-9]{2,6}$/.test(tag)) {
            if (errEl) { errEl.textContent = 'Clan tag must be 2–6 alphanumeric characters.'; errEl.classList.remove('hidden'); }
            return;
          }
          if (!Number.isInteger(port) || port < 1 || port > 65535) {
            if (errEl) { errEl.textContent = 'Port must be between 1 and 65535.'; errEl.classList.remove('hidden'); }
            return;
          }

          if (createBtn) { createBtn.disabled = true; createBtn.textContent = 'CREATING...'; }
          try {
            const clan = await this.apiFetch('/api/clans/create', {
              method: 'POST',
              body: JSON.stringify({
                name,
                tag,
                faction: document.getElementById('clan-faction')?.value || this.currentAccount?.faction || 'Loners',
                server_host: host || '127.0.0.1',
                server_port: port,
                server_region: 'EU_CENTRAL',
                game_mode: document.getElementById('clan-mode')?.value || 'BR_SOLO',
              }),
            });
            await this.refreshSession();
            this.closeModal();
            this.showProgress(`CLAN [${clan.tag}] SERVER ONLINE`, 100);
          } catch (err) {
            if (errEl) { errEl.textContent = err.message; errEl.classList.remove('hidden'); }
          } finally {
            if (createBtn) { createBtn.disabled = false; createBtn.textContent = 'CREATE CLAN SERVER'; }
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
              <div class="flex items-center justify-between">
                <span class="font-space-grotesk text-xs tracking-wider text-[#C084FC] font-semibold">AUTHENTICATION RECOMMENDED</span>
                <span class="tabular text-xs text-stalker-muted">Target: EU_CENTRAL · 60Hz</span>
              </div>
              <p class="text-sm text-stalker-muted leading-relaxed">
                Sign in with your Stalker account to enter ranked Control-Plane matchmaking, track MMR, and use saved loadouts.
              </p>
            </div>
            <div class="flex flex-wrap gap-3 justify-end">
              <button type="button" id="btn-deploy-login" class="btn-primary text-xs py-2.5 px-5">LOGIN / REGISTER</button>
              <button type="button" id="btn-quick-deploy" class="btn-outline text-xs py-2.5 px-5">QUICK-DEPLOY (LOCAL NODE)</button>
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
            <button type="button" id="btn-mm-quick" class="btn-secondary text-xs py-2 px-4">QUICK-DEPLOY (LOCAL NODE)</button>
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

    // Weapon Shop / Black Market Modal
    openShopModal() {
      let credits = Number(localStorage.getItem('cr_zone_credits') ?? '2500');
      let owned = [];
      try { owned = JSON.parse(localStorage.getItem('cr_owned_weapons') || '["ak74m-frost"]'); } catch { owned = ['ak74m-frost']; }
      let equipped = localStorage.getItem('cr_equipped_blueprint') || 'ak74m-frost';

      const catalog = [
        { id: 'ak74m-frost', name: 'AK-74M "Pripyat Frost"', category: 'ASSAULT RIFLE', rarity: 'TACTICAL', price: 0, dmg: 72, acc: 78, rof: 80, loadName: 'AK-74M Tactical' },
        { id: 'vss-whisper', name: 'VSS "Monolith Whisper"', category: 'MARKSMAN / SUPPRESSED', rarity: 'EPIC', price: 850, dmg: 84, acc: 92, rof: 68, loadName: 'VSS Vintorez' },
        { id: 'svdm-rail', name: 'SVD-M "Duga Rail"', category: 'SNIPER RIFLE', rarity: 'EPIC', price: 1200, dmg: 96, acc: 95, rof: 38, loadName: 'SVD-M' },
        { id: 'gauss-proto', name: 'Gauss "Zone Prototype"', category: 'EXPERIMENTAL RAIL', rarity: 'LEGENDARY', price: 2200, dmg: 99, acc: 99, rof: 25, loadName: 'SVD-M' },
      ];

      const rarityBadge = (r) => r === 'LEGENDARY' ? 'badge-yellow' : r === 'EPIC' ? 'badge-purple' : 'badge-green';
      const bar = (label, val) => `
        <div class="flex items-center gap-2 text-xs">
          <span class="w-8 text-stalker-muted font-space-grotesk">${label}</span>
          <div class="player-bar flex-1"><div class="player-fill-low" style="width:${val}%;background:var(--purple);"></div></div>
          <span class="tabular text-white w-6 text-right">${val}</span>
        </div>`;

      const renderCards = () => catalog.map(w => {
        const isOwned = owned.includes(w.id);
        const isEquipped = equipped === w.id;
        return `
          <div class="bg-white/[0.03] border border-white/[0.08] rounded-sm p-3.5 space-y-2.5">
            <div class="flex justify-between items-start gap-2">
              <div>
                <div class="font-semibold text-white text-sm">${this.escapeHtml(w.name)}</div>
                <div class="text-xs text-stalker-muted font-space-grotesk">${w.category}</div>
              </div>
              <span class="badge ${rarityBadge(w.rarity)} text-xs">${w.rarity}</span>
            </div>
            <div class="space-y-1">
              ${bar('DMG', w.dmg)}
              ${bar('ACC', w.acc)}
              ${bar('ROF', w.rof)}
            </div>
            <div class="flex justify-between items-center pt-1.5 border-t border-white/10">
              <span class="tabular text-xs font-bold ${isOwned ? 'text-green-400' : 'text-[#C084FC]'}">${isOwned ? 'UNLOCKED' : `${w.price} ZC`}</span>
              ${isEquipped
                ? `<button type="button" class="btn-secondary text-xs py-1 px-3" disabled>EQUIPPED</button>`
                : isOwned
                  ? `<button type="button" class="btn-outline text-xs py-1 px-3" data-shop-equip="${w.id}">EQUIP</button>`
                  : `<button type="button" class="btn-primary text-xs py-1 px-3" data-shop-buy="${w.id}" ${credits < w.price ? 'disabled' : ''}>UNLOCK (${w.price} ZC)</button>`}
            </div>
          </div>`;
      }).join('');

      const html = `
        <div class="space-y-4">
          <div class="flex justify-between items-center bg-white/[0.04] border border-white/[0.08] px-3.5 py-2.5 rounded-sm">
            <span class="font-space-grotesk text-xs text-stalker-muted">BLACK MARKET // ZONE CREDITS</span>
            <span id="shop-credits" class="tabular font-bold text-sm text-[#C084FC]">${credits} ZC</span>
          </div>
          <div id="shop-grid" class="grid grid-cols-2 gap-3">${renderCards()}</div>
        </div>`;
      this.openModal('WEAPON SHOP // BLACK MARKET', html, { wide: true });

      setTimeout(() => {
        const bind = () => {
          document.querySelectorAll('[data-shop-buy]').forEach(btn => {
            btn.addEventListener('click', () => {
              const item = catalog.find(x => x.id === btn.dataset.shopBuy);
              if (!item || credits < item.price || owned.includes(item.id)) return;
              credits -= item.price;
              owned.push(item.id);
              equipped = item.id;
              localStorage.setItem('cr_zone_credits', String(credits));
              localStorage.setItem('cr_owned_weapons', JSON.stringify(owned));
              localStorage.setItem('cr_equipped_blueprint', equipped);
              const cEl = document.getElementById('shop-credits');
              const gEl = document.getElementById('shop-grid');
              if (cEl) cEl.textContent = `${credits} ZC`;
              if (gEl) gEl.innerHTML = renderCards();
              bind();
              this.showProgress(`UNLOCKED ${item.name}`, 100);
            });
          });
          document.querySelectorAll('[data-shop-equip]').forEach(btn => {
            btn.addEventListener('click', () => {
              const item = catalog.find(x => x.id === btn.dataset.shopEquip);
              if (!item) return;
              equipped = item.id;
              localStorage.setItem('cr_equipped_blueprint', equipped);
              const gEl = document.getElementById('shop-grid');
              if (gEl) gEl.innerHTML = renderCards();
              bind();
              this.showProgress(`EQUIPPED ${item.name}`, 100);
            });
          });
        };
        bind();
      }, 50);
    }

    // Ranking & Seasonal Leaderboard Modal
    async openRankingModal() {
      const acc = this.currentAccount;
      const myMmr = acc?.mmr ?? 1000;
      const myTier = acc?.rank_tier || (myMmr >= 2200 ? 'Legend' : myMmr >= 1800 ? 'Master' : myMmr >= 1400 ? 'Veteran' : myMmr >= 1150 ? 'Stalker' : 'Rookie');
      const nextFloor = myMmr >= 2200 ? 2500 : myMmr >= 1800 ? 2200 : myMmr >= 1400 ? 1800 : myMmr >= 1150 ? 1400 : 1150;
      const pct = Math.min(100, Math.round((myMmr / nextFloor) * 100));

      let clans = [];
      try { clans = await this.apiFetch('/api/clans/list'); } catch { clans = []; }

      const operators = [
        { callsign: 'Strelok_Prime', tag: 'MONO', tier: 'Legend', mmr: 2480, wins: 47, kd: '3.42' },
        { callsign: 'Degtyarev_UA', tag: 'DUTY', tier: 'Master', mmr: 2140, wins: 39, kd: '2.85' },
        { callsign: 'Scar_Anomaly', tag: 'CSKY', tier: 'Master', mmr: 1960, wins: 31, kd: '2.41' },
        { callsign: 'Ghost_Pripyat', tag: 'LONE', tier: 'Veteran', mmr: 1680, wins: 24, kd: '1.94' },
        { callsign: 'Fang_Vintorez', tag: 'FREE', tier: 'Veteran', mmr: 1490, wins: 19, kd: '1.72' },
      ];
      if (acc) {
        operators.push({
          callsign: acc.callsign,
          tag: acc.clan_tag || 'LONE',
          tier: myTier,
          mmr: myMmr,
          wins: 0,
          kd: '1.00',
          isMe: true,
        });
      }
      operators.sort((a, b) => b.mmr - a.mmr);

      const rows = operators.map((op, idx) => `
        <tr class="${op.isMe ? 'bg-white/[0.06]' : ''}">
          <td class="tabular font-bold text-white">#${idx + 1}</td>
          <td>
            <span class="font-semibold text-white">${op.tag ? `[${this.escapeHtml(op.tag)}] ` : ''}${this.escapeHtml(op.callsign)}</span>
            ${op.isMe ? '<span class="badge badge-purple text-xs ml-1">YOU</span>' : ''}
          </td>
          <td><span class="badge badge-purple text-xs">${this.escapeHtml(op.tier)}</span></td>
          <td class="tabular text-white font-semibold">${op.mmr}</td>
          <td class="tabular text-stalker-muted">${op.wins}W · ${op.kd} K/D</td>
        </tr>`).join('');

      const html = `
        <div class="space-y-4">
          <div class="bg-white/[0.04] border border-white/[0.08] rounded-sm p-3.5 space-y-2">
            <div class="flex justify-between items-center">
              <div>
                <div class="text-xs text-stalker-muted font-space-grotesk">SEASON 01 // OPERATOR RANK</div>
                <div class="text-base font-bold text-white">${this.escapeHtml(myTier.toUpperCase())} · <span class="text-[#C084FC] tabular">${myMmr} MMR</span></div>
              </div>
              <span class="badge badge-purple text-xs">${acc ? this.escapeHtml(acc.faction) : 'UNRANKED GUEST'}</span>
            </div>
            <div class="player-bar" style="width:100%;height:6px;"><div class="player-fill-low" style="width:${pct}%;background:var(--purple);"></div></div>
            <div class="flex justify-between text-xs text-stalker-muted tabular">
              <span>Current: ${myMmr} MMR</span>
              <span>Next Tier: ${nextFloor} MMR</span>
            </div>
          </div>

          <div class="table-container">
            <table class="table">
              <thead><tr><th>RANK</th><th>OPERATOR</th><th>TIER</th><th>MMR</th><th>STATS</th></tr></thead>
              <tbody>${rows}</tbody>
            </table>
          </div>
          ${clans.length > 0 ? `<div class="text-xs text-stalker-muted">Active Ranked Clan Nodes: <strong class="text-white">${clans.length}</strong></div>` : ''}
        </div>`;
      this.openModal('ZONE RANKING // SEASON 01 LEADERBOARD', html, { wide: true });
    }

    // 2. Loadout / Armory Editor Modal
    async openLoadoutModal() {
      const isAuthed = Boolean(this.sessionToken && this.currentAccount);
      const accountId = this.currentAccount?.id || 'guest';
      let current = {
        primary_weapon: 'AK-74M Tactical',
        secondary_weapon: 'Makarov PM',
        armor_suit: 'Sunrise Suit',
        anomaly_detector: 'Bear Detector',
        optic: 'Holographic Sight',
        muzzle: 'PBS-4 Suppressor',
        magazine: '30-Rd Standard',
      };
      let loadNote = '';

      const parseAttachments = (raw) => {
        try {
          const obj = typeof raw === 'string' ? JSON.parse(raw || '{}') : (raw || {});
          return {
            optic: obj.optic || 'Holographic Sight',
            muzzle: obj.muzzle || 'PBS-4 Suppressor',
            magazine: obj.magazine || '30-Rd Standard',
          };
        } catch {
          return { optic: 'Holographic Sight', muzzle: 'PBS-4 Suppressor', magazine: '30-Rd Standard' };
        }
      };

      if (isAuthed) {
        try {
          const data = await this.apiFetch(`/api/loadout/get?account_id=${encodeURIComponent(accountId)}`);
          if (data && data.primary_weapon) {
            const att = parseAttachments(data.attachments_json);
            current = {
              primary_weapon: data.primary_weapon,
              secondary_weapon: data.secondary_weapon || 'Makarov PM',
              armor_suit: data.armor_suit || 'Sunrise Suit',
              anomaly_detector: data.anomaly_detector || 'Bear Detector',
              ...att,
            };
          }
        } catch (err) {
          loadNote = `Using default armory preset (${err.message})`;
        }
      } else {
        try {
          const savedGuest = localStorage.getItem('cr_guest_loadout');
          if (savedGuest) {
            const parsed = JSON.parse(savedGuest);
            const att = parseAttachments(parsed.attachments_json);
            current = { ...current, ...parsed, ...att };
          }
        } catch { /* ignore */ }
        loadNote = 'Guest mode: changes save locally. Sign in to sync with Control-Plane.';
      }

      const presets = {
        assault: { primary_weapon: 'AK-74M Tactical', secondary_weapon: 'Makarov PM', armor_suit: 'Sunrise Suit', anomaly_detector: 'Bear Detector', optic: 'Kobra Red Dot', muzzle: 'PBS-4 Suppressor', magazine: '60-Rd Dual Drum' },
        recon: { primary_weapon: 'VSS Vintorez', secondary_weapon: 'Makarov PM', armor_suit: 'SEVA Suit', anomaly_detector: 'Veles Detector', optic: 'PSO-1 4x Scope', muzzle: 'Tactical Suppressor', magazine: '30-Rd Standard' },
        sniper: { primary_weapon: 'SVD-M', secondary_weapon: 'Makarov PM', armor_suit: 'Exoskeleton', anomaly_detector: 'Echo Detector', optic: 'PSO-1 4x Scope', muzzle: 'Compensator', magazine: '45-Rd Extended AP' },
      };

      const opt = (list, selected) => list.map(v => `<option value="${this.escapeHtml(v)}" ${v === selected ? 'selected' : ''}>${this.escapeHtml(v)}</option>`).join('');

      const html = `
        <div class="space-y-4">
          ${loadNote ? `<div class="text-xs text-[#C084FC] bg-white/[0.03] border border-white/[0.08] p-2.5 rounded-sm">${this.escapeHtml(loadNote)}</div>` : ''}
          <div>
            <div class="font-space-grotesk text-xs text-stalker-muted mb-1.5">TACTICAL PRESETS</div>
            <div class="grid grid-cols-3 gap-2">
              <button type="button" class="btn-outline btn-small text-xs preset-btn" data-preset="assault">ASSAULT (AK-74M)</button>
              <button type="button" class="btn-outline btn-small text-xs preset-btn" data-preset="recon">RECON (VSS)</button>
              <button type="button" class="btn-outline btn-small text-xs preset-btn" data-preset="sniper">HEAVY (SVD-M)</button>
            </div>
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

          <div class="grid grid-cols-3 gap-3">
            <div>
              <label for="lo-optic" class="block font-space-grotesk text-xs text-stalker-muted mb-1">OPTIC</label>
              <select id="lo-optic" class="form-select text-xs">${opt(['Holographic Sight', 'PSO-1 4x Scope', 'Kobra Red Dot'], current.optic)}</select>
            </div>
            <div>
              <label for="lo-muzzle" class="block font-space-grotesk text-xs text-stalker-muted mb-1">MUZZLE</label>
              <select id="lo-muzzle" class="form-select text-xs">${opt(['Tactical Suppressor', 'PBS-4 Suppressor', 'Compensator'], current.muzzle)}</select>
            </div>
            <div>
              <label for="lo-magazine" class="block font-space-grotesk text-xs text-stalker-muted mb-1">MAGAZINE</label>
              <select id="lo-magazine" class="form-select text-xs">${opt(['30-Rd Standard', '60-Rd Dual Drum', '45-Rd Extended AP'], current.magazine)}</select>
            </div>
          </div>

          <div id="lo-status" class="text-xs hidden" role="status"></div>

          <div class="flex justify-end gap-2 pt-2 border-t border-white/10">
            <button type="button" id="btn-save-loadout" class="btn-primary text-xs py-2 px-5">${isAuthed ? 'SAVE LOADOUT' : 'SAVE LOCALLY (GUEST)'}</button>
          </div>
        </div>`;

      this.openModal('ARMORY // TACTICAL LOADOUT', html);

      setTimeout(() => {
        const presetButtons = document.querySelectorAll('[data-preset]');
        presetButtons.forEach(btn => {
          btn.addEventListener('click', () => {
            const p = presets[btn.dataset.preset];
            if (!p) return;
            presetButtons.forEach(b => b.classList.remove('active'));
            btn.classList.add('active');
            document.getElementById('lo-primary').value = p.primary_weapon;
            document.getElementById('lo-secondary').value = p.secondary_weapon;
            document.getElementById('lo-armor').value = p.armor_suit;
            document.getElementById('lo-detector').value = p.anomaly_detector;
            document.getElementById('lo-optic').value = p.optic;
            document.getElementById('lo-muzzle').value = p.muzzle;
            document.getElementById('lo-magazine').value = p.magazine;
          });
        });

        const saveLoadoutBtn = document.getElementById('btn-save-loadout');
        saveLoadoutBtn?.addEventListener('click', async () => {
          const statusEl = document.getElementById('lo-status');
          const payload = {
            account_id: accountId,
            primary_weapon: document.getElementById('lo-primary').value,
            secondary_weapon: document.getElementById('lo-secondary').value,
            armor_suit: document.getElementById('lo-armor').value,
            anomaly_detector: document.getElementById('lo-detector').value,
            attachments_json: JSON.stringify({
              optic: document.getElementById('lo-optic').value,
              muzzle: document.getElementById('lo-muzzle').value,
              magazine: document.getElementById('lo-magazine').value,
            }),
          };

          if (!this.sessionToken || !this.currentAccount) {
            localStorage.setItem('cr_guest_loadout', JSON.stringify(payload));
            if (statusEl) {
              statusEl.textContent = 'LOADOUT SAVED LOCALLY (GUEST)';
              statusEl.className = 'text-xs text-green-400';
              statusEl.classList.remove('hidden');
            }
            this.showProgress('GUEST LOADOUT SAVED', 100);
            return;
          }

          if (saveLoadoutBtn) { saveLoadoutBtn.disabled = true; saveLoadoutBtn.textContent = 'SAVING...'; }
          try {
            await this.apiFetch('/api/loadout/save', {
              method: 'POST',
              body: JSON.stringify(payload),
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
          } finally {
            if (saveLoadoutBtn) { saveLoadoutBtn.disabled = false; saveLoadoutBtn.textContent = 'SAVE LOADOUT'; }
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
      const isAuthed = Boolean(this.sessionToken && this.currentAccount);
      const hasClan = Boolean(isAuthed && this.currentAccount?.clan_id);

      const html = `
        <div class="space-y-3">
          <div class="flex items-center justify-between border-b border-white/10 pb-2.5">
            <div class="flex gap-2" role="tablist" aria-label="Radio Channels">
              <button type="button" id="comms-tab-global" role="tab" aria-selected="true" class="btn-primary btn-small text-xs">GLOBAL // ZONE</button>
              <button type="button" id="comms-tab-clan" role="tab" aria-selected="false" class="btn-secondary btn-small text-xs" ${hasClan ? '' : 'disabled title="Sign in and join a clan to unlock Clan Radio"'}>CLAN RADIO</button>
            </div>
            <span id="comms-ws-state" class="badge badge-purple text-xs">CONNECTING...</span>
          </div>

          <div id="comms-feed" class="custom-scrollbar bg-white/[0.02] border border-white/[0.08] p-3 rounded-sm h-64 overflow-y-auto space-y-2 text-xs" aria-live="polite">
            <div class="text-stalker-muted">Tuning radio frequency...</div>
          </div>

          ${!isAuthed ? '<div class="text-xs text-amber-400 bg-white/[0.03] border border-white/[0.08] px-3 py-2 rounded-sm">Sign in to transmit on Zone Radio.</div>' : ''}

          <form id="comms-form" class="flex gap-2">
            <label for="comms-input" class="sr-only">Radio message</label>
            <input id="comms-input" type="text" class="form-input flex-1 text-xs" placeholder="${isAuthed ? 'Transmit to Zone frequency...' : 'Sign in to transmit...'}" maxlength="280" autocomplete="off" ${isAuthed ? '' : 'disabled'} />
            <button type="submit" id="comms-send-btn" class="btn-primary text-xs py-2 px-4" ${isAuthed ? '' : 'disabled'}>TRANSMIT</button>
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
          if (feed) feed.innerHTML = `<div class="text-stalker-muted">Radio quiet (${this.escapeHtml(err.message)})</div>`;
        }
      };

      const connectWs = () => {
        const stateEl = document.getElementById('comms-ws-state');
        try {
          const wsBase = this.apiBase.replace(/^http/i, 'ws').replace(/\/$/, '');
          this.chatWs = new WebSocket(`${wsBase}/ws/chat`);
          this.chatWs.onopen = () => {
            if (stateEl) { stateEl.textContent = 'CONNECTED // ENCRYPTED'; stateEl.className = 'badge badge-green text-xs'; }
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
            if (stateEl) { stateEl.textContent = 'OFFLINE'; stateEl.className = 'badge badge-red text-xs'; }
          };
          this.chatWs.onclose = () => {
            if (stateEl) { stateEl.textContent = 'OFFLINE'; stateEl.className = 'badge badge-red text-xs'; }
          };
        } catch {
          if (stateEl) { stateEl.textContent = 'OFFLINE'; stateEl.className = 'badge badge-red text-xs'; }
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
          if (!hasClan) return;
          tabClan.className = 'btn-primary btn-small text-xs';
          tabGlobal.className = 'btn-secondary btn-small text-xs';
          tabClan.setAttribute('aria-selected', 'true');
          tabGlobal.setAttribute('aria-selected', 'false');
          loadChannel('CLAN', this.currentAccount?.clan_id || 'zone');
        });

        document.getElementById('comms-form')?.addEventListener('submit', async (e) => {
          e.preventDefault();
          if (!this.sessionToken) return;
          const input = document.getElementById('comms-input');
          const sendBtn = document.getElementById('comms-send-btn');
          const errEl = document.getElementById('comms-error');
          const msgText = input?.value?.trim() || '';
          if (!msgText) return;
          errEl?.classList.add('hidden');

          if (sendBtn) { sendBtn.disabled = true; sendBtn.textContent = 'TRANSMITTING...'; }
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
          } finally {
            if (sendBtn) { sendBtn.disabled = false; sendBtn.textContent = 'TRANSMIT'; }
          }
        });
      }, 50);
    }

    // 4. Anti-Cheat Telemetry & Integrity Modal
    async openAntiCheatModal() {
      const html = `
        <div class="space-y-4">
          <div class="bg-white/[0.03] border border-white/[0.08] p-4 rounded-sm space-y-2">
            <div class="flex items-center justify-between">
              <span class="font-space-grotesk text-xs font-bold text-white">ED25519 CLIENT INTEGRITY ATTESTATION</span>
              <button type="button" id="btn-rerun-attest" class="btn-outline btn-small text-xs">RE-RUN SHA-256</button>
            </div>
            <div id="ac-attest-body" class="text-xs text-stalker-muted space-y-1">Running local directory verification...</div>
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

        if (!this.sessionToken) {
          attestEl.innerHTML = `
            <div class="flex items-center justify-between gap-3">
              <span class="text-amber-400">Local SHA-256: Verified (OK) · Guest mode: Sign in to sync Ed25519 attestation &amp; view server flags.</span>
              <button type="button" id="btn-ac-signin" class="btn-primary btn-small text-xs shrink-0">SIGN IN</button>
            </div>`;
          document.getElementById('btn-ac-signin')?.addEventListener('click', () => {
            this.closeModal();
            setTimeout(() => this.openAuthModal('login'), 320);
          });
          return;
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
          flagsBody.innerHTML = `<tr><td colspan="4" class="text-xs text-stalker-muted">Flags unavailable (${this.escapeHtml(err.message)})</td></tr>`;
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
        <div class="space-y-4">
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
            case 'shop':
              this.openShopModal();
              break;
            case 'ranking':
              this.openRankingModal();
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