/** @type {import('tailwindcss').Config} */
export default {
  content: ['./index.html', './src/**/*.{js,jsx}'],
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
        rogenz: ['Rogenz', 'sans-serif'],
        display: ['Rogenz', 'ui-sans-serif', 'system-ui', 'sans-serif'],
        'space-grotesk': ['ui-sans-serif', 'system-ui', '-apple-system', 'sans-serif'],
      },
    },
  },
  plugins: [],
};
