import React from 'react';

/* The face buttons as tiny stroke glyphs, for the hint strip. */

const base = {
  viewBox: '0 0 24 24',
  fill: 'none',
  stroke: 'currentColor',
  strokeWidth: 3,
  strokeLinecap: 'round',
  strokeLinejoin: 'round',
};

export function CrossGlyph(props) {
  return (
    <svg {...base} {...props}>
      <path d="m5.5 5.5 13 13M18.5 5.5l-13 13" />
    </svg>
  );
}

export function CircleGlyph(props) {
  return (
    <svg {...base} {...props}>
      <circle cx="12" cy="12" r="8.5" />
    </svg>
  );
}

export function TriangleGlyph(props) {
  return (
    <svg {...base} {...props}>
      <path d="M12 4.5 21 19.5H3L12 4.5Z" />
    </svg>
  );
}

export function SquareGlyph(props) {
  return (
    <svg {...base} {...props}>
      <rect x="5" y="5" width="14" height="14" />
    </svg>
  );
}
