import React, { useState, useEffect, useMemo } from 'react';
import { Trophy, TrophyFilled, Badge, BareMetalServer, Renew } from '@carbon/icons-react';
import { apiFetch } from '../api/client';

const TIERS = [
  { name: 'Rookie', min: 0, next: 1150 },
  { name: 'Stalker', min: 1150, next: 1400 },
  { name: 'Veteran', min: 1400, next: 1800 },
  { name: 'Master', min: 1800, next: 2200 },
  { name: 'Legend', min: 2200, next: 2500 },
];

const SEED_OPERATORS = [
  { callsign: 'Strelok_Prime', tag: 'MONO', tier: 'Legend', mmr: 2480, wins: 47, kd: '3.42' },
  { callsign: 'Degtyarev_UA', tag: 'DUTY', tier: 'Master', mmr: 2140, wins: 39, kd: '2.85' },
  { callsign: 'Scar_Anomaly', tag: 'CSKY', tier: 'Master', mmr: 1960, wins: 31, kd: '2.41' },
  { callsign: 'Ghost_Pripyat', tag: 'LONE', tier: 'Veteran', mmr: 1680, wins: 24, kd: '1.94' },
  { callsign: 'Fang_Vintorez', tag: 'FREE', tier: 'Veteran', mmr: 1490, wins: 19, kd: '1.72' },
  { callsign: 'Nimble_Cordon', tag: 'LONE', tier: 'Stalker', mmr: 1340, wins: 14, kd: '1.48' },
  { callsign: 'Zulu_Yanov', tag: 'DUTY', tier: 'Stalker', mmr: 1210, wins: 11, kd: '1.31' },
  { callsign: 'Sokolov_Air', tag: 'CSKY', tier: 'Rookie', mmr: 1080, wins: 7, kd: '1.12' },
  { callsign: 'Vano_RedForest', tag: 'FREE', tier: 'Rookie', mmr: 940, wins: 4, kd: '0.96' },
];

function resolveTier(mmr) {
  if (mmr >= 2200) return TIERS[4];
  if (mmr >= 1800) return TIERS[3];
  if (mmr >= 1400) return TIERS[2];
  if (mmr >= 1150) return TIERS[1];
  return TIERS[0];
}

