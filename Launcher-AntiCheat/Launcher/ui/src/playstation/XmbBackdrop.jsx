import React, { Component, memo, useMemo } from 'react';
import { MeshGradient } from '@paper-design/shaders-react';
import { useReducedMotion } from 'motion/react';

const MeshGradientMemo = memo(MeshGradient);

class ShaderBoundary extends Component {
  constructor(props) {
    super(props);
    this.state = { failed: false };
  }

  static getDerivedStateFromError() {
    return { failed: true };
  }

  render() {
    if (this.state.failed) return null;
    return this.props.children;
  }
}

/*
 * Atmospheric Pripyat XMB Backdrop:
 * 1. Blurred Pripyat Ferris wheel photography (assets/bg_2.jpg)
 * 2. Measured dark atmospheric scrim for WCAG AA text contrast
 * 3. Animated 1/3-resolution MeshGradient wave tinted to overcast Zone mist & ochre
 *    blended smoothly across the blurred photo (preserving the exact PlayStation XMB motion).
 */
export default function XmbBackdrop({ dimmed = false }) {
  const reduceMotion = useReducedMotion();

  const meshColors = useMemo(
    () => [
      '#181c16', // deep Pripyat pine shadow
      '#4b5144', // overcast mist slate
      '#cfd2c3', // luminous overcast sky highlight
      '#272b22', // weathered iron dark
      '#a8975d', // Pripyat Ferris wheel gondola ochre
    ],
    []
  );

  return (
    <div
      aria-hidden="true"
      data-testid="xmb-backdrop"
      className="pointer-events-none fixed inset-0 z-0 overflow-hidden bg-[#121511]"
    >
      {/* Blurred Pripyat Ferris wheel photography */}
      <img
        src="./assets/bg_2.jpg"
        alt=""
        draggable={false}
        referrerPolicy="no-referrer"
        className="h-full w-full object-cover object-center scale-[1.07] blur-[11px] sm:blur-[13px] brightness-[0.82] contrast-[1.04] saturate-[0.95] transition-all duration-500"
      />

      {/* Measured contrast scrim — slightly deeper on dense sub-pages */}
      <div
        className="absolute inset-0 transition-opacity duration-300"
        style={{
          background: dimmed
            ? 'linear-gradient(180deg, rgba(10, 12, 10, 0.70) 0%, rgba(10, 12, 10, 0.62) 50%, rgba(8, 10, 8, 0.80) 100%)'
            : 'linear-gradient(180deg, rgba(12, 14, 11, 0.44) 0%, rgba(10, 12, 9, 0.34) 46%, rgba(8, 10, 8, 0.66) 100%)',
        }}
      />

      {/* The XMB wave: 1/3-resolution mesh shader upscaled 3x, blended softly over the photo */}
      <div
        className="absolute inset-0 overflow-hidden mix-blend-soft-light transition-opacity duration-300"
        style={{ opacity: dimmed ? 0.36 : 0.62 }}
      >
        <ShaderBoundary>
          <div
            style={{
              width: '33.4%',
              height: '33.4%',
              transform: 'scale(3)',
              transformOrigin: '0 0',
            }}
          >
            <MeshGradientMemo
              colors={meshColors}
              distortion={0.75}
              swirl={0.2}
              speed={reduceMotion ? 0 : 0.32}
              width="100%"
              height="100%"
            />
          </div>
        </ShaderBoundary>
      </div>

      {/* Subtle radial atmospheric vignette to anchor central XMB focus */}
      <div
        className="absolute inset-0"
        style={{
          background:
            'radial-gradient(ellipse 75% 68% at 50% 44%, rgba(255, 255, 255, 0.05) 0%, rgba(8, 10, 8, 0.38) 100%)',
        }}
      />
    </div>
  );
}
