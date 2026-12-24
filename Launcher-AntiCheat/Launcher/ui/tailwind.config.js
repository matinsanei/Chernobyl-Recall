import path from 'node:path';
import { fileURLToPath } from 'node:url';

const __dirname = path.dirname(fileURLToPath(import.meta.url));

/** @type {import('tailwindcss').Config} */
export default {
  content: [
    path.join(__dirname, 'index.html'),
    path.join(__dirname, 'src/**/*.{js,jsx}'),
  ],
  theme: {
    extend: {
      colors: {
        stalker: {
          bg: '#09090D',
          surface: '#111118',
          purple: '#7303F7',
          glow: '#C084FC',
          muted: '#9CA3AF',
        },
      },
      fontFamily: {
        sans: ['Poppins', 'ui-sans-serif', 'system-ui', '-apple-system', 'sans-serif'],
        rogenz: ['Rogenz', 'sans-serif'],
        display: ['Rogenz', 'Poppins', 'ui-sans-serif', 'system-ui', 'sans-serif'],
        'space-grotesk': ['Poppins', 'ui-sans-serif', 'system-ui', '-apple-system', 'sans-serif'],
      },
    },
  },
  plugins: [],
};