export default function RankingPage({ account, onOpenAuth }) {
  const [clanCount, setClanCount] = useState(0);
  const [loadingClans, setLoadingClans] = useState(true);

  const myMmr = account?.mmr ?? 1000;
  const resolved = resolveTier(myMmr);
  const myTier = account?.rank_tier || resolved.name;
  const nextFloor = resolved.next;
  const prevFloor = resolved.min;
  const span = Math.max(1, nextFloor - prevFloor);
  const pct = Math.min(100, Math.max(4, Math.round(((myMmr - prevFloor) / span) * 100)));

  const fetchClanNodes = async () => {
    setLoadingClans(true);
    try {
      const data = await apiFetch('/api/clans/list');
      const list = Array.isArray(data) ? data : data?.clans || [];
      setClanCount(list.length);
    } catch {
      setClanCount(0);
    } finally {
      setLoadingClans(false);
    }
  };

  useEffect(() => {
    fetchClanNodes();
  }, []);

  const leaderboard = useMemo(() => {
    const rows = SEED_OPERATORS.map((op) => ({ ...op, isMe: false }));
    if (account) {
      rows.push({
        callsign: account.callsign || 'OPERATOR',
        tag: account.clan_tag || 'LONE',
        tier: myTier,
        mmr: myMmr,
        wins: account.wins ?? 0,
        kd: account.kd ?? '1.00',
        isMe: true,
      });
    }
    rows.sort((a, b) => b.mmr - a.mmr);
    return rows.slice(0, 10);
  }, [account, myMmr, myTier]);

  return (
    <div className="h-full overflow-y-auto custom-scrollbar px-8 py-6 bg-[#09090D] text-white">
      <div className="max-w-7xl mx-auto space-y-6">
        {/* Header */}
        <div className="flex flex-wrap items-center justify-between gap-4 border-b border-white/[0.08] pb-4">
          <div className="flex items-center gap-3">
            <div className="w-10 h-10 rounded-sm bg-[#7303F7]/20 border border-[#7303F7]/50 flex items-center justify-center text-[#C084FC]">
              <Trophy size={22} />
            </div>
            <div>
              <div className="font-space-grotesk text-[11px] tracking-[0.2em] text-[#C084FC] uppercase">
                SEASON 01 // COMPETITIVE LADDER
              </div>
              <h1 className="font-space-grotesk text-2xl font-bold tracking-tight text-white">
                ZONE RANKING &amp; LEADERBOARD
              </h1>
            </div>
          </div>

          <div className="flex items-center gap-3">
            <div className="px-3 py-1.5 rounded-sm bg-white/[0.03] border border-white/[0.08] text-xs font-space-grotesk flex items-center gap-2 tabular-nums">
              <BareMetalServer size={14} className="text-[#C084FC]" />
              <span className="text-zinc-400">ACTIVE RANKED CLAN NODES:</span>
              <span className="font-bold text-white">{loadingClans ? '...' : clanCount}</span>
            </div>
            <button
              type="button"
              onClick={fetchClanNodes}
              className="btn-secondary text-xs py-1.5 px-3 flex items-center gap-1.5"
            >
              <Renew size={14} className={loadingClans ? 'animate-spin' : ''} />
              SYNC
            </button>
          </div>
        </div>

        {/* Hero Operator Rank Card */}
        <div className="relative overflow-hidden bg-gradient-to-br from-[#14111D] via-[#101016] to-[#09090D] border border-[#7303F7]/40 rounded-sm p-6 space-y-5">
          <div className="flex flex-wrap items-center justify-between gap-4">
            <div className="flex items-center gap-4">
              <div className="w-14 h-14 rounded-sm bg-[#7303F7]/25 border border-[#C084FC]/40 flex items-center justify-center text-[#C084FC]">
                <TrophyFilled size={28} />
              </div>
              <div>
                <div className="font-space-grotesk text-[11px] tracking-[0.18em] text-zinc-400 uppercase">
                  SEASON 01 // OPERATOR RANK
                </div>
                <div className="flex flex-wrap items-baseline gap-3 mt-0.5">
                  <span className="font-space-grotesk text-2xl font-bold tracking-wide text-white uppercase">
                    {myTier}
                  </span>
                  <span className="font-space-grotesk text-xl font-bold text-[#C084FC] tabular-nums">
                    {myMmr} MMR
                  </span>
                </div>
                <div className="text-xs text-zinc-400 mt-1">
                  {account ? (
                    <>
                      Operator <span className="text-white font-semibold">{account.callsign}</span>
                    </>
                  ) : (
                    <span>
                      Guest Telemetry —{' '}
                      <button
                        type="button"
                        onClick={() => onOpenAuth?.('login')}
                        className="text-[#C084FC] hover:underline font-semibold"
                      >
                        Sign in to record ranked MMR
                      </button>
                    </span>
                  )}
                </div>
              </div>
            </div>

            <div className="flex flex-wrap items-center gap-2">
              <span className="badge badge-purple text-xs flex items-center gap-1.5 px-3 py-1">
                <Badge size={13} />
                {account?.faction || 'UNRANKED GUEST'}
              </span>
              {account?.clan_tag && (
                <span className="px-3 py-1 rounded-sm bg-[#7303F7]/20 border border-[#7303F7]/50 text-xs font-space-grotesk font-bold text-[#C084FC]">
                  CLAN [{account.clan_tag}]
                </span>
              )}
            </div>
          </div>

          {/* Full-width MMR Progress Bar */}
          <div className="space-y-2">
            <div className="w-full h-2.5 bg-white/[0.06] rounded-full overflow-hidden border border-white/[0.06]">
              <div
                className="h-full bg-gradient-to-r from-[#7303F7] to-[#C084FC] transition-all duration-500"
                style={{ width: `${pct}%` }}
              />
            </div>
            <div className="flex flex-wrap justify-between items-center text-xs font-space-grotesk text-zinc-400 tabular-nums">
              <span>Current: {myMmr} MMR</span>
              <div className="hidden sm:flex items-center gap-3 text-[11px]">
                {TIERS.map((t) => (
                  <span
                    key={t.name}
                    className={
                      t.name.toLowerCase() === myTier.toLowerCase()
                        ? 'text-[#C084FC] font-bold'
                        : 'text-zinc-500'
                    }
                  >
                    {t.name} ({t.min}+)
                  </span>
                ))}
              </div>
              <span>Next Tier: {nextFloor} MMR</span>
            </div>
          </div>
        </div>

        {/* Top Operators Leaderboard Table */}
        <div className="bg-[#101016] border border-white/[0.08] rounded-sm overflow-hidden">
          <div className="px-5 py-3.5 border-b border-white/[0.08] flex items-center justify-between">
            <h2 className="font-space-grotesk text-sm font-bold tracking-wider uppercase text-white">
              TOP OPERATORS // SEASON 01 STANDINGS
            </h2>
            <span className="font-space-grotesk text-xs text-zinc-400 tabular-nums">
              TOP {leaderboard.length} OPERATORS
            </span>
          </div>

          <div className="overflow-x-auto">
            <table className="w-full text-left border-collapse">
              <thead>
                <tr className="border-b border-white/[0.08] bg-white/[0.02] font-space-grotesk text-[11px] tracking-wider text-zinc-400 uppercase">
                  <th className="py-3 px-4">Rank</th>
                  <th className="py-3 px-4">Operator</th>
                  <th className="py-3 px-4">Clan</th>
                  <th className="py-3 px-4">Tier</th>
                  <th className="py-3 px-4 text-right">MMR</th>
                  <th className="py-3 px-4 text-right">Wins</th>
                  <th className="py-3 px-4 text-right">K/D</th>
                </tr>
              </thead>
              <tbody className="divide-y divide-white/[0.05] text-sm">
                {leaderboard.map((op, idx) => (
                  <tr
                    key={`${op.callsign}-${idx}`}
                    className={
                      op.isMe
                        ? 'bg-[#7303F7]/15 border-l-2 border-l-[#C084FC]'
                        : 'hover:bg-white/[0.02] transition-colors'
                    }
                  >
                    <td className="py-3 px-4 font-space-grotesk font-bold tabular-nums text-white">
                      #{idx + 1}
                    </td>
                    <td className="py-3 px-4">
                      <div className="flex items-center gap-2">
                        <span className="font-semibold text-white">{op.callsign}</span>
                        {op.isMe && (
                          <span className="px-1.5 py-0.5 rounded-sm bg-[#7303F7] text-[10px] font-space-grotesk font-bold tracking-wider text-white">
                            YOU
                          </span>
                        )}
                      </div>
                    </td>
                    <td className="py-3 px-4">
                      <span className="font-space-grotesk text-xs text-[#C084FC] font-semibold">
                        [{op.tag}]
                      </span>
                    </td>
                    <td className="py-3 px-4">
                      <span className="badge badge-purple text-xs">{op.tier}</span>
                    </td>
                    <td className="py-3 px-4 text-right font-space-grotesk font-bold text-white tabular-nums">
                      {op.mmr}
                    </td>
                    <td className="py-3 px-4 text-right font-space-grotesk text-zinc-300 tabular-nums">
                      {op.wins}
                    </td>
                    <td className="py-3 px-4 text-right font-space-grotesk text-zinc-300 tabular-nums">
                      {op.kd}
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </div>
      </div>
    </div>
  );
}
