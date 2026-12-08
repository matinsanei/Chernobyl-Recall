import { useEffect, useId, useState } from 'react';
import { motion } from 'framer-motion';
import opentype from 'opentype.js';

function loadFontBuffer(url) {
  return new Promise((resolve, reject) => {
    const xhr = new XMLHttpRequest();
    xhr.open('GET', url, true);
    xhr.responseType = 'arraybuffer';
    xhr.onload = () => {
      if (xhr.status === 200 || xhr.status === 0) {
        if (xhr.response && xhr.response.byteLength > 0) {
          resolve(xhr.response);
          return;
        }
      }
      reject(new Error(`Failed to load font: ${url} (status ${xhr.status})`));
    };
    xhr.onerror = () => reject(new Error(`Network error loading font: ${url}`));
    xhr.send();
  });
}

export function Signature({
  text = 'Signature',
  color = '#FFFFFF',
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
            const buffer = await loadFontBuffer(path);
            font = opentype.parse(buffer);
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
          <path key={i} d={d} fill={color} />
        ))}
      </g>
    </motion.svg>
  );
}

export function SignatureSplash({ text = 'Chernobyl', onComplete }) {
  const [exiting, setExiting] = useState(false);

  useEffect(() => {
    const charCount = Math.max(text.length, 1);
    const drawFinishMs = Math.round((0.1 + (charCount - 1) * 0.2 + 0.85) * 1000);

    const exitTimer = setTimeout(() => setExiting(true), drawFinishMs + 600);
    const doneTimer = setTimeout(() => {
      if (onComplete) onComplete();
    }, drawFinishMs + 1150);

    return () => {
      clearTimeout(exitTimer);
      clearTimeout(doneTimer);
    };
  }, [text, onComplete]);

  return (
    <div
      className="fixed inset-0 z-[100] flex items-center justify-center bg-[#06060b] select-none transition-all duration-[550ms] ease-out"
      style={{
        opacity: exiting ? 0 : 1,
        transform: exiting ? 'scale(1.04)' : 'scale(1)',
        pointerEvents: exiting ? 'none' : 'auto',
      }}
    >
      <Signature
        text={text}
        color="#FFFFFF"
        fontSize={96}
        duration={0.85}
        delay={0.1}
        className="max-w-[90vw] h-auto"
      />
    </div>
  );
}

export default SignatureSplash;
