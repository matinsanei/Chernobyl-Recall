import React, { useEffect, useMemo, useRef, useState } from 'react';
import { CheckmarkFilled, Reset, Save } from '@carbon/icons-react';
import { apiFetch } from '../api/client';

const PRESETS = {
  assault: {
    id: 'assault',
    label: 'Assault · AK-74M',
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
    label: 'Recon · VSS',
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
    label: 'Heavy · SVD-M',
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
            setStatusNote('Synced with cloud armory');
          }
        } catch {
          if (active && !dirtyRef.current) {
            setStatusNote('Loaded default armory configuration');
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
          // ignore malformed localStorage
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

    return [
      { label: 'Damage', value: clampStat(base.dmg + (muzzle.dmg || 0)) },
      { label: 'Accuracy', value: clampStat(base.acc + (muzzle.acc || 0) + (optic.acc || 0)) },
      { label: 'Mobility', value: clampStat(base.mob + (armor.mob || 0) + (optic.mob || 0)) },
      { label: 'Stealth', value: clampStat(base.stealth + (armor.stealth || 0) + (muzzle.stealth || 0)) },
    ];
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
    showToast?.(`Applied preset: ${p.label}`, 'info');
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
      setStatusNote('Saved locally in this browser');
      showToast?.('Loadout saved locally', 'success');
      return;
    }

    setSaving(true);
    try {
      await apiFetch('/api/loadout/save', {
        method: 'POST',
        body: JSON.stringify(payload),
      });
      dirtyRef.current = false;
      setStatusNote('Saved to Control-Plane armory');
      showToast?.('Loadout saved to cloud armory', 'success');
    } catch (err) {
      const msg = err?.message || 'Save failed';
      setStatusNote(`Save failed: ${msg}`);
      showToast?.(`Save failed: ${msg}`, 'error');
    } finally {
      setSaving(false);
    }
  };

  const renderSelect = (id, label, value, options, onChange) => (
    <div className="space-y-1.5">
      <label htmlFor={id} className="block text-[12px] font-medium text-white/65">
        {label}
      </label>
      <select
        id={id}
        value={value}
        onChange={(e) => onChange(e.target.value)}
        className="form-select w-full text-[13px]"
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
    <div className="px-5 sm:px-8 py-7">
      <div className="max-w-6xl mx-auto space-y-6">
        {/* Header */}
        <div className="flex flex-wrap items-end justify-between gap-4">
          <div className="space-y-2">
            <div className="flex items-center gap-3">
              <img
                src="./playstation/xmb/rename.png"
                alt=""
                draggable={false}
                referrerPolicy="no-referrer"
                className="h-7 w-7 object-contain opacity-95"
              />
              <h1 className="text-2xl font-semibold tracking-tight text-white">
                Loadout Editor
              </h1>
            </div>
            <div className="xmb-hairline w-64" />
            <p className="text-[13px] text-white/65">
              {isAuthed
                ? 'Pre-drop weapon, suit, and attachment setup synced to your account'
                : 'Guest mode · changes are saved locally until you sign in'}
            </p>
          </div>

          <button
            type="button"
            onClick={() => applyPreset('assault')}
            className="btn-secondary btn-small"
          >
            <Reset size={14} />
            Reset defaults
          </button>
        </div>

        {/* Presets Segmented Strip */}
        <div className="flex flex-wrap items-center gap-2">
          {Object.values(PRESETS).map((preset) => {
            const isActive = activePresetId === preset.id;
            return (
              <button
                key={preset.id}
                type="button"
                onClick={() => applyPreset(preset.id)}
                className={`inline-flex items-center gap-2 px-4 py-2 rounded-lg text-[13px] font-medium border transition-colors whitespace-nowrap shrink-0 ${
                  isActive
                    ? 'bg-white text-[#111410] border-white'
                    : 'bg-[#10130f]/55 text-white/80 border-white/[0.14] hover:bg-white/10 hover:text-white backdrop-blur-md'
                }`}
              >
                <span>{preset.label}</span>
                {isActive && <CheckmarkFilled size={14} />}
              </button>
            );
          })}
        </div>

        {/* Main 2-Column Glass Grid */}
        <div className="grid grid-cols-1 lg:grid-cols-12 gap-6 items-stretch">
          {/* Left: Gear & Attachments */}
          <section className="lg:col-span-8 xmb-panel rounded-xl p-6 space-y-6">
            <div>
              <h2 className="text-[15px] font-semibold text-white">Core Equipment</h2>
              <p className="text-[12.5px] text-white/55 mt-0.5">
                Primary rifle, sidearm, protective suit, and anomaly scanner
              </p>
            </div>

            <div className="grid grid-cols-1 sm:grid-cols-2 gap-4">
              {renderSelect(
                'lo-primary',
                'Primary weapon',
                loadout.primary_weapon,
                PRIMARY_OPTIONS,
                (v) => updateField('primary_weapon', v)
              )}
              {renderSelect(
                'lo-secondary',
                'Secondary weapon',
                loadout.secondary_weapon,
                SECONDARY_OPTIONS,
                (v) => updateField('secondary_weapon', v)
              )}
              {renderSelect(
                'lo-armor',
                'Armor suit',
                loadout.armor_suit,
                ARMOR_OPTIONS,
                (v) => updateField('armor_suit', v)
              )}
              {renderSelect(
                'lo-detector',
                'Anomaly detector',
                loadout.anomaly_detector,
                DETECTOR_OPTIONS,
                (v) => updateField('anomaly_detector', v)
              )}
            </div>

            <div className="border-t border-white/[0.08] pt-5 space-y-4">
              <h2 className="text-[15px] font-semibold text-white">Weapon Attachments</h2>
              <div className="grid grid-cols-1 sm:grid-cols-3 gap-4">
                {renderSelect('lo-optic', 'Optic', loadout.optic, OPTIC_OPTIONS, (v) =>
                  updateField('optic', v)
                )}
                {renderSelect('lo-muzzle', 'Muzzle', loadout.muzzle, MUZZLE_OPTIONS, (v) =>
                  updateField('muzzle', v)
                )}
                {renderSelect('lo-magazine', 'Magazine', loadout.magazine, MAGAZINE_OPTIONS, (v) =>
                  updateField('magazine', v)
                )}
              </div>
            </div>
          </section>

          {/* Right: Live Ballistics Summary */}
          <aside className="lg:col-span-4 xmb-panel rounded-xl p-6 flex flex-col justify-between gap-6">
            <div className="space-y-5">
              <div>
                <div className="text-[12px] text-white/50">Active primary</div>
                <div className="text-lg font-semibold text-white mt-0.5">
                  {loadout.primary_weapon}
                </div>
                <div className="text-[12.5px] text-white/60 mt-1">
                  {loadout.optic} · {loadout.muzzle} · {loadout.magazine}
                </div>
              </div>

              <div className="border-t border-white/[0.08] pt-4 space-y-3.5">
                {computedStats.map((stat) => (
                  <div key={stat.label}>
                    <div className="flex items-center justify-between text-[12.5px] mb-1.5">
                      <span className="text-white/75">{stat.label}</span>
                      <span className="font-mono-tabular font-medium text-white">
                        {stat.value}
                      </span>
                    </div>
                    <div className="h-1.5 w-full rounded-full bg-white/[0.12] overflow-hidden">
                      <div
                        className="h-full rounded-full bg-[#d9b85c] transition-all duration-300"
                        style={{ width: `${stat.value}%` }}
                      />
                    </div>
                  </div>
                ))}
              </div>

              <div className="border-t border-white/[0.08] pt-4 space-y-2 text-[13px]">
                <div className="flex items-center justify-between">
                  <span className="text-white/55">Armor suit</span>
                  <span className="text-white font-medium">{loadout.armor_suit}</span>
                </div>
                <div className="flex items-center justify-between">
                  <span className="text-white/55">Detector</span>
                  <span className="text-white font-medium">{loadout.anomaly_detector}</span>
                </div>
              </div>
            </div>

            <div className="space-y-2.5 pt-4 border-t border-white/[0.08]">
              {statusNote && (
                <div className="text-[12px] text-[#e5c876]">{statusNote}</div>
              )}
              <button
                type="button"
                disabled={saving}
                onClick={handleSaveLoadout}
                className="btn-primary w-full py-2.5"
              >
                <Save size={15} />
                {saving
                  ? 'Saving...'
                  : isAuthed
                    ? 'Save loadout'
                    : 'Save locally'}
              </button>
            </div>
          </aside>
        </div>
      </div>
    </div>
  );
}
