(() => {
  const canvas = document.getElementById('snow-canvas');
  const ctx = canvas.getContext('2d');
  const flakes = Array.from({ length: 48 }, () => ({
    x: Math.random() * window.innerWidth,
    y: Math.random() * window.innerHeight,
    r: 0.9 + Math.random() * 1.5,
    v: 0.4 + Math.random() * 0.9,
  }));

  function resize() { canvas.width = window.innerWidth; canvas.height = window.innerHeight; }
  window.addEventListener('resize', resize);
  resize();

  function frame() {
    ctx.clearRect(0, 0, canvas.width, canvas.height);
    ctx.fillStyle = 'rgba(226, 232, 240, 0.4)';
    for (const f of flakes) {
      ctx.beginPath();
      ctx.arc(f.x, f.y, f.r, 0, Math.PI * 2);
      ctx.fill();
      f.y += f.v;
      if (f.y > canvas.height) { f.y = -4; f.x = Math.random() * canvas.width; }
    }
    requestAnimationFrame(frame);
  }
  requestAnimationFrame(frame);

  document.getElementById('btn-download-exe').addEventListener('click', (e) => {
    e.preventDefault();
    const el = document.getElementById('live-nodes');
    el.textContent = 'PREPARING ChornobylLauncher-win64.exe (3.2 MB)...';
  });
})();
