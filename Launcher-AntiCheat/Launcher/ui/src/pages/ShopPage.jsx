import React, { useMemo, useState } from 'react';
import {
  CheckmarkFilled,
  Currency,
  Filter,
  Locked,
  ShoppingCart,
  StarFilled,
  Tag,
  Unlocked,
} from '@carbon/icons-react';
import {
  getCredits,
  getEquippedBlueprint,
  getOwnedWeapons,
  setCredits,
  setEquippedBlueprint,
  setOwnedWeapons,
} from '../api/client';

const BLUEPRINTS = [
  {
    id: 'ak74m-frost',
    name: 'AK-74M "Pripyat Frost"',
    category: 'ASSAULT RIFLE',
    rarity: 'TACTICAL',
    price: 0,
    dmg: 72,
    acc: 78,
    rof: 80,
    description: 'Winterized 5.45x39mm carbine tuned for Pripyat urban corridors.',
  },
  {
    id: 'vss-whisper',
    name: 'VSS "Monolith Whisper"',
    category: 'MARKSMAN / SUPPRESSED',
    rarity: 'EPIC',
    price: 850,
    dmg: 84,
    acc: 92,
    rof: 68,
    description: 'Integrally suppressed 9x39mm platform with subsonic armor-piercing rounds.',
  },
  {
    id: 'svdm-rail',
    name: 'SVD-M "Duga Rail"',
    category: 'SNIPER RIFLE',
    rarity: 'EPIC',
    price: 1200,
    dmg: 96,
    acc: 95,
    rof: 38,
    description: 'Long-range 7.62x54mmR designated marksman rifle with reinforced barrel.',
  },
  {
    id: 'pkm-heavy',
    name: 'PKM "Exoskeleton Heavy"',
    category: 'LIGHT MACHINE GUN',
    rarity: 'EPIC',
    price: 1500,
    dmg: 92,
    acc: 64,
    rof: 74,
    description: 'Belt-fed suppression weapon engineered for heavy exo-suit operators.',
  },
  {
    id: 'gauss-proto',
    name: 'Gauss "Zone Prototype"',
    category: 'EXPERIMENTAL RAIL',
    rarity: 'LEGENDARY',
    price: 2200,
    dmg: 99,
    acc: 99,
    rof: 25,
    description: 'Electromagnetic accelerator powered by Flash artifact capacitors.',
  },
  {
    id: 'asval-redforest',
    name: 'AS Val "Red Forest"',
    category: 'SPECIAL CARBINE',
    rarity: 'LEGENDARY',
    price: 1950,
    dmg: 86,
    acc: 87,
    rof: 88,
    description: 'High-ROF suppressed assault carbine calibrated for anomaly-dense ambushes.',
  },
];

const RARITY_FILTERS = ['ALL', 'TACTICAL', 'EPIC', 'LEGENDARY'];

function getRarityStyles(rarity) {
  if (rarity === 'LEGENDARY') {
    return {
      badge: 'border-amber-400/50 bg-amber-400/15 text-amber-300',
      border: 'hover:border-amber-400/50',
    };
  }
  if (rarity === 'EPIC') {
    return {
      badge: 'border-[#C084FC]/50 bg-[#7303F7]/20 text-[#C084FC]',
      border: 'hover:border-[#C084FC]/50',
    };
  }
  return {
    badge: 'border-emerald-400/45 bg-emerald-500/15 text-emerald-300',
    border: 'hover:border-emerald-400/45',
  };
}

