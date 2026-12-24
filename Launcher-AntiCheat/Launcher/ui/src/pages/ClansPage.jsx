import React, { useState, useEffect, useCallback } from 'react';
import { Launch, Locked, Renew, WarningAlt } from '@carbon/icons-react';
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
      showToast?.(`Clan [${created?.tag || trimmedTag}] server registered`, 'success');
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
      showToast?.('Joined clan roster', 'success');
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
      showToast?.('Left clan roster', 'info');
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
    showToast?.(`Selected [${clan.tag}] ${ip}:${port}`, 'success');
    onNavigate?.('play');
  };

  return (
    <div className="px-5 sm:px-8 py-7">
      <div className="max-w-6xl mx-auto space-y-6">
        {/* Header */}
        <div className="flex flex-wrap items-end justify-between gap-4">
          <div className="space-y-2">
            <div className="flex items-center gap-3">
              <img
                src="./playstation/xmb/favorites.png"
                alt=""
                draggable={false}
                referrerPolicy="no-referrer"
                className="h-7 w-7 object-contain opacity-95"
              />
              <h1 className="text-2xl font-semibold tracking-tight text-white">
                Clan Command
              </h1>
            </div>
            <div className="xmb-hairline w-64" />
            <p className="text-[13px] text-white/65">
              {account?.clan_tag
                ? `Active roster [${account.clan_tag}] · join or host dedicated clan servers`
                : 'Join an active faction clan or register a dedicated clan server'}
            </p>
          </div>

          <button
            type="button"
            onClick={fetchClans}
            disabled={loading}
            className="btn-secondary btn-small"
          >
            <Renew size={14} className={loading ? 'animate-spin' : ''} />
            Refresh
          </button>
        </div>

        {/* 12-Col Frosted Glass Split */}
        <div className="grid grid-cols-1 lg:grid-cols-12 gap-6 items-start">
          {/* Left: Register Clan Server */}
          <section className="lg:col-span-5 xmb-panel rounded-xl p-6 space-y-5">
            <div className="flex items-center justify-between gap-2 pb-3 border-b border-white/[0.08]">
              <h2 className="text-[15px] font-semibold text-white">
                Register Clan Server
              </h2>
              {!isAuthed && (
                <span className="text-[12px] text-[#e5c876]">Sign-in required</span>
              )}
            </div>

            <form onSubmit={handleCreateClan} noValidate className="space-y-4">
              <div className={!isAuthed ? 'opacity-50 pointer-events-none space-y-4' : 'space-y-4'}>
                <div className="grid grid-cols-1 sm:grid-cols-3 gap-3">
                  <div className="sm:col-span-2">
                    <label htmlFor="clan-name" className="block text-[12px] text-white/65 mb-1.5">
                      Clan name
                    </label>
                    <input
                      id="clan-name"
                      type="text"
                      value={name}
                      onChange={(e) => setName(e.target.value)}
                      placeholder="Monolith Vanguard"
                      disabled={!isAuthed || creating}
                      className="form-input text-xs w-full"
                    />
                  </div>
                  <div>
                    <label htmlFor="clan-tag" className="block text-[12px] text-white/65 mb-1.5">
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
                    <label htmlFor="clan-faction" className="block text-[12px] text-white/65 mb-1.5">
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
                    <label htmlFor="clan-mode" className="block text-[12px] text-white/65 mb-1.5">
                      Game mode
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
                    <label htmlFor="clan-host" className="block text-[12px] text-white/65 mb-1.5">
                      Server IP / Host
                    </label>
                    <input
                      id="clan-host"
                      type="text"
                      value={serverHost}
                      onChange={(e) => setServerHost(e.target.value)}
                      placeholder="127.0.0.1"
                      disabled={!isAuthed || creating}
                      className="form-input text-xs w-full font-mono-tabular"
                    />
                  </div>
                  <div>
                    <label htmlFor="clan-port" className="block text-[12px] text-white/65 mb-1.5">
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
                      className="form-input text-xs w-full font-mono-tabular"
                    />
                  </div>
                </div>
              </div>

              {formError && (
                <div
                  role="alert"
                  className="flex items-center gap-2 text-xs text-rose-200 bg-rose-500/15 border border-rose-400/30 rounded-lg px-3 py-2"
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
                    className="btn-primary w-full py-2.5"
                  >
                    {creating ? 'Creating...' : 'Create clan server'}
                  </button>
                ) : (
                  <button
                    type="button"
                    onClick={() => onOpenAuth?.('login')}
                    className="btn-primary w-full py-2.5"
                  >
                    <Locked size={14} />
                    Sign in to create clan
                  </button>
                )}
              </div>
            </form>
          </section>

          {/* Right: Clan Servers Directory */}
          <section className="lg:col-span-7 xmb-panel rounded-xl overflow-hidden">
            <div className="px-6 py-4 border-b border-white/[0.08] flex items-center justify-between">
              <h2 className="text-[15px] font-semibold text-white">
                Clan Servers Directory
              </h2>
              <span className="text-[12.5px] text-white/55 font-mono-tabular">
                {clans.length} {clans.length === 1 ? 'server' : 'servers'}
              </span>
            </div>

            {fetchError && (
              <div className="m-4 flex items-center gap-2 text-xs text-rose-200 bg-rose-500/15 border border-rose-400/30 rounded-lg px-3 py-2">
                <WarningAlt size={14} className="shrink-0" />
                <span>Control-Plane unreachable: {fetchError}</span>
              </div>
            )}

            {loading ? (
              <div className="py-12 text-center text-[13px] text-white/55">
                Loading registered clan servers...
              </div>
            ) : clans.length === 0 ? (
              <div className="py-12 px-6 text-center text-[13px] text-white/55">
                No clan servers registered yet. Create the first dedicated clan server on the left.
              </div>
            ) : (
              <div className="divide-y divide-white/[0.07]">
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
                      className={`px-6 py-4 flex flex-wrap items-center justify-between gap-4 transition-colors hover:bg-white/[0.03] ${
                        isSelected ? 'bg-[#d9b85c]/[0.08]' : ''
                      }`}
                    >
                      <div className="space-y-1 min-w-0">
                        <div className="flex flex-wrap items-center gap-2">
                          <span className="font-mono-tabular text-[12.5px] font-semibold text-[#e5c876]">
                            [{c.tag}]
                          </span>
                          <span className="font-semibold text-[14.5px] text-white truncate">
                            {c.name}
                          </span>
                          <span aria-hidden="true" className="text-white/30">
                            ·
                          </span>
                          <span className="text-[12.5px] text-white/65">{c.faction}</span>
                          {isMember && (
                            <>
                              <span aria-hidden="true" className="text-white/30">
                                ·
                              </span>
                              <span className="text-[12px] text-emerald-300 font-medium">
                                Member
                              </span>
                            </>
                          )}
                        </div>
                        <div className="flex flex-wrap items-center gap-2 text-[12.5px] text-white/55 font-mono-tabular">
                          <span>
                            {c.server_host}:{c.server_port}
                          </span>
                          <span aria-hidden="true" className="text-white/30">
                            ·
                          </span>
                          <span>{c.game_mode || 'BR_SOLO'}</span>
                          <span aria-hidden="true" className="text-white/30">
                            ·
                          </span>
                          <span>{c.member_count ?? 1} members</span>
                          <span aria-hidden="true" className="text-white/30">
                            ·
                          </span>
                          <span className="text-white/80">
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
                            className="btn-secondary btn-small"
                          >
                            {isBusy ? '...' : 'Leave'}
                          </button>
                        ) : (
                          <button
                            type="button"
                            disabled={isBusy}
                            onClick={() => handleJoinClan(c.id)}
                            className="btn-outline btn-small"
                          >
                            {isBusy ? '...' : 'Join'}
                          </button>
                        )}
                        <button
                          type="button"
                          onClick={() => handleDeploy(c)}
                          className="btn-primary btn-small"
                        >
                          <Launch size={13} />
                          Select
                        </button>
                      </div>
                    </div>
                  );
                })}
              </div>
            )}
          </section>
        </div>
      </div>
    </div>
  );
}
