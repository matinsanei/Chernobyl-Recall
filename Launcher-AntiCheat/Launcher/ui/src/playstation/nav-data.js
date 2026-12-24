/*
 * PlayStation XMB menu model for Chernobyl: Recall.
 * Icons are the RetroArch XMB monochrome set (/playstation/xmb, CC-BY-4.0) —
 * crisp white PNGs seated directly over the animated July XMB wave.
 */

export const DEFAULT_CATEGORY_INDEX = 2;

export function buildNavCategories({
  account = null,
  selectedNode = null,
  mmActive = false,
  mmElapsed = '00:00',
  mmPosition = 1,
  mmAssignment = null,
  serverCount = 4,
  credits = 12500,
} = {}) {
  const nodeName = selectedNode?.name || 'Pripyat Hardcore #01';
  const nodePing = selectedNode?.pingMs ? `${selectedNode.pingMs}ms` : '22ms';

  const matchTitle = mmAssignment
    ? 'Deploy to Match'
    : mmActive
      ? 'Cancel Search'
      : 'Find Match';

  const matchSubtitle = mmAssignment
    ? `Lobby ${mmAssignment.lobby_id || 'PRIPYAT-01'} · ready for insertion`
    : mmActive
      ? `Searching EU Central · ${mmElapsed} · position #${mmPosition}`
      : 'Ranked extraction · EU Central · Solo';

  return [
    {
      id: 'armory',
      label: 'Armory',
      icon: 'folder',
      anchor: '#loadout',
      items: [
        {
          id: 'loadout-editor',
          icon: 'rename',
          title: 'Loadout Editor',
          subtitle: 'Primary rifle, armor suit & optics',
          action: { type: 'navigate', target: 'loadout' },
        },
        {
          id: 'weapon-blueprints',
          icon: 'add-favorite',
          title: 'Weapon Blueprints',
          subtitle: `Sidorovich exchange · ${Number(credits || 0).toLocaleString()} ZC`,
          action: { type: 'navigate', target: 'shop' },
        },
        {
          id: 'tactical-presets',
          icon: 'file',
          title: 'Saved Presets',
          subtitle: 'Assault, Recon & Heavy configurations',
          action: { type: 'navigate', target: 'loadout' },
        },
      ],
    },
    {
      id: 'social',
      label: 'Social',
      icon: 'menu_user',
      anchor: '#clans',
      items: [
        {
          id: 'clans',
          icon: 'favorites',
          title: 'Clan Command',
          subtitle: account?.clan_tag
            ? `Active roster [${account.clan_tag}] · dedicated clan servers`
            : 'Join or register a dedicated clan server',
          action: { type: 'navigate', target: 'clans' },
        },
        {
          id: 'comms',
          icon: 'movies',
          title: 'Tactical Radio',
          subtitle: 'Live global & clan frequency · daily contracts',
          action: { type: 'navigate', target: 'comms' },
        },
        {
          id: 'ranking',
          icon: 'menu_log',
          title: 'Leaderboard',
          subtitle: account
            ? `${account.rank_tier || 'Stalker'} · ${account.mmr ?? 1000} MMR`
            : 'Season 01 competitive standings',
          action: { type: 'navigate', target: 'ranking' },
        },
      ],
    },
    {
      id: 'play',
      label: 'Play',
      icon: 'default',
      anchor: '#play',
      items: [
        {
          id: 'find-match',
          icon: 'netplay',
          title: matchTitle,
          subtitle: matchSubtitle,
          action: { type: 'matchmaking', mode: 'BR_SOLO' },
        },
        {
          id: 'quick-deploy',
          icon: 'add-favorite',
          title: 'Quick Deploy',
          subtitle: `${nodeName} · ${nodePing}`,
          action: { type: 'quick-deploy' },
        },
        {
          id: 'zone-nodes',
          icon: 'database',
          title: 'Zone Nodes',
          subtitle: `${serverCount} active 60Hz dedicated servers`,
          action: { type: 'navigate', target: 'nodes' },
        },
        {
          id: 'squads-drop',
          icon: 'menu_user',
          title: 'Squads Drop',
          subtitle: '4-operator tactical extraction · EU Central',
          action: { type: 'matchmaking', mode: 'BR_SQUADS' },
        },
      ],
    },
    {
      id: 'security',
      label: 'Security',
      icon: 'menu_check',
      anchor: '#security',
      items: [
        {
          id: 'anticheat',
          icon: 'menu_check',
          title: 'Zone-Shield Integrity',
          subtitle: 'Ed25519 attestation & recent telemetry flags',
          action: { type: 'open-anticheat' },
        },
        {
          id: 'account',
          icon: 'menu_user',
          title: account ? account.callsign : 'Sign In / Register',
          subtitle: account
            ? `${account.faction || 'Loners'} · ${account.mmr ?? 1000} MMR · select to sign out`
            : 'Authenticate for ranked play, clans & cloud loadouts',
          action: { type: account ? 'logout' : 'open-auth' },
        },
        {
          id: 'system-status',
          icon: 'clock',
          title: 'Control-Plane Status',
          subtitle: 'Check live latency & cluster health',
          action: { type: 'ping-health' },
        },
      ],
    },
    {
      id: 'settings',
      label: 'Settings',
      icon: 'settings',
      anchor: '#settings',
      items: [
        {
          id: 'engine-graphics',
          icon: 'menu_ui',
          title: 'Engine & Graphics',
          subtitle: 'Lumen GI, shadows & texture streaming pool',
          action: { type: 'navigate', target: 'settings' },
        },
        {
          id: 'network-config',
          icon: 'netplay',
          title: 'Network & Endpoint',
          subtitle: 'Master server address, bandwidth & UDP hole punching',
          action: { type: 'navigate', target: 'settings' },
        },
        {
          id: 'about-recall',
          icon: 'menu_info',
          title: 'About Chernobyl: Recall',
          subtitle: 'Open-source UE 5.5.4 multiplayer mod · 60Hz ENet',
          action: { type: 'about' },
        },
      ],
    },
  ];
}

export const NAV = buildNavCategories();

export function clampIndex(index, length) {
  if (!Number.isFinite(length) || length <= 0) return 0;
  return Math.min(length - 1, Math.max(0, index));
}

/** Linear hex blend, for deriving the panel gradient from the monthly tint. */
export function mix(hex, other, weight) {
  const a = hex.match(/\w\w/g).map((c) => parseInt(c, 16));
  const b = other.match(/\w\w/g).map((c) => parseInt(c, 16));
  return `rgb(${a.map((v, i) => Math.round(v + (b[i] - v) * weight)).join(',')})`;
}
