import React, { useState, useEffect, useRef, useCallback } from 'react';
import { Locked, Renew, SendAlt, WarningAlt } from '@carbon/icons-react';
import { apiFetch, getWsUrl } from '../api/client';

const DAILY_CONTRACTS = [
  {
    id: 'c1',
    title: 'Pripyat Reconnaissance',
    desc: 'Survive 15 minutes inside the Pripyat inner ring.',
    reward: '+120 MMR · 1,500 ZC',
    progress: 65,
  },
  {
    id: 'c2',
    title: 'Artifact Extraction',
    desc: 'Secure 2 anomalous artifacts before the emission wave.',
    reward: '+85 MMR · 950 ZC',
    progress: 50,
  },
  {
    id: 'c3',
    title: 'Squad Elimination',
    desc: 'Eliminate 3 hostile operators in Squads or Clan War.',
    reward: '+150 MMR · 2,200 ZC',
    progress: 33,
  },
];

function formatMsgTime(ts) {
  try {
    if (!ts) return '--:--:--';
    const d = typeof ts === 'number' ? new Date(ts) : new Date(ts);
    if (Number.isNaN(d.getTime())) return String(ts);
    return d.toLocaleTimeString([], {
      hour12: false,
      hour: '2-digit',
      minute: '2-digit',
      second: '2-digit',
    });
  } catch {
    return '--:--:--';
  }
}

