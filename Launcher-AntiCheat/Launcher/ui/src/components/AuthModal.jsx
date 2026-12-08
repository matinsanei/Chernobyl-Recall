import React, { useEffect, useRef, useState } from 'react';
import { Close, Locked, Login, User } from '@carbon/icons-react';
import { apiFetch, setSessionToken } from '../api/client';

const FACTIONS = ['Loners', 'Duty', 'Freedom', 'Clear Sky', 'Mercenaries'];

export default function AuthModal({
  isOpen,
  initialMode = 'login',
  onClose,
  onSuccess,
}) {
  const [mode, setMode] = useState(initialMode);
  const [callsign, setCallsign] = useState('');
  const [password, setPassword] = useState('');
  const [faction, setFaction] = useState('Loners');
  const [error, setError] = useState('');
  const [loading, setLoading] = useState(false);
  const inputRef = useRef(null);

  useEffect(() => {
    if (!isOpen) return;
    setMode(initialMode);
    setError('');
    setPassword('');
    const timer = setTimeout(() => {
      inputRef.current?.focus();
    }, 30);
    return () => clearTimeout(timer);
  }, [isOpen, initialMode]);

  useEffect(() => {
    if (!isOpen) return;
    const handleKeyDown = (e) => {
      if (e.key === 'Escape' && !loading) {
        onClose();
      }
    };
    window.addEventListener('keydown', handleKeyDown);
    return () => window.removeEventListener('keydown', handleKeyDown);
  }, [isOpen, loading, onClose]);

  if (!isOpen) return null;

  const handleSubmit = async (e) => {
    e.preventDefault();
    const cleanCallsign = callsign.trim();
    setError('');

    if (!/^[A-Za-z0-9_-]{3,24}$/.test(cleanCallsign)) {
      setError('Callsign must be 3–24 characters (letters, numbers, _ or -).');
      return;
    }
    if (mode === 'register' && password.length < 6) {
      setError('Password must be at least 6 characters.');
      return;
    }
    if (mode === 'login' && password.length === 0) {
      setError('Please enter your password.');
      return;
    }

    setLoading(true);
    try {
      const endpoint = mode === 'register' ? '/api/auth/register' : '/api/auth/login';
      const resp = await apiFetch(endpoint, {
        method: 'POST',
        body: JSON.stringify({
          callsign: cleanCallsign,
          password,
          faction,
        }),
      });
      setSessionToken(resp.session_token);
      onSuccess(resp.account, resp.session_token);
      onClose();
    } catch (err) {
      setError(err?.message || 'Authentication failed.');
    } finally {
      setLoading(false);
    }
  };

  return (
    <div
      className="backdrop-fade fixed inset-0 z-50 flex items-center justify-center bg-black/75 backdrop-blur-sm p-4"
      onMouseDown={(e) => {
        if (e.target === e.currentTarget && !loading) onClose();
      }}
    >
      <div
        role="dialog"
        aria-modal="true"
        aria-labelledby="auth-modal-title"
        className="modal-pop glass-panel w-full max-w-md rounded-[3px] border border-white/15 overflow-hidden"
      >
        {/* Header */}
        <div className="flex items-center justify-between px-5 py-3.5 border-b border-white/10 bg-white/[0.02]">
          <div className="flex items-center gap-2">
            <Locked size={16} className="text-[#C084FC]" aria-hidden="true" />
            <h2
              id="auth-modal-title"
              className="font-display font-bold text-sm tracking-wider text-white uppercase"
            >
              STALKER // ACCOUNT AUTHENTICATION
            </h2>
          </div>
          <button
            type="button"
            onClick={onClose}
            disabled={loading}
            aria-label="Close authentication modal"
            className="h-7 w-7 flex items-center justify-center rounded-[2px] text-gray-400 hover:text-white hover:bg-white/10 transition-colors"
          >
            <Close size={16} aria-hidden="true" />
          </button>
        </div>

        {/* Body */}
        <div className="p-5 space-y-4">
          <div className="flex gap-2 border-b border-white/10 pb-3">
            <button
              type="button"
              onClick={() => {
                setMode('login');
                setError('');
              }}
              className={mode === 'login' ? 'btn-primary btn-small px-4' : 'btn-secondary btn-small px-4'}
            >
              LOGIN
            </button>
            <button
              type="button"
              onClick={() => {
                setMode('register');
                setError('');
              }}
              className={mode === 'register' ? 'btn-primary btn-small px-4' : 'btn-secondary btn-small px-4'}
            >
              REGISTER
            </button>
          </div>

          <form onSubmit={handleSubmit} className="space-y-3.5" noValidate>
            <div>
              <label
                htmlFor="auth-callsign"
                className="block text-[11px] font-semibold tracking-wider text-gray-400 uppercase mb-1.5"
              >
                CALLSIGN (3–24 chars)
              </label>
              <div className="relative">
                <User
                  size={15}
                  className="absolute left-3 top-1/2 -translate-y-1/2 text-gray-500 pointer-events-none"
                  aria-hidden="true"
                />
                <input
                  ref={inputRef}
                  id="auth-callsign"
                  type="text"
                  value={callsign}
                  onChange={(e) => setCallsign(e.target.value)}
                  autoComplete="username"
                  placeholder="Enter callsign..."
                  className="form-input w-full pl-10"
                  disabled={loading}
                />
              </div>
            </div>

            <div>
              <label
                htmlFor="auth-password"
                className="block text-[11px] font-semibold tracking-wider text-gray-400 uppercase mb-1.5"
              >
                PASSWORD (min 6 chars)
              </label>
              <input
                id="auth-password"
                type="password"
                value={password}
                onChange={(e) => setPassword(e.target.value)}
                autoComplete={mode === 'register' ? 'new-password' : 'current-password'}
                placeholder="Enter password..."
                className="form-input w-full"
                disabled={loading}
              />
            </div>

            {mode === 'register' && (
              <div>
                <label
                  htmlFor="auth-faction"
                  className="block text-[11px] font-semibold tracking-wider text-gray-400 uppercase mb-1.5"
                >
                  FACTION ALLEGIANCE
                </label>
                <select
                  id="auth-faction"
                  value={faction}
                  onChange={(e) => setFaction(e.target.value)}
                  className="form-select w-full"
                  disabled={loading}
                >
                  {FACTIONS.map((f) => (
                    <option key={f} value={f}>
                      {f}
                    </option>
                  ))}
                </select>
              </div>
            )}

            {error && (
              <div
                role="alert"
                className="text-xs text-red-300 bg-red-500/10 border border-red-500/30 rounded-[2px] px-3 py-2"
              >
                {error}
              </div>
            )}

            <div className="flex justify-end gap-2 pt-2">
              <button
                type="button"
                onClick={onClose}
                disabled={loading}
                className="btn-secondary btn-small px-4"
              >
                CANCEL
              </button>
              <button
                type="submit"
                disabled={loading}
                className="btn-primary btn-small px-5"
              >
                <Login size={14} aria-hidden="true" />
                <span>
                  {loading
                    ? mode === 'register'
                      ? 'CREATING ACCOUNT...'
                      : 'AUTHENTICATING...'
                    : mode === 'register'
                      ? 'CREATE ACCOUNT'
                      : 'AUTHENTICATE'}
                </span>
              </button>
            </div>
          </form>
        </div>
      </div>
    </div>
  );
}
