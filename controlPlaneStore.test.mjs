import test from 'node:test';
import assert from 'node:assert/strict';
import { createControlPlaneStore } from './controlPlaneStore.mjs';

test('auth register, login, and bearer verification work end-to-end', () => {
  const store = createControlPlaneStore();

  const badReg = store.register({ callsign: 'ab', password: 'secret' });
  assert.equal(badReg.error.status, 400);

  const reg = store.register({
    callsign: 'Stalker_Zero',
    password: 'password123',
    faction: 'Duty',
  });
  assert.equal(reg.error, undefined);
  assert.equal(reg.data.account.callsign, 'Stalker_Zero');
  assert.equal(reg.data.account.faction, 'Duty');
  assert.ok(reg.data.session_token);

  const dup = store.register({
    callsign: 'stalker_zero',
    password: 'password123',
  });
  assert.equal(dup.error.status, 409);

  const badLogin = store.login({ callsign: 'Stalker_Zero', password: 'wrong' });
  assert.equal(badLogin.error.status, 401);

  const okLogin = store.login({ callsign: 'Stalker_Zero', password: 'password123' });
  assert.equal(okLogin.error, undefined);
  const me = store.getAccountFromToken(okLogin.data.session_token);
  assert.equal(me.callsign, 'Stalker_Zero');
});

test('clans create, join, and leave update account membership', () => {
  const store = createControlPlaneStore();
  const { data: auth } = store.register({
    callsign: 'Commander_01',
    password: 'password123',
    faction: 'Freedom',
  });

  const created = store.createClan(auth.session_token, {
    name: 'Pripyat Wolves',
    tag: 'WOLF',
    faction: 'Freedom',
    server_host: '127.0.0.1',
    server_port: 7791,
  });
  assert.equal(created.error, undefined);
  assert.equal(created.data.tag, 'WOLF');

  const meAfterCreate = store.getAccountFromToken(auth.session_token);
  assert.equal(meAfterCreate.clan_tag, 'WOLF');

  const left = store.leaveClan(auth.session_token);
  assert.equal(left.data.left, true);
  assert.equal(store.getAccountFromToken(auth.session_token).clan_id, null);

  const joined = store.joinClan(auth.session_token, 'clan-mono-01');
  assert.equal(joined.data.tag, 'MONO');
  assert.equal(store.getAccountFromToken(auth.session_token).clan_tag, 'MONO');
});

test('matchmaking enqueue, status progression, and cancel work', () => {
  const store = createControlPlaneStore();
  const q = store.enqueueMatchmaking({
    account_id: 'acc-1',
    callsign: 'LoneWolf',
    mmr: 1300,
    region: 'EU_CENTRAL',
  });
  assert.equal(q.data.status, 'QUEUED');

  const st1 = store.getMatchmakingStatus('acc-1');
  assert.equal(st1.status, 'QUEUED');
  assert.equal(st1.is_queued, true);

  const cancelled = store.cancelMatchmaking('acc-1');
  assert.equal(cancelled.cancelled, true);

  const stIdle = store.getMatchmakingStatus('acc-1');
  assert.equal(stIdle.status, 'IDLE');
});

test('loadout save/get, anti-cheat attestation, and chat messages work', () => {
  const store = createControlPlaneStore();
  const { data: auth } = store.register({
    callsign: 'Scout_77',
    password: 'password123',
  });

  const saved = store.saveLoadout({
    account_id: auth.account.id,
    primary_weapon: 'VSS Vintorez',
    secondary_weapon: 'PB Silenced',
    armor_suit: 'SEVA Suit',
    anomaly_detector: 'Veles Detector',
    attachments_json: JSON.stringify({ optic: 'PSO-1 4x Scope' }),
  });
  assert.equal(saved.data.status, 'LOADOUT_SYNCHRONIZED');
  assert.equal(store.getLoadout(auth.account.id).primary_weapon, 'VSS Vintorez');

  const att = store.attestAntiCheat(auth.session_token, {
    client_hash: 'abc123',
    integrity_ok: true,
  });
  assert.equal(att.data.integrity_ok, true);
  assert.match(att.data.signature, /^ed25519:/);

  const msg = store.sendChatMessage({
    channel_type: 'GLOBAL',
    channel_id: 'zone-global',
    sender_id: auth.account.id,
    callsign: auth.account.callsign,
    faction: 'Loners',
    content: 'All clear near Yanov.',
  });
  assert.equal(msg.data.content, 'All clear near Yanov.');
  const history = store.getChatMessages('GLOBAL', 'zone-global', 10);
  assert.equal(history[history.length - 1].content, 'All clear near Yanov.');
});
