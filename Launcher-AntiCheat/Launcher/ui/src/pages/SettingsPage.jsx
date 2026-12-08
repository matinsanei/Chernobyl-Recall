import React, { useState, useEffect } from 'react';
import {
  Settings,
  ConnectionSignal,
  Terminal,
  Security,
  Save,
  Reset,
  Folder,
  CheckmarkFilled,
  WarningAlt,
} from '@carbon/icons-react';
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
  const [masterServer, setMasterServer] = useState(() => getApiBase() || 'http://127.0.0.1:8088');
  const [settings, setSettings] = useState(() => {
    const stored = loadSettings();
    return {
      ...DEFAULT_SETTINGS,
      ...stored,
      gameDirectory: stored.gameDirectory || stored.gameDir || DEFAULT_SETTINGS.gameDirectory,
    };
  });
  const [pingStatus, setPingStatus] = useState(null); // { ok, text }
  const [pinging, setPinging] = useState(false);
  const [verifyStatus, setVerifyStatus] = useState(null); // { ok, text }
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
    const base = raw.startsWith('http') ? raw.replace(/\/$/, '') : `http://${raw.replace(/\/$/, '')}`;
    setPinging(true);
    setPingStatus(null);
    const t0 = performance.now();
    try {
      const res = await fetch(`${base}/health`, { method: 'GET' });
      const ms = Math.round(performance.now() - t0);
      if (res.ok) {
        setPingStatus({ ok: true, text: `ONLINE // ${ms}ms` });
      } else {
        setPingStatus({ ok: false, text: `HTTP ${res.status}` });
      }
    } catch (err) {
      setPingStatus({ ok: false, text: err?.message || 'UNREACHABLE' });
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
          text: res?.message || (ok ? 'GAME EXECUTABLE VERIFIED' : 'EXECUTABLE NOT FOUND'),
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
          showToast?.(res?.error || 'FAILED TO SAVE CONFIGURATION', 'error');
          return;
        }
      } catch (err) {
        showToast?.(err?.message || 'FAILED TO SAVE CONFIGURATION', 'error');
        return;
      }
    }

    if (raw) {
      setApiBase(normalizedMaster);
      setMasterServer(normalizedMaster);
    }
    saveSettings({ ...settings, gameDir: settings.gameDirectory });
    showToast?.('CONFIGURATION SAVED', 'success');
  };

  const handleReset = async () => {
    const fresh = { ...DEFAULT_SETTINGS };
    const defaultMaster = 'http://127.0.0.1:8088';

    const electronAPI = getElectronAPI?.();
    if (electronAPI?.saveSettings) {
      try {
        const res = await electronAPI.saveSettings(mapFlatToDesktop(fresh, defaultMaster));
        if (res?.success === false) {
          showToast?.(res?.error || 'FAILED TO RESET CONFIGURATION', 'error');
          return;
        }
      } catch (err) {
        showToast?.(err?.message || 'FAILED TO RESET CONFIGURATION', 'error');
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
    showToast?.('SETTINGS RESET TO DEFAULTS', 'info');
  };

  return (
    <div className="h-full overflow-y-auto custom-scrollbar px-8 py-6 bg-[#09090D] text-white">
      <div className="max-w-7xl mx-auto space-y-6">
        {/* Header */}
        <div className="flex flex-wrap items-center justify-between gap-4 border-b border-white/[0.08] pb-4">
          <div className="flex items-center gap-3">
            <div className="w-10 h-10 rounded-sm bg-[#7303F7]/20 border border-[#7303F7]/50 flex items-center justify-center text-[#C084FC]">
              <Settings size={22} />
            </div>
            <div>
              <div className="font-space-grotesk text-[11px] tracking-[0.2em] text-[#C084FC] uppercase">
                LAUNCHER // ENGINE &amp; SECURITY
              </div>
              <h1 className="font-space-grotesk text-2xl font-bold tracking-tight text-white">
                SYSTEM &amp; ENGINE SETTINGS
              </h1>
            </div>
          </div>

          <div className="flex items-center gap-3">
            <button
              type="button"
              onClick={handleReset}
              className="btn-secondary text-xs py-2 px-4 flex items-center gap-2"
            >
              <Reset size={14} />
              RESET TO DEFAULTS
            </button>
            <button
              type="button"
              onClick={handleSave}
              className="btn-primary text-xs py-2 px-4 flex items-center gap-2"
            >
              <Save size={14} />
              SAVE CONFIGURATION
            </button>
          </div>
        </div>

        {/* 2-Column Grid */}
        <div className="grid grid-cols-1 lg:grid-cols-2 gap-6">
          {/* Network Configuration */}
          <section className="bg-[#101016] border border-white/[0.08] rounded-sm p-5 space-y-4">
            <div className="flex items-center gap-2 border-b border-white/[0.06] pb-3">
              <ConnectionSignal size={18} className="text-[#C084FC]" />
              <h2 className="font-space-grotesk text-sm font-bold tracking-wider uppercase text-white">
                NETWORK CONFIGURATION
              </h2>
            </div>

            <div className="space-y-4">
              <div>
                <label
                  htmlFor="master-server"
                  className="block font-space-grotesk text-[11px] tracking-wider text-zinc-400 mb-1.5 uppercase"
                >
                  Master Server Endpoint
                </label>
                <div className="flex items-center gap-2">
                  <input
                    id="master-server"
                    type="text"
                    value={masterServer}
                    onChange={(e) => setMasterServer(e.target.value)}
                    placeholder="http://127.0.0.1:8080"
                    className="form-input text-xs flex-1 tabular-nums"
                  />
                  <button
                    type="button"
                    onClick={handleTestPing}
                    disabled={pinging}
                    className="btn-outline text-xs py-2 px-3.5 shrink-0"
                  >
                    {pinging ? 'TESTING...' : 'TEST'}
                  </button>
                </div>
                {pingStatus && (
                  <div
                    className={`mt-1.5 text-[11px] font-space-grotesk flex items-center gap-1.5 ${
                      pingStatus.ok ? 'text-emerald-400' : 'text-red-400'
                    }`}
                  >
                    {pingStatus.ok ? <CheckmarkFilled size={13} /> : <WarningAlt size={13} />}
                    <span>{pingStatus.text}</span>
                  </div>
                )}
              </div>

              <div className="grid grid-cols-1 sm:grid-cols-2 gap-4">
                <div>
                  <label
                    htmlFor="bandwidth"
                    className="block font-space-grotesk text-[11px] tracking-wider text-zinc-400 mb-1.5 uppercase"
                  >
                    Bandwidth Cap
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
                  <label
                    htmlFor="timeout"
                    className="block font-space-grotesk text-[11px] tracking-wider text-zinc-400 mb-1.5 uppercase"
                  >
                    Packet Timeout (ms)
                  </label>
                  <input
                    id="timeout"
                    type="number"
                    min={1000}
                    max={60000}
                    step={500}
                    value={settings.timeout}
                    onChange={(e) => updateField('timeout', Number(e.target.value) || 10000)}
                    className="form-input text-xs w-full tabular-nums"
                  />
                </div>
              </div>

              <div className="flex items-center justify-between pt-2 border-t border-white/[0.06]">
                <div>
                  <div className="font-space-grotesk text-xs font-medium text-white">
                    UDP Hole Punching
                  </div>
                  <div className="text-[11px] text-zinc-400">
                    NAT traversal for peer-hosted squad &amp; clan relays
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

          {/* Game Optimization */}
          <section className="bg-[#101016] border border-white/[0.08] rounded-sm p-5 space-y-4">
            <div className="flex items-center gap-2 border-b border-white/[0.06] pb-3">
              <Terminal size={18} className="text-[#C084FC]" />
              <h2 className="font-space-grotesk text-sm font-bold tracking-wider uppercase text-white">
                GAME OPTIMIZATION
              </h2>
            </div>

            <div className="space-y-4">
              <div>
                <label
                  htmlFor="game-dir"
                  className="block font-space-grotesk text-[11px] tracking-wider text-zinc-400 mb-1.5 uppercase"
                >
                  Game Directory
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
                      className="absolute right-2.5 top-1/2 -translate-y-1/2 text-zinc-500 pointer-events-none"
                    />
                  </div>
                  <button
                    type="button"
                    onClick={handleVerifyDirectory}
                    disabled={verifying}
                    className="btn-outline text-xs py-2 px-3.5 shrink-0"
                  >
                    {verifying ? 'VERIFYING...' : 'VERIFY'}
                  </button>
                </div>
                {verifyStatus && (
                  <div
                    className={`mt-1.5 text-[11px] font-space-grotesk flex items-center gap-1.5 ${
                      verifyStatus.ok ? 'text-emerald-400' : 'text-amber-400'
                    }`}
                  >
                    {verifyStatus.ok ? <CheckmarkFilled size={13} /> : <WarningAlt size={13} />}
                    <span>{verifyStatus.text}</span>
                  </div>
                )}
              </div>

              <div className="grid grid-cols-1 sm:grid-cols-2 gap-4">
                <div>
                  <label
                    htmlFor="lumen-quality"
                    className="block font-space-grotesk text-[11px] tracking-wider text-zinc-400 mb-1.5 uppercase"
                  >
                    Lumen GI Quality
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
                  <label
                    htmlFor="shadow-quality"
                    className="block font-space-grotesk text-[11px] tracking-wider text-zinc-400 mb-1.5 uppercase"
                  >
                    Shadow Quality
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
                  <label
                    htmlFor="texture-pool"
                    className="font-space-grotesk text-[11px] tracking-wider text-zinc-400 uppercase"
                  >
                    Texture Streaming Pool
                  </label>
                  <span className="font-space-grotesk text-xs font-bold text-[#C084FC] tabular-nums">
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
                  className="w-full accent-[#7303F7] cursor-pointer"
                />
                <div className="flex justify-between text-[10px] text-zinc-500 font-space-grotesk tabular-nums mt-0.5">
                  <span>512 MB</span>
                  <span>4096 MB</span>
                  <span>8192 MB</span>
                </div>
              </div>
            </div>
          </section>

          {/* Anti-Cheat & Security (Full width or left column bottom) */}
          <section className="lg:col-span-2 bg-[#101016] border border-white/[0.08] rounded-sm p-5 space-y-4">
            <div className="flex items-center justify-between border-b border-white/[0.06] pb-3">
              <div className="flex items-center gap-2">
                <Security size={18} className="text-[#C084FC]" />
                <h2 className="font-space-grotesk text-sm font-bold tracking-wider uppercase text-white">
                  ANTI-CHEAT &amp; SECURITY
                </h2>
              </div>
              <span className="badge badge-purple text-[11px]">ZONE GUARD v2.4</span>
            </div>

            <div className="grid grid-cols-1 md:grid-cols-4 gap-5 items-center">
              <div>
                <label
                  htmlFor="ac-mode"
                  className="block font-space-grotesk text-[11px] tracking-wider text-zinc-400 mb-1.5 uppercase"
                >
                  Anti-Cheat Enforcement
                </label>
                <select
                  id="ac-mode"
                  value={settings.acMode}
                  onChange={(e) => updateField('acMode', e.target.value)}
                  className="form-select text-xs w-full"
                >
                  <option value="active">Active (Ranked Standard)</option>
                  <option value="strict">Strict (Tournament)</option>
                  <option value="passive">Passive (Custom Only)</option>
                </select>
              </div>

              <div className="flex items-center justify-between p-3 rounded-sm bg-white/[0.02] border border-white/[0.06]">
                <div>
                  <div className="font-space-grotesk text-xs font-medium text-white">
                    Memory Signature Scan
                  </div>
                  <div className="text-[11px] text-zinc-400">Heuristic DLL guard</div>
                </div>
                <input
                  type="checkbox"
                  aria-label="Memory Signature Scanning"
                  checked={Boolean(settings.memoryScan)}
                  onChange={(e) => updateField('memoryScan', e.target.checked)}
                  className="form-toggle"
                />
              </div>

              <div className="flex items-center justify-between p-3 rounded-sm bg-white/[0.02] border border-white/[0.06]">
                <div>
                  <div className="font-space-grotesk text-xs font-medium text-white">
                    Packet Validation
                  </div>
                  <div className="text-[11px] text-zinc-400">HMAC frame check</div>
                </div>
                <input
                  type="checkbox"
                  aria-label="Network Packet Validation"
                  checked={Boolean(settings.packetValidation)}
                  onChange={(e) => updateField('packetValidation', e.target.checked)}
                  className="form-toggle"
                />
              </div>

              <div className="flex items-center justify-between p-3 rounded-sm bg-white/[0.02] border border-white/[0.06]">
                <div>
                  <div className="font-space-grotesk text-xs font-medium text-white">
                    Behavioral Analysis
                  </div>
                  <div className="text-[11px] text-zinc-400">Telemetry anomaly ML</div>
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
