import React, { useState, useEffect, useMemo } from 'react';
import { Renew } from '@carbon/icons-react';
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
        callsign: account.callsign || 'Operator',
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
    <div className="px-5 sm:px-8 py-7">
      <div className="max-w-6xl mx-auto space-y-6">
        {/* Header */}
        <div className="flex flex-wrap items-end justify-between gap-4">
          <div className="space-y-2">
            <div className="flex items-center gap-3">
              <img
                src="./playstation/xmb/menu_log.png"
                alt=""
                draggable={false}
                referrerPolicy="no-referrer"
                className="h-7 w-7 object-contain opacity-95"
              />
              <h1 className="text-2xl font-semibold tracking-tight text-white">
                Zone Ranking
              </h1>
            </div>
            <div className="xmb-hairline w-64" />
            <p className="text-[13px] text-white/65">
              Season 01 competitive standings · {loadingClans ? '…' : clanCount} ranked clan servers active
            </p>
          </div>

          <button
            type="button"
            onClick={fetchClanNodes}
            disabled={loadingClans}
            className="btn-secondary btn-small"
          >
            <Renew size={14} className={loadingClans ? 'animate-spin' : ''} />
            Sync
          </button>
        </div>

        {/* Operator Rank Summary */}
        <section className="xmb-panel rounded-xl p-6 space-y-5">
          <div className="flex flex-wrap items-center justify-between gap-4">
            <div>
              <div className="text-[12px] text-white/55">
                {account ? `Operator ${account.callsign}` : 'Guest operator'}
                {account?.faction ? ` · ${account.faction}` : ''}
                {account?.clan_tag ? ` · [${account.clan_tag}]` : ''}
              </div>
              <div className="flex flex-wrap items-baseline gap-3 mt-1">
                <span className="text-2xl font-semibold text-white">{myTier}</span>
                <span className="text-xl font-semibold font-mono-tabular text-[#e5c876]">
                  {myMmr} MMR
                </span>
              </div>
            </div>

            {!account && (
              <button
                type="button"
                onClick={() => onOpenAuth?.('login')}
                className="btn-primary btn-small"
              >
                Sign in to record MMR
              </button>
            )}
          </div>

          {/* MMR Progress Bar */}
          <div className="space-y-2">
            <div className="w-full h-2 bg-white/10 rounded-full overflow-hidden">
              <div
                className="h-full bg-[#d9b85c] rounded-full transition-all duration-500"
                style={{ width: `${pct}%` }}
              />
            </div>
            <div className="flex flex-wrap justify-between items-center text-[12px] text-white/55 font-mono-tabular">
              <span>Current: {myMmr} MMR</span>
              <div className="hidden sm:flex items-center gap-4 text-[11.5px]">
                {TIERS.map((t) => (
                  <span
                    key={t.name}
                    className={
                      t.name.toLowerCase() === myTier.toLowerCase()
                        ? 'text-[#e5c876] font-semibold'
                        : 'text-white/40'
                    }
                  >
                    {t.name} ({t.min}+)
                  </span>
                ))}
              </div>
              <span>Next tier: {nextFloor} MMR</span>
            </div>
          </div>
        </section>

        {/* Leaderboard Table */}
        <section className="xmb-panel rounded-xl overflow-hidden">
          <div className="px-6 py-4 border-b border-white/[0.08] flex items-center justify-between">
            <h2 className="text-[15px] font-semibold text-white">Top Operators</h2>
            <span className="text-[12.5px] text-white/55 font-mono-tabular">
              Top {leaderboard.length}
            </span>
          </div>

          <div className="overflow-x-auto">
            <table className="w-full text-left border-collapse">
              <thead>
                <tr className="border-b border-white/[0.08] text-[12px] font-medium text-white/50">
                  <th className="py-3 px-6 font-medium">Rank</th>
                  <th className="py-3 px-4 font-medium">Operator</th>
                  <th className="py-3 px-4 font-medium">Clan</th>
                  <th className="py-3 px-4 font-medium">Tier</th>
                  <th className="py-3 px-4 text-right font-medium">MMR</th>
                  <th className="py-3 px-4 text-right font-medium">Wins</th>
                  <th className="py-3 px-6 text-right font-medium">K/D</th>
                </tr>
              </thead>
              <tbody className="divide-y divide-white/[0.06] text-sm">
                {leaderboard.map((op, idx) => (
                  <tr
                    key={`${op.callsign}-${idx}`}
                    className={
                      op.isMe
                        ? 'bg-[#d9b85c]/[0.11]'
                        : 'hover:bg-white/[0.03] transition-colors'
                    }
                  >
                    <td className="py-3.5 px-6 font-mono-tabular font-semibold text-white/80">
                      #{idx + 1}
                    </td>
                    <td className="py-3.5 px-4">
                      <span className="font-medium text-white">{op.callsign}</span>
                      {op.isMe && (
                        <span className="ml-2 text-[11.5px] text-[#e5c876] font-medium">
                          · You
                        </span>
                      )}
                    </td>
                    <td className="py-3.5 px-4 font-mono-tabular text-[12.5px] text-white/65">
                      [{op.tag}]
                    </td>
                    <td className="py-3.5 px-4 text-[13px] text-white/75">{op.tier}</td>
                    <td className="py-3.5 px-4 text-right font-mono-tabular font-semibold text-white">
                      {op.mmr}
                    </td>
                    <td className="py-3.5 px-4 text-right font-mono-tabular text-white/70">
                      {op.wins}
                    </td>
                    <td className="py-3.5 px-6 text-right font-mono-tabular text-white/70">
                      {op.kd}
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </section>
      </div>
    </div>
  );
}
