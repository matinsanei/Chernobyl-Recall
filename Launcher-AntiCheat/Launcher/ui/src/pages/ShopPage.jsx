import React, { useMemo, useState } from 'react';
import { CheckmarkFilled, Locked } from '@carbon/icons-react';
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
    category: 'Assault Rifle',
    rarity: 'Tactical',
    price: 0,
    dmg: 72,
    acc: 78,
    rof: 80,
    description: 'Winterized 5.45x39mm carbine tuned for Pripyat urban corridors.',
  },
  {
    id: 'vss-whisper',
    name: 'VSS "Monolith Whisper"',
    category: 'Marksman · Suppressed',
    rarity: 'Epic',
    price: 850,
    dmg: 84,
    acc: 92,
    rof: 68,
    description: 'Integrally suppressed 9x39mm platform with subsonic armor-piercing rounds.',
  },
  {
    id: 'svdm-rail',
    name: 'SVD-M "Duga Rail"',
    category: 'Sniper Rifle',
    rarity: 'Epic',
    price: 1200,
    dmg: 96,
    acc: 95,
    rof: 38,
    description: 'Long-range 7.62x54mmR designated marksman rifle with reinforced barrel.',
  },
  {
    id: 'pkm-heavy',
    name: 'PKM "Exoskeleton Heavy"',
    category: 'Light Machine Gun',
    rarity: 'Epic',
    price: 1500,
    dmg: 92,
    acc: 64,
    rof: 74,
    description: 'Belt-fed suppression weapon engineered for heavy exo-suit operators.',
  },
  {
    id: 'gauss-proto',
    name: 'Gauss "Zone Prototype"',
    category: 'Experimental Rail',
    rarity: 'Legendary',
    price: 2200,
    dmg: 99,
    acc: 99,
    rof: 25,
    description: 'Electromagnetic accelerator powered by Flash artifact capacitors.',
  },
  {
    id: 'asval-redforest',
    name: 'AS Val "Red Forest"',
    category: 'Special Carbine',
    rarity: 'Legendary',
    price: 1950,
    dmg: 86,
    acc: 87,
    rof: 88,
    description: 'High-ROF suppressed assault carbine calibrated for anomaly-dense ambushes.',
  },
];

