import React, { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { AnimatePresence, motion, useReducedMotion } from 'motion/react';
import { Close, Maximize, Subtract } from '@carbon/icons-react';
import {
  apiFetch,
  getCredits,
  launchGameClient,
  sendWinAction,
} from '../api/client';
import { CircleGlyph, CrossGlyph } from './glyphs';
import {
  buildNavCategories,
  clampIndex,
  DEFAULT_CATEGORY_INDEX,
} from './nav-data';
import { EASE_FADE, EASE_POS, EASE_SCALE, XMB_STEP } from './xmb-colors';
import './playstation.css';

/*
 * PlayStation XMB Home — full screen, one viewport, nothing scrolls.
 *
 * THE FOCUS IS FIXED, THE CONTENT MOVES: the liquid-glass pill stays parked
 * at the selection slot while categories glide horizontally and items flow
 * vertically beneath it.
 *
 * Keys: ← → category · ↑ ↓ item · ↵ select · Esc reset to Play.
 */

const STEP = 96; // px between category slots
const BAR_Y = '38vh'; // centered icon row inside the wave
const ITEM_ROW = 42; // rows below the bar
const ITEM_DROP = 66; // selection slot's distance below the bar
const BELOW_EXTRA = 38; // generous clearance under active PSP hairline + subtitle
const ABOVE_GAP = 64; // nearest scrolled-past item, above the bar
const ABOVE_ROW = ITEM_ROW;
const SLOT_W = 60;
const SLOT_H = 42;

function Icon({ name, className, style }) {
  return (
    <img
      src={`./playstation/xmb/${name}.png`}
      alt=""
      draggable={false}
      referrerPolicy="no-referrer"
      className={`select-none object-contain ${className ?? ''}`}
      style={style}
    />
  );
}

function formatElapsed(ms) {
  const totalSec = Math.max(0, Math.floor(ms / 1000));
  const mins = String(Math.floor(totalSec / 60)).padStart(2, '0');
  const secs = String(totalSec % 60).padStart(2, '0');
  return `${mins}:${secs}`;
}

function formatClock(date) {
  return date.toLocaleTimeString([], {
    hour: '2-digit',
    minute: '2-digit',
    hour12: false,
  });
}

export default function XmbMenu({
  account,
  sessionToken,
  selectedNode,
  onNavigate,
  onOpenAuth,
  onLogout,
  onOpenAntiCheat,
  showToast,
  modalOpen = false,
}) {
  const [catIndex, setCatIndex] = useState(DEFAULT_CATEGORY_INDEX);
  const [itemIndex, setItemIndex] = useState(0);
  const [dir, setDir] = useState(1);
  const [clockText, setClockText] = useState(() => formatClock(new Date()));
  const [serverCount, setServerCount] = useState(4);
  const [isCompactViewport, setIsCompactViewport] = useState(() =>
    typeof window !== 'undefined' ? window.innerWidth < 640 : false
  );

  // Live matchmaking state wired to Control-Plane API
  const [mmActive, setMmActive] = useState(false);
  const [mmPosition, setMmPosition] = useState(1);
  const [mmElapsed, setMmElapsed] = useState('00:00');
  const [mmAssignment, setMmAssignment] = useState(null);

  const rootRef = useRef(null);
  const onScreen = useRef(true);
  const startedAtRef = useRef(null);
  const pollTimerRef = useRef(null);
  const clockTimerRef = useRef(null);

  const reduceMotion = useReducedMotion();
  const step = reduceMotion ? 0 : XMB_STEP;

  const credits = useMemo(() => getCredits(), []);

  const navCategories = useMemo(
    () =>
      buildNavCategories({
        account,
        selectedNode,
        mmActive,
        mmElapsed,
        mmPosition,
        mmAssignment,
        serverCount,
        credits,
      }),
    [account, selectedNode, mmActive, mmElapsed, mmPosition, mmAssignment, serverCount, credits]
  );

  const safeCatIndex = clampIndex(catIndex, navCategories.length);
  const category = navCategories[safeCatIndex];
  const safeItemIndex = clampIndex(itemIndex, category.items.length);
  const activeItem = category.items[safeItemIndex];

  useEffect(() => {
    const onResize = () => setIsCompactViewport(window.innerWidth < 640);
    window.addEventListener('resize', onResize);
    return () => window.removeEventListener('resize', onResize);
  }, []);

  useEffect(() => {
    const id = setInterval(() => setClockText(formatClock(new Date())), 15000);
    return () => clearInterval(id);
  }, []);

  useEffect(() => {
    let alive = true;
    apiFetch('/api/servers/list')
      .then((list) => {
        if (alive && Array.isArray(list) && list.length > 0) {
          setServerCount(list.length);
        }
      })
      .catch(() => {});
    return () => {
      alive = false;
    };
  }, []);

  const clearQueueTimers = useCallback(() => {
    if (pollTimerRef.current) {
      clearInterval(pollTimerRef.current);
      pollTimerRef.current = null;
    }
    if (clockTimerRef.current) {
      clearInterval(clockTimerRef.current);
      clockTimerRef.current = null;
    }
  }, []);

  const pollStatus = useCallback(
    async (accountId) => {
      try {
        const status = await apiFetch(
          `/api/matchmaking/status?account_id=${encodeURIComponent(accountId)}`
        );
        if (status) {
          setMmPosition(status.queue_position ?? status.position ?? 1);
        }
        if (status?.assignment || status?.status === 'ASSIGNED') {
          sessionStorage.removeItem('cr_queue_started_at');
          clearQueueTimers();
          setMmActive(false);
          setMmAssignment(status.assignment || null);
          showToast?.('Match found — ready for deployment', 'success');
        } else if (
          status?.status === 'IDLE' ||
          status?.status === 'CANCELLED' ||
          status?.queued === false
        ) {
          sessionStorage.removeItem('cr_queue_started_at');
          clearQueueTimers();
          setMmActive(false);
          setMmElapsed('00:00');
        }
      } catch {
        // Keep polling quietly on transient hiccups
      }
    },
    [clearQueueTimers, showToast]
  );

  const startQueueTimers = useCallback(
    (accountId, startedAtMs) => {
      clearQueueTimers();
      startedAtRef.current = startedAtMs;
      setMmElapsed(formatElapsed(Date.now() - startedAtMs));

      clockTimerRef.current = setInterval(() => {
        setMmElapsed(formatElapsed(Date.now() - (startedAtRef.current || Date.now())));
      }, 1000);

      pollTimerRef.current = setInterval(() => {
        pollStatus(accountId);
      }, 2000);
    },
    [clearQueueTimers, pollStatus]
  );

  useEffect(() => {
    if (!account?.id || !sessionToken) {
      clearQueueTimers();
      setMmActive(false);
      setMmAssignment(null);
      setMmElapsed('00:00');
      return undefined;
    }

    let alive = true;
    apiFetch(`/api/matchmaking/status?account_id=${encodeURIComponent(account.id)}`)
      .then((status) => {
        if (!alive || !status) return;
        if (status.assignment || status.status === 'ASSIGNED') {
          setMmActive(false);
          setMmAssignment(status.assignment || null);
        } else if (status.status === 'QUEUED' || status.is_queued || status.queued) {
          const stored = Number(sessionStorage.getItem('cr_queue_started_at'));
          const startedAtMs = Number.isFinite(stored) && stored > 0 ? stored : Date.now();
          setMmPosition(status.queue_position ?? status.position ?? 1);
          setMmActive(true);
          startQueueTimers(account.id, startedAtMs);
        }
      })
      .catch(() => {});

    return () => {
      alive = false;
      clearQueueTimers();
    };
  }, [account?.id, sessionToken, clearQueueTimers, startQueueTimers]);

  const handleCancelQueue = useCallback(async () => {
    sessionStorage.removeItem('cr_queue_started_at');
    clearQueueTimers();
    setMmActive(false);
    setMmElapsed('00:00');
    if (account?.id) {
      try {
        await apiFetch('/api/matchmaking/cancel', {
          method: 'POST',
          body: JSON.stringify({ account_id: account.id }),
        });
      } catch {
        // ignore if already dequeued
      }
    }
    showToast?.('Matchmaking cancelled', 'info');
  }, [account?.id, clearQueueTimers, showToast]);

  const handleStartMatchmaking = useCallback(
    async (mode = 'BR_SOLO') => {
      if (mmAssignment) {
        launchGameClient({
          host: mmAssignment.server_host,
          port: mmAssignment.server_port,
          match_id: mmAssignment.match_id,
          lobby_id: mmAssignment.lobby_id,
        });
        showToast?.(`Deploying to ${mmAssignment.lobby_id || 'Pripyat-01'}`, 'success');
        return;
      }

      if (mmActive) {
        await handleCancelQueue();
        return;
      }

      if (!account || !sessionToken) {
        showToast?.('Sign in to enter ranked matchmaking', 'info');
        onOpenAuth?.('login');
        return;
      }

      try {
        await apiFetch('/api/matchmaking/queue', {
          method: 'POST',
          body: JSON.stringify({
            account_id: account.id,
            callsign: account.callsign,
            mmr: account.mmr ?? 1000,
            region: 'EU_CENTRAL',
            party_size: mode === 'BR_SQUADS' ? 4 : 1,
          }),
        });
        const startedAtMs = Date.now();
        sessionStorage.setItem('cr_queue_started_at', String(startedAtMs));
        setMmPosition(1);
        setMmAssignment(null);
        setMmActive(true);
        startQueueTimers(account.id, startedAtMs);
        showToast?.(`Queued for ${mode === 'BR_SQUADS' ? 'Squads' : 'Solo'} · EU Central`, 'info');
      } catch (err) {
        showToast?.(err?.message || 'Unable to enter matchmaking queue', 'error');
      }
    },
    [
      account,
      sessionToken,
      mmActive,
      mmAssignment,
      handleCancelQueue,
      onOpenAuth,
      showToast,
      startQueueTimers,
    ]
  );

  const executeItem = useCallback(
    async (item) => {
      const action = item?.action;
      if (!action) return;

      switch (action.type) {
        case 'navigate':
          onNavigate?.(action.target);
          break;
        case 'matchmaking':
          await handleStartMatchmaking(action.mode);
          break;
        case 'quick-deploy': {
          const node = selectedNode || {
            name: '[EU-Central] Pripyat Hardcore #01',
            ip: '127.0.0.1',
            port: 7777,
          };
          launchGameClient({
            host: node.ip || node.host || '127.0.0.1',
            port: node.port || 7777,
            account_id: account?.id || 'guest',
          });
          showToast?.(`Quick-deploying to ${node.name}`, 'success');
          break;
        }
        case 'open-anticheat':
          onOpenAntiCheat?.();
          break;
        case 'open-auth':
          onOpenAuth?.('login');
          break;
        case 'logout':
          onLogout?.();
          break;
        case 'ping-health': {
          const t0 = performance.now();
          try {
            await apiFetch('/health');
            const ms = Math.max(1, Math.round(performance.now() - t0));
            showToast?.(`Control-Plane operational · ${ms}ms`, 'success');
          } catch {
            showToast?.('Control-Plane unreachable', 'error');
          }
          break;
        }
        case 'about':
          showToast?.('Chernobyl: Recall · UE 5.5.4 · 60Hz Authoritative ENet', 'info');
          break;
        default:
          break;
      }
    },
    [
      account?.id,
      handleStartMatchmaking,
      onLogout,
      onNavigate,
      onOpenAntiCheat,
      onOpenAuth,
      selectedNode,
      showToast,
    ]
  );

  const moveCat = useCallback(
    (d) => {
      setDir(d);
      setCatIndex((i) => clampIndex(i + d, navCategories.length));
      setItemIndex(0);
    },
    [navCategories.length]
  );

  const moveItem = useCallback(
    (d) => {
      setItemIndex((i) => clampIndex(i + d, category.items.length));
    },
    [category.items.length]
  );

  useEffect(() => {
    const el = rootRef.current;
    if (!el) return undefined;
    const io = new IntersectionObserver(
      ([entry]) => {
        onScreen.current = entry.intersectionRatio > 0.5;
      },
      { threshold: 0.5 }
    );
    io.observe(el);
    return () => io.disconnect();
  }, []);

  useEffect(() => {
    const onKey = (e) => {
      if (!onScreen.current || modalOpen) return;
      const tag = document.activeElement?.tagName;
      if (tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT') return;

      const keys = {
        ArrowLeft: () => moveCat(-1),
        ArrowRight: () => moveCat(1),
        ArrowUp: () => moveItem(-1),
        ArrowDown: () => moveItem(1),
        Enter: () => executeItem(activeItem),
        Escape: () => {
          setDir(DEFAULT_CATEGORY_INDEX >= safeCatIndex ? 1 : -1);
          setCatIndex(DEFAULT_CATEGORY_INDEX);
          setItemIndex(0);
        },
      };
      if (keys[e.key]) {
        e.preventDefault();
        keys[e.key]();
      }
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [moveCat, moveItem, executeItem, activeItem, modalOpen, safeCatIndex]);

  const anchorX = isCompactViewport ? '24%' : '50%';

  return (
    <div
      ref={rootRef}
      data-testid="xmb-home"
      className="playstation-root relative z-10 h-dvh w-full select-none overflow-hidden text-white"
    >

      {/* Quiet minimal top bar — unboxed typography, zero pills, zero neon chrome */}
      <header className="draggable relative z-20 flex items-center justify-between gap-8 px-7 py-5 sm:px-9">
        <div className="flex items-center gap-6 min-w-0">
          <span className="text-[13.5px] font-semibold tracking-tight text-white xmb-text-shadow whitespace-nowrap shrink-0">
            Chernobyl: Recall
          </span>
          <nav
            aria-label="Quick Sections"
            className="no-drag hidden md:flex items-center gap-5 text-[13px] text-white/65"
          >
            <button
              type="button"
              onClick={() => onNavigate?.('nodes')}
              className="hover:text-white transition-colors whitespace-nowrap shrink-0 xmb-text-shadow focus-visible:outline-none focus-visible:underline"
            >
              Servers
            </button>
            <button
              type="button"
              onClick={() => onNavigate?.('loadout')}
              className="hover:text-white transition-colors whitespace-nowrap shrink-0 xmb-text-shadow focus-visible:outline-none focus-visible:underline"
            >
              Loadout
            </button>
            <button
              type="button"
              onClick={() => onNavigate?.('clans')}
              className="hover:text-white transition-colors whitespace-nowrap shrink-0 xmb-text-shadow focus-visible:outline-none focus-visible:underline"
            >
              Clans
            </button>
            <button
              type="button"
              onClick={() => onNavigate?.('comms')}
              className="hover:text-white transition-colors whitespace-nowrap shrink-0 xmb-text-shadow focus-visible:outline-none focus-visible:underline"
            >
              Comms
            </button>
          </nav>
        </div>

        <div className="no-drag flex items-center gap-4 text-[13px] text-white/85 shrink-0">
          <span className="xmb-mono text-[12.5px] text-white/70 xmb-text-shadow whitespace-nowrap">
            {clockText}
          </span>
          <span aria-hidden="true" className="text-white/35">
            ·
          </span>
          {account ? (
            <button
              type="button"
              onClick={onLogout}
              className="font-medium text-white hover:text-white/80 transition-colors whitespace-nowrap xmb-text-shadow focus-visible:outline-none focus-visible:underline"
            >
              {account.clan_tag ? `[${account.clan_tag}] ` : ''}
              {account.callsign}
            </button>
          ) : (
            <button
              type="button"
              onClick={() => onOpenAuth?.('login')}
              className="font-medium text-white underline-offset-4 hover:underline transition-opacity whitespace-nowrap xmb-text-shadow focus-visible:outline-none focus-visible:underline"
            >
              Sign in
            </button>
          )}
          {typeof window !== 'undefined' && Boolean(window.electronAPI?.windowControl) && (
            <div className="flex items-center gap-0.5 pl-2 border-l border-white/15">
              <button
                type="button"
                onClick={() => sendWinAction('minimize')}
                aria-label="Minimize window"
                className="h-7 w-7 flex items-center justify-center rounded text-white/65 hover:text-white hover:bg-white/10 transition-colors"
              >
                <Subtract size={14} />
              </button>
              <button
                type="button"
                onClick={() => sendWinAction('maximize')}
                aria-label="Maximize window"
                className="h-7 w-7 flex items-center justify-center rounded text-white/65 hover:text-white hover:bg-white/10 transition-colors"
              >
                <Maximize size={12} />
              </button>
              <button
                type="button"
                onClick={() => sendWinAction('close')}
                aria-label="Close window"
                className="h-7 w-7 flex items-center justify-center rounded text-white/65 hover:text-white hover:bg-red-500/80 transition-colors"
              >
                <Close size={14} />
              </button>
            </div>
          )}
        </div>
      </header>

      {/* Main XMB stage */}
      <main className="relative z-10 flex-1">
        {/* Horizontal category rail — centered like a navbar, the row moves */}
        <div
          role="tablist"
          aria-label="Launcher Categories"
          className="absolute"
          style={{ left: anchorX, top: `calc(${BAR_Y} - 32px)` }}
        >
          <motion.div
            className="flex"
            style={{ willChange: 'transform' }}
            animate={{ transform: `translateX(${-(safeCatIndex + 0.5) * STEP}px)` }}
            transition={{ duration: step, ease: EASE_POS }}
          >
            {navCategories.map(({ id, label, icon }, i) => {
              const isActive = i === safeCatIndex;
              return (
                <button
                  key={id}
                  type="button"
                  role="tab"
                  aria-label={label}
                  aria-selected={isActive}
                  onClick={() => {
                    if (i !== safeCatIndex) setDir(i > safeCatIndex ? 1 : -1);
                    setCatIndex(i);
                    setItemIndex(0);
                  }}
                  className="flex flex-col items-center gap-2 outline-none focus-visible:ring-2 focus-visible:ring-white/60 rounded-sm cursor-pointer"
                  style={{ width: STEP }}
                >
                  <motion.span
                    className="block"
                    animate={{ transform: `scale(${isActive ? 1.25 : 0.82})` }}
                    transition={{ duration: step, ease: EASE_SCALE }}
                  >
                    <Icon
                      name={icon}
                      className="h-9 w-9 transition-opacity duration-150"
                        style={{
                          opacity: isActive ? 1 : 0.48,
                          filter: isActive
                            ? 'drop-shadow(0 0 14px rgba(255,255,255,0.88)) drop-shadow(0 2px 4px rgba(0,0,0,0.5))'
                            : 'drop-shadow(0 2px 4px rgba(0,0,0,0.45))',
                        }}
                    />
                  </motion.span>
                  <motion.span
                    animate={{ opacity: isActive ? 1 : 0 }}
                    transition={{ duration: XMB_STEP, ease: EASE_FADE }}
                    className="text-[11.5px] font-medium xmb-text-shadow whitespace-nowrap"
                  >
                    {label}
                  </motion.span>
                </button>
              );
            })}
          </motion.div>
        </div>

        {/* Vertical item column crossing the bar at the anchor */}
        <div
          role="menu"
          aria-label={`${category.label} items`}
          className="absolute"
          style={{ left: anchorX, top: BAR_Y }}
        >
          {/*
           * The liquid pill: parked at the selection slot, FOREVER.
           * Items flow beneath it — the real XMB's fixed-focus model, zero layout animation.
           */}
          <span
            aria-hidden="true"
            className="liquid-glass pointer-events-none absolute rounded-full"
            style={{
              left: -SLOT_W / 2,
              top: ITEM_DROP - SLOT_H / 2,
              width: SLOT_W,
              height: SLOT_H,
            }}
          />

          {/* Hard cut + direction-aware drift on category change — no exit clone pileup */}
          <motion.div
            key={category.id}
            initial={{ opacity: 0.25, transform: `translateX(${dir * 20}px)` }}
            animate={{ opacity: 1, transform: 'translateX(0px)' }}
            transition={{ duration: 0.18, ease: EASE_FADE }}
            className="absolute left-0 top-0"
            style={{ willChange: 'transform, opacity' }}
          >
            {category.items.map((item, i) => {
              const isActive = i === safeItemIndex;
              const y =
                i < safeItemIndex
                  ? -ABOVE_GAP - (safeItemIndex - 1 - i) * ABOVE_ROW
                  : i === safeItemIndex
                    ? ITEM_DROP
                    : ITEM_DROP + BELOW_EXTRA + (i - safeItemIndex) * ITEM_ROW;

              return (
                <motion.button
                  key={item.id}
                  type="button"
                  role="menuitem"
                  aria-current={isActive ? 'true' : undefined}
                  onClick={() => (isActive ? executeItem(item) : setItemIndex(i))}
                  animate={{
                    transform: `translateY(${y - SLOT_H / 2}px)`,
                    opacity: isActive ? 1 : 0.7,
                  }}
                  transition={{
                    transform: { duration: step, ease: EASE_POS },
                    opacity: { duration: XMB_STEP, ease: EASE_FADE },
                  }}
                  className="absolute flex items-start gap-4 whitespace-nowrap text-left outline-none focus-visible:ring-2 focus-visible:ring-white/60 rounded-sm cursor-pointer"
                  style={{ left: -SLOT_W / 2, willChange: 'transform, opacity' }}
                >
                  <span
                    className="relative flex shrink-0 items-center justify-center"
                    style={{ width: SLOT_W, height: SLOT_H }}
                  >
                    <motion.span
                      animate={{ transform: `scale(${isActive ? 1 : 0.95})` }}
                      transition={{ duration: step, ease: EASE_SCALE }}
                      className="relative block"
                    >
                      <Icon
                        name={item.icon}
                        className="h-6 w-6"
                        style={{
                          opacity: isActive ? 1 : 0.65,
                          filter: 'drop-shadow(0 1px 3px rgba(0,0,0,0.5))',
                        }}
                      />
                    </motion.span>
                  </span>

                  <span className="flex flex-col pt-[9px]">
                    <motion.span
                      animate={{ transform: `scale(${isActive ? 1 : 0.85})` }}
                      transition={{ duration: step, ease: EASE_SCALE }}
                      className={`block origin-left text-[18px] leading-tight xmb-text-shadow ${
                        isActive ? 'font-medium text-white' : 'text-white/80'
                      }`}
                      style={
                        isActive
                          ? {
                              textShadow:
                                '0 0 16px rgba(255,255,255,0.82), 0 1px 4px rgba(0,0,0,0.6)',
                            }
                          : undefined
                      }
                    >
                      {item.title}
                    </motion.span>

                    {/* The PSP detail: hairline + subtitle, only under the selection */}
                    <AnimatePresence>
                      {isActive && (
                        <motion.span
                          initial={{ opacity: 0 }}
                          animate={{ opacity: 1 }}
                          exit={{ opacity: 0, transition: { duration: 0.08 } }}
                          transition={{ duration: XMB_STEP, ease: EASE_FADE, delay: 0.04 }}
                          className="flex flex-col gap-1.5 pt-1.5"
                        >
                          <span
                            className="h-px w-[min(260px,48vw)] sm:w-[min(260px,24vw)]"
                            style={{
                              background:
                                'linear-gradient(to right, rgba(255,255,255,0.95), rgba(255,255,255,0))',
                            }}
                          />
                          <span className="max-w-[calc(100vw-156px)] sm:max-w-none truncate text-[12px] text-white/90 xmb-text-shadow">
                            {item.subtitle}
                          </span>
                        </motion.span>
                      )}
                    </AnimatePresence>
                  </span>
                </motion.button>
              );
            })}
          </motion.div>
        </div>
      </main>

      {/* Quiet bottom strip — context on left, authentic PlayStation glyph hints on right */}
      <footer className="relative z-20 flex flex-wrap items-end justify-between gap-4 px-7 py-5 sm:px-9">
        <div className="flex flex-col gap-0.5">
          <span className="text-[14px] font-medium text-white xmb-text-shadow">
            {mmActive
              ? `Searching for match · ${mmElapsed}`
              : `${category.label} · ${activeItem.title}`}
          </span>
          <span className="text-[12px] text-white/65 xmb-text-shadow">
            {mmActive
              ? `EU Central · position #${mmPosition}`
              : 'Categories across, items down · arrow keys or click'}
          </span>
        </div>

        <div className="flex items-center gap-5 text-[12px] text-white/75 xmb-text-shadow">
          {mmActive && (
            <button
              type="button"
              onClick={handleCancelQueue}
              className="font-medium text-white underline-offset-4 hover:underline"
            >
              Cancel search
            </button>
          )}
          <button
            type="button"
            onClick={() => executeItem(activeItem)}
            className="inline-flex items-center gap-1.5 text-white/90 hover:text-white transition-colors"
          >
            <CrossGlyph className="h-3.5 w-3.5" aria-hidden="true" />
            <span>Open</span>
          </button>
          <button
            type="button"
            onClick={() => {
              setDir(DEFAULT_CATEGORY_INDEX >= safeCatIndex ? 1 : -1);
              setCatIndex(DEFAULT_CATEGORY_INDEX);
              setItemIndex(0);
            }}
            className="inline-flex items-center gap-1.5 text-white/70 hover:text-white transition-colors"
          >
            <CircleGlyph className="h-3.5 w-3.5" aria-hidden="true" />
            <span>Center</span>
          </button>
          <span className="hidden sm:inline xmb-mono text-[11.5px] text-white/55">
            {String(safeCatIndex + 1).padStart(2, '0')} / {String(navCategories.length).padStart(2, '0')}
          </span>
        </div>
      </footer>
    </div>
  );
}
