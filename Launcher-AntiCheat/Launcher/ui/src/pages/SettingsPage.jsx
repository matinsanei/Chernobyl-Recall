import React, { useState, useEffect } from 'react';
import { CheckmarkFilled, Folder, Reset, Save, WarningAlt } from '@carbon/icons-react';
import { getApiBase, setApiBase, loadSettings, saveSettings, getElectronAPI } from '../api/client';

const DEFAULT_SETTINGS = {
  lumenStrip: true,
  autoVerifySha: true,
  bandwidth: '1024',
  timeout: 10000,
  udpHolePunching: true,
  gameDirectory: 'C:\\Program Files\\S.T.A.L.K.E.R. 2\\',
  lumenQuality: 'disabled',
  shadowQuality: 'medium',
  texturePool: 2048,
  acMode: 'active',
  memoryScan: true,
  packetValidation: true,
  behavioralAnalysis: false,
};

function mapDesktopToFlat(cfg, prev) {
  if (!cfg || typeof cfg !== 'object') return prev;
  const net = cfg.network && typeof cfg.network === 'object' ? cfg.network : {};
  const gfx = cfg.graphics && typeof cfg.graphics === 'object' ? cfg.graphics : {};
  const ac = cfg.anticheat && typeof cfg.anticheat === 'object' ? cfg.anticheat : {};
  const lnch = cfg.launcher && typeof cfg.launcher === 'object' ? cfg.launcher : {};

  return {
    ...prev,
    bandwidth: String(net.bandwidth ?? cfg.bandwidth ?? prev.bandwidth),
    timeout: Number(net.timeout ?? cfg.timeout ?? prev.timeout) || 10000,
    udpHolePunching: Boolean(net.udpHolePunching ?? cfg.udpHolePunching ?? prev.udpHolePunching),
    gameDirectory: gfx.gameDirectory ?? cfg.gameDirectory ?? cfg.gameDir ?? prev.gameDirectory,
    lumenQuality: gfx.lumenQuality ?? cfg.lumenQuality ?? prev.lumenQuality,
    shadowQuality: gfx.shadowQuality ?? cfg.shadowQuality ?? prev.shadowQuality,
    texturePool: Number(gfx.texturePool ?? cfg.texturePool ?? prev.texturePool) || 2048,
    acMode: ac.mode ?? cfg.acMode ?? prev.acMode,
    memoryScan: Boolean(ac.memoryScan ?? cfg.memoryScan ?? prev.memoryScan),
    packetValidation: Boolean(ac.packetValidation ?? cfg.packetValidation ?? prev.packetValidation),
    behavioralAnalysis: Boolean(ac.behavioralAnalysis ?? cfg.behavioralAnalysis ?? prev.behavioralAnalysis),
    lumenStrip: Boolean(lnch.stripLumenGI ?? cfg.lumenStrip ?? prev.lumenStrip),
    autoVerifySha: Boolean(lnch.autoVerifySHA256 ?? cfg.autoVerifySha ?? prev.autoVerifySha),
  };
}

function mapFlatToDesktop(flat, masterServerUrl) {
  return {
    network: {
      masterServer: masterServerUrl,
      bandwidth: Number(flat.bandwidth) || 1024,
      timeout: Number(flat.timeout) || 10000,
      udpHolePunching: Boolean(flat.udpHolePunching),
    },
    graphics: {
      gameDirectory: flat.gameDirectory || '',
      lumenQuality: flat.lumenQuality || 'disabled',
      shadowQuality: flat.shadowQuality || 'medium',
      texturePool: Number(flat.texturePool) || 2048,
    },
    anticheat: {
      mode: flat.acMode || 'active',
      memoryScan: Boolean(flat.memoryScan),
      packetValidation: Boolean(flat.packetValidation),
      behavioralAnalysis: Boolean(flat.behavioralAnalysis),
    },
    launcher: {
      stripLumenGI: Boolean(flat.lumenStrip),
      autoVerifySHA256: Boolean(flat.autoVerifySha),
    },
  };
}

