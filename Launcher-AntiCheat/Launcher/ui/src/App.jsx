import React, { useCallback, useEffect, useRef, useState } from 'react';
import {
  apiFetch,
  getSessionToken,
  loadSettings,
  setSessionToken as persistSessionToken,
} from './api/client';
import TopBar from './components/TopBar';
import AuthModal from './components/AuthModal';
import AntiCheatModal from './components/AntiCheatModal';
import XmbBackdrop from './playstation/XmbBackdrop';
import XmbMenu from './playstation/XmbMenu';
import ZoneNodesPage from './pages/ZoneNodesPage';
import LoadoutPage from './pages/LoadoutPage';
import ShopPage from './pages/ShopPage';
import ClansPage from './pages/ClansPage';
import RankingPage from './pages/RankingPage';
import CommsPage from './pages/CommsPage';
import SettingsPage from './pages/SettingsPage';

const SUB_PAGES = {
  nodes: ZoneNodesPage,
  loadout: LoadoutPage,
  shop: ShopPage,
  clans: ClansPage,
  ranking: RankingPage,
  comms: CommsPage,
  settings: SettingsPage,
};

function resolveInitialTab() {
  try {
    const hash = window.location.hash.replace(/^#/, '').trim().toLowerCase();
    if (hash && SUB_PAGES[hash]) return hash;
  } catch {
    // ignore
  }
  return 'home';
}

function resolveInitialAuthModal() {
  try {
    const hash = window.location.hash.replace(/^#/, '').trim().toLowerCase();
    if (hash === 'login') return { open: true, mode: 'login' };
    if (hash === 'register') return { open: true, mode: 'register' };
  } catch {
    // ignore
  }
  return { open: false, mode: 'login' };
}

export default function App() {
  const [activeTab, setActiveTab] = useState(resolveInitialTab);
  const [sessionToken, setSessionToken] = useState(() => getSessionToken());
  const [account, setAccount] = useState(null);
  const [selectedNode, setSelectedNode] = useState(null);

  const [authModal, setAuthModal] = useState(resolveInitialAuthModal);
  const [antiCheatOpen, setAntiCheatOpen] = useState(false);

  const [toast, setToast] = useState(null);
  const toastTimerRef = useRef(null);

  const showToast = useCallback((message, type = 'info') => {
    if (!message) return;
    setToast({ message, type, id: Date.now() });
    if (toastTimerRef.current) clearTimeout(toastTimerRef.current);
    toastTimerRef.current = setTimeout(() => {
      setToast(null);
    }, 3400);
  }, []);

  useEffect(() => {
    return () => {
      if (toastTimerRef.current) clearTimeout(toastTimerRef.current);
    };
  }, []);

  const navigate = useCallback((tab) => {
    const next = tab === 'play' || !tab ? 'home' : tab;
    setActiveTab(next);
    try {
      const targetUrl = next === 'home' ? window.location.pathname : `${window.location.pathname}#${next}`;
      window.history.replaceState(null, '', targetUrl);
    } catch {
      // ignore history errors in sandboxed iframes
    }
  }, []);

  useEffect(() => {
    const onHashChange = () => {
      setActiveTab(resolveInitialTab());
      const nextAuth = resolveInitialAuthModal();
      if (nextAuth.open) {
        setAuthModal(nextAuth);
      }
    };
    window.addEventListener('hashchange', onHashChange);
    return () => window.removeEventListener('hashchange', onHashChange);
  }, []);

  // Allow Escape to return from any sub-page back to the PlayStation XMB home
  useEffect(() => {
    if (activeTab === 'home') return undefined;
    const onKeyDown = (e) => {
      if (e.key !== 'Escape' || authModal.open || antiCheatOpen) return;
      const tag = document.activeElement?.tagName;
      if (tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT') return;
      navigate('home');
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [activeTab, authModal.open, antiCheatOpen, navigate]);

  const refreshAccount = useCallback(async (tokenOverride) => {
    const tok = tokenOverride !== undefined ? tokenOverride : getSessionToken();
    if (!tok) {
      setAccount(null);
      return null;
    }
    try {
      const me = await apiFetch('/api/auth/me');
      setAccount(me);
      return me;
    } catch {
      persistSessionToken('');
      setSessionToken('');
      setAccount(null);
      return null;
    }
  }, []);

  useEffect(() => {
    refreshAccount();
    loadSettings();
  }, [refreshAccount]);

  const handleOpenAuth = useCallback((mode = 'login') => {
    setAuthModal({ open: true, mode });
  }, []);

  const handleAuthSuccess = useCallback(
    (nextAccount, nextToken) => {
      setSessionToken(nextToken);
      setAccount(nextAccount);
      showToast(`Signed in as ${nextAccount?.callsign || 'Stalker'}`, 'success');
    },
    [showToast]
  );

  const handleLogout = useCallback(() => {
    persistSessionToken('');
    setSessionToken('');
    setAccount(null);
    showToast('Signed out', 'info');
  }, [showToast]);

  const isHome = activeTab === 'home' || !SUB_PAGES[activeTab];
  const ActiveSubPage = SUB_PAGES[activeTab];

  return (
    <div className="relative w-screen h-dvh overflow-hidden bg-[#121511] text-white flex flex-col">
      <XmbBackdrop dimmed={!isHome} />

      {isHome ? (
        <XmbMenu
          account={account}
          sessionToken={sessionToken}
          selectedNode={selectedNode}
          onNavigate={navigate}
          onOpenAuth={handleOpenAuth}
          onLogout={handleLogout}
          onOpenAntiCheat={() => setAntiCheatOpen(true)}
          showToast={showToast}
          modalOpen={authModal.open || antiCheatOpen}
        />
      ) : (
        <>
          <TopBar
            activeTab={activeTab}
            onSelectTab={navigate}
            account={account}
            onOpenAuth={handleOpenAuth}
            onLogout={handleLogout}
          />
          <main className="relative z-10 flex-1 min-h-0 overflow-y-auto custom-scrollbar">
            <div key={activeTab} className="page-enter min-h-full">
              <ActiveSubPage
                account={account}
                sessionToken={sessionToken}
                selectedNode={selectedNode}
                setSelectedNode={setSelectedNode}
                onNavigate={navigate}
                onOpenAuth={handleOpenAuth}
                onRefreshAccount={refreshAccount}
                showToast={showToast}
              />
            </div>
          </main>
        </>
      )}

      {/* Subtle status toast */}
      {toast && (
        <div
          key={toast.id}
          role="status"
          aria-live="polite"
          className="toast-enter fixed bottom-16 left-1/2 z-40 pointer-events-none"
        >
          <div className="px-4 py-2 rounded-full text-[12.5px] font-medium tracking-normal shadow-xl border bg-[#131712]/88 border-white/20 text-white backdrop-blur-md">
            {toast.message}
          </div>
        </div>
      )}

      {/* Modals */}
      <AuthModal
        isOpen={authModal.open}
        initialMode={authModal.mode}
        onClose={() => setAuthModal((prev) => ({ ...prev, open: false }))}
        onSuccess={handleAuthSuccess}
      />

      <AntiCheatModal
        isOpen={antiCheatOpen}
        sessionToken={sessionToken}
        onClose={() => setAntiCheatOpen(false)}
        onOpenAuth={handleOpenAuth}
      />
    </div>
  );
}
