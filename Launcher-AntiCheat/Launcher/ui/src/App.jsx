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
import SignatureSplash from './components/SignatureSplash';
import PlayPage from './pages/PlayPage';
import ZoneNodesPage from './pages/ZoneNodesPage';
import LoadoutPage from './pages/LoadoutPage';
import ShopPage from './pages/ShopPage';
import ClansPage from './pages/ClansPage';
import RankingPage from './pages/RankingPage';
import CommsPage from './pages/CommsPage';
import SettingsPage from './pages/SettingsPage';

const BACKGROUNDS = [
  './assets/wallpaper.jpg',
  './assets/bg_2.jpg',
  './assets/bg_3.jpg',
  './assets/bg_4.jpg',
];

const PAGES = {
  play: PlayPage,
  nodes: ZoneNodesPage,
  loadout: LoadoutPage,
  shop: ShopPage,
  clans: ClansPage,
  ranking: RankingPage,
  comms: CommsPage,
  settings: SettingsPage,
};

export default function App() {
  const [activeTab, setActiveTab] = useState('play');
  const [sessionToken, setSessionToken] = useState(() => getSessionToken());
  const [account, setAccount] = useState(null);
  const [selectedNode, setSelectedNode] = useState(null);

  const [authModal, setAuthModal] = useState({ open: false, mode: 'login' });
  const [antiCheatOpen, setAntiCheatOpen] = useState(false);
  const [splashDone, setSplashDone] = useState(false);

  const [bgIndex, setBgIndex] = useState(0);
  const [settings, setSettings] = useState(() => loadSettings());
  const [toast, setToast] = useState(null);
  const toastTimerRef = useRef(null);
  const canvasRef = useRef(null);

  const showToast = useCallback((message, type = 'info') => {
    if (!message) return;
    setToast({ message, type, id: Date.now() });
    if (toastTimerRef.current) clearTimeout(toastTimerRef.current);
    toastTimerRef.current = setTimeout(() => {
      setToast(null);
    }, 3600);
  }, []);

  useEffect(() => {
    return () => {
      if (toastTimerRef.current) clearTimeout(toastTimerRef.current);
    };
  }, []);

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
  }, [refreshAccount]);

  // Listen for settings updates from SettingsPage
  useEffect(() => {
    const syncSettings = () => setSettings(loadSettings());
    window.addEventListener('storage', syncSettings);
    window.addEventListener('cr-settings-updated', syncSettings);
    return () => {
      window.removeEventListener('storage', syncSettings);
      window.removeEventListener('cr-settings-updated', syncSettings);
    };
  }, []);

  // Background slideshow (respects prefers-reduced-motion and settings.bgSlideshow)
  useEffect(() => {
    const reduced = window.matchMedia?.('(prefers-reduced-motion: reduce)')?.matches;
    if (reduced || !settings.bgSlideshow) return undefined;
    const interval = setInterval(() => {
      setBgIndex((prev) => (prev + 1) % BACKGROUNDS.length);
    }, 12000);
    return () => clearInterval(interval);
  }, [settings.bgSlideshow]);

  // Subtle snow / ash particle canvas (respects prefers-reduced-motion and settings.snowEffect)
  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return undefined;

    const reduced = window.matchMedia?.('(prefers-reduced-motion: reduce)')?.matches;
    if (reduced || !settings.snowEffect) {
      const ctx = canvas.getContext('2d');
      ctx?.clearRect(0, 0, canvas.width, canvas.height);
      return undefined;
    }

    const ctx = canvas.getContext('2d');
    if (!ctx) return undefined;

    let animId = 0;
    const resize = () => {
      canvas.width = window.innerWidth;
      canvas.height = window.innerHeight;
    };
    resize();
    window.addEventListener('resize', resize);

    // 3 depth layers: crisp far snow, drifting mid snow, and sparse subtle radiation ash motes
    const particles = Array.from({ length: 58 }, (_, i) => {
      const layer = i < 24 ? 0 : i < 48 ? 1 : 2;
      const isEmber = layer === 2 && i % 2 === 0;
      return {
        x: Math.random() * canvas.width,
        y: Math.random() * canvas.height,
        r: layer === 0 ? Math.random() * 0.9 + 0.5 : layer === 1 ? Math.random() * 1.4 + 0.9 : Math.random() * 1.8 + 1.2,
        speedY: layer === 0 ? 0.22 + Math.random() * 0.22 : layer === 1 ? 0.48 + Math.random() * 0.35 : 0.35 + Math.random() * 0.4,
        drift: (Math.random() - 0.5) * 0.22,
        phase: Math.random() * Math.PI * 2,
        freq: 0.0006 + Math.random() * 0.0009,
        amp: layer === 0 ? 0.18 : layer === 1 ? 0.45 : 0.7,
        alpha: layer === 0 ? 0.14 + Math.random() * 0.12 : layer === 1 ? 0.22 + Math.random() * 0.18 : 0.18 + Math.random() * 0.16,
        isEmber,
      };
    });

    const tick = (t) => {
      ctx.clearRect(0, 0, canvas.width, canvas.height);
      const wind = Math.sin(t * 0.00025) * 0.28;
      for (const p of particles) {
        const sway = Math.sin(t * p.freq + p.phase) * p.amp;
        p.x += p.drift + wind + sway * 0.35;
        p.y += p.speedY;

        if (p.y > canvas.height + 6) {
          p.y = -6;
          p.x = Math.random() * canvas.width;
        }
        if (p.x > canvas.width + 6) p.x = -6;
        if (p.x < -6) p.x = canvas.width + 6;

        // Soft fade near top & bottom edges
        const edgeFade = Math.min(1, p.y / 60, (canvas.height - p.y) / 80);
        const a = Math.max(0, p.alpha * edgeFade);

        if (p.isEmber) {
          const grad = ctx.createRadialGradient(p.x, p.y, 0, p.x, p.y, p.r * 2.4);
          grad.addColorStop(0, `rgba(192, 132, 252, ${a})`);
          grad.addColorStop(1, 'rgba(115, 3, 247, 0)');
          ctx.fillStyle = grad;
          ctx.beginPath();
          ctx.arc(p.x, p.y, p.r * 2.4, 0, Math.PI * 2);
          ctx.fill();
        } else {
          ctx.beginPath();
          ctx.arc(p.x, p.y, p.r, 0, Math.PI * 2);
          ctx.fillStyle = `rgba(226, 232, 240, ${a})`;
          ctx.fill();
        }
      }
      animId = window.requestAnimationFrame(tick);
    };
    animId = window.requestAnimationFrame(tick);

    return () => {
      window.cancelAnimationFrame(animId);
      window.removeEventListener('resize', resize);
    };
  }, [settings.snowEffect]);

  const handleOpenAuth = useCallback((mode = 'login') => {
    setAuthModal({ open: true, mode });
  }, []);

  const handleAuthSuccess = useCallback(
    (nextAccount, nextToken) => {
      setSessionToken(nextToken);
      setAccount(nextAccount);
      showToast(`AUTHENTICATED: ${nextAccount?.callsign || 'STALKER'}`, 'success');
    },
    [showToast]
  );

  const handleLogout = useCallback(() => {
    persistSessionToken('');
    setSessionToken('');
    setAccount(null);
    showToast('Signed out of Zone Control-Plane.', 'info');
  }, [showToast]);

  const ActivePage = PAGES[activeTab] || PlayPage;

  const toastBorder =
    toast?.type === 'error'
      ? 'border-red-500/50 text-red-200'
      : toast?.type === 'success'
        ? 'border-sky-400/50 text-sky-200'
        : 'border-[#C084FC]/45 text-gray-100';

  return (
    <div className="relative w-screen h-screen overflow-hidden bg-[#09090D] text-white flex flex-col">
      {/* Background Slideshow */}
      <div className="pointer-events-none fixed inset-0 z-0 overflow-hidden" aria-hidden="true">
        {BACKGROUNDS.map((src, idx) => (
          <img
            key={src}
            src={src}
            alt=""
            className={`absolute inset-0 w-full h-full object-cover transition-opacity duration-1000 ${
              idx === bgIndex ? 'opacity-60' : 'opacity-0'
            }`}
          />
        ))}
        {/* Subtle Vignette Scrim (lets Zone artwork breathe) */}
        <div className="absolute inset-0 bg-gradient-to-b from-[#09090D]/50 via-[#09090D]/20 to-[#09090D]/65" />
        <div className="absolute inset-0 bg-[radial-gradient(circle_at_top_right,rgba(115,3,247,0.06),transparent_55%)]" />
      </div>

      {/* Subtle Snow / Ash Canvas */}
      <canvas
        ref={canvasRef}
        aria-hidden="true"
        className="pointer-events-none fixed inset-0 z-[1]"
      />

      {/* Top Navigation */}
      <TopBar
        activeTab={activeTab}
        onSelectTab={setActiveTab}
        account={account}
        onOpenAuth={handleOpenAuth}
        onLogout={handleLogout}
        onOpenAntiCheat={() => setAntiCheatOpen(true)}
      />

      {/* Main Full-Screen Page Container */}
      <main className="relative z-10 flex-1 min-h-0 overflow-y-auto custom-scrollbar">
        <div key={activeTab} className="page-enter h-full">
          <ActivePage
            account={account}
            sessionToken={sessionToken}
            selectedNode={selectedNode}
            setSelectedNode={setSelectedNode}
            onNavigate={setActiveTab}
            onOpenAuth={handleOpenAuth}
            onRefreshAccount={refreshAccount}
            showToast={showToast}
          />
        </div>
      </main>

      {/* Bottom Toast Status Bar */}
      {toast && (
        <div
          key={toast.id}
          role="status"
          aria-live="polite"
          className="toast-enter fixed bottom-4 left-1/2 z-40 pointer-events-none"
        >
          <div
            className={`glass-panel px-4 py-2 rounded-[2px] border text-xs font-semibold tracking-wider uppercase shadow-2xl ${toastBorder}`}
          >
            {toast.message}
          </div>
        </div>
      )}

      {/* Animated Signature Splash on Cold Boot */}
      {!splashDone && (
        <SignatureSplash text="Chernobyl" onComplete={() => setSplashDone(true)} />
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