export default function SettingsPage({ showToast }) {
  const defaultOrigin =
    typeof window !== 'undefined' ? window.location.origin : 'http://127.0.0.1:3000';
  const [masterServer, setMasterServer] = useState(() => getApiBase() || defaultOrigin);
  const [settings, setSettings] = useState(() => {
    const stored = loadSettings();
    return {
      ...DEFAULT_SETTINGS,
      ...stored,
      gameDirectory: stored.gameDirectory || stored.gameDir || DEFAULT_SETTINGS.gameDirectory,
    };
  });
  const [pingStatus, setPingStatus] = useState(null);
  const [pinging, setPinging] = useState(false);
  const [verifyStatus, setVerifyStatus] = useState(null);
  const [verifying, setVerifying] = useState(false);

  useEffect(() => {
    let mounted = true;
    const electronAPI = getElectronAPI?.();
    if (electronAPI?.loadSettings) {
      electronAPI
        .loadSettings()
        .then((electronCfg) => {
          if (!mounted || !electronCfg || typeof electronCfg !== 'object') return;
          if (electronCfg.network?.masterServer) {
            const ms = String(electronCfg.network.masterServer).trim();
            if (ms) {
              setMasterServer(ms.startsWith('http') ? ms : `http://${ms}`);
            }
          }
          setSettings((prev) => mapDesktopToFlat(electronCfg, prev));
        })
        .catch(() => {});
    }
    return () => {
      mounted = false;
    };
  }, []);

  const updateField = (key, value) => {
    setSettings((prev) => ({ ...prev, [key]: value }));
  };

  const handleTestPing = async () => {
    const raw = masterServer.trim();
    if (!raw) return;
    const base = raw.startsWith('http')
      ? raw.replace(/\/$/, '')
      : `http://${raw.replace(/\/$/, '')}`;
    setPinging(true);
    setPingStatus(null);
    const t0 = performance.now();
    try {
      const res = await fetch(`${base}/health`, { method: 'GET' });
      const ms = Math.max(1, Math.round(performance.now() - t0));
      if (res.ok) {
        setPingStatus({ ok: true, text: `Reachable · ${ms}ms` });
      } else {
        setPingStatus({ ok: false, text: `HTTP ${res.status}` });
      }
    } catch (err) {
      setPingStatus({ ok: false, text: err?.message || 'Unreachable' });
    } finally {
      setPinging(false);
    }
  };

  const handleVerifyDirectory = async () => {
    setVerifying(true);
    setVerifyStatus(null);
    try {
      const electronAPI = getElectronAPI?.();
      if (electronAPI?.verifyGameDirectory) {
        const res = await electronAPI.verifyGameDirectory(settings.gameDirectory);
        const ok = Boolean(res?.valid ?? res?.found ?? res === true);
        setVerifyStatus({
          ok,
          text: res?.message || (ok ? 'Game executable verified' : 'Executable not found'),
        });
      } else {
        setVerifyStatus({
          ok: false,
          text: 'Desktop IPC unavailable in browser preview',
        });
      }
    } catch (err) {
      setVerifyStatus({ ok: false, text: err?.message || 'Verification failed' });
    } finally {
      setVerifying(false);
    }
  };

  const handleSave = async () => {
    const raw = masterServer.trim();
    const normalizedMaster = raw
      ? raw.startsWith('http')
        ? raw
        : `http://${raw}`
      : getApiBase();

    const electronAPI = getElectronAPI?.();
    if (electronAPI?.saveSettings) {
      try {
        const desktopPayload = mapFlatToDesktop(settings, normalizedMaster);
        const res = await electronAPI.saveSettings(desktopPayload);
        if (res?.success === false) {
          showToast?.(res?.error || 'Failed to save configuration', 'error');
          return;
        }
      } catch (err) {
        showToast?.(err?.message || 'Failed to save configuration', 'error');
        return;
      }
    }

    if (raw) {
      setApiBase(normalizedMaster);
      setMasterServer(normalizedMaster);
    }
    saveSettings({ ...settings, gameDir: settings.gameDirectory });
    showToast?.('Settings saved', 'success');
  };

  const handleReset = async () => {
    const fresh = { ...DEFAULT_SETTINGS };
    const defaultMaster = defaultOrigin;

    const electronAPI = getElectronAPI?.();
    if (electronAPI?.saveSettings) {
      try {
        const res = await electronAPI.saveSettings(mapFlatToDesktop(fresh, defaultMaster));
        if (res?.success === false) {
          showToast?.(res?.error || 'Failed to reset configuration', 'error');
          return;
        }
      } catch (err) {
        showToast?.(err?.message || 'Failed to reset configuration', 'error');
        return;
      }
    }

    try {
      localStorage.removeItem('cr_settings');
    } catch {
      // ignore storage errors
    }
    setSettings(fresh);
    saveSettings({ ...fresh, gameDir: fresh.gameDirectory });
    setPingStatus(null);
    setVerifyStatus(null);
    showToast?.('Settings reset to defaults', 'info');
  };

  return (
    <div className="px-5 sm:px-8 py-7">
      <div className="max-w-6xl mx-auto space-y-6">
        {/* Header */}
        <div className="flex flex-wrap items-end justify-between gap-4">
          <div className="space-y-2">
            <div className="flex items-center gap-3">
              <img
                src="./playstation/xmb/settings.png"
                alt=""
                draggable={false}
                referrerPolicy="no-referrer"
                className="h-7 w-7 object-contain opacity-95"
              />
              <h1 className="text-2xl font-semibold tracking-tight text-white">
                System &amp; Engine Settings
              </h1>
            </div>
            <div className="xmb-hairline w-64" />
            <p className="text-[13px] text-white/65">
              Network endpoints, UE 5.5.4 rendering budgets, and Zone-Shield integrity preferences
            </p>
          </div>

          <div className="flex items-center gap-2.5">
            <button type="button" onClick={handleReset} className="btn-secondary btn-small">
              <Reset size={14} />
              Reset defaults
            </button>
            <button type="button" onClick={handleSave} className="btn-primary btn-small">
              <Save size={14} />
              Save settings
            </button>
          </div>
        </div>

        {/* 2-Column Frosted Glass Grid */}
        <div className="grid grid-cols-1 lg:grid-cols-2 gap-6">
          {/* Network Configuration */}
          <section className="xmb-panel rounded-xl p-6 space-y-5">
            <div className="pb-3 border-b border-white/[0.08]">
              <h2 className="text-[15px] font-semibold text-white">Network Configuration</h2>
            </div>

            <div className="space-y-4">
              <div>
                <label htmlFor="master-server" className="block text-[12px] text-white/65 mb-1.5">
                  Master server endpoint
                </label>
                <div className="flex items-center gap-2">
                  <input
                    id="master-server"
                    type="text"
                    value={masterServer}
                    onChange={(e) => setMasterServer(e.target.value)}
                    placeholder="http://127.0.0.1:3000"
                    className="form-input text-xs flex-1 font-mono-tabular"
                  />
                  <button
                    type="button"
                    onClick={handleTestPing}
                    disabled={pinging}
                    className="btn-outline btn-small"
                  >
                    {pinging ? 'Testing...' : 'Test'}
                  </button>
                </div>
                {pingStatus && (
                  <div
                    className={`mt-2 text-[12px] flex items-center gap-1.5 ${
                      pingStatus.ok ? 'text-emerald-300' : 'text-rose-300'
                    }`}
                  >
                    {pingStatus.ok ? <CheckmarkFilled size={13} /> : <WarningAlt size={13} />}
                    <span>{pingStatus.text}</span>
                  </div>
                )}
              </div>

              <div className="grid grid-cols-1 sm:grid-cols-2 gap-4">
                <div>
                  <label htmlFor="bandwidth" className="block text-[12px] text-white/65 mb-1.5">
                    Bandwidth cap
                  </label>
                  <select
                    id="bandwidth"
                    value={settings.bandwidth}
                    onChange={(e) => updateField('bandwidth', e.target.value)}
                    className="form-select text-xs w-full"
                  >
                    <option value="512">512 KB/s (Low)</option>
                    <option value="1024">1024 KB/s (Standard)</option>
                    <option value="2048">2048 KB/s (High)</option>
                    <option value="4096">4096 KB/s (Uncapped)</option>
                  </select>
                </div>

                <div>
                  <label htmlFor="timeout" className="block text-[12px] text-white/65 mb-1.5">
                    Packet timeout (ms)
                  </label>
                  <input
                    id="timeout"
                    type="number"
                    min={1000}
                    max={60000}
                    step={500}
                    value={settings.timeout}
                    onChange={(e) => updateField('timeout', Number(e.target.value) || 10000)}
                    className="form-input text-xs w-full font-mono-tabular"
                  />
                </div>
              </div>

              <div className="flex items-center justify-between pt-3 border-t border-white/[0.08]">
                <div>
                  <div className="text-[13px] font-medium text-white">UDP hole punching</div>
                  <div className="text-[12px] text-white/55">
                    NAT traversal for squad and clan relays
                  </div>
                </div>
                <input
                  type="checkbox"
                  aria-label="UDP Hole Punching"
                  checked={Boolean(settings.udpHolePunching)}
                  onChange={(e) => updateField('udpHolePunching', e.target.checked)}
                  className="form-toggle"
                />
              </div>
            </div>
          </section>

          {/* Engine & Graphics */}
          <section className="xmb-panel rounded-xl p-6 space-y-5">
            <div className="pb-3 border-b border-white/[0.08]">
              <h2 className="text-[15px] font-semibold text-white">Engine &amp; Graphics</h2>
            </div>

            <div className="space-y-4">
              <div>
                <label htmlFor="game-dir" className="block text-[12px] text-white/65 mb-1.5">
                  Game directory
                </label>
                <div className="flex items-center gap-2">
                  <div className="relative flex-1">
                    <input
                      id="game-dir"
                      type="text"
                      value={settings.gameDirectory}
                      onChange={(e) => updateField('gameDirectory', e.target.value)}
                      placeholder="C:\Program Files\S.T.A.L.K.E.R. 2\"
                      className="form-input text-xs w-full pr-8"
                    />
                    <Folder
                      size={14}
                      className="absolute right-2.5 top-1/2 -translate-y-1/2 text-white/40 pointer-events-none"
                    />
                  </div>
                  <button
                    type="button"
                    onClick={handleVerifyDirectory}
                    disabled={verifying}
                    className="btn-outline btn-small"
                  >
                    {verifying ? 'Verifying...' : 'Verify'}
                  </button>
                </div>
                {verifyStatus && (
                  <div
                    className={`mt-2 text-[12px] flex items-center gap-1.5 ${
                      verifyStatus.ok ? 'text-emerald-300' : 'text-[#e5c876]'
                    }`}
                  >
                    {verifyStatus.ok ? <CheckmarkFilled size={13} /> : <WarningAlt size={13} />}
                    <span>{verifyStatus.text}</span>
                  </div>
                )}
              </div>

              <div className="grid grid-cols-1 sm:grid-cols-2 gap-4">
                <div>
                  <label htmlFor="lumen-quality" className="block text-[12px] text-white/65 mb-1.5">
                    Lumen GI quality
                  </label>
                  <select
                    id="lumen-quality"
                    value={settings.lumenQuality}
                    onChange={(e) => updateField('lumenQuality', e.target.value)}
                    className="form-select text-xs w-full"
                  >
                    <option value="disabled">Disabled (Max FPS)</option>
                    <option value="low">Low</option>
                    <option value="medium">Medium</option>
                    <option value="high">High</option>
                    <option value="epic">Epic</option>
                  </select>
                </div>

                <div>
                  <label htmlFor="shadow-quality" className="block text-[12px] text-white/65 mb-1.5">
                    Shadow quality
                  </label>
                  <select
                    id="shadow-quality"
                    value={settings.shadowQuality}
                    onChange={(e) => updateField('shadowQuality', e.target.value)}
                    className="form-select text-xs w-full"
                  >
                    <option value="low">Low</option>
                    <option value="medium">Medium</option>
                    <option value="high">High</option>
                    <option value="epic">Epic</option>
                  </select>
                </div>
              </div>

              <div className="pt-1">
                <div className="flex items-center justify-between mb-1.5">
                  <label htmlFor="texture-pool" className="text-[12px] text-white/65">
                    Texture streaming pool
                  </label>
                  <span className="text-[12.5px] font-semibold font-mono-tabular text-[#e5c876]">
                    {settings.texturePool} MB
                  </span>
                </div>
                <input
                  id="texture-pool"
                  type="range"
                  min={512}
                  max={8192}
                  step={256}
                  value={settings.texturePool}
                  onChange={(e) => updateField('texturePool', Number(e.target.value))}
                  className="w-full cursor-pointer"
                />
                <div className="flex justify-between text-[11px] text-white/45 font-mono-tabular mt-1">
                  <span>512 MB</span>
                  <span>4096 MB</span>
                  <span>8192 MB</span>
                </div>
              </div>
            </div>
          </section>

          {/* Anti-Cheat & Security */}
          <section className="lg:col-span-2 xmb-panel rounded-xl p-6 space-y-5">
            <div className="flex items-center justify-between pb-3 border-b border-white/[0.08]">
              <h2 className="text-[15px] font-semibold text-white">Anti-Cheat &amp; Integrity</h2>
              <span className="text-[12px] text-white/55">Zone-Shield Protection</span>
            </div>

            <div className="grid grid-cols-1 md:grid-cols-4 gap-6 items-center">
              <div>
                <label htmlFor="ac-mode" className="block text-[12px] text-white/65 mb-1.5">
                  Enforcement mode
                </label>
                <select
                  id="ac-mode"
                  value={settings.acMode}
                  onChange={(e) => updateField('acMode', e.target.value)}
                  className="form-select text-xs w-full"
                >
                  <option value="active">Active (Ranked standard)</option>
                  <option value="strict">Strict (Tournament)</option>
                  <option value="passive">Passive (Custom only)</option>
                </select>
              </div>

              <div className="flex items-center justify-between gap-3">
                <div>
                  <div className="text-[13px] font-medium text-white">Memory scan</div>
                  <div className="text-[12px] text-white/55">Heuristic DLL guard</div>
                </div>
                <input
                  type="checkbox"
                  aria-label="Memory Signature Scanning"
                  checked={Boolean(settings.memoryScan)}
                  onChange={(e) => updateField('memoryScan', e.target.checked)}
                  className="form-toggle"
                />
              </div>

              <div className="flex items-center justify-between gap-3">
                <div>
                  <div className="text-[13px] font-medium text-white">Packet validation</div>
                  <div className="text-[12px] text-white/55">HMAC frame check</div>
                </div>
                <input
                  type="checkbox"
                  aria-label="Network Packet Validation"
                  checked={Boolean(settings.packetValidation)}
                  onChange={(e) => updateField('packetValidation', e.target.checked)}
                  className="form-toggle"
                />
              </div>

              <div className="flex items-center justify-between gap-3">
                <div>
                  <div className="text-[13px] font-medium text-white">Behavioral analysis</div>
                  <div className="text-[12px] text-white/55">Anomaly detection</div>
                </div>
                <input
                  type="checkbox"
                  aria-label="Behavioral Analysis"
                  checked={Boolean(settings.behavioralAnalysis)}
                  onChange={(e) => updateField('behavioralAnalysis', e.target.checked)}
                  className="form-toggle"
                />
              </div>
            </div>
          </section>
        </div>
      </div>
    </div>
  );
}
