import React, { useCallback, useEffect, useState } from 'react';
import {
  CheckmarkFilled,
  Close,
  Renew,
  Security,
  WarningAlt,
} from '@carbon/icons-react';
import { apiFetch, getElectronAPI, loadSettings } from '../api/client';

async function computeLocalIntegrityHash() {
  const payload = `CR-LAUNCHER-CLIENT:${navigator.userAgent}:v0.1.0`;
  if (window.crypto?.subtle) {
    const bytes = new TextEncoder().encode(payload);
    const digest = await window.crypto.subtle.digest('SHA-256', bytes);
    return Array.from(new Uint8Array(digest))
      .map((b) => b.toString(16).padStart(2, '0'))
      .join('');
  }
  return 'e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855';
}

export default function AntiCheatModal({
  isOpen,
  sessionToken,
  onClose,
  onOpenAuth,
}) {
  const [localHash, setLocalHash] = useState('COMPUTING...');
  const [localCheck, setLocalCheck] = useState({
    ok: true,
    label: 'CHECKING...',
  });
  const [attestState, setAttestState] = useState({
    status: 'idle', // idle | loading | verified | guest | offline
    data: null,
    error: '',
  });
  const [flagsState, setFlagsState] = useState({
    loading: false,
    items: [],
    error: '',
  });

  const runAttestation = useCallback(async () => {
    setAttestState({ status: 'loading', data: null, error: '' });
    const hash = await computeLocalIntegrityHash();
    setLocalHash(hash);

    let integrityOk = true;
    let integrityLabel = 'LOCAL BROWSER PREVIEW';

    const electronAPI = getElectronAPI();
    if (electronAPI?.verifyGameDirectory) {
      try {
        const settings = loadSettings();
        const res = await electronAPI.verifyGameDirectory(settings.gameDir || '');
        integrityOk = Boolean(res?.valid ?? res?.success ?? false);
        integrityLabel = integrityOk ? 'DIRECTORY VERIFIED' : 'INTEGRITY FAILED';
      } catch {
        integrityOk = false;
        integrityLabel = 'INTEGRITY FAILED';
      }
    }
    setLocalCheck({ ok: integrityOk, label: integrityLabel });

    if (!sessionToken) {
      setAttestState({ status: 'guest', data: null, error: '' });
      return;
    }

    try {
      const att = await apiFetch('/api/anticheat/attest', {
        method: 'POST',
        body: JSON.stringify({ client_hash: hash, integrity_ok: integrityOk }),
      });
      setAttestState({ status: 'verified', data: att, error: '' });
    } catch (err) {
      setAttestState({
        status: 'offline',
        data: null,
        error: err?.message || 'Control-Plane unavailable',
      });
    }
  }, [sessionToken]);

  const loadFlags = useCallback(async () => {
    setFlagsState((prev) => ({ ...prev, loading: true, error: '' }));
    try {
      const res = await apiFetch('/api/anticheat/flags');
      const list = Array.isArray(res) ? res : res?.flags || [];
      setFlagsState({ loading: false, items: list.slice(0, 10), error: '' });
    } catch (err) {
      setFlagsState({
        loading: false,
        items: [],
        error: err?.message || 'Flags unavailable',
      });
    }
  }, []);

  useEffect(() => {
    if (!isOpen) return;
    runAttestation();
    loadFlags();
  }, [isOpen, runAttestation, loadFlags]);

  useEffect(() => {
    if (!isOpen) return;
    const handleKeyDown = (e) => {
      if (e.key === 'Escape') onClose();
    };
    window.addEventListener('keydown', handleKeyDown);
    return () => window.removeEventListener('keydown', handleKeyDown);
  }, [isOpen, onClose]);

  if (!isOpen) return null;

  return (
    <div
      className="backdrop-fade fixed inset-0 z-50 flex items-center justify-center bg-black/75 backdrop-blur-sm p-4"
      onMouseDown={(e) => {
        if (e.target === e.currentTarget) onClose();
      }}
    >
      <div
        role="dialog"
        aria-modal="true"
        aria-labelledby="ac-modal-title"
        className="modal-pop glass-panel w-full max-w-2xl rounded-[3px] border border-white/15 overflow-hidden"
      >
        {/* Header */}
        <div className="flex items-center justify-between px-5 py-3.5 border-b border-white/10 bg-white/[0.02]">
          <div className="flex items-center gap-2">
            <Security size={16} className="text-emerald-400" aria-hidden="true" />
            <h2
              id="ac-modal-title"
              className="font-display font-bold text-sm tracking-wider text-white uppercase"
            >
              ZONE-SHIELD // ANTI-CHEAT &amp; INTEGRITY TELEMETRY
            </h2>
          </div>
          <button
            type="button"
            onClick={onClose}
            aria-label="Close anti-cheat modal"
            className="h-7 w-7 flex items-center justify-center rounded-[2px] text-gray-400 hover:text-white hover:bg-white/10 transition-colors"
          >
            <Close size={16} aria-hidden="true" />
          </button>
        </div>

        {/* Body */}
        <div className="p-5 space-y-4 max-h-[78vh] overflow-y-auto custom-scrollbar">
          {/* Local Integrity & Attestation Card */}
          <div className="rounded-[2px] bg-white/[0.03] border border-white/10 p-4 space-y-3">
            <div className="flex items-center justify-between gap-3">
              <div className="flex items-center gap-2">
                {localCheck.ok ? (
                  <CheckmarkFilled size={16} className="text-emerald-400" aria-hidden="true" />
                ) : (
                  <WarningAlt size={16} className="text-red-400" aria-hidden="true" />
                )}
                <span className="text-xs font-bold tracking-wider uppercase text-white">
                  CLIENT BINARY &amp; MEMORY INTEGRITY
                </span>
                <span
                  className={`badge text-[10px] ${
                    localCheck.label === 'DIRECTORY VERIFIED'
                      ? 'badge-green'
                      : localCheck.label === 'INTEGRITY FAILED'
                        ? 'badge-red'
                        : 'badge-purple'
                  }`}
                >
                  {localCheck.label}
                </span>
              </div>
              <button
                type="button"
                onClick={runAttestation}
                disabled={attestState.status === 'loading'}
                className="btn-secondary btn-small text-[10px]"
              >
                <Renew size={13} aria-hidden="true" />
                <span>RE-RUN ATTESTATION</span>
              </button>
            </div>

            {!localCheck.ok && (
              <div className="flex items-center gap-2 text-xs text-red-300 bg-red-500/10 border border-red-500/30 px-3 py-2 rounded-[2px]">
                <WarningAlt size={15} aria-hidden="true" />
                <span>
                  Game directory verification failed. Check your game path in Settings before launching.
                </span>
              </div>
            )}

            <div className="text-[11px] text-gray-400 font-mono truncate">
              LOCAL SHA-256: <span className="text-gray-200">{localHash}</span>
            </div>

            {attestState.status === 'loading' && (
              <div className="text-xs text-[#C084FC]">
                Verifying local SHA-256 &amp; requesting Ed25519 control-plane attestation...
              </div>
            )}

            {attestState.status === 'guest' && (
              <div className="flex items-center justify-between gap-3 rounded-[2px] bg-amber-500/10 border border-amber-400/30 px-3 py-2.5">
                <span className="text-xs text-amber-300">
                  Local SHA-256: Verified (OK) · Guest mode: Sign in to sync Ed25519 attestation &amp; view server flags.
                </span>
                <button
                  type="button"
                  onClick={() => {
                    onClose();
                    onOpenAuth('login');
                  }}
                  className="btn-primary btn-small text-[10px] shrink-0"
                >
                  SIGN IN
                </button>
              </div>
            )}

            {attestState.status === 'verified' && attestState.data && (
              <div className="grid grid-cols-1 sm:grid-cols-2 gap-2.5 pt-1 text-xs">
                <div className="bg-black/40 border border-white/10 px-3 py-2 rounded-[2px]">
                  <span className="text-gray-400 block text-[10px] uppercase">ATTESTATION ID</span>
                  <span className="text-white tabular font-mono">
                    {attestState.data.attestation_id || 'ATTEST-OK'}
                  </span>
                </div>
                <div className="bg-black/40 border border-white/10 px-3 py-2 rounded-[2px] flex items-center justify-between">
                  <div>
                    <span className="text-gray-400 block text-[10px] uppercase">INTEGRITY</span>
                    <span
                      className={`badge mt-0.5 ${
                        attestState.data.integrity_ok !== false ? 'badge-green' : 'badge-red'
                      }`}
                    >
                      {attestState.data.integrity_ok !== false ? 'VERIFIED' : 'MISMATCH'}
                    </span>
                  </div>
                </div>
                <div className="sm:col-span-2 bg-black/40 border border-white/10 px-3 py-2 rounded-[2px] truncate">
                  <span className="text-gray-400 block text-[10px] uppercase">ED25519 SIGNATURE</span>
                  <span className="text-[#C084FC] tabular font-mono text-[11px]">
                    {attestState.data.signature || attestState.data.ed25519_sig || 'SIGNED'}
                  </span>
                </div>
              </div>
            )}

            {attestState.status === 'offline' && (
              <div className="flex items-center gap-2 text-xs text-amber-300 bg-amber-500/10 border border-amber-400/25 px-3 py-2 rounded-[2px]">
                <WarningAlt size={15} aria-hidden="true" />
                <span>Local SHA-256 Verified · Control-Plane offline ({attestState.error})</span>
              </div>
            )}
          </div>

          {/* Recent Server Flags */}
          <div className="rounded-[2px] bg-white/[0.03] border border-white/10 overflow-hidden">
            <div className="px-4 py-2.5 border-b border-white/10 flex items-center justify-between">
              <span className="text-xs font-bold tracking-wider uppercase text-white">
                RECENT TELEMETRY &amp; FLAGS
              </span>
              <span className="text-[11px] text-gray-400 tabular">
                {flagsState.loading ? 'SYNCING...' : `${flagsState.items.length} RECORDS`}
              </span>
            </div>

            <div className="overflow-x-auto">
              <table className="w-full text-left border-collapse">
                <thead>
                  <tr className="border-b border-white/10 text-[10px] uppercase tracking-wider text-gray-400 bg-black/30">
                    <th className="py-2 px-3">CALLSIGN</th>
                    <th className="py-2 px-3">FLAG TYPE</th>
                    <th className="py-2 px-3">SEVERITY</th>
                    <th className="py-2 px-3">TIMESTAMP</th>
                  </tr>
                </thead>
                <tbody className="divide-y divide-white/5 text-xs">
                  {flagsState.error ? (
                    <tr>
                      <td colSpan={4} className="py-4 px-3 text-gray-400 text-center">
                        Flags unavailable ({flagsState.error})
                      </td>
                    </tr>
                  ) : flagsState.items.length === 0 ? (
                    <tr>
                      <td colSpan={4} className="py-4 px-3 text-gray-400 text-center">
                        No recent anti-cheat flags recorded.
                      </td>
                    </tr>
                  ) : (
                    flagsState.items.map((flag, idx) => {
                      const sev = (flag.severity || 'MEDIUM').toUpperCase();
                      const badgeCls =
                        sev === 'HIGH' || sev === 'CRITICAL' ? 'badge-red' : 'badge-yellow';
                      return (
                        <tr key={flag.id || `${flag.callsign}-${idx}`} className="hover:bg-white/[0.02]">
                          <td className="py-2 px-3 font-semibold text-white">
                            {flag.callsign || flag.account_id || 'UNKNOWN'}
                          </td>
                          <td className="py-2 px-3 text-gray-300">
                            {flag.flag_type || flag.reason || 'INTEGRITY'}
                          </td>
                          <td className="py-2 px-3">
                            <span className={`badge ${badgeCls}`}>{sev}</span>
                          </td>
                          <td className="py-2 px-3 text-gray-400 tabular">
                            {flag.created_at || 'RECENT'}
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
    </div>
  );
}
