import React, { useState, useEffect, useRef, useCallback } from 'react';
import {
  Radio,
  SendAlt,
  Locked,
  BareMetalServer,
  CheckmarkOutline,
  Renew,
  WarningAlt,
} from '@carbon/icons-react';
import { apiFetch, getWsUrl } from '../api/client';

const DAILY_CONTRACTS = [
  {
    id: 'c1',
    title: 'PRIPYAT RECONNAISSANCE',
    desc: 'Survive 15 minutes inside the Pripyat inner ring.',
    reward: '+120 MMR // 1,500 RU',
    progress: 65,
  },
  {
    id: 'c2',
    title: 'ARTIFACT EXTRACTION',
    desc: 'Secure 2 anomalous artifacts before emission wave.',
    reward: '+85 MMR // 950 RU',
    progress: 50,
  },
  {
    id: 'c3',
    title: 'SQUAD ELIMINATION',
    desc: 'Eliminate 3 hostile operators in Squads or Clan War.',
    reward: '+150 MMR // 2,200 RU',
    progress: 33,
  },
];

function formatMsgTime(ts) {
  try {
    if (!ts) return '--:--:--';
    const d = typeof ts === 'number' ? new Date(ts) : new Date(ts);
    if (Number.isNaN(d.getTime())) return String(ts);
    return d.toLocaleTimeString([], { hour12: false, hour: '2-digit', minute: '2-digit', second: '2-digit' });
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
          if (!payload.channel_type || (payload.channel_type === cur.type && payload.channel_id === cur.id)) {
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
            sender_callsign: account?.callsign || 'GUEST_STALKER',
            sender_faction: account?.faction || 'Loners',
            content: text,
            timestamp: Date.now(),
          },
        ]);
      }
    } catch (err) {
      setMsgError(`Transmit failed: ${err?.message || 'Unknown error'}`);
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
    showToast?.(`NODE SELECTED: ${srv.name || `${ip}:${port}`}`, 'success');
    onNavigate?.('play');
  };

  return (
    <div className="h-full overflow-y-auto custom-scrollbar px-8 py-6 bg-[#09090D] text-white">
      <div className="max-w-7xl mx-auto h-full flex flex-col gap-6">
        {/* Header */}
        <div className="flex flex-wrap items-center justify-between gap-4 border-b border-white/[0.08] pb-4 shrink-0">
          <div className="flex items-center gap-3">
            <div className="w-10 h-10 rounded-sm bg-[#7303F7]/20 border border-[#7303F7]/50 flex items-center justify-center text-[#C084FC]">
              <Radio size={22} />
            </div>
            <div>
              <div className="font-space-grotesk text-[11px] tracking-[0.2em] text-[#C084FC] uppercase">
                ENCRYPTED FREQUENCY // ZONE NET
              </div>
              <h1 className="font-space-grotesk text-2xl font-bold tracking-tight text-white">
                TACTICAL RADIO &amp; DAILY CONTRACTS
              </h1>
            </div>
          </div>

          <div
            className={`px-3 py-1.5 rounded-sm border text-xs font-space-grotesk font-bold tracking-wider flex items-center gap-2 ${
              wsConnected
                ? 'bg-emerald-500/10 border-emerald-500/40 text-emerald-300'
                : 'bg-red-500/10 border-red-500/40 text-red-400'
            }`}
          >
            <span
              className={`w-2 h-2 rounded-full ${
                wsConnected ? 'bg-emerald-400 animate-pulse' : 'bg-red-500'
              }`}
            />
            {wsConnected ? 'CONNECTED // ENCRYPTED' : 'OFFLINE'}
          </div>
        </div>

        {/* 2-Column Main Area (2/3 Left, 1/3 Right) */}
        <div className="grid grid-cols-1 lg:grid-cols-12 gap-6 flex-1 min-h-[460px]">
          {/* Left 2/3: Live Radio Chat */}
          <div className="lg:col-span-8 bg-[#101016] border border-white/[0.08] rounded-sm flex flex-col overflow-hidden min-h-[420px] max-h-[calc(100vh-210px)]">
            {/* Channel Tabs */}
            <div className="px-4 py-3 border-b border-white/[0.08] bg-white/[0.02] flex flex-wrap items-center justify-between gap-3 shrink-0">
              <div className="flex items-center gap-2" role="tablist">
                <button
                  type="button"
                  role="tab"
                  aria-selected={channelType === 'GLOBAL'}
                  onClick={switchToGlobal}
                  className={
                    channelType === 'GLOBAL'
                      ? 'btn-primary text-xs py-1.5 px-3.5'
                      : 'btn-secondary text-xs py-1.5 px-3.5'
                  }
                >
                  GLOBAL ZONE
                </button>
                <button
                  type="button"
                  role="tab"
                  aria-selected={channelType === 'CLAN'}
                  disabled={!hasClan}
                  onClick={switchToClan}
                  title={hasClan ? 'Switch to Clan Radio' : 'Join a clan to unlock Clan Radio'}
                  className={`${
                    channelType === 'CLAN'
                      ? 'btn-primary text-xs py-1.5 px-3.5'
                      : 'btn-secondary text-xs py-1.5 px-3.5'
                  } ${!hasClan ? 'opacity-45 cursor-not-allowed' : ''}`}
                >
                  CLAN RADIO {account?.clan_tag ? `[${account.clan_tag}]` : ''}
                </button>
              </div>
              <span className="font-space-grotesk text-[11px] text-zinc-400 tracking-wider">
                FREQ: {channelType === 'GLOBAL' ? '144.800 MHz' : 'CLAN-ENC'}
              </span>
            </div>

            {/* Scrollable Message Feed */}
            <div
              ref={feedRef}
              className="flex-1 overflow-y-auto custom-scrollbar p-4 space-y-2.5 text-xs font-mono"
            >
              {loadingMsgs ? (
                <div className="text-zinc-400 font-space-grotesk">Scanning frequency...</div>
              ) : messages.length === 0 ? (
                <div className="text-zinc-500 font-space-grotesk">
                  {msgError
                    ? `Radio quiet (${msgError})`
                    : 'No recent transmissions on this frequency.'}
                </div>
              ) : (
                messages.map((m, i) => {
                  const msgTime = m.timestamp || m.created_at;
                  const msgCallsign = m.sender_callsign || m.callsign || 'STALKER';
                  const msgFaction = m.sender_faction || m.faction;
                  const msgContent = m.content ?? m.message ?? m.text ?? '';
                  return (
                    <div
                      key={m.id || `${msgTime}-${i}`}
                      className="border-b border-white/[0.04] pb-2 leading-relaxed"
                    >
                      <span className="tabular-nums text-zinc-500 mr-2">
                        {formatMsgTime(msgTime)}
                      </span>
                      <span className="font-bold text-[#C084FC] mr-1.5">
                        [{msgCallsign}]
                      </span>
                      {msgFaction && (
                        <span className="text-[10px] font-space-grotesk text-zinc-400 mr-2">
                          ({msgFaction})
                        </span>
                      )}
                      <span className="text-zinc-200 break-words">{msgContent}</span>
                    </div>
                  );
                })
              )}
            </div>

            {/* Error Banner */}
            {msgError && messages.length > 0 && (
              <div className="px-4 py-1.5 bg-red-500/10 border-t border-red-500/30 text-xs text-red-400 flex items-center gap-2">
                <WarningAlt size={13} />
                <span>{msgError}</span>
              </div>
            )}

            {/* Transmit Bar */}
            <form
              onSubmit={handleTransmit}
              className="p-3.5 border-t border-white/[0.08] bg-[#0B0B10] shrink-0"
            >
              {!sessionToken ? (
                <div className="flex items-center justify-between gap-3 px-3 py-2 rounded-sm bg-white/[0.03] border border-white/[0.08]">
                  <div className="flex items-center gap-2 text-xs text-amber-400 font-space-grotesk">
                    <Locked size={14} />
                    <span>Sign in to transmit on encrypted Zone frequencies</span>
                  </div>
                  <button
                    type="button"
                    onClick={() => onOpenAuth?.('login')}
                    className="btn-primary text-xs py-1.5 px-3"
                  >
                    SIGN IN
                  </button>
                </div>
              ) : (
                <div className="flex items-center gap-2.5">
                  <input
                    type="text"
                    value={draft}
                    onChange={(e) => setDraft(e.target.value)}
                    placeholder={`Transmit on ${channelType === 'GLOBAL' ? 'GLOBAL ZONE' : 'CLAN RADIO'}...`}
                    disabled={sending}
                    maxLength={400}
                    className="form-input text-xs flex-1"
                  />
                  <button
                    type="submit"
                    disabled={sending || !draft.trim()}
                    className="btn-primary text-xs py-2 px-4 flex items-center gap-1.5 shrink-0"
                  >
                    <SendAlt size={14} />
                    {sending ? 'TRANSMITTING...' : 'TRANSMIT'}
                  </button>
                </div>
              )}
            </form>
          </div>

          {/* Right 1/3: Daily Contracts & Live Server Population */}
          <div className="lg:col-span-4 space-y-5">
            {/* Daily Zone Contracts */}
            <div className="bg-[#101016] border border-white/[0.08] rounded-sm p-4 space-y-3.5">
              <div className="flex items-center justify-between border-b border-white/[0.06] pb-2.5">
                <div className="flex items-center gap-2">
                  <CheckmarkOutline size={16} className="text-[#C084FC]" />
                  <h2 className="font-space-grotesk text-xs font-bold tracking-wider uppercase text-white">
                    DAILY ZONE CONTRACTS
                  </h2>
                </div>
                <span className="text-[10px] font-space-grotesk text-[#C084FC]">RESET 00:00 UTC</span>
              </div>

              <div className="space-y-3">
                {DAILY_CONTRACTS.map((c) => (
                  <div
                    key={c.id}
                    className="p-3 rounded-sm bg-white/[0.02] border border-white/[0.06] space-y-2"
                  >
                    <div className="flex items-center justify-between gap-2">
                      <span className="font-space-grotesk text-xs font-bold text-white">
                        {c.title}
                      </span>
                      <span className="text-[10px] font-space-grotesk text-[#C084FC] tabular-nums">
                        {c.progress}%
                      </span>
                    </div>
                    <p className="text-[11px] text-zinc-400 leading-snug">{c.desc}</p>
                    <div className="w-full h-1.5 bg-white/[0.06] rounded-full overflow-hidden">
                      <div
                        className="h-full bg-[#7303F7]"
                        style={{ width: `${c.progress}%` }}
                      />
                    </div>
                    <div className="text-[10px] font-space-grotesk text-emerald-400 tracking-wider">
                      REWARD: {c.reward}
                    </div>
                  </div>
                ))}
              </div>
            </div>

            {/* Live Server Population */}
            <div className="bg-[#101016] border border-white/[0.08] rounded-sm p-4 space-y-3.5">
              <div className="flex items-center justify-between border-b border-white/[0.06] pb-2.5">
                <div className="flex items-center gap-2">
                  <BareMetalServer size={16} className="text-[#C084FC]" />
                  <h2 className="font-space-grotesk text-xs font-bold tracking-wider uppercase text-white">
                    LIVE SERVER POPULATION
                  </h2>
                </div>
                <button
                  type="button"
                  onClick={loadServers}
                  className="text-zinc-400 hover:text-white transition-colors"
                  title="Refresh servers"
                >
                  <Renew size={14} className={loadingServers ? 'animate-spin' : ''} />
                </button>
              </div>

              {loadingServers ? (
                <div className="text-xs text-zinc-400 font-space-grotesk py-4 text-center">
                  Querying Master Server...
                </div>
              ) : servers.length === 0 ? (
                <div className="text-xs text-zinc-500 font-space-grotesk py-4 text-center">
                  No active dedicated servers reported.
                </div>
              ) : (
                <div className="space-y-2.5">
                  {servers.slice(0, 5).map((srv, idx) => {
                    const cur = srv.current_players ?? srv.players ?? 0;
                    const max = srv.max_players ?? srv.maxPlayers ?? 100;
                    const fillPct = Math.min(100, Math.round((cur / Math.max(1, max)) * 100));
                    return (
                      <div
                        key={srv.id || `${srv.name}-${idx}`}
                        className="p-2.5 rounded-sm bg-white/[0.02] border border-white/[0.06] space-y-1.5"
                      >
                        <div className="flex items-center justify-between gap-2">
                          <span className="text-xs font-semibold text-white truncate">
                            {srv.name || `Zone Node #${idx + 1}`}
                          </span>
                          <button
                            type="button"
                            onClick={() => handleSelectServer(srv)}
                            className="text-[10px] font-space-grotesk font-bold text-[#C084FC] hover:underline shrink-0"
                          >
                            DEPLOY
                          </button>
                        </div>
                        <div className="flex items-center justify-between text-[11px] text-zinc-400 font-space-grotesk tabular-nums">
                          <span>{srv.zone || srv.game_mode || 'Pripyat'}</span>
                          <span>
                            {cur}/{max}
                          </span>
                        </div>
                        <div className="w-full h-1 bg-white/[0.06] rounded-full overflow-hidden">
                          <div
                            className="h-full bg-[#C084FC]"
                            style={{ width: `${fillPct}%` }}
                          />
                        </div>
                      </div>
                    );
                  })}
                </div>
              )}
            </div>
          </div>
        </div>
      </div>
    </div>
  );
}
