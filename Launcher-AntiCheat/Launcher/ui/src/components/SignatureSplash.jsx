import { useEffect, useId, useState } from 'react';
import { motion } from 'framer-motion';
import opentype from 'opentype.js';

export function Signature({
  text = 'Signature',
  color = 'currentColor',
  fontSize = 32,
  duration = 1.5,
  delay = 0,
  className = '',
  inView = false,
  once = true,
  fontUrl,
}) {
  const [paths, setPaths] = useState([]);
  const [width, setWidth] = useState(300);
  const height = fontSize * 3; // Give plenty of vertical space
  const horizontalPadding = fontSize * 0.1;
  const topMargin = fontSize * 1.5; // Shift down
  const baseline = topMargin;
  const maskId = `signature-reveal-${useId().replace(/:/g, '')}`;

  useEffect(() => {
    let cancelled = false;

    async function load() {
      try {
        let font;
        const fontPaths = fontUrl
          ? [fontUrl]
          : [
              './assets/fonts/LastoriaBoldRegular.otf',
              './assets/fonts/rogenz.otf',
              '/LastoriaBoldRegular.otf',
              'https://www.componentry.fun/LastoriaBoldRegular.otf',
            ];

        for (const path of fontPaths) {
          try {
            font = await opentype.load(path);
            if (font) break;
          } catch {
            // Try next path
          }
        }

        if (!font) {
          throw new Error('Font could not be loaded from any path');
        }

        let x = horizontalPadding;
        const newPaths = [];

        for (const char of text) {
          const glyph = font.charToGlyph(char);
          const glyphPath = glyph.getPath(x, baseline, fontSize);
          newPaths.push(glyphPath.toPathData(3));

          const advanceWidth = glyph.advanceWidth ?? font.unitsPerEm;
          x += advanceWidth * (fontSize / font.unitsPerEm);
        }

        if (!cancelled) {
          setPaths(newPaths);
          setWidth(x + horizontalPadding);
        }
      } catch (error) {
        console.error('Signature component font load error:', error);
        if (!cancelled) {
          setPaths([]);
          setWidth(text.length * fontSize * 0.6);
        }
      }
    }

    load();
    return () => {
      cancelled = true;
    };
  }, [text, fontSize, baseline, horizontalPadding, fontUrl]);

  const variants = {
    hidden: { pathLength: 0, opacity: 0 },
    visible: { pathLength: 1, opacity: 1 },
  };

  return (
    <motion.svg
      key={paths.length}
      width={width}
      height={height}
      viewBox={`0 0 ${width} ${height}`}
      fill="none"
      className={`overflow-visible ${className}`}
      initial="hidden"
      whileInView={inView ? 'visible' : undefined}
      animate={inView ? undefined : 'visible'}
      viewport={{ once }}
    >
      <defs>
        <mask id={maskId} maskUnits="userSpaceOnUse">
          {paths.map((d, i) => (
            <motion.path
              key={i}
              d={d}
              stroke="white"
              strokeWidth={fontSize * 0.22}
              fill="none"
              variants={variants}
              transition={{
                pathLength: {
                  delay: delay + i * 0.2,
                  duration,
                  ease: 'easeInOut',
                },
                opacity: {
                  delay: delay + i * 0.2 + 0.01,
                  duration: 0.01,
                },
              }}
              vectorEffect="non-scaling-stroke"
              strokeLinecap="round"
              strokeLinejoin="round"
            />
          ))}
        </mask>
      </defs>

      {paths.map((d, i) => (
        <motion.path
          key={i}
          d={d}
          stroke={color}
          strokeWidth={2}
          fill="none"
          style={{ transition: 'stroke 450ms cubic-bezier(0.22, 1, 0.36, 1)' }}
          variants={variants}
          transition={{
            pathLength: {
              delay: delay + i * 0.2,
              duration,
              ease: 'easeInOut',
            },
            opacity: {
              delay: delay + i * 0.2 + 0.01,
              duration: 0.01,
            },
          }}
          vectorEffect="non-scaling-stroke"
          strokeLinecap="butt"
          strokeLinejoin="round"
        />
      ))}

      <g mask={`url(#${maskId})`}>
        {paths.map((d, i) => (
          <path
            key={i}
            d={d}
            fill={color}
            style={{ transition: 'fill 450ms cubic-bezier(0.22, 1, 0.36, 1)' }}
          />
        ))}
      </g>
    </motion.svg>
  );
}

export function SignatureSplash({ text = 'Chernobyl', onComplete }) {
  // Phases: 'draw' -> 'blue' -> 'exit'
  const [phase, setPhase] = useState('draw');

  useEffect(() => {
    const charCount = Math.max(text.length, 1);
    const drawFinishMs = Math.round((0.1 + (charCount - 1) * 0.2 + 0.85) * 1000);

    const blueTimer = setTimeout(() => setPhase('blue'), drawFinishMs + 250);
    const exitTimer = setTimeout(() => setPhase('exit'), drawFinishMs + 1150);
    const doneTimer = setTimeout(() => {
      if (onComplete) onComplete();
    }, drawFinishMs + 1700);

    return () => {
      clearTimeout(blueTimer);
      clearTimeout(exitTimer);
      clearTimeout(doneTimer);
    };
  }, [text, onComplete]);

  const activeColor = phase === 'draw' ? '#F8FAFC' : '#38BDF8';

  return (
    <div
      className="fixed inset-0 z-[100] flex flex-col items-center justify-center bg-[#06060b] select-none transition-all duration-[550ms] ease-out"
      style={{
        opacity: phase === 'exit' ? 0 : 1,
        transform: phase === 'exit' ? 'scale(1.04)' : 'scale(1)',
        pointerEvents: phase === 'exit' ? 'none' : 'auto',
      }}
    >
      {/* Subtle ambient glow that shifts to electric blue */}
      <div
        className="pointer-events-none absolute w-[560px] h-[240px] rounded-full blur-[95px] transition-all duration-700"
        style={{
          background:
            phase === 'draw'
              ? 'radial-gradient(circle, rgba(168, 85, 247, 0.18), transparent 70%)'
              : 'radial-gradient(circle, rgba(56, 189, 248, 0.32), transparent 70%)',
        }}
      />

      {/* Exact Componentry Signature SVG */}
      <div
        className="relative flex flex-col items-center justify-center px-8 transition-all duration-500"
        style={{
          filter:
            phase === 'blue' || phase === 'exit'
              ? 'drop-shadow(0 0 22px rgba(56, 189, 248, 0.55))'
              : 'drop-shadow(0 0 10px rgba(248, 250, 252, 0.12))',
        }}
      >
        <Signature
          text={text}
          color={activeColor}
          fontSize={96}
          duration={0.85}
          delay={0.1}
          className="max-w-[90vw] h-auto"
        />

        <div
          className="mt-1 flex items-center gap-3 transition-all duration-500"
          style={{
            opacity: phase === 'draw' ? 0.55 : 0.95,
          }}
        >
          <span
            className="h-px w-10 transition-colors duration-500"
            style={{ backgroundColor: phase === 'draw' ? '#7c3aed' : '#38BDF8' }}
          />
          <span
            className="text-[11px] font-semibold tracking-[0.38em] uppercase transition-colors duration-500"
            style={{ color: phase === 'draw' ? '#a1a1aa' : '#7dd3fc' }}
          >
            Recall // Tactical Uplink
          </span>
          <span
            className="h-px w-10 transition-colors duration-500"
            style={{ backgroundColor: phase === 'draw' ? '#7c3aed' : '#38BDF8' }}
          />
        </div>
      </div>
    </div>
  );
}

export default SignatureSplash;
