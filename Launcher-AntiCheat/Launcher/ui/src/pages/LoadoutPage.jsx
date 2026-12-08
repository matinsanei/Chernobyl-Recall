import React, { useEffect, useMemo, useRef, useState } from 'react';
import {
  CheckmarkFilled,
  Layers,
  Radar,
  Reset,
  Save,
  Security,
  Target,
  Tools,
  WarningAlt,
} from '@carbon/icons-react';
import { apiFetch } from '../api/client';

const PRESETS = {
  assault: {
    id: 'assault',
    label: 'ASSAULT (AK-74M)',
    primary_weapon: 'AK-74M Tactical',
    secondary_weapon: 'Makarov PM',
    armor_suit: 'Sunrise Suit',
    anomaly_detector: 'Bear Detector',
    optic: 'Kobra Red Dot',
    muzzle: 'PBS-4 Suppressor',
    magazine: '60-Rd Dual Drum',
  },
  recon: {
    id: 'recon',
    label: 'RECON (VSS)',
    primary_weapon: 'VSS Vintorez',
    secondary_weapon: 'PB Silenced',
    armor_suit: 'SEVA Suit',
    anomaly_detector: 'Veles Detector',
    optic: 'PSO-1 4x Scope',
    muzzle: 'Tactical Suppressor',
    magazine: '30-Rd Standard',
  },
  heavy: {
    id: 'heavy',
    label: 'HEAVY (SVD-M)',
    primary_weapon: 'SVD-M',
    secondary_weapon: 'UDP Compact',
    armor_suit: 'Exoskeleton',
    anomaly_detector: 'Echo Detector',
    optic: 'PSO-1 4x Scope',
    muzzle: 'Compensator',
    magazine: '45-Rd Extended AP',
  },
};

const PRIMARY_OPTIONS = [
  'AK-74M Tactical',
  'VSS Vintorez',
  'SVD-M',
  'PKM Exoskeleton Heavy',
  'AS Val Red Forest',
];
const SECONDARY_OPTIONS = ['Makarov PM', 'UDP Compact', 'PB Silenced'];
const ARMOR_OPTIONS = ['Sunrise Suit', 'SEVA Suit', 'Exoskeleton'];
const DETECTOR_OPTIONS = ['Echo Detector', 'Bear Detector', 'Veles Detector'];
const OPTIC_OPTIONS = ['Holographic Sight', 'PSO-1 4x Scope', 'Kobra Red Dot'];
const MUZZLE_OPTIONS = ['Tactical Suppressor', 'PBS-4 Suppressor', 'Compensator'];
const MAGAZINE_OPTIONS = ['30-Rd Standard', '60-Rd Dual Drum', '45-Rd Extended AP'];

const WEAPON_BASE_STATS = {
  'AK-74M Tactical': { dmg: 72, acc: 78, mob: 76, stealth: 60 },
  'VSS Vintorez': { dmg: 84, acc: 90, mob: 72, stealth: 94 },
  'SVD-M': { dmg: 96, acc: 95, mob: 48, stealth: 52 },
  'PKM Exoskeleton Heavy': { dmg: 92, acc: 64, mob: 34, stealth: 22 },
  'AS Val Red Forest': { dmg: 86, acc: 85, mob: 80, stealth: 92 },
};

const ARMOR_MODS = {
  'Sunrise Suit': { mob: 8, stealth: 6 },
  'SEVA Suit': { mob: 2, stealth: 4 },
  Exoskeleton: { mob: -14, stealth: -16 },
};

const MUZZLE_MODS = {
  'Tactical Suppressor': { acc: 4, stealth: 14 },
  'PBS-4 Suppressor': { acc: 3, stealth: 12 },
  Compensator: { dmg: 4, acc: 7, stealth: -12 },
};

const OPTIC_MODS = {
  'Holographic Sight': { acc: 3, mob: 2 },
  'PSO-1 4x Scope': { acc: 8, mob: -4 },
  'Kobra Red Dot': { acc: 2, mob: 4 },
};

const clampStat = (v) => Math.max(10, Math.min(99, v));

