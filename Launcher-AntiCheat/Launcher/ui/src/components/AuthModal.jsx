import React, { useEffect, useMemo, useRef, useState } from 'react';
import { motion, useReducedMotion } from 'motion/react';
import {
  ArrowRight,
  Close,
  View,
  ViewOff,
  WarningAlt,
} from '@carbon/icons-react';
import { apiFetch, setSessionToken } from '../api/client';
import { CircleGlyph } from '../playstation/glyphs';

const FACTIONS = [
  {
    name: 'Loners',
    region: 'Cordon · Rostok',
    note: 'Independent stalkers navigating the Zone on their own terms.',
  },
  {
    name: 'Duty',
    region: 'Rostok Barricade',
    note: 'Disciplined paramilitary unit holding back the spread of anomalies.',
  },
  {
    name: 'Freedom',
    region: 'Dark Valley · Warehouses',
    note: 'Free spirits defending open research and unrestricted access to the Zone.',
  },
  {
    name: 'Clear Sky',
    region: 'Great Swamps',
    note: 'Field researchers studying emissions and spatial distortions.',
  },
  {
    name: 'Mercenaries',
    region: 'Dead City · Pripyat',
    note: 'Contract operators deployed for high-stakes extraction assignments.',
  },
];

function evaluatePasswordStrength(pw) {
  if (!pw) return { level: 0, label: '' };
  let score = 0;
  if (pw.length >= 6) score += 1;
  if (pw.length >= 10) score += 1;
  if (/[0-9]/.test(pw) && /[A-Za-z]/.test(pw)) score += 1;
  if (/[^A-Za-z0-9]/.test(pw)) score += 1;

  if (score <= 1) return { level: 1, label: 'Weak', color: 'bg-rose-400' };
  if (score === 2) return { level: 2, label: 'Fair', color: 'bg-[#d9b85c]' };
  if (score === 3) return { level: 3, label: 'Strong', color: 'bg-emerald-300' };
  return { level: 4, label: 'Very strong', color: 'bg-emerald-300' };
}

