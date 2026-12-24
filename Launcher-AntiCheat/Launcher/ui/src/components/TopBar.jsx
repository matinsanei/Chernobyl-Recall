import React from 'react';
import { Close, Maximize, Subtract } from '@carbon/icons-react';
import { sendWinAction } from '../api/client';

const NAV_TABS = [
  { id: 'home', label: 'XMB' },
  { id: 'nodes', label: 'Servers' },
  { id: 'loadout', label: 'Loadout' },
  { id: 'shop', label: 'Blueprints' },
  { id: 'clans', label: 'Clans' },
  { id: 'ranking', label: 'Ranking' },
  { id: 'comms', label: 'Comms' },
  { id: 'settings', label: 'Settings' },
];

export default function TopBar({
  activeTab,
  onSelectTab,
  account,
  onOpenAuth,
  onLogout,
}) {
  const clanTag = account?.clan_tag ? `[${account.clan_tag}] ` : '';
  const isElectron = typeof window !== 'undefined' && Boolean(window.electronAPI?.windowControl);

  return (
    <header className="draggable relative z-30 h-14 w-full shrink-0 border-b border-white/[0.1] bg-[#10130f]/58 backdrop-blur-xl px-5 sm:px-8 flex items-center justify-between gap-6">
      {/* Zone 1: Single-line Brand wordmark returning to XMB Home */}
      <button
        type="button"
        onClick={() => onSelectTab('home')}
        className="no-drag text-[13.5px] font-semibold tracking-tight text-white hover:text-white/80 transition-colors whitespace-nowrap shrink-0 focus-visible:outline-none focus-visible:underline"
      >
        Chernobyl: Recall
      </button>

      {/* Zone 2: Clean single-line navigation links */}
      <nav
        className="no-drag flex items-center gap-5 sm:gap-6 overflow-x-auto no-scrollbar"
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
              className={`relative py-4 text-[13px] font-medium whitespace-nowrap shrink-0 transition-colors focus-visible:outline-none focus-visible:underline ${
                isActive ? 'text-white' : 'text-white/55 hover:text-white'
              }`}
            >
              {tab.label}
              {isActive && (
                <span
                  aria-hidden="true"
                  className="absolute bottom-0 left-0 right-0 h-[2px] bg-[#d9b85c]"
                />
              )}
            </button>
          );
        })}
      </nav>

      {/* Zone 3: Single primary account action + Electron window controls */}
      <div className="no-drag flex items-center gap-3 shrink-0">
        {account ? (
          <button
            type="button"
            onClick={onLogout}
            className="text-[13px] font-medium text-white/85 hover:text-white transition-colors whitespace-nowrap shrink-0 focus-visible:outline-none focus-visible:underline"
            title="Sign out"
          >
            {clanTag}
            {account.callsign} · Sign out
          </button>
        ) : (
          <button
            type="button"
            onClick={() => onOpenAuth('login')}
            className="btn-primary btn-small"
          >
            Sign in
          </button>
        )}

        {isElectron && (
          <div className="flex items-center gap-0.5 pl-2 border-l border-white/10">
            <button
              type="button"
              onClick={() => sendWinAction('minimize')}
              aria-label="Minimize window"
              className="h-7 w-7 flex items-center justify-center rounded text-white/60 hover:text-white hover:bg-white/10 transition-colors"
            >
              <Subtract size={14} />
            </button>
            <button
              type="button"
              onClick={() => sendWinAction('maximize')}
              aria-label="Maximize window"
              className="h-7 w-7 flex items-center justify-center rounded text-white/60 hover:text-white hover:bg-white/10 transition-colors"
            >
              <Maximize size={12} />
            </button>
            <button
              type="button"
              onClick={() => sendWinAction('close')}
              aria-label="Close window"
              className="h-7 w-7 flex items-center justify-center rounded text-white/60 hover:text-white hover:bg-red-500/80 transition-colors"
            >
              <Close size={14} />
            </button>
          </div>
        )}
      </div>
    </header>
  );
}