function parseAttachments(raw) {
  try {
    const obj = typeof raw === 'string' ? JSON.parse(raw) : raw || {};
    return {
      optic: obj.optic || 'Holographic Sight',
      muzzle: obj.muzzle || 'PBS-4 Suppressor',
      magazine: obj.magazine || '30-Rd Standard',
    };
  } catch {
    return {
      optic: 'Holographic Sight',
      muzzle: 'PBS-4 Suppressor',
      magazine: '30-Rd Standard',
    };
  }
}

export default function LoadoutPage({ account, sessionToken, showToast }) {
  const isAuthed = Boolean(account && sessionToken);
  const accountId = account?.id || 'guest';

  const [loadout, setLoadout] = useState({
    primary_weapon: PRESETS.assault.primary_weapon,
    secondary_weapon: PRESETS.assault.secondary_weapon,
    armor_suit: PRESETS.assault.armor_suit,
    anomaly_detector: PRESETS.assault.anomaly_detector,
    optic: PRESETS.assault.optic,
    muzzle: PRESETS.assault.muzzle,
    magazine: PRESETS.assault.magazine,
  });

  const [saving, setSaving] = useState(false);
  const [statusNote, setStatusNote] = useState('');
  const dirtyRef = useRef(false);

  useEffect(() => {
    let active = true;
    dirtyRef.current = false;
    setLoadout({
      primary_weapon: PRESETS.assault.primary_weapon,
      secondary_weapon: PRESETS.assault.secondary_weapon,
      armor_suit: PRESETS.assault.armor_suit,
      anomaly_detector: PRESETS.assault.anomaly_detector,
      optic: PRESETS.assault.optic,
      muzzle: PRESETS.assault.muzzle,
      magazine: PRESETS.assault.magazine,
    });
    setStatusNote('');

    async function loadInitial() {
      if (isAuthed) {
        try {
          const data = await apiFetch(
            `/api/loadout/get?account_id=${encodeURIComponent(accountId)}`
          );
          if (active && !dirtyRef.current && data && data.primary_weapon) {
            const att = parseAttachments(data.attachments_json);
            setLoadout({
              primary_weapon: data.primary_weapon,
              secondary_weapon: data.secondary_weapon || 'Makarov PM',
              armor_suit: data.armor_suit || 'Sunrise Suit',
              anomaly_detector: data.anomaly_detector || 'Bear Detector',
              ...att,
            });
            setStatusNote('Synced with Control-Plane Armory.');
          }
        } catch {
          if (active && !dirtyRef.current) {
            setStatusNote('Using default armory preset.');
          }
        }
      } else {
        try {
          const savedGuest = localStorage.getItem('cr_guest_loadout');
          if (savedGuest && active && !dirtyRef.current) {
            const parsed = JSON.parse(savedGuest);
            const att = parseAttachments(parsed.attachments_json);
            setLoadout((prev) => ({
              ...prev,
              primary_weapon: parsed.primary_weapon || prev.primary_weapon,
              secondary_weapon: parsed.secondary_weapon || prev.secondary_weapon,
              armor_suit: parsed.armor_suit || prev.armor_suit,
              anomaly_detector: parsed.anomaly_detector || prev.anomaly_detector,
              ...att,
            }));
          }
        } catch {
          // Ignore malformed localStorage
        }
        if (active && !dirtyRef.current) {
          setStatusNote('');
        }
      }
    }

    loadInitial();
    return () => {
      active = false;
    };
  }, [accountId, isAuthed]);

  const activePresetId = useMemo(() => {
    for (const p of Object.values(PRESETS)) {
      if (
        loadout.primary_weapon === p.primary_weapon &&
        loadout.secondary_weapon === p.secondary_weapon &&
        loadout.armor_suit === p.armor_suit &&
        loadout.anomaly_detector === p.anomaly_detector &&
        loadout.optic === p.optic &&
        loadout.muzzle === p.muzzle &&
        loadout.magazine === p.magazine
      ) {
        return p.id;
      }
    }
    return null;
  }, [loadout]);

  const computedStats = useMemo(() => {
    const base = WEAPON_BASE_STATS[loadout.primary_weapon] || WEAPON_BASE_STATS['AK-74M Tactical'];
    const armor = ARMOR_MODS[loadout.armor_suit] || {};
    const muzzle = MUZZLE_MODS[loadout.muzzle] || {};
    const optic = OPTIC_MODS[loadout.optic] || {};

    return {
      DMG: clampStat(base.dmg + (muzzle.dmg || 0)),
      ACC: clampStat(base.acc + (muzzle.acc || 0) + (optic.acc || 0)),
      MOB: clampStat(base.mob + (armor.mob || 0) + (optic.mob || 0)),
      STEALTH: clampStat(base.stealth + (armor.stealth || 0) + (muzzle.stealth || 0)),
    };
  }, [loadout]);

  const applyPreset = (presetKey) => {
    const p = PRESETS[presetKey];
    if (!p) return;
    dirtyRef.current = true;
    setLoadout({
      primary_weapon: p.primary_weapon,
      secondary_weapon: p.secondary_weapon,
      armor_suit: p.armor_suit,
      anomaly_detector: p.anomaly_detector,
      optic: p.optic,
      muzzle: p.muzzle,
      magazine: p.magazine,
    });
    showToast?.(`PRESET APPLIED: ${p.label}`, 'info');
  };

  const updateField = (field, value) => {
    dirtyRef.current = true;
    setLoadout((prev) => ({ ...prev, [field]: value }));
  };

  const handleSaveLoadout = async () => {
    const payload = {
      account_id: accountId,
      primary_weapon: loadout.primary_weapon,
      secondary_weapon: loadout.secondary_weapon,
      armor_suit: loadout.armor_suit,
      anomaly_detector: loadout.anomaly_detector,
      attachments_json: JSON.stringify({
        optic: loadout.optic,
        muzzle: loadout.muzzle,
        magazine: loadout.magazine,
      }),
    };

    if (!isAuthed) {
      localStorage.setItem('cr_guest_loadout', JSON.stringify(payload));
      dirtyRef.current = false;
      setStatusNote('Loadout saved locally (Guest Mode).');
      showToast?.('GUEST LOADOUT SAVED LOCALLY', 'success');
      return;
    }

    setSaving(true);
    try {
      await apiFetch('/api/loadout/save', {
        method: 'POST',
        body: JSON.stringify(payload),
      });
      dirtyRef.current = false;
      setStatusNote('Loadout saved to Control-Plane.');
      showToast?.('LOADOUT SAVED TO CONTROL-PLANE', 'success');
    } catch (err) {
      const msg = err?.message || 'Save failed';
      setStatusNote(`Save failed: ${msg}`);
      showToast?.(`LOADOUT SAVE FAILED: ${msg}`, 'error');
    } finally {
      setSaving(false);
    }
  };

  const renderSelect = (id, label, value, options, onChange) => (
    <div className="rounded-sm border border-white/10 bg-white/[0.02] p-2.5">
      <label
        htmlFor={id}
        className="block text-[10px] font-semibold tracking-widest text-zinc-400 uppercase mb-1"
      >
        {label}
      </label>
      <select
        id={id}
        value={value}
        onChange={(e) => onChange(e.target.value)}
        className="w-full rounded-sm border border-white/15 bg-[#09090D] px-2.5 py-1.5 text-xs text-white focus:border-[#7303F7] focus:outline-none"
      >
        {options.map((opt) => (
          <option key={opt} value={opt}>
            {opt}
          </option>
        ))}
      </select>
    </div>
  );

  return (
    <div className="h-full overflow-y-auto custom-scrollbar px-8 py-4">
      <div className="max-w-7xl mx-auto space-y-3">
        {/* Header */}
        <div className="flex flex-wrap items-center justify-between gap-3">
          <div>
            <div className="text-[10px] font-semibold tracking-widest text-[#C084FC] uppercase">
              ARMORY // PRE-DROP CONFIGURATION
            </div>
            <h1 className="text-xl font-bold tracking-wider text-white uppercase">
              TACTICAL LOADOUT EDITOR
            </h1>
          </div>

          <button
            type="button"
            onClick={() => applyPreset('assault')}
            className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-sm border border-white/15 bg-white/[0.03] hover:border-white/30 text-xs font-semibold tracking-wider text-zinc-200 uppercase transition"
          >
            <Reset size={14} />
            RESET DEFAULT
          </button>
        </div>

        {/* Guest Notice Banner */}
        {!isAuthed && (
          <div className="flex items-center gap-2 rounded-sm border border-amber-500/35 bg-amber-500/10 px-3.5 py-2 text-xs text-amber-200">
            <WarningAlt size={15} className="shrink-0 text-amber-400" />
            <span>
              <strong>Guest Mode:</strong> Loadout changes are saved locally in this browser. Sign
              in to sync your armory with the Control-Plane.
            </span>
          </div>
        )}

        {/* Tactical Presets Bar */}
        <section className="rounded-sm border border-white/10 bg-[#09090D]/80 backdrop-blur-md p-3">
          <div className="flex items-center gap-2 text-[10px] font-semibold tracking-widest text-zinc-400 uppercase mb-2">
            <Layers size={13} className="text-[#C084FC]" />
            TACTICAL PRESETS
          </div>
          <div className="grid grid-cols-1 sm:grid-cols-3 gap-2.5">
            {Object.values(PRESETS).map((preset) => {
              const isActive = activePresetId === preset.id;
              return (
                <button
                  key={preset.id}
                  type="button"
                  onClick={() => applyPreset(preset.id)}
                  className={`flex items-center justify-between rounded-sm border px-3.5 py-2 text-xs font-bold tracking-wider uppercase transition ${
                    isActive
                      ? 'border-[#7303F7] bg-[#7303F7]/20 text-white shadow-[0_0_20px_rgba(115,3,247,0.25)]'
                      : 'border-white/10 bg-white/[0.02] text-zinc-300 hover:border-white/25 hover:text-white'
                  }`}
                >
                  <span>{preset.label}</span>
                  {isActive && <CheckmarkFilled size={14} className="text-[#C084FC]" />}
                </button>
              );
            })}
          </div>
        </section>

        {/* Main Content: 2-Column Armory Grid + Right Stats Preview */}
        <div className="grid grid-cols-1 lg:grid-cols-12 gap-4">
          {/* 2-Column Armory Grid */}
          <section className="lg:col-span-8 rounded-sm border border-white/10 bg-[#09090D]/85 backdrop-blur-md p-4 space-y-3">
            <div className="flex items-center gap-2 text-[11px] font-semibold tracking-widest text-zinc-400 uppercase">
              <Tools size={14} className="text-[#C084FC]" />
              CORE GEAR &amp; ATTACHMENTS
            </div>

            <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
              {renderSelect(
                'lo-primary',
                'PRIMARY WEAPON',
                loadout.primary_weapon,
                PRIMARY_OPTIONS,
                (v) => updateField('primary_weapon', v)
              )}
              {renderSelect(
                'lo-secondary',
                'SECONDARY WEAPON',
                loadout.secondary_weapon,
                SECONDARY_OPTIONS,
                (v) => updateField('secondary_weapon', v)
              )}
              {renderSelect(
                'lo-armor',
                'ARMOR SUIT',
                loadout.armor_suit,
                ARMOR_OPTIONS,
                (v) => updateField('armor_suit', v)
              )}
              {renderSelect(
                'lo-detector',
                'ANOMALY DETECTOR',
                loadout.anomaly_detector,
                DETECTOR_OPTIONS,
                (v) => updateField('anomaly_detector', v)
              )}
              <div className="sm:col-span-2 grid grid-cols-1 sm:grid-cols-3 gap-3">
                {renderSelect('lo-optic', 'OPTIC', loadout.optic, OPTIC_OPTIONS, (v) =>
                  updateField('optic', v)
                )}
                {renderSelect('lo-muzzle', 'MUZZLE', loadout.muzzle, MUZZLE_OPTIONS, (v) =>
                  updateField('muzzle', v)
                )}
                {renderSelect('lo-magazine', 'MAGAZINE', loadout.magazine, MAGAZINE_OPTIONS, (v) =>
                  updateField('magazine', v)
                )}
              </div>
            </div>
          </section>

          {/* Right Weapon Stats Preview Panel */}
          <aside className="lg:col-span-4 flex flex-col">
            <section className="rounded-sm border border-white/10 bg-[#09090D]/85 backdrop-blur-md p-4 flex-1 flex flex-col justify-between">
              <div>
                <div className="flex items-center gap-2 text-[11px] font-semibold tracking-widest text-zinc-400 uppercase mb-2.5">
                  <Target size={14} className="text-[#C084FC]" />
                  WEAPON STATS PREVIEW
                </div>

                <div className="rounded-sm border border-white/10 bg-white/[0.03] p-3 mb-3">
                  <div className="text-[10px] uppercase tracking-wider text-zinc-400">
                    EQUIPPED PRIMARY
                  </div>
                  <div className="text-sm font-bold text-white mt-0.5">
                    {loadout.primary_weapon}
                  </div>
                  <div className="mt-1.5 flex flex-wrap gap-1 text-[10px] text-[#C084FC]">
                    <span className="px-1.5 py-0.5 rounded-sm bg-[#7303F7]/15 border border-[#7303F7]/40">
                      {loadout.optic}
                    </span>
                    <span className="px-1.5 py-0.5 rounded-sm bg-[#7303F7]/15 border border-[#7303F7]/40">
                      {loadout.muzzle}
                    </span>
                    <span className="px-1.5 py-0.5 rounded-sm bg-[#7303F7]/15 border border-[#7303F7]/40">
                      {loadout.magazine}
                    </span>
                  </div>
                </div>

                {/* Stat Bars */}
                <div className="space-y-2 mb-3">
                  {Object.entries(computedStats).map(([stat, val]) => (
                    <div key={stat}>
                      <div className="flex items-center justify-between text-[11px] mb-0.5">
                        <span className="font-semibold tracking-wider text-zinc-300">{stat}</span>
                        <span className="font-mono font-bold text-white tabular-nums">{val}</span>
                      </div>
                      <div className="h-1.5 w-full rounded-full bg-white/10 overflow-hidden">
                        <div
                          className="h-full rounded-full transition-all duration-300"
                          style={{
                            width: `${val}%`,
                            background: 'linear-gradient(90deg, #7303F7 0%, #C084FC 100%)',
                          }}
                        />
                      </div>
                    </div>
                  ))}
                </div>

                <div className="rounded-sm border border-white/10 bg-white/[0.02] p-2.5 space-y-1 text-xs text-zinc-300 mb-3">
                  <div className="flex items-center justify-between">
                    <span className="inline-flex items-center gap-1.5 text-zinc-400">
                      <Security size={13} className="text-[#C084FC]" /> Armor
                    </span>
                    <span className="font-medium text-white">{loadout.armor_suit}</span>
                  </div>
                  <div className="flex items-center justify-between">
                    <span className="inline-flex items-center gap-1.5 text-zinc-400">
                      <Radar size={13} className="text-[#C084FC]" /> Detector
                    </span>
                    <span className="font-medium text-white">{loadout.anomaly_detector}</span>
                  </div>
                </div>
              </div>

              <div className="space-y-2 pt-2.5 border-t border-white/10">
                {statusNote && (
                  <div className="text-[11px] text-emerald-400 font-medium">{statusNote}</div>
                )}
                <button
                  type="button"
                  disabled={saving}
                  onClick={handleSaveLoadout}
                  className="w-full inline-flex items-center justify-center gap-2 py-2.5 rounded-sm bg-[#7303F7] hover:bg-[#8218ff] disabled:opacity-60 text-xs font-bold tracking-widest text-white uppercase shadow-[0_0_24px_rgba(115,3,247,0.4)] transition"
                >
                  <Save size={15} />
                  {saving
                    ? 'SAVING...'
                    : isAuthed
                    ? 'SAVE LOADOUT'
                    : 'SAVE LOCALLY (GUEST)'}
                </button>
              </div>
            </section>
          </aside>
        </div>
      </div>
    </div>
  );
}