export default function CommsPage({
  account,
  sessionToken,
  setSelectedNode,
  onNavigate,
  onOpenAuth,
  showToast,
}) {
  const hasClan = Boolean(account?.clan_id);
  const [channelType, setChannelType] = useState('GLOBAL');
  const [channelId, setChannelId] = useState('zone-global');

  const [messages, setMessages] = useState([]);
  const [loadingMsgs, setLoadingMsgs] = useState(true);
  const [msgError, setMsgError] = useState('');
  const [wsConnected, setWsConnected] = useState(false);

  const [draft, setDraft] = useState('');
  const [sending, setSending] = useState(false);

  const [servers, setServers] = useState([]);
  const [loadingServers, setLoadingServers] = useState(true);

  const feedRef = useRef(null);
  const wsRef = useRef(null);
  const channelRef = useRef({ type: channelType, id: channelId });

  useEffect(() => {
    channelRef.current = { type: channelType, id: channelId };
  }, [channelType, channelId]);

  const scrollToBottom = useCallback(() => {
    if (feedRef.current) {
      feedRef.current.scrollTop = feedRef.current.scrollHeight;
    }
  }, []);

  const loadMessages = useCallback(async (type, id) => {
    setLoadingMsgs(true);
    setMsgError('');
    try {
      const res = await apiFetch(
        `/api/chat/messages?channel_type=${encodeURIComponent(type)}&channel_id=${encodeURIComponent(id)}&limit=30`
      );
      const list = Array.isArray(res) ? res : res?.messages || [];
      setMessages(list);
    } catch (err) {
      setMessages([]);
      setMsgError(err?.message || 'Radio quiet');
    } finally {
      setLoadingMsgs(false);
    }
  }, []);

  useEffect(() => {
    scrollToBottom();
  }, [messages, scrollToBottom]);

  useEffect(() => {
    loadMessages(channelType, channelId);
  }, [channelType, channelId, loadMessages]);

  useEffect(() => {
    let ws;
    try {
      const wsPath = `/ws/chat?channel_type=${encodeURIComponent(channelType)}&channel_id=${encodeURIComponent(channelId)}`;
      ws = new WebSocket(getWsUrl(wsPath));
      wsRef.current = ws;

      ws.onopen = () => {
        setWsConnected(true);
        ws.send(
          JSON.stringify({
            type: 'subscribe',
            channel_type: channelType,
            channel_id: channelId,
          })
        );
      };

      ws.onmessage = (evt) => {
        try {
          const payload = JSON.parse(evt.data);
          const cur = channelRef.current;
          if (
            !payload.channel_type ||
            (payload.channel_type === cur.type && payload.channel_id === cur.id)
          ) {
            setMessages((prev) => [...prev, payload]);
          }
        } catch {
          // ignore malformed frame
        }
      };

      ws.onerror = () => setWsConnected(false);
      ws.onclose = () => setWsConnected(false);
    } catch {
      setWsConnected(false);
    }

    return () => {
      try {
        ws?.close();
      } catch {
        // ignore close errors
      }
      wsRef.current = null;
    };
  }, [channelType, channelId]);

  const loadServers = useCallback(async () => {
    setLoadingServers(true);
    try {
      const res = await apiFetch('/api/servers/list');
      setServers(Array.isArray(res) ? res : res?.servers || []);
    } catch {
      setServers([]);
    } finally {
      setLoadingServers(false);
    }
  }, []);

  useEffect(() => {
    loadServers();
  }, [loadServers]);

  const switchToGlobal = () => {
    setChannelType('GLOBAL');
    setChannelId('zone-global');
  };

  const switchToClan = () => {
    if (!hasClan) return;
    setChannelType('CLAN');
    setChannelId(account.clan_id);
  };

  const handleTransmit = async (e) => {
    e.preventDefault();
    if (!sessionToken) return;
    const text = draft.trim();
    if (!text) return;

    setSending(true);
    setMsgError('');
    try {
      await apiFetch('/api/chat/send', {
        method: 'POST',
        body: JSON.stringify({
          channel_type: channelType,
          channel_id: channelId,
          sender_id: account?.id,
          callsign: account?.callsign,
          faction: account?.faction || 'Loners',
          content: text,
        }),
      });
      setDraft('');
      if (!wsRef.current || wsRef.current.readyState !== WebSocket.OPEN) {
        setMessages((prev) => [
          ...prev,
          {
            sender_callsign: account?.callsign || 'Guest_Stalker',
            sender_faction: account?.faction || 'Loners',
            content: text,
            timestamp: Date.now(),
          },
        ]);
      }
    } catch (err) {
      setMsgError(`Send failed: ${err?.message || 'Unknown error'}`);
    } finally {
      setSending(false);
    }
  };

  const handleSelectServer = (srv) => {
    const ip = srv.ip || srv.host || srv.server_host || '127.0.0.1';
    const port = Number(srv.port || srv.server_port || 7777);
    setSelectedNode?.({
      ip,
      host: ip,
      port,
      name: srv.name || `${ip}:${port}`,
      zone: srv.zone || srv.map || 'Pripyat',
    });
    showToast?.(`Selected ${srv.name || `${ip}:${port}`}`, 'success');
    onNavigate?.('play');
  };

  return (
    <div className="px-5 sm:px-8 py-7">
      <div className="max-w-6xl mx-auto space-y-6">
        {/* Header */}
        <div className="flex flex-wrap items-end justify-between gap-4">
          <div className="space-y-2">
            <div className="flex items-center gap-3">
              <img
                src="./playstation/xmb/movies.png"
                alt=""
                draggable={false}
                referrerPolicy="no-referrer"
                className="h-7 w-7 object-contain opacity-95"
              />
              <h1 className="text-2xl font-semibold tracking-tight text-white">
                Tactical Radio
              </h1>
            </div>
            <div className="xmb-hairline w-64" />
            <p className="text-[13px] text-white/65">
              Live Zone channels, daily contracts, and active server populations
            </p>
          </div>

          <div className="text-[12.5px] font-mono-tabular">
            <span className={wsConnected ? 'text-emerald-300' : 'text-white/55'}>
              {wsConnected ? 'Live link connected' : 'Offline'}
            </span>
          </div>
        </div>

        {/* 2-Column Frosted Glass Layout */}
        <div className="grid grid-cols-1 lg:grid-cols-12 gap-6 items-start">
          {/* Left 2/3: Live Chat */}
          <section className="lg:col-span-8 xmb-panel rounded-xl flex flex-col overflow-hidden h-[540px]">
            <div className="px-5 py-3.5 border-b border-white/[0.08] flex flex-wrap items-center justify-between gap-3 shrink-0">
              <div className="flex items-center gap-2" role="tablist">
                <button
                  type="button"
                  role="tab"
                  aria-selected={channelType === 'GLOBAL'}
                  onClick={switchToGlobal}
                  className={
                    channelType === 'GLOBAL'
                      ? 'btn-primary btn-small'
                      : 'btn-secondary btn-small'
                  }
                >
                  Global Zone
                </button>
                <button
                  type="button"
                  role="tab"
                  aria-selected={channelType === 'CLAN'}
                  disabled={!hasClan}
                  onClick={switchToClan}
                  title={hasClan ? 'Switch to Clan Radio' : 'Join a clan to unlock Clan Radio'}
                  className={
                    channelType === 'CLAN'
                      ? 'btn-primary btn-small'
                      : 'btn-secondary btn-small'
                  }
                >
                  Clan Radio {account?.clan_tag ? `[${account.clan_tag}]` : ''}
                </button>
              </div>
              <span className="font-mono-tabular text-[12px] text-white/50">
                {channelType === 'GLOBAL' ? '144.800 MHz' : 'Encrypted clan link'}
              </span>
            </div>

            <div
              ref={feedRef}
              className="flex-1 overflow-y-auto custom-scrollbar px-5 py-4 space-y-3 text-[13px]"
            >
              {loadingMsgs ? (
                <div className="text-white/55">Scanning frequency...</div>
              ) : messages.length === 0 ? (
                <div className="text-white/50">
                  {msgError
                    ? `Radio quiet (${msgError})`
                    : 'No recent transmissions on this channel.'}
                </div>
              ) : (
                messages.map((m, i) => {
                  const msgTime = m.timestamp || m.created_at;
                  const msgCallsign = m.sender_callsign || m.callsign || 'Stalker';
                  const msgFaction = m.sender_faction || m.faction;
                  const msgContent = m.content ?? m.message ?? m.text ?? '';
                  return (
                    <div
                      key={m.id || `${msgTime}-${i}`}
                      className="border-b border-white/[0.06] pb-2.5 leading-relaxed"
                    >
                      <span className="font-mono-tabular text-[11.5px] text-white/45 mr-2.5">
                        {formatMsgTime(msgTime)}
                      </span>
                      <span className="font-semibold text-[#e5c876] mr-1.5">
                        {msgCallsign}
                      </span>
                      {msgFaction && (
                        <span className="text-[11.5px] text-white/50 mr-2">
                          ({msgFaction})
                        </span>
                      )}
                      <span className="text-white/90 break-words">{msgContent}</span>
                    </div>
                  );
                })
              )}
            </div>

            {msgError && messages.length > 0 && (
              <div className="px-5 py-2 bg-rose-500/15 border-t border-rose-400/30 text-xs text-rose-200 flex items-center gap-2">
                <WarningAlt size={14} />
                <span>{msgError}</span>
              </div>
            )}

            <form
              onSubmit={handleTransmit}
              className="p-4 border-t border-white/[0.08] bg-black/20 shrink-0"
            >
              {!sessionToken ? (
                <div className="flex items-center justify-between gap-3">
                  <div className="flex items-center gap-2 text-[13px] text-white/75">
                    <Locked size={14} className="text-[#e5c876]" />
                    <span>Sign in to transmit on Zone radio channels</span>
                  </div>
                  <button
                    type="button"
                    onClick={() => onOpenAuth?.('login')}
                    className="btn-primary btn-small"
                  >
                    Sign in
                  </button>
                </div>
              ) : (
                <div className="flex items-center gap-2.5">
                  <input
                    type="text"
                    value={draft}
                    onChange={(e) => setDraft(e.target.value)}
                    placeholder={`Message ${channelType === 'GLOBAL' ? 'Global Zone' : 'Clan Radio'}...`}
                    disabled={sending}
                    maxLength={400}
                    className="form-input text-xs flex-1"
                  />
                  <button
                    type="submit"
                    disabled={sending || !draft.trim()}
                    className="btn-primary btn-small"
                  >
                    <SendAlt size={14} />
                    {sending ? 'Sending...' : 'Send'}
                  </button>
                </div>
              )}
            </form>
          </section>

          {/* Right 1/3: Daily Contracts + Active Servers */}
          <div className="lg:col-span-4 space-y-6">
            <section className="xmb-panel rounded-xl p-5 space-y-4">
              <div className="flex items-center justify-between pb-3 border-b border-white/[0.08]">
                <h2 className="text-[14.5px] font-semibold text-white">Daily Contracts</h2>
                <span className="text-[11.5px] text-white/50 font-mono-tabular">
                  Resets 00:00 UTC
                </span>
              </div>

              <div className="divide-y divide-white/[0.07]">
                {DAILY_CONTRACTS.map((c) => (
                  <div key={c.id} className="py-3 first:pt-0 last:pb-0 space-y-1.5">
                    <div className="flex items-center justify-between gap-2">
                      <span className="text-[13.5px] font-medium text-white">{c.title}</span>
                      <span className="text-[12px] font-mono-tabular text-[#e5c876]">
                        {c.progress}%
                      </span>
                    </div>
                    <p className="text-[12px] text-white/60 leading-snug">{c.desc}</p>
                    <div className="w-full h-1 bg-white/[0.12] rounded-full overflow-hidden">
                      <div
                        className="h-full bg-[#d9b85c] rounded-full"
                        style={{ width: `${c.progress}%` }}
                      />
                    </div>
                    <div className="text-[11.5px] text-white/55 font-mono-tabular">
                      Reward: {c.reward}
                    </div>
                  </div>
                ))}
              </div>
            </section>

            <section className="xmb-panel rounded-xl p-5 space-y-4">
              <div className="flex items-center justify-between pb-3 border-b border-white/[0.08]">
                <h2 className="text-[14.5px] font-semibold text-white">Active Servers</h2>
                <button
                  type="button"
                  onClick={loadServers}
                  className="text-white/55 hover:text-white transition-colors"
                  aria-label="Refresh servers"
                >
                  <Renew size={14} className={loadingServers ? 'animate-spin' : ''} />
                </button>
              </div>

              {loadingServers ? (
                <div className="text-[12.5px] text-white/55 py-3 text-center">
                  Loading server list...
                </div>
              ) : servers.length === 0 ? (
                <div className="text-[12.5px] text-white/50 py-3 text-center">
                  No active dedicated servers reported.
                </div>
              ) : (
                <div className="divide-y divide-white/[0.07]">
                  {servers.slice(0, 5).map((srv, idx) => {
                    const cur = srv.current_players ?? srv.players ?? 0;
                    const max = srv.max_players ?? srv.maxPlayers ?? 100;
                    const fillPct = Math.min(100, Math.round((cur / Math.max(1, max)) * 100));
                    return (
                      <div key={srv.id || `${srv.name}-${idx}`} className="py-2.5 first:pt-0 last:pb-0 space-y-1.5">
                        <div className="flex items-center justify-between gap-2">
                          <span className="text-[13px] font-medium text-white truncate">
                            {srv.name || `Zone Node #${idx + 1}`}
                          </span>
                          <button
                            type="button"
                            onClick={() => handleSelectServer(srv)}
                            className="text-[12px] font-medium text-[#e5c876] hover:underline shrink-0"
                          >
                            Select
                          </button>
                        </div>
                        <div className="flex items-center justify-between text-[11.5px] text-white/55 font-mono-tabular">
                          <span>{srv.zone || srv.game_mode || 'Pripyat'}</span>
                          <span>
                            {cur}/{max}
                          </span>
                        </div>
                        <div className="w-full h-1 bg-white/[0.12] rounded-full overflow-hidden">
                          <div
                            className="h-full bg-[#d9b85c] rounded-full"
                            style={{ width: `${fillPct}%` }}
                          />
                        </div>
                      </div>
                    );
                  })}
                </div>
              )}
            </section>
          </div>
        </div>
      </div>
    </div>
  );
}
