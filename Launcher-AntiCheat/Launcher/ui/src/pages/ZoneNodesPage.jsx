import React, { useCallback, useEffect, useMemo, useState } from 'react';
import { PlayFilledAlt, Renew, Search } from '@carbon/icons-react';
import { apiFetch } from '../api/client';

const FALLBACK_NODES = [
  {
    id: 'fallback-pripyat-01',
    name: '[EU-Central] Pripyat Hardcore #01',
    ip: '127.0.0.1',
    port: 7777,
    region: 'EU-Central',
    zone: 'Pripyat',
    mode: 'BR_SOLO',
    players: 74,
    maxPlayers: 100,
    tickRate: 60,
    pingMs: 24,
  },
  {
    id: 'fallback-redforest-02',
    name: '[EU-West] Red Forest Squads #02',
    ip: '127.0.0.1',
    port: 7778,
    region: 'EU-West',
    zone: 'Red Forest',
    mode: 'BR_SQUADS',
    players: 58,
    maxPlayers: 100,
    tickRate: 60,
    pingMs: 38,
  },
  {
    id: 'fallback-rostok-03',
    name: '[NA-East] Rostok Arena #03',
    ip: '127.0.0.1',
    port: 7779,
    region: 'NA-East',
    zone: 'Rostok',
    mode: 'FIVEM_CLAN_BR',
    players: 42,
    maxPlayers: 64,
    tickRate: 60,
    pingMs: 88,
  },
];

function inferZoneFromName(name, region) {
  const hay = `${name || ''} ${region || ''}`.toLowerCase();
  if (hay.includes('pripyat')) return 'Pripyat';
  if (hay.includes('red forest') || hay.includes('forest')) return 'Red Forest';
  if (hay.includes('rostok')) return 'Rostok';
  if (hay.includes('zaton')) return 'Zaton';
  if (hay.includes('cordon')) return 'Cordon';
  return region || 'Pripyat';
}

function formatMode(mode) {
  const map = {
    BR_SOLO: 'Solo BR',
    BR_SQUADS: 'Squads BR',
    FIVEM_CLAN_BR: 'Clan BR',
    CLAN_WAR_BR: 'Clan War',
  };
  return map[mode] || mode || 'Solo BR';
}

function getPingTextClass(pingMs) {
  if (pingMs < 60) return 'text-emerald-300';
  if (pingMs <= 120) return 'text-[#e5c876]';
  return 'text-rose-300';
}

