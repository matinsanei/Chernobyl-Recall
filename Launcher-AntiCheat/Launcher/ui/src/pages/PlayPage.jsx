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
    <div className="h-full overflow-y-auto custom-scrollbar px-6 py-5 flex flex-col justify-between">
      <div className="w-full flex-1 flex flex-col lg:flex-row items-stretch lg:items-end justify-between gap-8 pb-1">
        {/* LEFT / CENTER: OPEN CINEMATIC HERO (lets the Zone artwork breathe!) */}
        <div className="flex-1 flex flex-col justify-between min-h-full py-2 max-w-2xl">
          {/* Top-left minimal briefing header (no heavy box) */}
          <div className="space-y-3">
            <div className="inline-flex items-center gap-2 px-2.5 py-1 rounded-[2px] bg-[#09090D]/60 backdrop-blur-sm border border-[#7303F7]/50 text-[#C084FC] text-[11px] font-semibold tracking-widest uppercase">
              <span className="h-2 w-2 rounded-full bg-[#C084FC] animate-pulse" />
              SEASON 01 // PRIPYAT EXTRACTION
            </div>
            <h1 className="text-4xl sm:text-5xl font-extrabold tracking-wide text-white uppercase drop-shadow-[0_4px_24px_rgba(0,0,0,0.85)] leading-none">
              CHORNOBYL:{' '}
              <span className="font-rogenz font-normal text-5xl sm:text-6xl text-[#C084FC] tracking-wider">
                RECALL
              </span>
            </h1>
            <p className="text-sm text-zinc-200/90 max-w-lg leading-relaxed drop-shadow-[0_2px_10px_rgba(0,0,0,0.9)]">
              Drop into Sector 4 Pripyat solo or with a 4-operator squad. Secure anomalous
              artifacts and extract before the Zone closes.
            </p>
          </div>

          {/* Bottom-left compact Deployment Strip */}
          <div className="mt-8 space-y-3">
            {/* Compact Target Node + Region + Mode pills */}
            <div className="flex flex-wrap items-center gap-2">
              <button
                type="button"
                onClick={() => onNavigate?.('nodes')}
                className="inline-flex items-center gap-2 px-3 py-1.5 rounded-[2px] bg-[#09090D]/70 backdrop-blur-md border border-white/15 hover:border-[#C084FC]/60 text-xs text-white transition"
              >
                <BareMetalServer size={14} className="text-[#C084FC]" />
                <span className="font-semibold truncate max-w-[180px]">{targetNode.name}</span>
                <span className="text-[10px] text-sky-300 font-mono">
                  {targetNode.pingMs ? `${targetNode.pingMs}ms` : '60Hz'}
                </span>
              </button>

              <div className="inline-flex rounded-[2px] bg-[#09090D]/70 backdrop-blur-md border border-white/15 p-0.5">
                {REGIONS.map((r) => (
                  <button
                    key={r.id}
                    type="button"
                    disabled={mmActive}
                    onClick={() => setRegion(r.id)}
                    className={`px-2.5 py-1 text-[11px] font-bold tracking-wider rounded-[1px] transition ${
                      region === r.id
                        ? 'bg-[#7303F7] text-white'
                        : 'text-zinc-300 hover:text-white'
                    }`}
                  >
                    {r.label}
                  </button>
                ))}
              </div>

              <div className="inline-flex rounded-[2px] bg-[#09090D]/70 backdrop-blur-md border border-white/15 p-0.5">
                {MODES.map((m) => (
                  <button
                    key={m.id}
                    type="button"
                    disabled={mmActive}
                    onClick={() => setMode(m.id)}
                    className={`px-2.5 py-1 text-[11px] font-bold tracking-wider rounded-[1px] transition ${
                      mode === m.id
                        ? 'bg-[#7303F7] text-white'
                        : 'text-zinc-300 hover:text-white'
                    }`}
                  >
                    {m.label}
                  </button>
                ))}
              </div>
            </div>

            {mmError && (
              <div className="flex items-center gap-2 rounded-[2px] border border-red-500/40 bg-red-500/15 backdrop-blur-md px-3.5 py-2 text-xs text-red-200">
                <WarningAlt size={15} className="shrink-0" />
                <span>{mmError}</span>
              </div>
            )}

            {/* Action Bar */}
            {mmAssignment ? (
              <div className="rounded-[2px] border border-sky-400/45 bg-[#09090D]/80 backdrop-blur-md p-4 flex flex-wrap items-center justify-between gap-4">
                <div>
                  <div className="flex items-center gap-2 text-xs font-bold tracking-widest text-sky-300 uppercase mb-0.5">
                    <CheckmarkFilled size={15} />
                    MATCH FOUND // READY FOR INSERTION
                  </div>
                  <div className="text-sm font-semibold text-white">
                    Lobby {mmAssignment.lobby_id || 'PRIPYAT-01'} ({mmAssignment.server_host}:
                    {mmAssignment.server_port})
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
                  className="btn-primary text-xs px-5 py-2.5"
                >
                  <Rocket size={16} />
                  DEPLOY TO MATCH
                </button>
              </div>
            ) : mmActive ? (
              <div className="rounded-[2px] border border-[#7303F7]/65 bg-[#09090D]/80 backdrop-blur-md p-3.5 flex flex-wrap items-center justify-between gap-4">
                <div className="flex items-center gap-3">
                  <div className="flex h-10 w-10 items-center justify-center rounded-[2px] bg-[#7303F7]/25 border border-[#7303F7] text-[#C084FC]">
                    <Renew size={18} className="animate-spin" />
                  </div>
                  <div>
                    <div className="text-xs font-bold tracking-widest text-[#C084FC] uppercase">
                      SEARCHING FOR ZONE MATCH...
                    </div>
                    <div className="flex items-center gap-2.5 mt-0.5 text-xs text-white font-mono tabular-nums">
                      <span className="inline-flex items-center gap-1">
                        <Time size={13} className="text-zinc-400" />
                        {mmElapsed}
                      </span>
                      <span className="text-zinc-500">|</span>
                      <span>POS #{mmPosition}</span>
                      <span className="text-zinc-500">|</span>
                      <span className="text-zinc-300">
                        {region} // {mode}
                      </span>
                    </div>
                  </div>
                </div>
                <button
                  type="button"
                  onClick={handleCancelQueue}
                  className="inline-flex items-center gap-1.5 px-3.5 py-2 rounded-[2px] border border-red-500/40 bg-red-500/10 hover:bg-red-500/20 text-xs font-bold tracking-wider text-red-300 uppercase transition"
                >
                  <Close size={14} />
                  CANCEL
                </button>
              </div>
            ) : (
              <div className="flex flex-wrap items-center gap-3">
                <button
                  type="button"
                  disabled={isQueuing}
                  onClick={handleFindMatch}
                  className="btn-primary px-8 py-3.5 text-sm shadow-[0_0_30px_rgba(115,3,247,0.5)]"
                >
                  <PlayFilledAlt size={17} />
                  {isQueuing ? 'ENTERING QUEUE...' : 'FIND MATCH'}
                </button>
                <button
                  type="button"
                  onClick={handleQuickDeploy}
                  className="btn-secondary bg-[#09090D]/70 backdrop-blur-md px-5 py-3.5 text-xs"
                >
                  <Flash size={15} className="text-[#C084FC]" />
                  QUICK-DEPLOY
                </button>
              </div>
            )}
          </div>
        </div>

        {/* RIGHT SIDEBAR (Slim & Semi-Transparent) */}
        <aside className="w-full lg:w-80 shrink-0 flex flex-col gap-3.5">
          {/* Operator Readiness Card */}
          <section className="rounded-[2px] border border-white/10 bg-[#09090D]/65 backdrop-blur-md p-4">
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
                  <span className="px-2.5 py-1 rounded-sm bg-sky-500/10 border border-sky-400/35 text-sky-300 text-[11px] font-bold tracking-wider">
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
                    <div className="text-sm font-bold text-sky-300">COMBAT READY</div>
                  </div>
                </div>
              </div>
            ) : (
              <div className="space-y-3">
                <div className="rounded-sm border border-[#C084FC]/30 bg-[#7303F7]/10 p-3 text-xs text-slate-300 leading-relaxed">
                  Operating in <span className="font-semibold text-[#C084FC]">Guest Mode</span>. Sign in to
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
                <span className="inline-flex items-center gap-1 text-sky-300 font-semibold">
                  <CheckmarkFilled size={14} /> READY
                </span>
              </li>
              <li className="flex items-center justify-between rounded-sm bg-white/[0.02] border border-white/10 px-3 py-2.5">
                <span className="inline-flex items-center gap-2 text-zinc-200">
                  <Wifi size={15} className="text-[#C084FC]" />
                  ENet UDP
                </span>
                <span className="inline-flex items-center gap-1 text-sky-300 font-semibold">
                  <CheckmarkFilled size={14} /> 60HZ
                </span>
              </li>
              <li className="flex items-center justify-between rounded-sm bg-white/[0.02] border border-white/10 px-3 py-2.5">
                <span className="inline-flex items-center gap-2 text-zinc-200">
                  <Security size={15} className="text-[#C084FC]" />
                  AC Session Attestation
                </span>
                {isAuthed ? (
                  <span className="inline-flex items-center gap-1 text-sky-300 font-semibold">
                    <CheckmarkFilled size={14} /> VERIFIED
                  </span>
                ) : (
                  <span className="text-[#C084FC] font-semibold">STANDBY</span>
                )}
              </li>
            </ul>
          </section>
        </aside>
      </div>
    </div>
  );
}
