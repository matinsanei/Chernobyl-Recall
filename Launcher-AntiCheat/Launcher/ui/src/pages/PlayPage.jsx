import React, { useEffect, useRef, useState } from 'react';
import {
  Activity,
  BareMetalServer,
  CheckmarkFilled,
  Chip,
  Close,
  Flash,
  Globe,
  PlayFilledAlt,
  Radar,
  Renew,
  Rocket,
  Security,
  Settings,
  Time,
  UserAvatar,
  WarningAlt,
  Wifi,
} from '@carbon/icons-react';
import {
  apiFetch,
  launchGameClient,
  loadSettings,
  saveSettings,
} from '../api/client';

const REGIONS = [
  { id: 'EU_CENTRAL', label: 'EU CENTRAL', location: 'Frankfurt', ping: '~24ms' },
  { id: 'EU_WEST', label: 'EU WEST', location: 'Amsterdam', ping: '~34ms' },
  { id: 'NA_EAST', label: 'NA EAST', location: 'Virginia', ping: '~92ms' },
];

const MODES = [
  { id: 'BR_SOLO', label: 'BR SOLO', subtitle: '1P // LONE WOLF', partySize: 1 },
  { id: 'BR_SQUADS', label: 'BR SQUADS', subtitle: '4P // TACTICAL SQUAD', partySize: 4 },
  { id: 'FIVEM_CLAN_BR', label: 'CLAN WAR BR', subtitle: '60HZ // FACTION OPS', partySize: 1 },
];

function formatElapsed(ms) {
  const totalSec = Math.max(0, Math.floor(ms / 1000));
  const mins = String(Math.floor(totalSec / 60)).padStart(2, '0');
  const secs = String(totalSec % 60).padStart(2, '0');
  return `${mins}:${secs}`;
}

