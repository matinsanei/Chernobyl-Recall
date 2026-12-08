import React, { useEffect, useRef, useState } from 'react';
import opentype from 'opentype.js';

/**
 * Animated SVG Handwriting Signature Splash (Componentry Signature pattern)
 * Draws "Chernobyl" (starting cleanly with "Che...") using opentype.js + Rogenz font,
 * holds, shifts color to electric blue (#38BDF8), and fades smoothly into the main UI.
 */
export default function SignatureSplash({
  text = 'Chernobyl',
  fontUrl = './assets/fonts/rogenz.otf',
  fontSize = 86,
  onComplete,
}) {
  const [glyphPaths, setGlyphPaths] = useState([]);
  const [viewBox, setViewBox] = useState('0 0 640 140');
  const [phase, setPhase] = useState('drawing'); // 'drawing' | 'blue' | 'exiting'
  const pathRefs = useRef([]);
  const [lengths, setLengths] = useState([]);

  useEffect(() => {
    let cancelled = false;
    opentype.load(fontUrl, (err, font) => {
      if (cancelled || err || !font) {
        return;
      }
      const scale = fontSize / font.unitsPerEm;
      let cursorX = 24;
      const baselineY = fontSize * 1.12;
      const paths = [];
      const glyphs = font.stringToGlyphs(text);

      for (let i = 0; i < glyphs.length; i++) {
        const glyph = glyphs[i];
        const pathObj = glyph.getPath(cursorX, baselineY, fontSize);
        const d = pathObj.toPathData(2);
        if (d) {
          paths.push({ id: `${i}-${glyph.name || i}`, d, index: i });
        }
        cursorX += (glyph.advanceWidth || 0) * scale;
        if (i < glyphs.length - 1) {
          cursorX += font.getKerningValue(glyph, glyphs[i + 1]) * scale;
        }
      }

      const width = Math.max(360, Math.ceil(cursorX + 24));
      const height = Math.ceil(fontSize * 1.48);
      setViewBox(`0 0 ${width} ${height}`);
      setGlyphPaths(paths);
    });
    return () => {
      cancelled = true;
    };
  }, [text, fontUrl, fontSize]);

  useEffect(() => {
    if (glyphPaths.length === 0) return;
    const measured = glyphPaths.map((_, idx) => {
      const el = pathRefs.current[idx];
      try {
        return el ? Math.ceil(el.getTotalLength()) : 500;
      } catch {
        return 500;
      }
    });
    setLengths(measured);
  }, [glyphPaths]);

  useEffect(() => {
    const reduced = window.matchMedia?.('(prefers-reduced-motion: reduce)')?.matches;
    if (reduced) {
      const t = setTimeout(() => onComplete?.(), 350);
      return () => clearTimeout(t);
    }

    const tBlue = setTimeout(() => setPhase('blue'), 1850);
    const tExit = setTimeout(() => setPhase('exiting'), 2850);
    const tDone = setTimeout(() => onComplete?.(), 3400);
    return () => {
      clearTimeout(tBlue);
      clearTimeout(tExit);
      clearTimeout(tDone);
    };
  }, [onComplete]);

  const activeColor = phase === 'drawing' ? '#F8FAFC' : '#38BDF8';
  const activeGlow =
    phase === 'drawing'
      ? 'drop-shadow(0 0 18px rgba(192, 132, 252, 0.55))'
      : 'drop-shadow(0 0 28px rgba(56, 189, 248, 0.85))';

  return (
    <div
      onClick={() => {
        setPhase('exiting');
        setTimeout(() => onComplete?.(), 280);
      }}
      role="status"
      aria-label="Initializing Chernobyl: Recall"
      className={`fixed inset-0 z-50 flex flex-col items-center justify-center bg-[#09090D] select-none transition-all duration-500 ease-out ${
        phase === 'exiting' ? 'opacity-0 scale-[1.03] pointer-events-none' : 'opacity-100 scale-100'
      }`}
    >
      {/* Subtle atmospheric radial glow */}
      <div
        aria-hidden="true"
        className="pointer-events-none absolute inset-0 transition-opacity duration-700"
        style={{
          background:
            phase === 'drawing'
              ? 'radial-gradient(circle at 50% 48%, rgba(115, 3, 247, 0.16) 0%, transparent 62%)'
              : 'radial-gradient(circle at 50% 48%, rgba(56, 189, 248, 0.2) 0%, transparent 62%)',
        }}
      />

      <div className="relative z-10 flex flex-col items-center px-6">
        {glyphPaths.length > 0 ? (
          <svg
            viewBox={viewBox}
            className="w-[min(560px,86vw)] h-auto overflow-visible transition-all duration-700"
            style={{ filter: activeGlow }}
          >
            {glyphPaths.map((g, idx) => {
              const len = lengths[idx] || 520;
              const delayMs = idx * 115;
              return (
                <path
                  key={g.id}
                  ref={(el) => {
                    pathRefs.current[idx] = el;
                  }}
                  d={g.d}
                  fill={activeColor}
                  stroke={activeColor}
                  strokeWidth={2.2}
                  strokeLinecap="round"
                  strokeLinejoin="round"
                  style={{
                    strokeDasharray: len,
                    strokeDashoffset: len,
                    fillOpacity: 0,
                    transition: 'stroke 650ms ease, fill 650ms ease',
                    animation: `sigDraw 1100ms cubic-bezier(0.22, 1, 0.36, 1) ${delayMs}ms forwards, sigFill 450ms ease ${delayMs + 680}ms forwards`,
                  }}
                />
              );
            })}
          </svg>
        ) : (
          <div
            className="font-rogenz text-6xl tracking-wider transition-colors duration-700"
            style={{ color: activeColor, filter: activeGlow }}
          >
            {text}
          </div>
        )}

        <div className="mt-4 flex items-center gap-3 text-[11px] font-semibold tracking-[0.28em] uppercase text-zinc-400">
          <span
            className="h-1.5 w-1.5 rounded-full transition-colors duration-500"
            style={{ backgroundColor: activeColor }}
          />
          <span>
            {phase === 'drawing' ? 'INITIALIZING ZONE PROTOCOL' : 'SYSTEMS ONLINE // ENTERING ZONE'}
          </span>
        </div>
      </div>
    </div>
  );
}
