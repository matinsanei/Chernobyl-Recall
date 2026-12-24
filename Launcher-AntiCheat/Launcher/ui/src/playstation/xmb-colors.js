/*
 * XMB monthly wave tints, from psdevwiki's "Template:XMB colors" —
 * derived from Sony's own rgb-01…rgb-12.dds wave textures.
 */
export const XMB_MONTHS = [
  { name: 'January', hex: '#D8BF1A' },
  { name: 'February', hex: '#6DB217' },
  { name: 'March', hex: '#E17E9A' },
  { name: 'April', hex: '#178816' },
  { name: 'May', hex: '#9A61C8' },
  { name: 'June', hex: '#02CDC7' },
  { name: 'July', hex: '#0C76C0' },
  { name: 'August', hex: '#B444C0' },
  { name: 'September', hex: '#E5A708' },
  { name: 'October', hex: '#875B1E' },
  { name: 'November', hex: '#E3412A' },
  { name: 'December', hex: '#C93A22' },
];

/* XMB property-split easings (a real XMB fingerprint) + frame-paced step */
export const XMB_STEP = 0.167; // XMB_DELAY = 166.667ms
export const EASE_POS = [0.5, 1, 0.89, 1]; // ease-out-quad
export const EASE_SCALE = [0.16, 1, 0.3, 1]; // ease-out-expo
export const EASE_FADE = [0, 0.55, 0.45, 1]; // ease-out-circ
