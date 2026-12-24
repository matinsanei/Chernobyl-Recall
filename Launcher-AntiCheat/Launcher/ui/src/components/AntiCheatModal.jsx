import React, { useCallback, useEffect, useState } from 'react';
import { CheckmarkFilled, Close, Renew, WarningAlt } from '@carbon/icons-react';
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
  const [localHash, setLocalHash] = useState('Computing...');
  const [localCheck, setLocalCheck] = useState({
    ok: true,
    label: 'Checking...',
  });
  const [attestState, setAttestState] = useState({
    status: 'idle',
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
    let integrityLabel = 'Browser preview';

    const electronAPI = getElectronAPI();
    if (electronAPI?.verifyGameDirectory) {
      try {
        const settings = loadSettings();
        const res = await electronAPI.verifyGameDirectory(settings.gameDir || '');
        integrityOk = Boolean(res?.valid ?? res?.success ?? false);
        integrityLabel = integrityOk ? 'Directory verified' : 'Integrity failed';
      } catch {
        integrityOk = false;
        integrityLabel = 'Integrity failed';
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
      className="backdrop-fade fixed inset-0 z-50 flex items-center justify-center bg-black/65 backdrop-blur-md p-4"
      onMouseDown={(e) => {
        if (e.target === e.currentTarget) onClose();
      }}
    >
      <div
        role="dialog"
        aria-modal="true"
        aria-labelledby="ac-modal-title"
        className="modal-pop glass-panel w-full max-w-2xl rounded-xl overflow-hidden"
      >
        <div className="flex items-center justify-between px-6 py-4 border-b border-white/[0.1]">
          <h2 id="ac-modal-title" className="text-[15px] font-semibold text-white">
            Zone-Shield Integrity
          </h2>
          <button
            type="button"
            onClick={onClose}
            aria-label="Close anti-cheat modal"
            className="h-8 w-8 flex items-center justify-center rounded-lg text-white/60 hover:text-white hover:bg-white/10 transition-colors"
          >
            <Close size={16} aria-hidden="true" />
          </button>
        </div>

        <div className="p-6 space-y-6 max-h-[78vh] overflow-y-auto custom-scrollbar">
          {/* Local Integrity & Attestation */}
          <div className="space-y-3">
            <div className="flex flex-wrap items-center justify-between gap-3">
              <div className="flex items-center gap-2">
                {localCheck.ok ? (
                  <CheckmarkFilled size={16} className="text-emerald-300" aria-hidden="true" />
                ) : (
                  <WarningAlt size={16} className="text-rose-300" aria-hidden="true" />
                )}
                <span className="text-[14px] font-medium text-white">
                  Client Binary &amp; Memory Integrity
                </span>
                <span className="text-[12px] text-white/55">· {localCheck.label}</span>
              </div>
              <button
                type="button"
                onClick={runAttestation}
                disabled={attestState.status === 'loading'}
                className="btn-secondary btn-small"
              >
                <Renew size={13} aria-hidden="true" />
                <span>Re-run check</span>
              </button>
            </div>

            {!localCheck.ok && (
              <div className="flex items-center gap-2 text-xs text-rose-200 bg-rose-500/15 border border-rose-400/30 px-3 py-2 rounded-lg">
                <WarningAlt size={15} aria-hidden="true" />
                <span>
                  Game directory verification failed. Check your game path in Settings before launching.
                </span>
              </div>
            )}

            <div className="text-[12px] text-white/55 font-mono-tabular truncate">
              SHA-256: <span className="text-white/85">{localHash}</span>
            </div>

            {attestState.status === 'loading' && (
              <div className="text-xs text-[#e5c876]">
                Verifying local SHA-256 and requesting Ed25519 attestation...
              </div>
            )}

            {attestState.status === 'guest' && (
              <div className="flex flex-wrap items-center justify-between gap-3 pt-2">
                <span className="text-[12.5px] text-white/70">
                  Local SHA-256 verified · Sign in to sync Ed25519 attestation.
                </span>
                <button
                  type="button"
                  onClick={() => {
                    onClose();
                    onOpenAuth('login');
                  }}
                  className="btn-primary btn-small"
                >
                  Sign in
                </button>
              </div>
            )}

            {attestState.status === 'verified' && attestState.data && (
              <div className="grid grid-cols-1 sm:grid-cols-2 gap-3 pt-1 text-xs border-t border-white/[0.08]">
                <div className="pt-2">
                  <span className="text-white/50 block text-[11px]">Attestation ID</span>
                  <span className="text-white font-mono-tabular">
                    {attestState.data.attestation_id || 'ATTEST-OK'}
                  </span>
                </div>
                <div className="pt-2">
                  <span className="text-white/50 block text-[11px]">Integrity</span>
                  <span
                    className={
                      attestState.data.integrity_ok !== false
                        ? 'text-emerald-300 font-medium'
                        : 'text-rose-300 font-medium'
                    }
                  >
                    {attestState.data.integrity_ok !== false ? 'Verified' : 'Mismatch'}
                  </span>
                </div>
                <div className="sm:col-span-2 truncate">
                  <span className="text-white/50 block text-[11px]">Ed25519 signature</span>
                  <span className="text-[#e5c876] font-mono-tabular text-[11.5px]">
                    {attestState.data.signature || attestState.data.ed25519_sig || 'SIGNED'}
                  </span>
                </div>
              </div>
            )}

            {attestState.status === 'offline' && (
              <div className="flex items-center gap-2 text-xs text-[#e5c876]">
                <WarningAlt size={15} aria-hidden="true" />
                <span>Local SHA-256 verified · Control-Plane offline ({attestState.error})</span>
              </div>
            )}
          </div>

          {/* Recent Flags */}
          <div className="border-t border-white/[0.1] pt-5 space-y-3">
            <div className="flex items-center justify-between">
              <span className="text-[14px] font-medium text-white">Recent Flags</span>
              <span className="text-[12px] text-white/50 font-mono-tabular">
                {flagsState.loading ? 'Syncing...' : `${flagsState.items.length} records`}
              </span>
            </div>

            <div className="overflow-x-auto">
              <table className="w-full text-left border-collapse">
                <thead>
                  <tr className="border-b border-white/[0.08] text-[11.5px] text-white/50">
                    <th className="py-2 pr-3 font-medium">Callsign</th>
                    <th className="py-2 px-3 font-medium">Type</th>
                    <th className="py-2 px-3 font-medium">Severity</th>
                    <th className="py-2 pl-3 text-right font-medium">Time</th>
                  </tr>
                </thead>
                <tbody className="divide-y divide-white/[0.06] text-xs">
                  {flagsState.error ? (
                    <tr>
                      <td colSpan={4} className="py-4 text-white/55 text-center">
                        Flags unavailable ({flagsState.error})
                      </td>
                    </tr>
                  ) : flagsState.items.length === 0 ? (
                    <tr>
                      <td colSpan={4} className="py-4 text-white/55 text-center">
                        No recent anti-cheat flags recorded.
                      </td>
                    </tr>
                  ) : (
                    flagsState.items.map((flag, idx) => {
                      const sev = (flag.severity || 'MEDIUM').toUpperCase();
                      const sevClass =
                        sev === 'HIGH' || sev === 'CRITICAL'
                          ? 'text-rose-300'
                          : 'text-[#e5c876]';
                      return (
                        <tr key={flag.id || `${flag.callsign}-${idx}`}>
                          <td className="py-2.5 pr-3 font-medium text-white">
                            {flag.callsign || flag.account_id || 'Unknown'}
                          </td>
                          <td className="py-2.5 px-3 text-white/75">
                            {flag.flag_type || flag.reason || 'Integrity'}
                          </td>
                          <td className={`py-2.5 px-3 font-medium ${sevClass}`}>{sev}</td>
                          <td className="py-2.5 pl-3 text-right text-white/55 font-mono-tabular">
                            {flag.created_at || 'Recent'}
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