export default function PlayPage({
  account,
  sessionToken,
  selectedNode,
  onNavigate,
  onOpenAuth,
  onRefreshAccount,
  showToast,
}) {
  const [region, setRegion] = useState('EU_CENTRAL');
  const [mode, setMode] = useState('BR_SOLO');

  const [mmActive, setMmActive] = useState(false);
  const [mmPosition, setMmPosition] = useState(1);
  const [mmElapsed, setMmElapsed] = useState('00:00');
  const [mmAssignment, setMmAssignment] = useState(null);
  const [mmError, setMmError] = useState('');
  const [isQueuing, setIsQueuing] = useState(false);

  const [settings, setSettings] = useState(() => {
    const loaded = loadSettings() || {};
    return {
      ...loaded,
      stripLumen: Boolean(loaded.stripLumen ?? loaded.strip_lumen ?? false),
      autoVerifySha: Boolean(loaded.autoVerifySha ?? loaded.auto_verify_sha256 ?? true),
    };
  });

  const startedAtRef = useRef(null);
  const pollTimerRef = useRef(null);
  const clockTimerRef = useRef(null);

  const targetNode = selectedNode || {
    name: '[EU-Central] Pripyat Hardcore #01',
    ip: '127.0.0.1',
    port: 7777,
    zone: 'Pripyat',
    players: 74,
    maxPlayers: 100,
    pingMs: 24,
  };

  const clearTimers = () => {
    if (pollTimerRef.current) {
      clearInterval(pollTimerRef.current);
      pollTimerRef.current = null;
    }
    if (clockTimerRef.current) {
      clearInterval(clockTimerRef.current);
      clockTimerRef.current = null;
    }
  };

  const startQueueTimers = (accountId, startedAtMs) => {
    clearTimers();
    startedAtRef.current = startedAtMs;
    setMmElapsed(formatElapsed(Date.now() - startedAtMs));

    clockTimerRef.current = setInterval(() => {
      setMmElapsed(formatElapsed(Date.now() - (startedAtRef.current || Date.now())));
    }, 1000);

    pollTimerRef.current = setInterval(() => {
      pollStatus(accountId);
    }, 2000);
  };

  useEffect(() => {
    let active = true;

    if (!account?.id || !sessionToken) {
      clearTimers();
      setMmActive(false);
      setMmAssignment(null);
      setMmElapsed('00:00');
      return () => {
        active = false;
        clearTimers();
      };
    }

    async function restoreMatchmakingState() {
      try {
        const status = await apiFetch(
          `/api/matchmaking/status?account_id=${encodeURIComponent(account.id)}`
        );
        if (!active || !status) return;

        if (status.assignment || status.status === 'ASSIGNED') {
          sessionStorage.removeItem('cr_queue_started_at');
          clearTimers();
          setMmActive(false);
          setMmAssignment(status.assignment || null);
          return;
        }

        const isQueued =
          status.status === 'QUEUED' ||
          status.queued === true ||
          status.in_queue === true ||
          (status.queue_position != null && status.status !== 'IDLE' && status.status !== 'CANCELLED');

        if (isQueued) {
          const storedStart = Number(sessionStorage.getItem('cr_queue_started_at'));
          const startedAtMs =
            Number.isFinite(storedStart) && storedStart > 0 ? storedStart : Date.now();
          sessionStorage.setItem('cr_queue_started_at', String(startedAtMs));
          setMmPosition(status.queue_position ?? status.position ?? 1);
          setMmAssignment(null);
          setMmActive(true);
          startQueueTimers(account.id, startedAtMs);
        } else {
          sessionStorage.removeItem('cr_queue_started_at');
          clearTimers();
          setMmActive(false);
        }
      } catch {
        // Ignore transient status check errors on mount
      }
    }

    restoreMatchmakingState();

    return () => {
      active = false;
      clearTimers();
    };
  }, [account?.id, sessionToken]);

  const handleToggleSetting = (key, label) => {
    setSettings((prev) => {
      const nextVal = !prev[key];
      const updated = {
        ...prev,
        [key]: nextVal,
        ...(key === 'stripLumen' ? { strip_lumen: nextVal } : {}),
        ...(key === 'autoVerifySha' ? { auto_verify_sha256: nextVal } : {}),
      };
      saveSettings(updated);
      showToast?.(`${label}: ${nextVal ? 'ENABLED' : 'DISABLED'}`, 'info');
      return updated;
    });
  };

  const pollStatus = async (accountId) => {
    try {
      const status = await apiFetch(
        `/api/matchmaking/status?account_id=${encodeURIComponent(accountId)}`
      );
      if (status) {
        const pos = status.queue_position ?? status.position ?? 1;
        setMmPosition(pos);
      }
      if (status?.assignment || status?.status === 'ASSIGNED') {
        sessionStorage.removeItem('cr_queue_started_at');
        clearTimers();
        setMmActive(false);
        setMmAssignment(status.assignment || null);
        showToast?.('MATCH FOUND // DEPLOYING TO ZONE NODE', 'success');
        if (status.assignment?.server_host) {
          launchGameClient?.(
            status.assignment.server_host,
            status.assignment.server_port,
            {
              match_id: status.assignment.match_id,
              lobby_id: status.assignment.lobby_id,
            }
          );
        }
      } else if (
        status?.status === 'IDLE' ||
        status?.status === 'CANCELLED' ||
        status?.queued === false
      ) {
        sessionStorage.removeItem('cr_queue_started_at');
        clearTimers();
        setMmActive(false);
        setMmElapsed('00:00');
      }
    } catch (err) {
      // Keep polling silently on transient network glitches
      console.warn('Matchmaking poll error:', err?.message || err);
    }
  };

  const handleFindMatch = async () => {
    if (!account || !sessionToken) {
      showToast?.('SIGN IN REQUIRED FOR RANKED MATCHMAKING', 'warning');
      onOpenAuth?.();
      return;
    }

    setMmError('');
    setMmAssignment(null);
    setIsQueuing(true);

    const selectedMode = MODES.find((m) => m.id === mode) || MODES[0];

    try {
      await apiFetch('/api/matchmaking/queue', {
        method: 'POST',
        body: JSON.stringify({
          account_id: account.id,
          callsign: account.callsign,
          mmr: account.mmr ?? 1000,
          region,
          party_size: selectedMode.partySize,
        }),
      });

      const startedAtMs = Date.now();
      sessionStorage.setItem('cr_queue_started_at', String(startedAtMs));
      setMmPosition(1);
      setMmActive(true);
      startQueueTimers(account.id, startedAtMs);

      showToast?.(`QUEUED FOR ${selectedMode.label} (${region})`, 'info');
    } catch (err) {
      const message = err?.message || 'Unable to enter matchmaking queue';
      setMmError(message);
      showToast?.(`QUEUE FAILED: ${message}`, 'error');
    } finally {
      setIsQueuing(false);
    }
  };

  const handleCancelQueue = async () => {
    sessionStorage.removeItem('cr_queue_started_at');
    clearTimers();
    setMmActive(false);
    setMmElapsed('00:00');
    if (account?.id) {
      try {
        await apiFetch('/api/matchmaking/cancel', {
          method: 'POST',
          body: JSON.stringify({ account_id: account.id }),
        });
      } catch {
        // Ignore if already dequeued
      }
    }
    showToast?.('MATCHMAKING CANCELLED', 'info');
  };

  const handleQuickDeploy = () => {
    showToast?.(`QUICK-DEPLOYING TO ${targetNode.name}`, 'success');
    launchGameClient?.(targetNode.ip, targetNode.port, {
      region,
      mode,
      account_id: account?.id || 'guest',
    });
  };

  const isAuthed = Boolean(account && sessionToken);

  return (
    <div className="h-full overflow-y-auto custom-scrollbar px-8 py-6">
      <div className="max-w-7xl mx-auto grid grid-cols-1 lg:grid-cols-12 gap-6">
        {/* LEFT / CENTER HERO AREA */}
        <div className="lg:col-span-8 flex flex-col gap-5">
          {/* Season 01 Tactical Briefing */}
          <section className="relative overflow-hidden rounded-sm border border-white/10 bg-[#09090D]/85 backdrop-blur-md p-6">
            <div
              className="pointer-events-none absolute -top-24 -right-24 h-64 w-64 rounded-full opacity-25 blur-3xl"
              style={{ background: 'radial-gradient(circle, #7303F7 0%, transparent 70%)' }}
            />
            <div className="relative flex flex-wrap items-center justify-between gap-3 mb-3">
              <div className="inline-flex items-center gap-2 px-2.5 py-1 rounded-sm bg-[#7303F7]/20 border border-[#7303F7]/50 text-[#C084FC] text-[11px] font-semibold tracking-widest uppercase">
                <span className="h-2 w-2 rounded-full bg-[#C084FC] animate-pulse" />
                SEASON 01 // TACTICAL BRIEFING
              </div>
              <span className="text-xs font-mono text-zinc-400">
                UE 5.5.4 // BUILD 0.1.0-RC
              </span>
            </div>

            <h1 className="relative text-2xl sm:text-3xl font-bold tracking-wider text-white uppercase mb-2">
              CHORNOBYL: <span className="text-[#C084FC]">RECALL</span>
            </h1>
            <p className="relative text-sm text-zinc-300 max-w-2xl leading-relaxed mb-5">
              Emission levels spiking across Sector 4 Pripyat. Drop in solo or with a 4-operator
              squad, secure anomalous artifacts, and extract before the Zone closes.
            </p>

            {/* Selected Target Node Summary */}
            <div className="relative flex flex-wrap items-center justify-between gap-4 rounded-sm border border-white/10 bg-white/[0.03] px-4 py-3">
              <div className="flex items-center gap-3 min-w-0">
                <div className="flex h-9 w-9 shrink-0 items-center justify-center rounded-sm bg-[#7303F7]/20 border border-[#7303F7]/40 text-[#C084FC]">
                  <BareMetalServer size={18} />
                </div>
                <div className="min-w-0">
                  <div className="text-[11px] uppercase tracking-wider text-zinc-400">
                    SELECTED TARGET NODE
                  </div>
                  <div className="truncate text-sm font-semibold text-white">
                    {targetNode.name}
                  </div>
                  <div className="text-xs font-mono text-[#C084FC] tabular-nums">
                    {targetNode.ip}:{targetNode.port}
                    {targetNode.pingMs ? ` // ${targetNode.pingMs}ms` : ''}
                  </div>
                </div>
              </div>
              <button
                type="button"
                onClick={() => onNavigate?.('nodes')}
                className="shrink-0 px-3.5 py-2 rounded-sm border border-white/15 bg-white/[0.04] hover:border-[#C084FC]/60 hover:bg-[#7303F7]/15 text-xs font-semibold tracking-wider text-white transition"
              >
                CHANGE NODE
              </button>
            </div>
          </section>

          {/* Region & Mode Selectors */}
          <section className="rounded-sm border border-white/10 bg-[#09090D]/80 backdrop-blur-md p-5 space-y-5">
            <div>
              <div className="flex items-center gap-2 text-xs font-semibold tracking-widest text-zinc-400 uppercase mb-3">
                <Globe size={15} className="text-[#C084FC]" />
                DEPLOYMENT REGION
              </div>
              <div className="grid grid-cols-1 sm:grid-cols-3 gap-3">
                {REGIONS.map((r) => {
                  const active = region === r.id;
                  return (
                    <button
                      key={r.id}
                      type="button"
                      disabled={mmActive}
                      onClick={() => setRegion(r.id)}
                      className={`text-left rounded-sm border p-3.5 transition ${
                        active
                          ? 'border-[#7303F7] bg-[#7303F7]/15 shadow-[0_0_20px_rgba(115,3,247,0.22)]'
                          : 'border-white/10 bg-white/[0.02] hover:border-white/25 hover:bg-white/[0.04]'
                      } ${mmActive ? 'opacity-60 cursor-not-allowed' : ''}`}
                    >
                      <div className="flex items-center justify-between mb-1">
                        <span className="text-xs font-bold tracking-wider text-white">
                          {r.label}
                        </span>
                        <span className="text-[11px] font-mono text-[#C084FC] tabular-nums">
                          {r.ping}
                        </span>
                      </div>
                      <div className="text-xs text-zinc-400">{r.location}</div>
                    </button>
                  );
                })}
              </div>
            </div>

            <div>
              <div className="flex items-center gap-2 text-xs font-semibold tracking-widest text-zinc-400 uppercase mb-3">
                <Radar size={15} className="text-[#C084FC]" />
                COMBAT MODE
              </div>
              <div className="grid grid-cols-1 sm:grid-cols-3 gap-3">
                {MODES.map((m) => {
                  const active = mode === m.id;
                  return (
                    <button
                      key={m.id}
                      type="button"
                      disabled={mmActive}
                      onClick={() => setMode(m.id)}
                      className={`text-left rounded-sm border p-3.5 transition ${
                        active
                          ? 'border-[#7303F7] bg-[#7303F7]/15 shadow-[0_0_20px_rgba(115,3,247,0.22)]'
                          : 'border-white/10 bg-white/[0.02] hover:border-white/25 hover:bg-white/[0.04]'
                      } ${mmActive ? 'opacity-60 cursor-not-allowed' : ''}`}
                    >
                      <div className="text-xs font-bold tracking-wider text-white mb-1">
                        {m.label}
                      </div>
                      <div className="text-[11px] font-mono text-zinc-400">{m.subtitle}</div>
                    </button>
                  );
                })}
              </div>
            </div>
          </section>

          {/* Matchmaking Queue / Match Found / Primary CTA */}
          <section className="rounded-sm border border-white/10 bg-[#09090D]/85 backdrop-blur-md p-5">
            {mmError && (
              <div className="mb-4 flex items-center gap-2 rounded-sm border border-red-500/40 bg-red-500/10 px-3.5 py-2.5 text-xs text-red-300">
                <WarningAlt size={16} className="shrink-0" />
                <span>{mmError}</span>
              </div>
            )}

            {mmAssignment ? (
              <div className="rounded-sm border border-emerald-500/40 bg-emerald-500/10 p-4 flex flex-wrap items-center justify-between gap-4">
                <div>
                  <div className="flex items-center gap-2 text-xs font-bold tracking-widest text-emerald-400 uppercase mb-1">
                    <CheckmarkFilled size={16} />
                    MATCH FOUND // READY FOR INSERTION
                  </div>
                  <div className="text-sm font-semibold text-white">
                    Lobby {mmAssignment.lobby_id || 'PRIPYAT-01'} ({mmAssignment.server_host}:
                    {mmAssignment.server_port})
                  </div>
                  <div className="text-xs font-mono text-zinc-300 mt-0.5">
                    MATCH ID: {mmAssignment.match_id || 'CR-LIVE'}
                  </div>
                </div>
                <button
                  type="button"
                  onClick={() =>
                    launchGameClient?.(mmAssignment.server_host, mmAssignment.server_port, {
                      match_id: mmAssignment.match_id,
                      lobby_id: mmAssignment.lobby_id,
                    })
                  }
                  className="inline-flex items-center gap-2 px-5 py-2.5 rounded-sm bg-[#7303F7] hover:bg-[#8218ff] text-xs font-bold tracking-widest text-white uppercase shadow-[0_0_24px_rgba(115,3,247,0.45)] transition"
                >
                  <Rocket size={16} />
                  DEPLOY TO MATCH
                </button>
              </div>
            ) : mmActive ? (
              <div className="rounded-sm border border-[#7303F7]/60 bg-[#7303F7]/10 p-4 flex flex-wrap items-center justify-between gap-4">
                <div className="flex items-center gap-4">
                  <div className="flex h-11 w-11 items-center justify-center rounded-sm bg-[#7303F7]/25 border border-[#7303F7] text-[#C084FC]">
                    <Renew size={20} className="animate-spin" />
                  </div>
                  <div>
                    <div className="text-xs font-bold tracking-widest text-[#C084FC] uppercase">
                      SEARCHING FOR ZONE MATCH...
                    </div>
                    <div className="flex items-center gap-3 mt-1 text-sm text-white font-mono tabular-nums">
                      <span className="inline-flex items-center gap-1">
                        <Time size={14} className="text-zinc-400" />
                        {mmElapsed}
                      </span>
                      <span className="text-zinc-500">|</span>
                      <span>POS #{mmPosition}</span>
                      <span className="text-zinc-500">|</span>
                      <span className="text-xs text-zinc-300">
                        {region} // {mode}
                      </span>
                    </div>
                  </div>
                </div>

                <button
                  type="button"
                  onClick={handleCancelQueue}
                  className="inline-flex items-center gap-1.5 px-4 py-2 rounded-sm border border-red-500/40 bg-red-500/10 hover:bg-red-500/20 text-xs font-bold tracking-wider text-red-300 uppercase transition"
                >
                  <Close size={15} />
                  CANCEL QUEUE
                </button>
              </div>
            ) : (
              <div className="flex flex-wrap items-center justify-between gap-4">
                <div>
                  <div className="text-xs font-semibold tracking-widest text-zinc-400 uppercase">
                    READY TO DEPLOY
                  </div>
                  <div className="text-sm text-zinc-200 mt-0.5">
                    {MODES.find((m) => m.id === mode)?.label} on{' '}
                    <span className="text-[#C084FC] font-medium">{region}</span>
                  </div>
                </div>
                <div className="flex flex-wrap items-center gap-3">
                  <button
                    type="button"
                    onClick={handleQuickDeploy}
                    className="inline-flex items-center gap-2 px-4 py-3 rounded-sm border border-white/15 bg-white/[0.04] hover:border-[#C084FC]/60 hover:bg-white/[0.08] text-xs font-bold tracking-widest text-white uppercase transition"
                  >
                    <Flash size={16} className="text-[#C084FC]" />
                    QUICK-DEPLOY
                  </button>
                  <button
                    type="button"
                    disabled={isQueuing}
                    onClick={handleFindMatch}
                    className="inline-flex items-center gap-2 px-6 py-3 rounded-sm bg-[#7303F7] hover:bg-[#8218ff] disabled:opacity-60 text-xs font-bold tracking-widest text-white uppercase shadow-[0_0_24px_rgba(115,3,247,0.45)] transition"
                  >
                    <PlayFilledAlt size={16} />
                    {isQueuing ? 'ENTERING QUEUE...' : 'FIND MATCH'}
                  </button>
                </div>
              </div>
            )}
          </section>
        </div>

        {/* RIGHT SIDEBAR */}
        <aside className="lg:col-span-4 flex flex-col gap-5">
          {/* Operator Readiness Card */}
          <section className="rounded-sm border border-white/10 bg-[#09090D]/85 backdrop-blur-md p-5">
            <div className="flex items-center justify-between mb-4">
              <div className="flex items-center gap-2 text-xs font-semibold tracking-widest text-zinc-400 uppercase">
                <UserAvatar size={15} className="text-[#C084FC]" />
                OPERATOR READINESS
              </div>
              {isAuthed && onRefreshAccount && (
                <button
                  type="button"
                  onClick={onRefreshAccount}
                  title="Refresh operator profile"
                  className="text-zinc-400 hover:text-white transition"
                >
                  <Renew size={15} />
                </button>
              )}
            </div>

            {isAuthed ? (
              <div className="space-y-3">
                <div className="flex items-center justify-between">
                  <div>
                    <div className="text-base font-bold text-white tracking-wide">
                      {account.callsign}
                    </div>
                    <div className="text-xs text-[#C084FC]">
                      {account.faction || 'Loner'} //{' '}
                      {account.clan_tag ? `[${account.clan_tag}]` : 'NO CLAN'}
                    </div>
                  </div>
                  <span className="px-2.5 py-1 rounded-sm bg-emerald-500/15 border border-emerald-500/35 text-emerald-400 text-[11px] font-bold tracking-wider">
                    ONLINE
                  </span>
                </div>

                <div className="grid grid-cols-2 gap-2.5 pt-2 border-t border-white/10">
                  <div className="rounded-sm bg-white/[0.03] border border-white/10 p-2.5">
                    <div className="text-[10px] uppercase tracking-wider text-zinc-400">MMR</div>
                    <div className="text-sm font-bold text-white tabular-nums">
                      {account.mmr ?? 1000}
                    </div>
                  </div>
                  <div className="rounded-sm bg-white/[0.03] border border-white/10 p-2.5">
                    <div className="text-[10px] uppercase tracking-wider text-zinc-400">STATUS</div>
                    <div className="text-sm font-bold text-emerald-400">COMBAT READY</div>
                  </div>
                </div>
              </div>
            ) : (
              <div className="space-y-3">
                <div className="rounded-sm border border-amber-500/30 bg-amber-500/10 p-3 text-xs text-amber-200 leading-relaxed">
                  Operating in <span className="font-semibold">Guest Mode</span>. Sign in to
                  enable ranked matchmaking, clan ops, and cloud loadout sync.
                </div>
                <button
                  type="button"
                  onClick={() => onOpenAuth?.()}
                  className="w-full py-2.5 rounded-sm bg-[#7303F7] hover:bg-[#8218ff] text-xs font-bold tracking-widest text-white uppercase transition"
                >
                  SIGN IN / REGISTER
                </button>
              </div>
            )}
          </section>

          {/* Quick Performance Toggles */}
          <section className="rounded-sm border border-white/10 bg-[#09090D]/85 backdrop-blur-md p-5">
            <div className="flex items-center gap-2 text-xs font-semibold tracking-widest text-zinc-400 uppercase mb-4">
              <Settings size={15} className="text-[#C084FC]" />
              QUICK PERFORMANCE
            </div>

            <div className="space-y-3">
              <button
                type="button"
                onClick={() => handleToggleSetting('stripLumen', 'Strip Lumen GI')}
                className="w-full flex items-center justify-between rounded-sm border border-white/10 bg-white/[0.02] hover:bg-white/[0.05] px-3.5 py-3 text-left transition"
              >
                <div>
                  <div className="text-xs font-semibold text-white">Strip Lumen GI</div>
                  <div className="text-[11px] text-zinc-400">Boost FPS on mid-tier GPUs</div>
                </div>
                <span
                  className={`px-2 py-0.5 rounded-sm text-[10px] font-bold tracking-wider ${
                    settings.stripLumen
                      ? 'bg-[#7303F7]/25 border border-[#7303F7] text-[#C084FC]'
                      : 'bg-white/5 border border-white/15 text-zinc-400'
                  }`}
                >
                  {settings.stripLumen ? 'ON' : 'OFF'}
                </span>
              </button>

              <button
                type="button"
                onClick={() => handleToggleSetting('autoVerifySha', 'Auto-Verify SHA-256')}
                className="w-full flex items-center justify-between rounded-sm border border-white/10 bg-white/[0.02] hover:bg-white/[0.05] px-3.5 py-3 text-left transition"
              >
                <div>
                  <div className="text-xs font-semibold text-white">Auto-Verify SHA-256</div>
                  <div className="text-[11px] text-zinc-400">Validate pak integrity pre-launch</div>
                </div>
                <span
                  className={`px-2 py-0.5 rounded-sm text-[10px] font-bold tracking-wider ${
                    settings.autoVerifySha
                      ? 'bg-[#7303F7]/25 border border-[#7303F7] text-[#C084FC]'
                      : 'bg-white/5 border border-white/15 text-zinc-400'
                  }`}
                >
                  {settings.autoVerifySha ? 'ON' : 'OFF'}
                </span>
              </button>
            </div>
          </section>

          {/* Pre-Deploy Checklist */}
          <section className="rounded-sm border border-white/10 bg-[#09090D]/85 backdrop-blur-md p-5">
            <div className="flex items-center gap-2 text-xs font-semibold tracking-widest text-zinc-400 uppercase mb-4">
              <Activity size={15} className="text-[#C084FC]" />
              PRE-DEPLOY CHECKLIST
            </div>

            <ul className="space-y-2.5 text-xs">
              <li className="flex items-center justify-between rounded-sm bg-white/[0.02] border border-white/10 px-3 py-2.5">
                <span className="inline-flex items-center gap-2 text-zinc-200">
                  <Chip size={15} className="text-[#C084FC]" />
                  UE4SS 5.5.4 Hook
                </span>
                <span className="inline-flex items-center gap-1 text-emerald-400 font-semibold">
                  <CheckmarkFilled size={14} /> READY
                </span>
              </li>
              <li className="flex items-center justify-between rounded-sm bg-white/[0.02] border border-white/10 px-3 py-2.5">
                <span className="inline-flex items-center gap-2 text-zinc-200">
                  <Wifi size={15} className="text-[#C084FC]" />
                  ENet UDP
                </span>
                <span className="inline-flex items-center gap-1 text-emerald-400 font-semibold">
                  <CheckmarkFilled size={14} /> 60HZ
                </span>
              </li>
              <li className="flex items-center justify-between rounded-sm bg-white/[0.02] border border-white/10 px-3 py-2.5">
                <span className="inline-flex items-center gap-2 text-zinc-200">
                  <Security size={15} className="text-[#C084FC]" />
                  AC Session Attestation
                </span>
                {isAuthed ? (
                  <span className="inline-flex items-center gap-1 text-emerald-400 font-semibold">
                    <CheckmarkFilled size={14} /> VERIFIED
                  </span>
                ) : (
                  <span className="text-amber-400 font-semibold">STANDBY</span>
                )}
              </li>
            </ul>
          </section>
        </aside>
      </div>
    </div>
  );
}
