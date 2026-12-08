import React, { useCallback, useEffect, useMemo, useState } from 'react';
import {
  Activity,
  BareMetalServer,
  Globe,
  Group,
  Location,
  PlayFilledAlt,
  Renew,
  Search,
  SignalStrength,
} from '@carbon/icons-react';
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

function getPingBadgeClass(pingMs) {
  if (pingMs < 60) {
    return 'text-sky-300 bg-sky-500/10 border-sky-400/35';
  }
  if (pingMs <= 120) {
    return 'text-[#C084FC] bg-[#7303F7]/15 border-[#C084FC]/35';
  }
  return 'text-red-400 bg-red-500/10 border-red-500/35';
}

function getFillColor(pct) {
  if (pct >= 85) return 'bg-red-500';
  if (pct >= 50) return 'bg-sky-400';
  return 'bg-[#7303F7]';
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

  const fetchNodes = useCallback(async (manual = false) => {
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
          showToast?.(`SYNCED ${merged.length} LIVE ZONE NODES`, 'success');
        }
      } else if (manual) {
        showToast?.('USING CACHED ZONE NODES (API OFFLINE)', 'info');
      }
    } catch {
      if (manual) {
        showToast?.('FAILED TO REACH CONTROL-PLANE', 'warning');
      }
    } finally {
      setLoading(false);
    }
  }, [showToast]);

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
    showToast?.(`TARGET NODE SELECTED: ${node.name}`, 'success');
    onNavigate?.('play');
  };

  return (
    <div className="h-full overflow-y-auto custom-scrollbar px-8 py-6">
      <div className="max-w-7xl mx-auto space-y-5">
        {/* Header + Summary KPI Strip */}
        <div className="flex flex-wrap items-end justify-between gap-4">
          <div>
            <div className="text-[11px] font-semibold tracking-widest text-[#C084FC] uppercase mb-1">
              LIVE DEDICATED INFRASTRUCTURE
            </div>
            <h1 className="text-2xl font-bold tracking-wider text-white uppercase">
              ZONE NODES // SERVER BROWSER
            </h1>
          </div>

          <div className="grid grid-cols-3 gap-3">
            <div className="rounded-sm border border-white/10 bg-[#09090D]/80 px-4 py-2.5 min-w-[130px]">
              <div className="flex items-center gap-1.5 text-[10px] uppercase tracking-wider text-zinc-400">
                <BareMetalServer size={13} className="text-[#C084FC]" />
                ACTIVE NODES
              </div>
              <div className="text-lg font-bold text-white tabular-nums mt-0.5">
                {kpis.activeNodes}
              </div>
            </div>

            <div className="rounded-sm border border-white/10 bg-[#09090D]/80 px-4 py-2.5 min-w-[140px]">
              <div className="flex items-center gap-1.5 text-[10px] uppercase tracking-wider text-zinc-400">
                <Group size={13} className="text-[#C084FC]" />
                TOTAL PLAYERS
              </div>
              <div className="text-lg font-bold text-white tabular-nums mt-0.5">
                {kpis.totalPlayers}
                <span className="text-xs font-normal text-zinc-400">/{kpis.totalCap}</span>
              </div>
            </div>

            <div className="rounded-sm border border-white/10 bg-[#09090D]/80 px-4 py-2.5 min-w-[120px]">
              <div className="flex items-center gap-1.5 text-[10px] uppercase tracking-wider text-zinc-400">
                <SignalStrength size={13} className="text-[#C084FC]" />
                AVG PING
              </div>
              <div
                className={`text-lg font-bold tabular-nums mt-0.5 ${
                  kpis.avgPing < 60
                    ? 'text-sky-300'
                    : kpis.avgPing <= 120
                    ? 'text-[#C084FC]'
                    : 'text-red-400'
                }`}
              >
                {kpis.avgPing}ms
              </div>
            </div>
          </div>
        </div>

        {/* Single-Row Top Filter Bar */}
        <div className="rounded-sm border border-white/10 bg-[#09090D]/85 backdrop-blur-md p-3.5 flex flex-wrap lg:flex-nowrap items-center gap-3">
          <div className="flex items-center gap-2 min-w-[145px]">
            <Globe size={15} className="text-[#C084FC] shrink-0" />
            <select
              aria-label="Filter by Region"
              value={regionFilter}
              onChange={(e) => setRegionFilter(e.target.value)}
              className="w-full rounded-sm border border-white/15 bg-black/60 px-2.5 py-2 text-xs text-white focus:border-[#7303F7] focus:outline-none"
            >
              {regionOptions.map((r) => (
                <option key={r} value={r}>
                  {r === 'ALL' ? 'REGION: ALL' : r}
                </option>
              ))}
            </select>
          </div>

          <div className="flex items-center gap-2 min-w-[145px]">
            <Location size={15} className="text-[#C084FC] shrink-0" />
            <select
              aria-label="Filter by Zone"
              value={zoneFilter}
              onChange={(e) => setZoneFilter(e.target.value)}
              className="w-full rounded-sm border border-white/15 bg-black/60 px-2.5 py-2 text-xs text-white focus:border-[#7303F7] focus:outline-none"
            >
              {zoneOptions.map((z) => (
                <option key={z} value={z}>
                  {z === 'ALL' ? 'ZONE: ALL' : z}
                </option>
              ))}
            </select>
          </div>

          <div className="flex items-center gap-2 min-w-[155px]">
            <Activity size={15} className="text-[#C084FC] shrink-0" />
            <select
              aria-label="Filter by Population"
              value={popFilter}
              onChange={(e) => setPopFilter(e.target.value)}
              className="w-full rounded-sm border border-white/15 bg-black/60 px-2.5 py-2 text-xs text-white focus:border-[#7303F7] focus:outline-none"
            >
              <option value="ALL">POPULATION: ALL</option>
              <option value="AVAILABLE">AVAILABLE SLOTS</option>
              <option value="LOW">LOW (&lt;50%)</option>
              <option value="MEDIUM">MEDIUM (50-85%)</option>
              <option value="HIGH">HIGH (&gt;85%)</option>
            </select>
          </div>

          <div className="relative flex-1 min-w-[180px]">
            <Search
              size={15}
              className="pointer-events-none absolute left-3 top-1/2 -translate-y-1/2 text-zinc-400"
            />
            <input
              type="text"
              value={searchQuery}
              onChange={(e) => setSearchQuery(e.target.value)}
              placeholder="Search node name, IP, or mode..."
              className="w-full rounded-sm border border-white/15 bg-black/60 pl-9 pr-3 py-2 text-xs text-white placeholder-zinc-500 focus:border-[#7303F7] focus:outline-none"
            />
          </div>

          <button
            type="button"
            disabled={loading}
            onClick={() => fetchNodes(true)}
            className="shrink-0 inline-flex items-center gap-2 px-4 py-2 rounded-sm border border-white/15 bg-white/[0.04] hover:border-[#C084FC]/60 hover:bg-[#7303F7]/15 text-xs font-bold tracking-wider text-white uppercase transition disabled:opacity-60"
          >
            <Renew size={15} className={loading ? 'animate-spin text-[#C084FC]' : 'text-[#C084FC]'} />
            REFRESH
          </button>
        </div>

        {/* Full-Width Dark Glass Table */}
        <div className="rounded-sm border border-white/10 bg-[#09090D]/85 backdrop-blur-md overflow-hidden">
          <div className="overflow-x-auto">
            <table className="w-full text-left border-collapse">
              <thead>
                <tr className="border-b border-white/10 bg-white/[0.03] text-[11px] font-semibold tracking-widest text-zinc-400 uppercase">
                  <th className="px-4 py-3">NODE NAME</th>
                  <th className="px-4 py-3">MODE / REGION</th>
                  <th className="px-4 py-3 w-48">PLAYERS</th>
                  <th className="px-4 py-3">PING</th>
                  <th className="px-4 py-3">TICK</th>
                  <th className="px-4 py-3 text-right">ACTION</th>
                </tr>
              </thead>
              <tbody className="divide-y divide-white/[0.06] text-sm">
                {filteredNodes.length === 0 ? (
                  <tr>
                    <td colSpan={6} className="px-4 py-10 text-center text-xs text-zinc-400">
                      No Zone Nodes match the active filters.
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
                        className={`transition hover:bg-white/[0.03] ${
                          isSelected ? 'bg-[#7303F7]/10' : ''
                        }`}
                      >
                        <td className="px-4 py-3.5">
                          <div className="flex items-center gap-2.5">
                            <span
                              className={`h-2 w-2 rounded-full shrink-0 ${
                                isSelected ? 'bg-[#C084FC]' : 'bg-sky-400'
                              }`}
                            />
                            <div>
                              <div className="font-semibold text-white text-sm">{node.name}</div>
                              <div className="text-[11px] font-mono text-zinc-400 tabular-nums">
                                {node.ip}:{node.port} // {node.zone}
                              </div>
                            </div>
                          </div>
                        </td>

                        <td className="px-4 py-3.5">
                          <div className="flex flex-wrap items-center gap-1.5">
                            <span className="px-2 py-0.5 rounded-sm bg-[#7303F7]/20 border border-[#7303F7]/40 text-[#C084FC] text-[10px] font-bold tracking-wider">
                              {node.mode}
                            </span>
                            <span className="px-2 py-0.5 rounded-sm bg-white/[0.05] border border-white/10 text-zinc-300 text-[10px] font-semibold">
                              {node.region}
                            </span>
                          </div>
                        </td>

                        <td className="px-4 py-3.5">
                          <div className="flex items-center justify-between text-xs font-mono tabular-nums mb-1">
                            <span className="text-white font-semibold">
                              {node.players}/{node.maxPlayers}
                            </span>
                            <span className="text-zinc-400">{pct}%</span>
                          </div>
                          <div className="h-1.5 w-full rounded-full bg-white/10 overflow-hidden">
                            <div
                              className={`h-full rounded-full transition-all ${getFillColor(pct)}`}
                              style={{ width: `${pct}%` }}
                            />
                          </div>
                        </td>

                        <td className="px-4 py-3.5">
                          <span
                            className={`inline-flex items-center px-2 py-0.5 rounded-sm border text-xs font-mono font-semibold tabular-nums ${getPingBadgeClass(
                              node.pingMs
                            )}`}
                          >
                            {node.pingMs}ms
                          </span>
                        </td>

                        <td className="px-4 py-3.5">
                          <span className="px-2 py-0.5 rounded-sm bg-white/[0.05] border border-white/10 text-xs font-mono text-zinc-300 tabular-nums">
                            {node.tickRate || 60}Hz
                          </span>
                        </td>

                        <td className="px-4 py-3.5 text-right">
                          <button
                            type="button"
                            onClick={() => handleDeploy(node)}
                            className={`inline-flex items-center gap-1.5 px-3.5 py-1.5 rounded-sm text-xs font-bold tracking-wider uppercase transition ${
                              isSelected
                                ? 'bg-[#C084FC] text-[#09090D]'
                                : 'bg-[#7303F7] hover:bg-[#8218ff] text-white shadow-[0_0_16px_rgba(115,3,247,0.35)]'
                            }`}
                          >
                            <PlayFilledAlt size={13} />
                            {isSelected ? 'SELECTED' : 'DEPLOY'}
                          </button>
                        </td>
                      </tr>
                    );
                  })
                )}
              </tbody>
            </table>
          </div>
        </div>
      </div>
    </div>
  );
}