export default function AuthModal({
  isOpen,
  initialMode = 'login',
  onClose,
  onSuccess,
}) {
  const [mode, setMode] = useState(initialMode);
  const [callsign, setCallsign] = useState('');
  const [password, setPassword] = useState('');
  const [showPassword, setShowPassword] = useState(false);
  const [faction, setFaction] = useState('Loners');
  const [error, setError] = useState('');
  const [loading, setLoading] = useState(false);
  const inputRef = useRef(null);
  const reduceMotion = useReducedMotion();

  const activeFaction = useMemo(
    () => FACTIONS.find((f) => f.name === faction) || FACTIONS[0],
    [faction]
  );

  const pwStrength = useMemo(() => evaluatePasswordStrength(password), [password]);

  useEffect(() => {
    if (!isOpen) return;
    setMode(initialMode);
    setError('');
    setPassword('');
    setShowPassword(false);
    const timer = setTimeout(() => {
      inputRef.current?.focus();
    }, 50);
    return () => clearTimeout(timer);
  }, [isOpen, initialMode]);

  useEffect(() => {
    if (!isOpen) return undefined;
    const handleKeyDown = (e) => {
      if (e.key === 'Escape' && !loading) {
        onClose();
      }
    };
    window.addEventListener('keydown', handleKeyDown);
    return () => window.removeEventListener('keydown', handleKeyDown);
  }, [isOpen, loading, onClose]);

  if (!isOpen) return null;

  const isRegister = mode === 'register';

  const handleSubmit = async (e) => {
    e.preventDefault();
    const cleanCallsign = callsign.trim();
    setError('');

    if (!/^[A-Za-z0-9_-]{3,24}$/.test(cleanCallsign)) {
      setError('Callsign must be 3–24 characters using letters, numbers, _ or -.');
      return;
    }
    if (isRegister && password.length < 6) {
      setError('Password must be at least 6 characters.');
      return;
    }
    if (!isRegister && password.length === 0) {
      setError('Please enter your password.');
      return;
    }

    setLoading(true);
    try {
      const endpoint = isRegister ? '/api/auth/register' : '/api/auth/login';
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
      setError(err?.message || 'Authentication failed. Check your credentials.');
    } finally {
      setLoading(false);
    }
  };

  return (
    <div
      data-testid="auth-screen"
      className="backdrop-fade fixed inset-0 z-50 flex items-center justify-center bg-[#0a0c09]/75 backdrop-blur-xl p-4 sm:p-6 overflow-y-auto"
      onMouseDown={(e) => {
        if (e.target === e.currentTarget && !loading) onClose();
      }}
    >
      <motion.div
        role="dialog"
        aria-modal="true"
        aria-labelledby="auth-modal-title"
        initial={reduceMotion ? false : { opacity: 0, y: 14, scale: 0.985 }}
        animate={{ opacity: 1, y: 0, scale: 1 }}
        transition={{ duration: 0.24, ease: [0.16, 1, 0.3, 1] }}
        className="relative w-full max-w-5xl rounded-2xl overflow-hidden border border-white/[0.14] bg-[#10130f]/85 shadow-[0_32px_90px_rgba(0,0,0,0.75)] grid grid-cols-1 lg:grid-cols-12 my-auto"
      >
        {/* Left: Cinematic Pripyat Visual Showcase */}
        <div className="relative hidden lg:flex lg:col-span-6 flex-col justify-between p-9 min-h-[580px] overflow-hidden bg-[#131712]">
          <img
            src="./assets/bg_2.jpg"
            alt="Pripyat Ferris wheel under overcast Exclusion Zone skies"
            draggable={false}
            referrerPolicy="no-referrer"
            className="absolute inset-0 h-full w-full object-cover object-center scale-[1.03] brightness-[0.86] contrast-[1.06]"
          />

          {/* Measured cinematic scrims for razor-sharp contrast */}
          <div
            aria-hidden="true"
            className="absolute inset-0"
            style={{
              background:
                'linear-gradient(180deg, rgba(10, 12, 9, 0.56) 0%, rgba(10, 12, 9, 0.16) 40%, rgba(10, 12, 9, 0.88) 84%, rgba(8, 10, 8, 0.96) 100%)',
            }}
          />

          {/* Top brand mark */}
          <div className="relative z-10 flex items-center gap-3">
            <img
              src="./playstation/xmb/default.png"
              alt=""
              draggable={false}
              referrerPolicy="no-referrer"
              className="h-6 w-6 object-contain opacity-95 drop-shadow-[0_2px_6px_rgba(0,0,0,0.6)]"
            />
            <span className="text-[14px] font-semibold tracking-tight text-white drop-shadow-[0_1px_4px_rgba(0,0,0,0.6)]">
              Chernobyl: Recall
            </span>
          </div>

          {/* Bottom editorial copy & live faction dossier */}
          <div className="relative z-10 space-y-5">
            <div className="space-y-2.5">
              <h2
                className="text-[30px] font-semibold leading-[1.15] tracking-tight text-white"
                style={{ textWrap: 'balance' }}
              >
                {isRegister ? 'Claim your callsign in Pripyat' : 'Return to the Exclusion Zone'}
              </h2>
              <div className="xmb-hairline w-52" />
              <p className="text-[13.5px] leading-relaxed text-white/75 max-w-md">
                {isRegister
                  ? 'Register an operator profile to sync cloud loadouts, join dedicated clan servers, and compete on the Season 01 ladder.'
                  : 'Sign in for 60Hz ranked matchmaking, cloud-synced armory presets, clan server hosting, and live tactical radio.'}
              </p>
            </div>

            {isRegister ? (
              <motion.div
                key={activeFaction.name}
                initial={reduceMotion ? false : { opacity: 0, y: 4 }}
                animate={{ opacity: 1, y: 0 }}
                transition={{ duration: 0.16 }}
                className="pt-4 border-t border-white/[0.14] space-y-1"
              >
                <div className="flex items-center gap-2 text-[12.5px]">
                  <span className="font-semibold text-[#e5c876]">{activeFaction.name}</span>
                  <span aria-hidden="true" className="text-white/35">
                    ·
                  </span>
                  <span className="text-white/60 font-mono-tabular">{activeFaction.region}</span>
                </div>
                <p className="text-[12.5px] text-white/70 leading-relaxed">
                  {activeFaction.note}
                </p>
              </motion.div>
            ) : (
              <motion.div
                key="signin-summary"
                initial={reduceMotion ? false : { opacity: 0, y: 4 }}
                animate={{ opacity: 1, y: 0 }}
                transition={{ duration: 0.16 }}
                className="pt-4 border-t border-white/[0.14] flex flex-wrap items-center gap-x-3 gap-y-1 text-[12px] text-white/65"
              >
                <span>60Hz Authoritative ENet</span>
                <span aria-hidden="true" className="text-white/30">
                  ·
                </span>
                <span>Cloud Loadouts</span>
                <span aria-hidden="true" className="text-white/30">
                  ·
                </span>
                <span>Zone-Shield Verified</span>
              </motion.div>
            )}
          </div>
        </div>

        {/* Right: Frosted Glass Auth Studio */}
        <div className="lg:col-span-6 flex flex-col justify-between p-6 sm:p-9 bg-[#121511]/90 backdrop-blur-2xl">
          {/* Top controls: mode switch + close */}
          <div className="flex items-center justify-between gap-4 pb-6 border-b border-white/[0.08]">
            <div
              role="tablist"
              aria-label="Authentication mode"
              className="flex items-center gap-6"
            >
              <button
                type="button"
                role="tab"
                aria-selected={!isRegister}
                onClick={() => {
                  setMode('login');
                  setError('');
                }}
                className={`relative pb-1.5 text-[14px] font-medium transition-colors whitespace-nowrap shrink-0 focus-visible:outline-none focus-visible:underline ${
                  !isRegister ? 'text-white' : 'text-white/45 hover:text-white/80'
                }`}
              >
                Sign in
                {!isRegister && (
                  <span
                    aria-hidden="true"
                    className="absolute bottom-0 left-0 right-0 h-[2px] bg-[#d9b85c]"
                  />
                )}
              </button>
              <button
                type="button"
                role="tab"
                aria-selected={isRegister}
                onClick={() => {
                  setMode('register');
                  setError('');
                }}
                className={`relative pb-1.5 text-[14px] font-medium transition-colors whitespace-nowrap shrink-0 focus-visible:outline-none focus-visible:underline ${
                  isRegister ? 'text-white' : 'text-white/45 hover:text-white/80'
                }`}
              >
                Create account
                {isRegister && (
                  <span
                    aria-hidden="true"
                    className="absolute bottom-0 left-0 right-0 h-[2px] bg-[#d9b85c]"
                  />
                )}
              </button>
            </div>

            <button
              type="button"
              onClick={onClose}
              disabled={loading}
              aria-label="Close authentication modal"
              className="h-9 w-9 flex items-center justify-center rounded-lg text-white/55 hover:text-white hover:bg-white/10 transition-colors shrink-0"
            >
              <Close size={18} aria-hidden="true" />
            </button>
          </div>

          {/* Form Body */}
          <div className="py-7 space-y-6 flex-1 flex flex-col justify-center">
            <div className="space-y-1.5">
              <h1
                id="auth-modal-title"
                className="text-[22px] font-semibold tracking-tight text-white"
              >
                {isRegister ? 'Create your operator profile' : 'Sign in to your account'}
              </h1>
              <p className="text-[13px] text-white/55">
                {isRegister
                  ? 'Choose a unique callsign and pick your starting faction.'
                  : 'Enter your operator callsign and password to continue.'}
              </p>
            </div>

            <form onSubmit={handleSubmit} className="space-y-4" noValidate>
              <div>
                <div className="flex items-center justify-between mb-1.5">
                  <label htmlFor="auth-callsign" className="text-[12.5px] font-medium text-white/80">
                    Callsign
                  </label>
                  <span className="text-[11.5px] text-white/40 font-mono-tabular">
                    {callsign.trim().length}/24
                  </span>
                </div>
                <input
                  ref={inputRef}
                  id="auth-callsign"
                  type="text"
                  maxLength={24}
                  value={callsign}
                  onChange={(e) => setCallsign(e.target.value)}
                  autoComplete="username"
                  placeholder="e.g. Strelok_UA"
                  className="form-input w-full h-11 px-3.5 text-[14px]"
                  disabled={loading}
                />
              </div>

              <div>
                <div className="flex items-center justify-between mb-1.5">
                  <label htmlFor="auth-password" className="text-[12.5px] font-medium text-white/80">
                    Password
                  </label>
                  {isRegister && pwStrength.label && (
                    <span className="text-[11.5px] text-white/60">{pwStrength.label}</span>
                  )}
                </div>
                <div className="relative">
                  <input
                    id="auth-password"
                    type={showPassword ? 'text' : 'password'}
                    value={password}
                    onChange={(e) => setPassword(e.target.value)}
                    autoComplete={isRegister ? 'new-password' : 'current-password'}
                    placeholder={isRegister ? 'Minimum 6 characters' : 'Enter password'}
                    className="form-input w-full h-11 pl-3.5 pr-11 text-[14px]"
                    disabled={loading}
                  />
                  <button
                    type="button"
                    onClick={() => setShowPassword((prev) => !prev)}
                    aria-label={showPassword ? 'Hide password' : 'Show password'}
                    className="absolute right-2 top-1/2 -translate-y-1/2 h-8 w-8 flex items-center justify-center rounded-md text-white/50 hover:text-white transition-colors"
                  >
                    {showPassword ? <ViewOff size={16} /> : <View size={16} />}
                  </button>
                </div>

                {isRegister && password.length > 0 && (
                  <div className="grid grid-cols-4 gap-1.5 mt-2" aria-hidden="true">
                    {[1, 2, 3, 4].map((step) => (
                      <div
                        key={step}
                        className={`h-1 rounded-full transition-colors ${
                          step <= pwStrength.level ? pwStrength.color : 'bg-white/10'
                        }`}
                      />
                    ))}
                  </div>
                )}
              </div>

              {isRegister && (
                <div className="space-y-2 pt-1">
                  <div className="text-[12.5px] font-medium text-white/80">
                    Starting faction
                  </div>
                  <div
                    role="radiogroup"
                    aria-label="Starting faction"
                    className="grid grid-cols-2 sm:grid-cols-3 gap-2"
                  >
                    {FACTIONS.map((f) => {
                      const selected = faction === f.name;
                      return (
                        <button
                          key={f.name}
                          type="button"
                          role="radio"
                          aria-checked={selected}
                          disabled={loading}
                          onClick={() => setFaction(f.name)}
                          className={`px-3 py-2 rounded-lg border text-left text-[12.5px] font-medium transition-colors whitespace-nowrap ${
                            selected
                              ? 'border-[#d9b85c] bg-[#d9b85c]/20 text-[#f6e3a4] shadow-[0_0_0_1px_rgba(217,184,92,0.35)]'
                              : 'border-white/15 bg-white/[0.03] text-white/65 hover:border-white/30 hover:text-white'
                          }`}
                        >
                          {f.name}
                        </button>
                      );
                    })}
                  </div>
                </div>
              )}

              {error && (
                <div
                  role="alert"
                  className="flex items-start gap-2.5 text-[12.5px] text-rose-200 bg-rose-500/15 border border-rose-400/30 rounded-lg px-3.5 py-2.5"
                >
                  <WarningAlt size={16} className="shrink-0 mt-0.5 text-rose-300" />
                  <span>{error}</span>
                </div>
              )}

              <div className="pt-2">
                <button
                  type="submit"
                  disabled={loading}
                  className="btn-primary w-full h-11 text-[14px] justify-center"
                >
                  <span>
                    {loading
                      ? isRegister
                        ? 'Creating account...'
                        : 'Signing in...'
                      : isRegister
                        ? 'Create account'
                        : 'Sign in'}
                  </span>
                  {!loading && <ArrowRight size={16} aria-hidden="true" />}
                </button>
              </div>
            </form>
          </div>

          {/* Quiet Footer Strip */}
          <div className="pt-5 border-t border-white/[0.08] flex flex-wrap items-center justify-between gap-3 text-[12.5px] text-white/55">
            <button
              type="button"
              onClick={onClose}
              disabled={loading}
              className="hover:text-white transition-colors focus-visible:outline-none focus-visible:underline"
            >
              Continue as guest
            </button>

            <span className="inline-flex items-center gap-1.5 text-white/45">
              <CircleGlyph className="h-3 w-3" aria-hidden="true" />
              <span>Esc to close</span>
            </span>
          </div>
        </div>
      </motion.div>
    </div>
  );
}
