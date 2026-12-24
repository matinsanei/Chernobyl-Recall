import crypto from 'node:crypto';

const DEFAULT_LOADOUT = {
  primary_weapon: 'AK-74M Tactical',
  secondary_weapon: 'Makarov PM',
  armor_suit: 'Sunrise Suit',
  anomaly_detector: 'Bear Detector',
  attachments_json: JSON.stringify({
    optic: 'Kobra Red Dot',
    muzzle: 'PBS-4 Suppressor',
    magazine: '60-Rd Dual Drum',
  }),
};

function createSeedServers() {
  return [
    {
      id: 'eu-central-pripyat-01',
      name: '[EU-Central] Pripyat Hardcore #01',
      host: '127.0.0.1',
      port: 7777,
      region: 'EU-Central',
      zone: 'Pripyat',
      game_mode: 'BR_SOLO',
      current_players: 78,
      max_players: 100,
      tick_rate: 60,
      ping_ms: 22,
      status: 'READY',
    },
    {
      id: 'eu-west-redforest-02',
      name: '[EU-West] Red Forest Squads #02',
      host: '127.0.0.1',
      port: 7778,
      region: 'EU-West',
      zone: 'Red Forest',
      game_mode: 'BR_SQUADS',
      current_players: 64,
      max_players: 100,
      tick_rate: 60,
      ping_ms: 35,
      status: 'READY',
    },
    {
      id: 'na-east-rostok-03',
      name: '[NA-East] Rostok Arena #03',
      host: '127.0.0.1',
      port: 7779,
      region: 'NA-East',
      zone: 'Rostok',
      game_mode: 'FIVEM_CLAN_BR',
      current_players: 46,
      max_players: 64,
      tick_rate: 60,
      ping_ms: 88,
      status: 'READY',
    },
    {
      id: 'eu-central-zaton-04',
      name: '[EU-Central] Zaton Emission #04',
      host: '127.0.0.1',
      port: 7780,
      region: 'EU-Central',
      zone: 'Zaton',
      game_mode: 'BR_SQUADS',
      current_players: 91,
      max_players: 100,
      tick_rate: 60,
      ping_ms: 27,
      status: 'READY',
    },
  ];
}

function createSeedClans() {
  return [
    {
      id: 'clan-mono-01',
      name: 'Monolith Vanguard',
      tag: 'MONO',
      leader_id: 'seed-strelok',
      faction: 'Monolith',
      server_host: '127.0.0.1',
      server_port: 7788,
      server_region: 'EU-Central',
      game_mode: 'CLAN_WAR_BR',
      member_count: 18,
      current_players: 34,
      max_players: 64,
      ping_ms: 26,
      created_at: '2026-12-20T12:00:00Z',
    },
    {
      id: 'clan-duty-02',
      name: 'Rostok Iron Guard',
      tag: 'DUTY',
      leader_id: 'seed-degtyarev',
      faction: 'Duty',
      server_host: '127.0.0.1',
      server_port: 7789,
      server_region: 'EU-West',
      game_mode: 'BR_SQUADS',
      member_count: 14,
      current_players: 28,
      max_players: 64,
      ping_ms: 39,
      created_at: '2026-12-21T15:30:00Z',
    },
  ];
}

function createSeedMessages() {
  const now = Date.now();
  return [
    {
      id: 'msg-seed-1',
      channel_type: 'GLOBAL',
      channel_id: 'zone-global',
      sender_id: 'seed-strelok',
      sender_callsign: 'Strelok_Prime',
      sender_faction: 'Loners',
      content: 'Emission front clearing Sector 4 Pripyat. Squads moving north toward the Ferris wheel.',
      timestamp: now - 180000,
    },
    {
      id: 'msg-seed-2',
      channel_type: 'GLOBAL',
      channel_id: 'zone-global',
      sender_id: 'seed-degtyarev',
      sender_callsign: 'Degtyarev_UA',
      sender_faction: 'Duty',
      content: 'EU-Central #01 holding steady at 60Hz. Need two more for Red Forest squad drop.',
      timestamp: now - 60000,
    },
  ];
}