const RARITY_FILTERS = ['All', 'Tactical', 'Epic', 'Legendary'];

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

  const [rarityFilter, setRarityFilter] = useState('All');

  const filteredBlueprints = useMemo(() => {
    if (rarityFilter === 'All') return BLUEPRINTS;
    return BLUEPRINTS.filter((b) => b.rarity === rarityFilter);
  }, [rarityFilter]);

  const handleUnlock = (blueprint) => {
    if (owned.includes(blueprint.id)) return;
    if (credits < blueprint.price) {
      showToast?.('Insufficient Zone Credits (ZC)', 'warning');
      return;
    }

    const nextCredits = credits - blueprint.price;
    const nextOwned = [...owned, blueprint.id];

    setCredits(nextCredits);
    setOwnedWeapons(nextOwned);
    setCreditsState(nextCredits);
    setOwnedState(nextOwned);

    showToast?.(`Unlocked ${blueprint.name} (-${blueprint.price} ZC)`, 'success');
  };

  const handleEquip = (blueprint) => {
    if (!owned.includes(blueprint.id)) return;
    setEquippedBlueprint(blueprint.id);
    setEquippedState(blueprint.id);
    showToast?.(`Equipped ${blueprint.name}`, 'success');
  };

  const renderStatBar = (label, value) => (
    <div key={label} className="flex items-center gap-3 text-[12px]">
      <span className="w-14 text-white/55">{label}</span>
      <div className="h-1 flex-1 rounded-full bg-white/[0.12] overflow-hidden">
        <div
          className="h-full rounded-full bg-[#d9b85c] transition-all duration-300"
          style={{ width: `${value}%` }}
        />
      </div>
      <span className="w-6 text-right font-mono-tabular text-white/90">{value}</span>
    </div>
  );

  return (
    <div className="px-5 sm:px-8 py-7">
      <div className="max-w-6xl mx-auto space-y-6">
        {/* Header + Credits */}
        <div className="flex flex-wrap items-end justify-between gap-4">
          <div className="space-y-2">
            <div className="flex items-center gap-3">
              <img
                src="./playstation/xmb/add-favorite.png"
                alt=""
                draggable={false}
                referrerPolicy="no-referrer"
                className="h-7 w-7 object-contain opacity-95"
              />
              <h1 className="text-2xl font-semibold tracking-tight text-white">
                Weapon Blueprints
              </h1>
            </div>
            <div className="xmb-hairline w-64" />
            <p className="text-[13px] text-white/65">
              Sidorovich exchange · unlock and equip field-tested weapon configurations
            </p>
          </div>

          <div className="text-right">
            <div className="text-[11.5px] text-white/50">Zone Credits</div>
            <div className="text-xl font-semibold font-mono-tabular text-white">
              {credits.toLocaleString()}{' '}
              <span className="text-sm font-medium text-[#d9b85c]">ZC</span>
            </div>
          </div>
        </div>

        {/* Rarity Segmented Filter */}
        <div className="flex flex-wrap items-center gap-2">
          {RARITY_FILTERS.map((r) => {
            const active = rarityFilter === r;
            return (
              <button
                key={r}
                type="button"
                onClick={() => setRarityFilter(r)}
                className={`px-3.5 py-1.5 rounded-lg text-[13px] font-medium border transition-colors whitespace-nowrap shrink-0 ${
                  active
                    ? 'bg-white text-[#111410] border-white'
                    : 'bg-[#10130f]/55 text-white/75 border-white/[0.14] hover:bg-white/10 hover:text-white backdrop-blur-md'
                }`}
              >
                {r}
              </button>
            );
          })}
        </div>

        {/* 3-Column Frosted Glass Grid */}
        <div className="grid grid-cols-1 md:grid-cols-2 xl:grid-cols-3 gap-5">
          {filteredBlueprints.map((w) => {
            const isOwned = owned.includes(w.id);
            const isEquipped = equipped === w.id;
            const canAfford = credits >= w.price;

            return (
              <article
                key={w.id}
                className={`xmb-panel rounded-xl p-5 flex flex-col justify-between transition-colors ${
                  isEquipped ? 'border-[#d9b85c]/65' : 'hover:border-white/25'
                }`}
              >
                <div>
                  <div className="text-[12px] text-white/55">
                    <span>{w.category}</span>
                    <span aria-hidden="true" className="mx-1.5 text-white/30">
                      ·
                    </span>
                    <span className={w.rarity === 'Legendary' ? 'text-[#e5c876]' : 'text-white/75'}>
                      {w.rarity}
                    </span>
                  </div>
                  <h2 className="text-[16px] font-semibold text-white mt-1 leading-snug">
                    {w.name}
                  </h2>

                  <p className="text-[13px] text-white/65 leading-relaxed mt-2 mb-5">
                    {w.description}
                  </p>

                  <div className="space-y-2 mb-5">
                    {renderStatBar('Damage', w.dmg)}
                    {renderStatBar('Accuracy', w.acc)}
                    {renderStatBar('Fire rate', w.rof)}
                  </div>
                </div>

                <div className="flex items-center justify-between gap-3 pt-4 border-t border-white/[0.08]">
                  <div className="text-[13px] font-mono-tabular">
                    {isOwned ? (
                      <span className="text-emerald-300">Owned</span>
                    ) : (
                      <span className="text-white/90 font-medium">
                        {w.price.toLocaleString()} ZC
                      </span>
                    )}
                  </div>

                  {isEquipped ? (
                    <span className="inline-flex items-center gap-1.5 text-[12.5px] font-medium text-[#e5c876]">
                      <CheckmarkFilled size={14} />
                      Equipped
                    </span>
                  ) : isOwned ? (
                    <button
                      type="button"
                      onClick={() => handleEquip(w)}
                      className="btn-secondary btn-small"
                    >
                      Equip
                    </button>
                  ) : (
                    <button
                      type="button"
                      disabled={!canAfford}
                      onClick={() => handleUnlock(w)}
                      className="btn-primary btn-small"
                    >
                      <Locked size={12} />
                      Unlock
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
