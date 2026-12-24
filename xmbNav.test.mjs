import test from 'node:test';
import assert from 'node:assert/strict';
import {
  buildNavCategories,
  clampIndex,
  DEFAULT_CATEGORY_INDEX,
  mix,
} from './Launcher-AntiCheat/Launcher/ui/src/playstation/nav-data.js';
import { XMB_MONTHS } from './Launcher-AntiCheat/Launcher/ui/src/playstation/xmb-colors.js';

test('mix blends hex colors linearly', () => {
  assert.equal(mix('#000000', '#ffffff', 0), 'rgb(0,0,0)');
  assert.equal(mix('#000000', '#ffffff', 1), 'rgb(255,255,255)');
  assert.equal(mix('#0C76C0', '#000000', 0.5), 'rgb(6,59,96)');
  assert.equal(XMB_MONTHS[6].hex, '#0C76C0');
});

test('clampIndex bounds indices safely', () => {
  assert.equal(clampIndex(-2, 5), 0);
  assert.equal(clampIndex(10, 5), 4);
  assert.equal(clampIndex(2, 5), 2);
  assert.equal(clampIndex(0, 0), 0);
});

test('buildNavCategories centers Play category and reflects live state', () => {
  const nav = buildNavCategories({
    account: { callsign: 'Stalker_Zero', clan_tag: 'WOLF', mmr: 1450, rank_tier: 'Veteran' },
    selectedNode: { name: 'Red Forest #02', pingMs: 31 },
    mmActive: true,
    mmElapsed: '00:14',
    mmPosition: 2,
    serverCount: 6,
  });

  assert.equal(nav.length, 5);
  assert.equal(nav[DEFAULT_CATEGORY_INDEX].id, 'play');
  assert.equal(nav[DEFAULT_CATEGORY_INDEX].items[0].title, 'Cancel Search');
  assert.match(nav[DEFAULT_CATEGORY_INDEX].items[0].subtitle, /00:14/);
  assert.match(nav[DEFAULT_CATEGORY_INDEX].items[1].subtitle, /Red Forest #02 · 31ms/);
  assert.match(nav[DEFAULT_CATEGORY_INDEX].items[2].subtitle, /6 active/);
  assert.equal(nav[3].items[1].title, 'Stalker_Zero');
});
