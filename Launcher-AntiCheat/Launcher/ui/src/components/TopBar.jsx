import React from 'react';
import {
  Close,
  Login,
  Logout,
  Maximize,
  Security,
  Subtract,
} from '@carbon/icons-react';
import { sendWinAction } from '../api/client';

const NAV_TABS = [
  { id: 'play', label: 'PLAY' },
  { id: 'nodes', label: 'ZONE NODES' },
  { id: 'loadout', label: 'LOADOUT' },
  { id: 'shop', label: 'SHOP' },
  { id: 'clans', label: 'CLANS' },
  { id: 'ranking', label: 'RANKING' },
  { id: 'comms', label: 'COMMS' },
  { id: 'settings', label: 'SETTINGS' },
];

export default function TopBar({
  activeTab,
  onSelectTab,
  account,
  onOpenAuth,
  onLogout,
  onOpenAntiCheat,
}) {
  const clanTag = account?.clan_tag ? `[${account.clan_tag}] ` : '';

  return (
    <header className="draggable relative z-30 h-16 w-full shrink-0 border-b border-white/10 bg-[#09090D]/85 backdrop-blur-xl px-4 flex items-center justify-between gap-2">
      {/* Left: Brand */}
      <div className="no-drag flex items-center gap-2.5 shrink-0">
        <button
          type="button"
          onClick={() => onSelectTab('play')}
          className="flex items-center gap-2.5 focus:outline-none group"
          aria-label="Chernobyl Recall Home"
        >
          <img
            src="./assets/logo.png"
            alt="Chernobyl: Recall"
            className="h-10 w-10 object-contain drop-shadow-[0_0_14px_rgba(115,3,247,0.65)] transition-transform duration-200 group-hover:scale-105"
          />
          <div className="inline-flex items-stretch border-2 border-white/90 rounded-[2px] overflow-hidden leading-none shadow-[0_0_16px_rgba(115,3,247,0.22)] transition-shadow duration-200 group-hover:shadow-[0_0_22px_rgba(192,132,252,0.45)]">
            <span className="font-rogenz font-normal px-2.5 py-1.5 text-[13px] tracking-[0.12em] text-white bg-black/80 flex items-center">
              CHERNOBYL
            </span>
            <span className="font-rogenz font-normal px-2.5 py-1.5 text-[13px] tracking-[0.12em] text-white bg-[#7303F7] flex items-center">
              RECALL
            </span>
          </div>
        </button>
      </div>

      {/* Center: Navigation Tabs */}
      <nav
        className="no-drag flex items-center h-full gap-0.5 shrink-0"
        aria-label="Primary Navigation"
      >
        {NAV_TABS.map((tab) => {
          const isActive = activeTab === tab.id;
          return (
            <button
              key={tab.id}
              type="button"
              onClick={() => onSelectTab(tab.id)}
              aria-current={isActive ? 'page' : undefined}
              className={`relative h-full px-2 py-2 flex items-center text-[11px] font-bold tracking-[0.07em] uppercase whitespace-nowrap transition-all duration-150 active:scale-[0.97] ${
                isActive
                  ? 'text-white'
                  : 'text-gray-300/80 hover:text-white'
              }`}
            >
              <span>{tab.label}</span>
              {isActive && (
                <span
                  aria-hidden="true"
                  className="tab-indicator-enter absolute bottom-0 left-1 right-1 h-[3px] bg-[#7303F7] shadow-[0_0_12px_#C084FC]"
                />
              )}
            </button>
          );
        })}
      </nav>

      {/* Right: AC Pill, Account & Window Controls */}
      <div className="no-drag flex items-center gap-2 shrink-0">
        <button
          type="button"
          onClick={onOpenAntiCheat}
          className="inline-flex items-center gap-1.5 px-2 py-1 rounded-full bg-sky-500/10 border border-sky-400/35 text-[10px] font-bold tracking-[0.08em] text-sky-200 hover:bg-sky-500/20 hover:border-sky-400/60 transition-colors whitespace-nowrap"
          title="Open Anti-Cheat & Integrity Telemetry"
        >
          <span className="ac-pulse h-1.5 w-1.5 rounded-full bg-sky-400 shadow-[0_0_8px_#38bdf8]" />
          <Security size={12} aria-hidden="true" />
          <span>AC PROTECTED</span>
        </button>

        {account ? (
          <div className="flex items-center gap-1.5">
            <div className="hidden sm:flex items-center gap-1 px-2 py-1 rounded-[2px] bg-white/[0.04] border border-white/10 text-xs whitespace-nowrap">
              <span className="font-bold tracking-wider text-white">
                {clanTag && <span className="text-[#C084FC]">{clanTag}</span>}
                {account.callsign}
              </span>
            </div>
            <button
              type="button"
              onClick={onLogout}
              className="btn-secondary btn-small text-[10px] py-1 px-2 whitespace-nowrap"
              title="Sign out"
            >
              <Logout size={13} aria-hidden="true" />
              <span>LOGOUT</span>
            </button>
          </div>
        ) : (
          <button
            type="button"
            onClick={() => onOpenAuth('login')}
            className="btn-primary btn-small text-[10px] py-1 px-2.5 whitespace-nowrap"
          >
            <Login size={13} aria-hidden="true" />
            <span>LOGIN / REGISTER</span>
          </button>
        )}

        {/* Window Controls */}
        <div className="flex items-center border-l border-white/10 pl-1.5 ml-0.5 gap-0.5">
          <button
            type="button"
            onClick={() => sendWinAction('minimize')}
            aria-label="Minimize window"
            className="h-7 w-7 flex items-center justify-center rounded-[2px] text-gray-400 hover:text-white hover:bg-white/10 transition-colors"
          >
            <Subtract size={14} aria-hidden="true" />
          </button>
          <button
            type="button"
            onClick={() => sendWinAction('maximize')}
            aria-label="Maximize window"
            className="h-7 w-7 flex items-center justify-center rounded-[2px] text-gray-400 hover:text-white hover:bg-white/10 transition-colors"
          >
            <Maximize size={12} aria-hidden="true" />
          </button>
          <button
            type="button"
            onClick={() => sendWinAction('close')}
            aria-label="Close launcher"
            className="h-7 w-7 flex items-center justify-center rounded-[2px] text-gray-400 hover:text-white hover:bg-red-500/80 transition-colors"
          >
            <Close size={14} aria-hidden="true" />
          </button>
        </div>
      </div>
    </header>
  );
}