function createSeedFlags() {
  return [
    {
      id: 'flag-seed-1',
      account_id: 'acc-9182',
      callsign: 'Bandit_0x4F',
      flag_type: 'SPEED_HACK_DELTA',
      severity: 'HIGH',
      created_at: '2026-12-24 05:42:11 UTC',
    },
    {
      id: 'flag-seed-2',
      account_id: 'acc-4410',
      callsign: 'Snork_Bypass',
      flag_type: 'PAK_CHECKSUM_WARN',
      severity: 'MEDIUM',
      created_at: '2026-12-24 06:05:39 UTC',
    },
  ];
}

export function createControlPlaneStore() {
  const secret = crypto.randomBytes(32);
  const accountsById = new Map();
  const accountsByCallsign = new Map();
  const loadoutsByAccountId = new Map();
  const clansById = new Map(createSeedClans().map((c) => [c.id, c]));
  const servers = createSeedServers();
  const queueByAccountId = new Map();
  const chatChannels = new Map([['GLOBAL:zone-global', createSeedMessages()]]);
  const anticheatFlags = createSeedFlags();

  function hashPassword(password, salt = crypto.randomBytes(16).toString('hex')) {
    const derived = crypto.scryptSync(password, salt, 32).toString('hex');
    return `${salt}:${derived}`;
  }

  function verifyPassword(password, stored) {
    const [salt, hash] = String(stored || '').split(':');
    if (!salt || !hash) return false;
    const derived = crypto.scryptSync(password, salt, 32);
    const expected = Buffer.from(hash, 'hex');
    if (derived.length !== expected.length) return false;
    return crypto.timingSafeEqual(derived, expected);
  }

  function issueSessionToken(account) {
    const payload = Buffer.from(
      JSON.stringify({
        account_id: account.id,
        callsign: account.callsign,
        exp: Math.floor(Date.now() / 1000) + 86400,
      })
    ).toString('base64url');
    const sig = crypto.createHmac('sha256', secret).update(payload).digest('base64url');
    return `${payload}.${sig}`;
  }

  function verifySessionToken(token) {
    if (!token || typeof token !== 'string') return null;
    const parts = token.split('.');
    if (parts.length !== 2) return null;
    const [payload, sig] = parts;
    const expected = crypto.createHmac('sha256', secret).update(payload).digest('base64url');
    const a = Buffer.from(sig);
    const b = Buffer.from(expected);
    if (a.length !== b.length || !crypto.timingSafeEqual(a, b)) return null;
    try {
      const claims = JSON.parse(Buffer.from(payload, 'base64url').toString('utf8'));
      if (!claims?.account_id || claims.exp < Math.floor(Date.now() / 1000)) return null;
      return claims;
    } catch {
      return null;
    }
  }

  function publicAccount(acc) {
    if (!acc) return null;
    const clan = acc.clan_id ? clansById.get(acc.clan_id) : null;
    return {
      id: acc.id,
      callsign: acc.callsign,
      faction: acc.faction,
      mmr: acc.mmr,
      rank_tier: acc.rank_tier,
      wins: acc.wins,
      kd: acc.kd,
      clan_id: clan ? clan.id : null,
      clan_tag: clan ? clan.tag : null,
      is_banned: false,
    };
  }

  function register({ callsign, password, faction = 'Loners' }) {
    const clean = String(callsign || '').trim();
    if (!/^[A-Za-z0-9_-]{3,24}$/.test(clean)) {
      return { error: { status: 400, message: 'INVALID_CALLSIGN: Must be 3-24 chars [A-Za-z0-9_-]' } };
    }
    if (!password || String(password).length < 6 || String(password).length > 128) {
      return { error: { status: 400, message: 'INVALID_PASSWORD: Must be 6-128 characters' } };
    }
    const key = clean.toLowerCase();
    if (accountsByCallsign.has(key)) {
      return { error: { status: 409, message: 'CALLSIGN_ALREADY_EXISTS' } };
    }

    const account = {
      id: `acc-${crypto.randomUUID().slice(0, 8)}`,
      callsign: clean,
      passwordHash: hashPassword(String(password)),
      faction: String(faction || 'Loners').trim() || 'Loners',
      mmr: 1200,
      rank_tier: 'Stalker',
      wins: 3,
      kd: '1.35',
      clan_id: null,
    };
    accountsById.set(account.id, account);
    accountsByCallsign.set(key, account);
    loadoutsByAccountId.set(account.id, { account_id: account.id, ...DEFAULT_LOADOUT });

    return {
      data: {
        account: publicAccount(account),
        session_token: issueSessionToken(account),
        ban_status: { is_banned: false, reason: null },
        active_servers: listServers(),
      },
    };
  }

  function login({ callsign, password }) {
    const clean = String(callsign || '').trim();
    if (!clean) {
      return { error: { status: 400, message: 'CALLSIGN_REQUIRED' } };
    }
    const existing = accountsByCallsign.get(clean.toLowerCase());
    if (!existing) {
      return { error: { status: 401, message: 'ACCOUNT_NOT_FOUND_REGISTER_FIRST' } };
    }
    if (!verifyPassword(String(password || ''), existing.passwordHash)) {
      return { error: { status: 401, message: 'INVALID_CREDENTIALS' } };
    }

    return {
      data: {
        account: publicAccount(existing),
        session_token: issueSessionToken(existing),
        ban_status: { is_banned: false, reason: null },
        active_servers: listServers(),
      },
    };
  }

  function getAccountFromToken(token) {
    const claims = verifySessionToken(token);
    if (!claims) return null;
    const acc = accountsById.get(claims.account_id);
    return acc ? publicAccount(acc) : null;
  }

  function listServers() {
    return servers.map((s) => ({ ...s }));
  }

  function listClans() {
    return Array.from(clansById.values()).map((c) => ({ ...c }));
  }

  function createClan(token, { name, tag, faction = 'Loners', server_host = '127.0.0.1', server_port = 7788, server_region = 'EU-Central', game_mode = 'CLAN_WAR_BR' }) {
    const claims = verifySessionToken(token);
    if (!claims) return { error: { status: 401, message: 'UNAUTHORIZED' } };
    const acc = accountsById.get(claims.account_id);
    if (!acc) return { error: { status: 404, message: 'ACCOUNT_NOT_FOUND' } };

    const cleanName = String(name || '').trim();
    const cleanTag = String(tag || '').trim().toUpperCase();
    const portNum = Number(server_port);

    if (cleanName.length < 3 || cleanName.length > 32) {
      return { error: { status: 400, message: 'INVALID_CLAN_NAME: Must be 3-32 characters' } };
    }
    if (!/^[A-Z0-9]{2,6}$/.test(cleanTag)) {
      return { error: { status: 400, message: 'INVALID_CLAN_TAG: Must be 2-6 alphanumeric chars' } };
    }
    if (!Number.isInteger(portNum) || portNum < 1 || portNum > 65535) {
      return { error: { status: 400, message: 'INVALID_PORT' } };
    }
    for (const c of clansById.values()) {
      if (c.tag === cleanTag) {
        return { error: { status: 409, message: 'CLAN_TAG_ALREADY_EXISTS' } };
      }
    }

    if (acc.clan_id && clansById.has(acc.clan_id)) {
      const prev = clansById.get(acc.clan_id);
      prev.member_count = Math.max(0, prev.member_count - 1);
    }

    const clan = {
      id: `clan-${crypto.randomUUID().slice(0, 8)}`,
      name: cleanName,
      tag: cleanTag,
      leader_id: acc.id,
      faction: String(faction || acc.faction || 'Loners').trim(),
      server_host: String(server_host || '127.0.0.1').trim(),
      server_port: portNum,
      server_region: String(server_region || 'EU-Central').trim(),
      game_mode: String(game_mode || 'CLAN_WAR_BR').trim(),
      member_count: 1,
      current_players: 1,
      max_players: 64,
      ping_ms: 28,
      created_at: new Date().toISOString(),
    };
    clansById.set(clan.id, clan);
    acc.clan_id = clan.id;

    return { data: { ...clan } };
  }

  function joinClan(token, clanId) {
    const claims = verifySessionToken(token);
    if (!claims) return { error: { status: 401, message: 'UNAUTHORIZED' } };
    const acc = accountsById.get(claims.account_id);
    if (!acc) return { error: { status: 404, message: 'ACCOUNT_NOT_FOUND' } };

    const clan = clansById.get(clanId);
    if (!clan) return { error: { status: 404, message: 'CLAN_NOT_FOUND' } };

    if (acc.clan_id && acc.clan_id !== clan.id && clansById.has(acc.clan_id)) {
      const prev = clansById.get(acc.clan_id);
      prev.member_count = Math.max(0, prev.member_count - 1);
    }
    if (acc.clan_id !== clan.id) {
      clan.member_count += 1;
      acc.clan_id = clan.id;
    }

    return { data: { ...clan } };
  }

  function leaveClan(token) {
    const claims = verifySessionToken(token);
    if (!claims) return { error: { status: 401, message: 'UNAUTHORIZED' } };
    const acc = accountsById.get(claims.account_id);
    if (!acc) return { error: { status: 404, message: 'ACCOUNT_NOT_FOUND' } };

    if (!acc.clan_id) {
      return { data: { left: false } };
    }
    const prev = clansById.get(acc.clan_id);
    if (prev) {
      prev.member_count = Math.max(0, prev.member_count - 1);
    }
    acc.clan_id = null;
    return { data: { left: true } };
  }

  function enqueueMatchmaking({ account_id, callsign, mmr = 1000, region = 'EU_CENTRAL', party_size = 1 }) {
    if (!account_id) {
      return { error: { status: 400, message: 'ACCOUNT_ID_REQUIRED' } };
    }
    const ticket = {
      ticket_id: `tkt-${crypto.randomUUID().slice(0, 8)}`,
      account_id,
      callsign: callsign || 'STALKER',
      mmr: Number(mmr) || 1000,
      region,
      party_size: Number(party_size) || 1,
      queued_at: Date.now(),
      polls: 0,
    };
    queueByAccountId.set(account_id, ticket);
    return { data: { status: 'QUEUED', ticket_id: ticket.ticket_id } };
  }

  function getMatchmakingStatus(accountId) {
    const entry = queueByAccountId.get(accountId);
    if (!entry) {
      return {
        status: 'IDLE',
        is_queued: false,
        queued: false,
        position: null,
        assignment: null,
      };
    }

    entry.polls += 1;
    const elapsedMs = Date.now() - entry.queued_at;
    // Assign match after a brief realistic search window (~4 seconds or 3 polls)
    if (elapsedMs >= 4000 || entry.polls >= 3) {
      const target =
        servers.find((s) =>
          s.region.toUpperCase().replace('-', '_') === String(entry.region || '').toUpperCase()
        ) || servers[0];
      const assignment = {
        match_id: `match-${crypto.randomUUID().slice(0, 8)}`,
        lobby_id: `${target.zone.toUpperCase().replace(/\s+/g, '-')}-01`,
        server_host: target.host,
        server_port: target.port,
        region: entry.region,
      };
      queueByAccountId.delete(accountId);
      return {
        status: 'ASSIGNED',
        is_queued: false,
        queued: false,
        position: 0,
        match_id: assignment.match_id,
        assignment,
      };
    }

    return {
      status: 'QUEUED',
      is_queued: true,
      queued: true,
      queue_position: 1,
      position: 1,
      assignment: null,
    };
  }

  function cancelMatchmaking(accountId) {
    const existed = queueByAccountId.delete(accountId);
    return { cancelled: existed };
  }

  function getLoadout(accountId) {
    const existing = loadoutsByAccountId.get(accountId);
    if (!existing) {
      return { account_id: accountId, ...DEFAULT_LOADOUT };
    }
    return { ...existing };
  }

  function saveLoadout({ account_id, primary_weapon, secondary_weapon, armor_suit, anomaly_detector, attachments_json }) {
    if (!account_id) {
      return { error: { status: 400, message: 'ACCOUNT_ID_REQUIRED' } };
    }
    const next = {
      account_id,
      primary_weapon: primary_weapon || DEFAULT_LOADOUT.primary_weapon,
      secondary_weapon: secondary_weapon || DEFAULT_LOADOUT.secondary_weapon,
      armor_suit: armor_suit || DEFAULT_LOADOUT.armor_suit,
      anomaly_detector: anomaly_detector || DEFAULT_LOADOUT.anomaly_detector,
      attachments_json: typeof attachments_json === 'string' ? attachments_json : JSON.stringify(attachments_json || {}),
    };
    loadoutsByAccountId.set(account_id, next);
    return { data: { status: 'LOADOUT_SYNCHRONIZED', loadout: next } };
  }

  function attestAntiCheat(token, { client_hash, integrity_ok = true }) {
    const claims = verifySessionToken(token);
    if (!claims) return { error: { status: 401, message: 'UNAUTHORIZED' } };
    const cleanHash = String(client_hash || '').trim();
    const attestationId = `ATT-${crypto.randomUUID().slice(0, 8).toUpperCase()}`;
    const issuedAt = Math.floor(Date.now() / 1000);
    const sig = crypto
      .createHmac('sha256', secret)
      .update(`${attestationId}:${claims.account_id}:${cleanHash}:${Boolean(integrity_ok)}:${issuedAt}`)
      .digest('hex');

    if (!integrity_ok) {
      anticheatFlags.unshift({
        id: `flag-${crypto.randomUUID().slice(0, 8)}`,
        account_id: claims.account_id,
        callsign: claims.callsign,
        flag_type: 'INTEGRITY_MISMATCH',
        severity: 'HIGH',
        created_at: new Date().toISOString(),
      });
    }

    return {
      data: {
        attestation_id: attestationId,
        account_id: claims.account_id,
        client_hash: cleanHash,
        integrity_ok: Boolean(integrity_ok),
        issued_at: issuedAt,
        expires_at: issuedAt + 600,
        signature: `ed25519:${sig}`,
      },
    };
  }

  function getAntiCheatFlags(limit = 50) {
    return anticheatFlags.slice(0, Math.max(1, Math.min(100, Number(limit) || 50)));
  }

  function getChatMessages(channelType = 'GLOBAL', channelId = 'zone-global', limit = 30) {
    const key = `${channelType}:${channelId}`;
    const list = chatChannels.get(key) || [];
    const safeLimit = Math.max(1, Math.min(200, Number(limit) || 30));
    return list.slice(-safeLimit);
  }

  function sendChatMessage({ channel_type = 'GLOBAL', channel_id = 'zone-global', sender_id = 'guest', callsign = 'STALKER', faction = 'Loners', content }) {
    const text = String(content || '').trim();
    if (!text) {
      return { error: { status: 400, message: 'MESSAGE_CONTENT_EMPTY' } };
    }
    const key = `${channel_type}:${channel_id}`;
    if (!chatChannels.has(key)) {
      chatChannels.set(key, []);
    }
    const msg = {
      id: `msg-${crypto.randomUUID().slice(0, 8)}`,
      channel_type,
      channel_id,
      sender_id,
      sender_callsign: callsign || 'STALKER',
      sender_faction: faction || 'Loners',
      content: text.slice(0, 400),
      timestamp: Date.now(),
    };
    const arr = chatChannels.get(key);
    arr.push(msg);
    if (arr.length > 200) arr.shift();
    return { data: msg };
  }

  return {
    register,
    login,
    getAccountFromToken,
    listServers,
    listClans,
    createClan,
    joinClan,
    leaveClan,
    enqueueMatchmaking,
    getMatchmakingStatus,
    cancelMatchmaking,
    getLoadout,
    saveLoadout,
    attestAntiCheat,
    getAntiCheatFlags,
    getChatMessages,
    sendChatMessage,
  };
}