export default function ZoneNodesPage({
  selectedNode,
  setSelectedNode,
  onNavigate,
  showToast,
}) {
  const [nodes, setNodes] = useState(FALLBACK_NODES);
  const [loading, setLoading] = useState(false);

  const [regionFilter, setRegionFilter] = useState('ALL');
  const [zoneFilter, setZoneFilter] = useState('ALL');
  const [popFilter, setPopFilter] = useState('ALL');
  const [searchQuery, setSearchQuery] = useState('');

  const fetchNodes = useCallback(
    async (manual = false) => {
      setLoading(true);
      try {
        const [servers, clans] = await Promise.all([
          apiFetch('/api/servers/list').catch(() => []),
          apiFetch('/api/clans/list').catch(() => []),
        ]);

        const merged = [];
        if (Array.isArray(servers)) {
          for (const s of servers) {
            merged.push({
              id: `srv-${s.id || s.name}-${s.port}`,
              name: s.name,
              ip: s.host,
              port: s.port,
              region: s.region || 'EU-Central',
              zone: s.zone || inferZoneFromName(s.name, s.region),
              mode: s.game_mode || s.mode || 'BR_SOLO',
              players: Number(s.current_players ?? 0),
              maxPlayers: Number(s.max_players ?? 100),
              tickRate: Number(s.tick_rate ?? 60),
              pingMs: Number(s.ping_ms ?? 32),
            });
          }
        }

        if (Array.isArray(clans)) {
          for (const c of clans) {
            merged.push({
              id: `clan-${c.id || c.tag}-${c.server_port}`,
              name: `[${c.tag}] ${c.name}`,
              ip: c.server_host || '127.0.0.1',
              port: c.server_port || 7777,
              region: c.server_region || 'EU-Central',
              zone: inferZoneFromName(c.name, c.server_region),
              mode: c.game_mode || 'FIVEM_CLAN_BR',
              players: Number(c.current_players ?? 0),
              maxPlayers: Number(c.max_players ?? 64),
              tickRate: 60,
              pingMs: Number(c.ping_ms ?? 36),
            });
          }
        }

        if (merged.length > 0) {
          setNodes(merged);
          if (manual) {
            showToast?.(`Synced ${merged.length} active servers`, 'success');
          }
        } else if (manual) {
          showToast?.('Showing cached server list', 'info');
        }
      } catch {
        if (manual) {
          showToast?.('Unable to reach Control-Plane', 'warning');
        }
      } finally {
        setLoading(false);
      }
    },
    [showToast]
  );

  useEffect(() => {
    fetchNodes(false);
  }, [fetchNodes]);

  const regionOptions = useMemo(() => {
    const set = new Set(nodes.map((n) => n.region).filter(Boolean));
    return ['ALL', ...Array.from(set)];
  }, [nodes]);

  const zoneOptions = useMemo(() => {
    const set = new Set(nodes.map((n) => n.zone).filter(Boolean));
    return ['ALL', ...Array.from(set)];
  }, [nodes]);

  const filteredNodes = useMemo(() => {
    const q = searchQuery.trim().toLowerCase();
    return nodes.filter((n) => {
      if (regionFilter !== 'ALL' && n.region !== regionFilter) return false;
      if (zoneFilter !== 'ALL' && n.zone !== zoneFilter) return false;

      const pct = n.maxPlayers > 0 ? (n.players / n.maxPlayers) * 100 : 0;
      if (popFilter === 'LOW' && pct >= 50) return false;
      if (popFilter === 'MEDIUM' && (pct < 50 || pct > 85)) return false;
      if (popFilter === 'HIGH' && pct <= 85) return false;
      if (popFilter === 'AVAILABLE' && n.players >= n.maxPlayers) return false;

      if (q) {
        const hay = `${n.name} ${n.ip}:${n.port} ${n.mode} ${n.zone}`.toLowerCase();
        if (!hay.includes(q)) return false;
      }
      return true;
    });
  }, [nodes, regionFilter, zoneFilter, popFilter, searchQuery]);

  const kpis = useMemo(() => {
    const totalPlayers = filteredNodes.reduce((sum, n) => sum + n.players, 0);
    const totalCap = filteredNodes.reduce((sum, n) => sum + n.maxPlayers, 0);
    const avgPing =
      filteredNodes.length > 0
        ? Math.round(
            filteredNodes.reduce((sum, n) => sum + n.pingMs, 0) / filteredNodes.length
          )
        : 0;
    return {
      activeNodes: filteredNodes.length,
      totalPlayers,
      totalCap,
      avgPing,
    };
  }, [filteredNodes]);

  const handleDeploy = (node) => {
    setSelectedNode?.(node);
    showToast?.(`Selected ${node.name}`, 'success');
    onNavigate?.('play');
  };

  return (
    <div className="px-5 sm:px-8 py-7">
      <div className="max-w-6xl mx-auto space-y-6">
        {/* XMB-inspired Page Header */}
        <div className="flex flex-wrap items-end justify-between gap-6">
          <div className="space-y-2">
            <div className="flex items-center gap-3">
              <img
                src="./playstation/xmb/database.png"
                alt=""
                draggable={false}
                referrerPolicy="no-referrer"
                className="h-7 w-7 object-contain opacity-95"
              />
              <h1 className="text-2xl font-semibold tracking-tight text-white">
                Zone Nodes
              </h1>
            </div>
            <div className="xmb-hairline w-64" />
            <p className="text-[13px] text-white/65">
              Live 60Hz dedicated servers and clan instances · press Esc to return to XMB
            </p>
          </div>

          {/* Unboxed inline summary figures */}
          <div className="flex flex-wrap items-center gap-6 text-[13px]">
            <div>
              <div className="text-[11.5px] text-white/50">Active nodes</div>
              <div className="text-lg font-semibold text-white font-mono-tabular">
                {kpis.activeNodes}
              </div>
            </div>
            <div className="h-7 w-px bg-white/[0.12]" aria-hidden="true" />
            <div>
              <div className="text-[11.5px] text-white/50">Operators online</div>
              <div className="text-lg font-semibold text-white font-mono-tabular">
                {kpis.totalPlayers}
                <span className="text-xs font-normal text-white/50">/{kpis.totalCap}</span>
              </div>
            </div>
            <div className="h-7 w-px bg-white/[0.12]" aria-hidden="true" />
            <div>
              <div className="text-[11.5px] text-white/50">Average latency</div>
              <div className={`text-lg font-semibold font-mono-tabular ${getPingTextClass(kpis.avgPing)}`}>
                {kpis.avgPing}ms
              </div>
            </div>
          </div>
        </div>

        {/* Unified Frosted Glass Surface: Filter Bar + Server Table */}
        <section className="xmb-panel rounded-xl overflow-hidden">
          {/* Filter Controls */}
          <div className="p-4 border-b border-white/[0.09] flex flex-wrap lg:flex-nowrap items-center gap-3">
            <div className="relative flex-1 min-w-[200px]">
              <Search
                size={15}
                className="pointer-events-none absolute left-3 top-1/2 -translate-y-1/2 text-white/45"
              />
              <input
                type="text"
                value={searchQuery}
                onChange={(e) => setSearchQuery(e.target.value)}
                placeholder="Search server name, IP, or sector..."
                className="form-input w-full pl-9 text-xs"
              />
            </div>

            <select
              aria-label="Filter by Region"
              value={regionFilter}
              onChange={(e) => setRegionFilter(e.target.value)}
              className="form-select text-xs min-w-[140px]"
            >
              {regionOptions.map((r) => (
                <option key={r} value={r}>
                  {r === 'ALL' ? 'All regions' : r}
                </option>
              ))}
            </select>

            <select
              aria-label="Filter by Zone"
              value={zoneFilter}
              onChange={(e) => setZoneFilter(e.target.value)}
              className="form-select text-xs min-w-[135px]"
            >
              {zoneOptions.map((z) => (
                <option key={z} value={z}>
                  {z === 'ALL' ? 'All sectors' : z}
                </option>
              ))}
            </select>

            <select
              aria-label="Filter by Population"
              value={popFilter}
              onChange={(e) => setPopFilter(e.target.value)}
              className="form-select text-xs min-w-[145px]"
            >
              <option value="ALL">All populations</option>
              <option value="AVAILABLE">Open slots</option>
              <option value="LOW">Low (&lt;50%)</option>
              <option value="MEDIUM">Medium (50–85%)</option>
              <option value="HIGH">High (&gt;85%)</option>
            </select>

            <button
              type="button"
              disabled={loading}
              onClick={() => fetchNodes(true)}
              className="btn-secondary btn-small"
            >
              <Renew size={14} className={loading ? 'animate-spin' : ''} />
              Refresh
            </button>
          </div>

          {/* Server Rows */}
          <div className="overflow-x-auto">
            <table className="w-full text-left border-collapse">
              <thead>
                <tr className="border-b border-white/[0.08] text-[12px] font-medium text-white/50">
                  <th className="px-5 py-3 font-medium">Server</th>
                  <th className="px-4 py-3 font-medium">Mode &amp; Region</th>
                  <th className="px-4 py-3 font-medium w-48">Population</th>
                  <th className="px-4 py-3 font-medium text-right">Ping</th>
                  <th className="px-4 py-3 font-medium text-right">Tick</th>
                  <th className="px-5 py-3 font-medium text-right">Action</th>
                </tr>
              </thead>
              <tbody className="divide-y divide-white/[0.06] text-sm">
                {filteredNodes.length === 0 ? (
                  <tr>
                    <td colSpan={6} className="px-5 py-12 text-center text-sm text-white/55">
                      No servers match your current filters.
                    </td>
                  </tr>
                ) : (
                  filteredNodes.map((node) => {
                    const pct =
                      node.maxPlayers > 0
                        ? Math.min(100, Math.round((node.players / node.maxPlayers) * 100))
                        : 0;
                    const isSelected =
                      selectedNode &&
                      selectedNode.ip === node.ip &&
                      selectedNode.port === node.port &&
                      selectedNode.name === node.name;

                    return (
                      <tr
                        key={node.id}
                        className={`transition-colors hover:bg-white/[0.04] ${
                          isSelected ? 'bg-[#d9b85c]/[0.09]' : ''
                        }`}
                      >
                        <td className="px-5 py-3.5">
                          <div className="font-medium text-white text-[14px]">{node.name}</div>
                          <div className="text-[12px] text-white/50 font-mono-tabular mt-0.5">
                            {node.ip}:{node.port} · {node.zone}
                          </div>
                        </td>

                        <td className="px-4 py-3.5 text-[13px] text-white/75 whitespace-nowrap">
                          <span>{formatMode(node.mode)}</span>
                          <span aria-hidden="true" className="mx-2 text-white/30">
                            ·
                          </span>
                          <span className="text-white/55">{node.region}</span>
                        </td>

                        <td className="px-4 py-3.5">
                          <div className="flex items-center justify-between text-[12px] font-mono-tabular mb-1.5">
                            <span className="text-white">
                              {node.players}/{node.maxPlayers}
                            </span>
                            <span className="text-white/45">{pct}%</span>
                          </div>
                          <div className="h-1 w-full rounded-full bg-white/[0.12] overflow-hidden">
                            <div
                              className={`h-full rounded-full transition-all ${
                                pct >= 85 ? 'bg-rose-400' : 'bg-[#d9b85c]'
                              }`}
                              style={{ width: `${pct}%` }}
                            />
                          </div>
                        </td>

                        <td
                          className={`px-4 py-3.5 text-right text-[13px] font-mono-tabular font-medium ${getPingTextClass(
                            node.pingMs
                          )}`}
                        >
                          {node.pingMs}ms
                        </td>

                        <td className="px-4 py-3.5 text-right text-[13px] font-mono-tabular text-white/70">
                          {node.tickRate || 60}Hz
                        </td>

                        <td className="px-5 py-3.5 text-right">
                          <button
                            type="button"
                            onClick={() => handleDeploy(node)}
                            className={
                              isSelected ? 'btn-secondary btn-small' : 'btn-primary btn-small'
                            }
                          >
                            <PlayFilledAlt size={12} />
                            {isSelected ? 'Selected' : 'Select'}
                          </button>
                        </td>
                      </tr>
                    );
                  })
                )}
              </tbody>
            </table>
          </div>
        </section>
      </div>
    </div>
  );
}