export default function ShopPage({ showToast }) {
  const [credits, setCreditsState] = useState(() => {
    const val = Number(getCredits());
    return Number.isFinite(val) ? val : 2500;
  });

  const [owned, setOwnedState] = useState(() => {
    const list = getOwnedWeapons();
    return Array.isArray(list) && list.length > 0 ? list : ['ak74m-frost'];
  });

  const [equipped, setEquippedState] = useState(
    () => getEquippedBlueprint() || 'ak74m-frost'
  );

  const [rarityFilter, setRarityFilter] = useState('ALL');

  const filteredBlueprints = useMemo(() => {
    if (rarityFilter === 'ALL') return BLUEPRINTS;
    return BLUEPRINTS.filter((b) => b.rarity === rarityFilter);
  }, [rarityFilter]);

  const handleUnlock = (blueprint) => {
    if (owned.includes(blueprint.id)) return;
    if (credits < blueprint.price) {
      showToast?.('INSUFFICIENT ZONE CREDITS (ZC)', 'warning');
      return;
    }

    const nextCredits = credits - blueprint.price;
    const nextOwned = [...owned, blueprint.id];

    setCredits(nextCredits);
    setOwnedWeapons(nextOwned);
    setCreditsState(nextCredits);
    setOwnedState(nextOwned);

    showToast?.(`UNLOCKED ${blueprint.name} (-${blueprint.price} ZC)`, 'success');
  };

  const handleEquip = (blueprint) => {
    if (!owned.includes(blueprint.id)) return;
    setEquippedBlueprint(blueprint.id);
    setEquippedState(blueprint.id);
    showToast?.(`EQUIPPED ${blueprint.name}`, 'success');
  };

  const renderStatBar = (label, value) => (
    <div key={label} className="flex items-center gap-2.5 text-xs">
      <span className="w-8 font-semibold tracking-wider text-zinc-400">{label}</span>
      <div className="h-1.5 flex-1 rounded-full bg-white/10 overflow-hidden">
        <div
          className="h-full rounded-full transition-all duration-300"
          style={{
            width: `${value}%`,
            background: 'linear-gradient(90deg, #7303F7 0%, #C084FC 100%)',
          }}
        />
      </div>
      <span className="w-6 text-right font-mono font-bold text-white tabular-nums">{value}</span>
    </div>
  );

  return (
    <div className="h-full overflow-y-auto custom-scrollbar px-8 py-6">
      <div className="max-w-7xl mx-auto space-y-6">
        {/* Header + Zone Credits */}
        <div className="flex flex-wrap items-center justify-between gap-4">
          <div>
            <div className="flex items-center gap-2 text-[11px] font-semibold tracking-widest text-[#C084FC] uppercase mb-1">
              <ShoppingCart size={14} />
              BLACK MARKET // SIDOROVICH EXCHANGE
            </div>
            <h1 className="text-2xl font-bold tracking-wider text-white uppercase">
              WEAPON BLUEPRINTS
            </h1>
          </div>

          <div className="flex items-center gap-3 rounded-sm border border-[#7303F7]/50 bg-[#7303F7]/15 px-4 py-2.5 shadow-[0_0_20px_rgba(115,3,247,0.2)]">
            <Currency size={18} className="text-[#C084FC]" />
            <div>
              <div className="text-[10px] uppercase tracking-widest text-zinc-300">
                ZONE CREDITS
              </div>
              <div className="text-base font-bold font-mono text-white tabular-nums">
                {credits.toLocaleString()} <span className="text-[#C084FC]">ZC</span>
              </div>
            </div>
          </div>
        </div>

        {/* Rarity Filter Bar */}
        <div className="flex flex-wrap items-center justify-between gap-3 rounded-sm border border-white/10 bg-[#09090D]/80 backdrop-blur-md px-4 py-3">
          <div className="flex items-center gap-2 text-xs font-semibold tracking-widest text-zinc-400 uppercase">
            <Filter size={15} className="text-[#C084FC]" />
            RARITY FILTER
          </div>

          <div className="flex flex-wrap items-center gap-2">
            {RARITY_FILTERS.map((r) => {
              const active = rarityFilter === r;
              return (
                <button
                  key={r}
                  type="button"
                  onClick={() => setRarityFilter(r)}
                  className={`px-3.5 py-1.5 rounded-sm border text-xs font-bold tracking-wider uppercase transition ${
                    active
                      ? 'border-[#7303F7] bg-[#7303F7] text-white shadow-[0_0_14px_rgba(115,3,247,0.4)]'
                      : 'border-white/15 bg-white/[0.03] text-zinc-300 hover:border-white/30 hover:text-white'
                  }`}
                >
                  {r}
                </button>
              );
            })}
          </div>
        </div>

        {/* 3-Column Blueprint Grid */}
        <div className="grid grid-cols-1 md:grid-cols-2 xl:grid-cols-3 gap-5">
          {filteredBlueprints.map((w) => {
            const isOwned = owned.includes(w.id);
            const isEquipped = equipped === w.id;
            const canAfford = credits >= w.price;
            const rarityStyle = getRarityStyles(w.rarity);

            return (
              <article
                key={w.id}
                className={`flex flex-col justify-between rounded-sm border bg-[#09090D]/85 backdrop-blur-md p-5 transition ${
                  isEquipped
                    ? 'border-[#7303F7] shadow-[0_0_24px_rgba(115,3,247,0.22)]'
                    : `border-white/10 ${rarityStyle.border}`
                }`}
              >
                <div>
                  <div className="flex items-start justify-between gap-2 mb-2">
                    <div>
                      <h2 className="text-base font-bold text-white leading-snug">{w.name}</h2>
                      <div className="text-[11px] font-semibold tracking-wider text-zinc-400 uppercase mt-0.5">
                        {w.category}
                      </div>
                    </div>
                    <span
                      className={`shrink-0 inline-flex items-center gap-1 px-2 py-0.5 rounded-sm border text-[10px] font-bold tracking-wider uppercase ${rarityStyle.badge}`}
                    >
                      {w.rarity === 'LEGENDARY' && <StarFilled size={10} />}
                      {w.rarity}
                    </span>
                  </div>

                  <p className="text-xs text-zinc-400 leading-relaxed mb-4">{w.description}</p>

                  <div className="space-y-2 mb-5">
                    {renderStatBar('DMG', w.dmg)}
                    {renderStatBar('ACC', w.acc)}
                    {renderStatBar('ROF', w.rof)}
                  </div>
                </div>

                <div className="flex items-center justify-between gap-3 pt-3.5 border-t border-white/10">
                  <div className="inline-flex items-center gap-1.5 text-xs font-mono font-bold tabular-nums">
                    {isOwned ? (
                      <span className="inline-flex items-center gap-1 text-emerald-400">
                        <Unlocked size={14} /> UNLOCKED
                      </span>
                    ) : (
                      <span className="inline-flex items-center gap-1 text-[#C084FC]">
                        <Tag size={14} /> {w.price.toLocaleString()} ZC
                      </span>
                    )}
                  </div>

                  {isEquipped ? (
                    <button
                      type="button"
                      disabled
                      className="inline-flex items-center gap-1.5 px-4 py-2 rounded-sm border border-[#7303F7] bg-[#7303F7]/20 text-xs font-bold tracking-wider text-[#C084FC] uppercase cursor-default"
                    >
                      <CheckmarkFilled size={14} />
                      EQUIPPED
                    </button>
                  ) : isOwned ? (
                    <button
                      type="button"
                      onClick={() => handleEquip(w)}
                      className="inline-flex items-center gap-1.5 px-4 py-2 rounded-sm border border-white/20 bg-white/[0.05] hover:border-[#C084FC] hover:bg-[#7303F7]/20 text-xs font-bold tracking-wider text-white uppercase transition"
                    >
                      EQUIP
                    </button>
                  ) : (
                    <button
                      type="button"
                      disabled={!canAfford}
                      onClick={() => handleUnlock(w)}
                      className="inline-flex items-center gap-1.5 px-4 py-2 rounded-sm bg-[#7303F7] hover:bg-[#8218ff] disabled:bg-white/10 disabled:text-zinc-500 disabled:cursor-not-allowed text-xs font-bold tracking-wider text-white uppercase transition"
                    >
                      <Locked size={13} />
                      UNLOCK
                    </button>
                  )}
                </div>
              </article>
            );
          })}
        </div>
      </div>
    </div>
  );
}
