import React, { useState, useEffect, useCallback } from 'react';
import {
  Group,
  BareMetalServer,
  Add,
  Renew,
  Launch,
  Locked,
  CheckmarkFilled,
  WarningAlt,
} from '@carbon/icons-react';
import { apiFetch } from '../api/client';

const FACTIONS = ['Loners', 'Duty', 'Freedom', 'Monolith', 'Clear Sky', 'Mercenaries'];
const GAME_MODES = [
  { value: 'BR_SOLO', label: 'Battle Royale Solo' },
  { value: 'BR_SQUADS', label: 'Battle Royale Squads' },
  { value: 'CLAN_WAR_BR', label: 'Clan War BR' },
];

export default function ClansPage({
  account,
  sessionToken,
  selectedNode,
  setSelectedNode,
  onNavigate,
  onOpenAuth,
  onRefreshAccount,
  showToast,
}) {
  const [clans, setClans] = useState([]);
  const [loading, setLoading] = useState(true);
  const [fetchError, setFetchError] = useState('');

  // Form state
  const [name, setName] = useState('');
  const [tag, setTag] = useState('');
  const [faction, setFaction] = useState(account?.faction || 'Loners');
  const [gameMode, setGameMode] = useState('BR_SOLO');
  const [serverHost, setServerHost] = useState('127.0.0.1');
  const [serverPort, setServerPort] = useState('7788');
  const [formError, setFormError] = useState('');
  const [creating, setCreating] = useState(false);
  const [actionClanId, setActionClanId] = useState(null);

  const isAuthed = Boolean(sessionToken);
  const myClanId = account?.clan_id || null;

  const fetchClans = useCallback(async () => {
    setLoading(true);
    setFetchError('');
    try {
      const data = await apiFetch('/api/clans/list');
      setClans(Array.isArray(data) ? data : data?.clans || []);
    } catch (err) {
      setFetchError(err?.message || 'Control-Plane unreachable');
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    fetchClans();
  }, [fetchClans]);

  useEffect(() => {
    if (account?.faction) {
      setFaction(account.faction);
    }
  }, [account?.faction]);

  const handleCreateClan = async (e) => {
    e.preventDefault();
    if (!isAuthed) {
      onOpenAuth?.('login');
      return;
    }

    const trimmedName = name.trim();
    const trimmedTag = tag.trim().toUpperCase();
    const trimmedHost = serverHost.trim() || '127.0.0.1';
    const portNum = Number(serverPort);

    setFormError('');
    if (trimmedName.length < 3 || trimmedName.length > 32) {
      setFormError('Clan name must be 3–32 characters.');
      return;
    }
    if (!/^[A-Za-z0-9]{2,6}$/.test(trimmedTag)) {
      setFormError('Clan tag must be 2–6 alphanumeric characters.');
      return;
    }
    if (!Number.isInteger(portNum) || portNum < 1 || portNum > 65535) {
      setFormError('Port must be between 1 and 65535.');
      return;
    }

    setCreating(true);
    try {
      const created = await apiFetch('/api/clans/create', {
        method: 'POST',
        body: JSON.stringify({
          name: trimmedName,
          tag: trimmedTag,
          faction,
          server_host: trimmedHost,
          server_port: portNum,
          server_region: 'EU_CENTRAL',
          game_mode: gameMode,
        }),
      });
      await onRefreshAccount?.();
      await fetchClans();
      setName('');
      setTag('');
      showToast?.(`CLAN [${created?.tag || trimmedTag}] SERVER ONLINE`, 'success');
    } catch (err) {
      setFormError(err?.message || 'Failed to register clan server.');
    } finally {
      setCreating(false);
    }
  };

  const handleJoinClan = async (clanId) => {
    if (!isAuthed) {
      onOpenAuth?.('login');
      return;
    }
    setActionClanId(clanId);
    try {
      await apiFetch('/api/clans/join', {
        method: 'POST',
        body: JSON.stringify({ clan_id: clanId }),
      });
      await onRefreshAccount?.();
      await fetchClans();
      showToast?.('JOINED CLAN ROSTER', 'success');
    } catch (err) {
      showToast?.(err?.message || 'Failed to join clan', 'error');
    } finally {
      setActionClanId(null);
    }
  };

  const handleLeaveClan = async (clanId) => {
    setActionClanId(clanId);
    try {
      await apiFetch('/api/clans/leave', {
        method: 'POST',
        body: '{}',
      });
      await onRefreshAccount?.();
      await fetchClans();
      showToast?.('LEFT CLAN ROSTER', 'info');
    } catch (err) {
      showToast?.(err?.message || 'Failed to leave clan', 'error');
    } finally {
      setActionClanId(null);
    }
  };

  const handleDeploy = (clan) => {
    const ip = clan.server_host || '127.0.0.1';
    const port = Number(clan.server_port) || 7777;
    setSelectedNode?.({
      ip,
      host: ip,
      port,
      name: `[${clan.tag}] ${clan.name}`,
      zone: clan.game_mode || 'CLAN_WAR_BR',
      faction: clan.faction,
    });
    showToast?.(`DEPLOY TARGET SET: [${clan.tag}] ${ip}:${port}`, 'success');
    onNavigate?.('play');
  };

  return (
    <div className="h-full overflow-y-auto custom-scrollbar px-8 py-6 bg-[#09090D] text-white">
      <div className="max-w-7xl mx-auto space-y-6">
        {/* Header */}
        <div className="flex flex-wrap items-center justify-between gap-4 border-b border-white/[0.08] pb-4">
          <div className="flex items-center gap-3">
            <div className="w-10 h-10 rounded-sm bg-[#7303F7]/20 border border-[#7303F7]/50 flex items-center justify-center text-[#C084FC]">
              <Group size={22} />
            </div>
            <div>
              <div className="font-space-grotesk text-[11px] tracking-[0.2em] text-[#C084FC] uppercase">
                FACTION COMMAND // DEDICATED NODES
              </div>
              <h1 className="font-space-grotesk text-2xl font-bold tracking-tight text-white">
                CLAN MASTER &amp; CLAN SERVERS
              </h1>
            </div>
          </div>

          <div className="flex items-center gap-3">
            {account?.clan_tag && (
              <div className="px-3 py-1.5 rounded-sm bg-[#7303F7]/15 border border-[#7303F7]/40 text-xs font-space-grotesk flex items-center gap-2">
                <CheckmarkFilled size={14} className="text-[#C084FC]" />
                <span className="text-zinc-300">ACTIVE CLAN:</span>
                <span className="font-bold text-white">[{account.clan_tag}]</span>
              </div>
            )}
            <button
              type="button"
              onClick={fetchClans}
              disabled={loading}
              className="btn-secondary text-xs py-2 px-3.5 flex items-center gap-2"
            >
              <Renew size={14} className={loading ? 'animate-spin' : ''} />
              REFRESH
            </button>
          </div>
        </div>

        {/* Main 12-col tactical grid */}
        <div className="grid grid-cols-1 lg:grid-cols-12 gap-6 items-start">
          {/* Left: Create Clan & Register Dedicated Server */}
          <div className="lg:col-span-5 bg-[#101016] border border-white/[0.08] rounded-sm p-5 space-y-4">
            <div className="flex items-center justify-between border-b border-white/[0.06] pb-3">
              <div className="flex items-center gap-2">
                <Add size={18} className="text-[#C084FC]" />
                <h2 className="font-space-grotesk text-sm font-bold tracking-wider uppercase text-white">
                  CREATE CLAN &amp; REGISTER SERVER
                </h2>
              </div>
              {!isAuthed && (
                <span className="inline-flex items-center gap-1 text-[11px] font-space-grotesk text-amber-400 bg-amber-500/10 border border-amber-500/30 px-2 py-0.5 rounded-sm">
                  <Locked size={12} />
                  AUTH REQUIRED
                </span>
              )}
            </div>

            <form onSubmit={handleCreateClan} noValidate className="space-y-3.5">
              <div className={!isAuthed ? 'opacity-50 pointer-events-none space-y-3.5' : 'space-y-3.5'}>
                <div className="grid grid-cols-1 sm:grid-cols-3 gap-3">
                  <div className="sm:col-span-2">
                    <label
                      htmlFor="clan-name"
                      className="block font-space-grotesk text-[11px] tracking-wider text-zinc-400 mb-1 uppercase"
                    >
                      Clan Name
                    </label>
                    <input
                      id="clan-name"
                      type="text"
                      value={name}
                      onChange={(e) => setName(e.target.value)}
                      placeholder="e.g. Monolith Vanguard"
                      disabled={!isAuthed || creating}
                      className="form-input text-xs w-full"
                    />
                  </div>
                  <div>
                    <label
                      htmlFor="clan-tag"
                      className="block font-space-grotesk text-[11px] tracking-wider text-zinc-400 mb-1 uppercase"
                    >
                      Tag (2–6)
                    </label>
                    <input
                      id="clan-tag"
                      type="text"
                      maxLength={6}
                      value={tag}
                      onChange={(e) => setTag(e.target.value.toUpperCase())}
                      placeholder="MONO"
                      disabled={!isAuthed || creating}
                      className="form-input text-xs w-full uppercase"
                    />
                  </div>
                </div>

                <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
                  <div>
                    <label
                      htmlFor="clan-faction"
                      className="block font-space-grotesk text-[11px] tracking-wider text-zinc-400 mb-1 uppercase"
                    >
                      Faction
                    </label>
                    <select
                      id="clan-faction"
                      value={faction}
                      onChange={(e) => setFaction(e.target.value)}
                      disabled={!isAuthed || creating}
                      className="form-select text-xs w-full"
                    >
                      {FACTIONS.map((f) => (
                        <option key={f} value={f}>
                          {f}
                        </option>
                      ))}
                    </select>
                  </div>
                  <div>
                    <label
                      htmlFor="clan-mode"
                      className="block font-space-grotesk text-[11px] tracking-wider text-zinc-400 mb-1 uppercase"
                    >
                      Game Mode
                    </label>
                    <select
                      id="clan-mode"
                      value={gameMode}
                      onChange={(e) => setGameMode(e.target.value)}
                      disabled={!isAuthed || creating}
                      className="form-select text-xs w-full"
                    >
                      {GAME_MODES.map((m) => (
                        <option key={m.value} value={m.value}>
                          {m.label}
                        </option>
                      ))}
                    </select>
                  </div>
                </div>

                <div className="grid grid-cols-1 sm:grid-cols-3 gap-3">
                  <div className="sm:col-span-2">
                    <label
                      htmlFor="clan-host"
                      className="block font-space-grotesk text-[11px] tracking-wider text-zinc-400 mb-1 uppercase"
                    >
                      Server IP / Host
                    </label>
                    <input
                      id="clan-host"
                      type="text"
                      value={serverHost}
                      onChange={(e) => setServerHost(e.target.value)}
                      placeholder="127.0.0.1"
                      disabled={!isAuthed || creating}
                      className="form-input text-xs w-full tabular-nums"
                    />
                  </div>
                  <div>
                    <label
                      htmlFor="clan-port"
                      className="block font-space-grotesk text-[11px] tracking-wider text-zinc-400 mb-1 uppercase"
                    >
                      Port
                    </label>
                    <input
                      id="clan-port"
                      type="number"
                      min={1}
                      max={65535}
                      value={serverPort}
                      onChange={(e) => setServerPort(e.target.value)}
                      placeholder="7788"
                      disabled={!isAuthed || creating}
                      className="form-input text-xs w-full tabular-nums"
                    />
                  </div>
                </div>
              </div>

              {formError && (
                <div
                  role="alert"
                  className="flex items-center gap-2 text-xs text-red-400 bg-red-500/10 border border-red-500/30 rounded-sm px-3 py-2"
                >
                  <WarningAlt size={14} className="shrink-0" />
                  <span>{formError}</span>
                </div>
              )}

              <div className="pt-1">
                {isAuthed ? (
                  <button
                    type="submit"
                    disabled={creating}
                    className="btn-primary w-full py-2.5 text-xs font-space-grotesk tracking-wider flex items-center justify-center gap-2"
                  >
                    <BareMetalServer size={15} />
                    {creating ? 'CREATING...' : 'CREATE CLAN SERVER'}
                  </button>
                ) : (
                  <button
                    type="button"
                    onClick={() => onOpenAuth?.('login')}
                    className="btn-primary w-full py-2.5 text-xs font-space-grotesk tracking-wider flex items-center justify-center gap-2"
                  >
                    <Locked size={15} />
                    SIGN IN TO CREATE CLAN
                  </button>
                )}
              </div>
            </form>
          </div>

          {/* Right: Full Clan Servers Directory */}
          <div className="lg:col-span-7 bg-[#101016] border border-white/[0.08] rounded-sm p-5 space-y-4">
            <div className="flex items-center justify-between border-b border-white/[0.06] pb-3">
              <div className="flex items-center gap-2">
                <BareMetalServer size={18} className="text-[#C084FC]" />
                <h2 className="font-space-grotesk text-sm font-bold tracking-wider uppercase text-white">
                  CLAN SERVERS DIRECTORY
                </h2>
              </div>
              <span className="font-space-grotesk text-xs text-zinc-400 tabular-nums">
                {clans.length} REGISTERED {clans.length === 1 ? 'NODE' : 'NODES'}
              </span>
            </div>

            {fetchError && (
              <div className="flex items-center gap-2 text-xs text-red-400 bg-red-500/10 border border-red-500/30 rounded-sm px-3 py-2">
                <WarningAlt size={14} className="shrink-0" />
                <span>Control-Plane offline or unreachable: {fetchError}</span>
              </div>
            )}

            {loading ? (
              <div className="py-12 text-center text-xs text-zinc-400 font-space-grotesk tracking-wider">
                SCANNING ZONE CLAN NODES...
              </div>
            ) : clans.length === 0 ? (
              <div className="py-12 text-center border border-dashed border-white/[0.08] rounded-sm">
                <p className="text-xs text-zinc-400 font-space-grotesk">
                  No clan servers registered yet. Create the first dedicated clan node.
                </p>
              </div>
            ) : (
              <div className="space-y-3">
                {clans.map((c) => {
                  const isMember = myClanId === c.id;
                  const isBusy = actionClanId === c.id;
                  const isSelected =
                    selectedNode &&
                    (selectedNode.ip === c.server_host || selectedNode.host === c.server_host) &&
                    Number(selectedNode.port) === Number(c.server_port);

                  return (
                    <div
                      key={c.id}
                      className={`p-4 rounded-sm border transition-colors ${
                        isSelected
                          ? 'bg-[#7303F7]/10 border-[#7303F7]/60'
                          : 'bg-white/[0.02] border-white/[0.07] hover:border-white/20'
                      }`}
                    >
                      <div className="flex flex-wrap items-center justify-between gap-3">
                        <div className="space-y-1 min-w-0">
                          <div className="flex flex-wrap items-center gap-2">
                            <span className="font-space-grotesk text-xs font-bold px-2 py-0.5 rounded-sm bg-[#7303F7]/25 border border-[#7303F7]/50 text-[#C084FC]">
                              [{c.tag}]
                            </span>
                            <span className="font-semibold text-sm text-white truncate">
                              {c.name}
                            </span>
                            <span className="badge badge-purple text-[11px]">{c.faction}</span>
                            {isMember && (
                              <span className="text-[10px] font-space-grotesk font-bold px-1.5 py-0.5 rounded-sm bg-emerald-500/15 text-emerald-300 border border-emerald-500/30">
                                YOUR CLAN
                              </span>
                            )}
                          </div>
                          <div className="flex flex-wrap items-center gap-3 text-xs text-zinc-400 font-space-grotesk tabular-nums">
                            <span>
                              {c.server_host}:{c.server_port}
                            </span>
                            <span>·</span>
                            <span className="text-zinc-300">{c.game_mode || 'BR_SOLO'}</span>
                            <span>·</span>
                            <span>{c.member_count ?? 1} members</span>
                            <span>·</span>
                            <span className="text-[#C084FC]">
                              {c.current_players ?? 0}/{c.max_players ?? 100} online
                            </span>
                          </div>
                        </div>

                        <div className="flex items-center gap-2 shrink-0">
                          {isMember ? (
                            <button
                              type="button"
                              disabled={isBusy}
                              onClick={() => handleLeaveClan(c.id)}
                              className="btn-secondary text-xs py-1.5 px-3"
                            >
                              {isBusy ? '...' : 'LEAVE'}
                            </button>
                          ) : (
                            <button
                              type="button"
                              disabled={isBusy}
                              onClick={() => handleJoinClan(c.id)}
                              className="btn-outline text-xs py-1.5 px-3"
                            >
                              {isBusy ? '...' : 'JOIN'}
                            </button>
                          )}
                          <button
                            type="button"
                            onClick={() => handleDeploy(c)}
                            className="btn-primary text-xs py-1.5 px-3.5 flex items-center gap-1.5"
                          >
                            <Launch size={13} />
                            DEPLOY TO SERVER
                          </button>
                        </div>
                      </div>
                    </div>
                  );
                })}
              </div>
            )}
          </div>
        </div>
      </div>
    </div>
  );
}
